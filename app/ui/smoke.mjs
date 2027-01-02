// Run from app/ui with a verified fx-chain --with-test checkout and the history example.
import { chromium } from "playwright-core";
import { createServer } from "vite";
import { execFileSync } from "node:child_process";
import { resolve } from "node:path";
import assert from "node:assert/strict";

const [, , checkout, file = "Sources/UI/Cell.swift", number = "3", screenshot] =
  process.argv;
const root = resolve(checkout);
const line = Number(number);
const data = JSON.parse(
  execFileSync(
    resolve("../../target/release/examples/history"),
    [resolve(root, file), number],
    { maxBuffer: 16000000 },
  ),
);
const {
  code,
  result: { history },
} = data;
const server = await createServer({ server: { host: "127.0.0.1" } });
await server.listen();
const browser = await chromium.launch({ channel: "chrome" });
try {
  const page = await browser.newPage({
    viewport: { width: 1260, height: 780 },
  });
  page.on("pageerror", console.error);
  await page.route("**/", (route) =>
    route.fulfill({
      contentType: "text/html",
      body: '<meta charset=utf-8><div id="app"></div>',
    }),
  );
  await page.goto(server.resolvedUrls.local[0]);
  await page.evaluate(async (data) => {
    const { mockWindows, mockIPC } =
      await import("/node_modules/@tauri-apps/api/mocks.js");
    mockWindows("main");
    mockIPC(
      (cmd, args) => {
        if (cmd === "open_repo") return data;
        if (cmd === "file_at") return args.onData.onmessage(data.code);
        if (cmd === "query") {
          window.range = [args.start, args.end];
          return args.onData.onmessage(data.result);
        }
        if (cmd === "open_task") {
          window.task = args;
          return;
        }
        throw Error(cmd);
      },
      { shouldMockEvents: true },
    );
    await import("/src/main.ts");
    const { emit } = await import("/node_modules/@tauri-apps/api/event.js");
    await new Promise((resolve) => setTimeout(resolve, 20));
    await emit("tauri://drag-drop", {
      position: { x: 1, y: 1 },
      paths: [data.root + "/" + data.file],
    });
  }, data);
  const editor = page.locator(".cm-content");
  await editor.waitFor();
  await page
    .locator(".cm-scroller")
    .evaluate(
      (el, n) =>
        (el.scrollTop =
          (n - 10) *
          parseFloat(
            getComputedStyle(el.querySelector(".cm-line")).lineHeight,
          )),
      line,
    );
  const row = page
    .locator(".cm-line")
    .filter({ hasText: code.split("\n")[line - 1].trim() })
    .first();
  await row.click({ clickCount: 3 });
  await page.locator(".shield").first().waitFor({ timeout: 10000 });
  assert.deepEqual(await page.evaluate(() => window.range), [line, line]);
  if (file === "Sources/UI/Cell.swift") {
    assert.equal(
      await page.locator(".commit").innerText(),
      data.rev.slice(0, 7),
    );
    assert.equal(await page.locator(".cm-line.selected").count(), 1);
    assert.match(await page.locator("aside").innerText(), /вызвал IOS-200/);
    assert.equal(
      await page.locator(".shield").getAttribute("title"),
      "IOS-200 · " + history.protected_lines[0].reason,
    );
    await page.getByRole("link", { name: "IOS-100" }).click();
    const card = await page.evaluate(() => window.task);
    assert.equal(card.key, "IOS-100");
    assert.match(card.body, /IOS-100.*→ IOS-200/);
    await page.getByText("guarding", { exact: true }).waitFor();
    await page.getByRole("button", { name: "Запустить" }).waitFor();
  }
  if (file.endsWith("/HydratedMessageBody.swift") && line === 167) {
    assert.match(
      await page.locator(".shield").getAttribute("title"),
      /Fix mention overflow handling/,
    );
    const description = await page.locator("aside").innerText();
    assert.match(description, /HydratedMessageBodyTest\/testVarious/);
    assert.match(description, /Max Radermacher/);
  }
  if (file.endsWith("/OWSFormat.swift") && line === 170) {
    assert.equal(data.rev.slice(0, 8), "a690a26d");
    assert.match(await page.locator(".followup").innerText(), /f3b2118 → 919e744/);
    assert.match(await page.locator(".shield").getAttribute("title"), /IOS-2364/);
    assert.match(await page.locator("aside").innerText(), /OWSFormatTest\/testTimeIntervals/);
    assert.equal(history.protected_lines[0].tests[0].strength, "history");
  }
  if (screenshot) await page.screenshot({ path: screenshot });
} finally {
  await browser.close();
  await server.close();
}
