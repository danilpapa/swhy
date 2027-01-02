import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { EditorState, StateEffect, StateField } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  gutter,
  GutterMarker,
  lineNumbers,
} from "@codemirror/view";
import {
  StreamLanguage,
  syntaxHighlighting,
  defaultHighlightStyle,
} from "@codemirror/language";
import { swift } from "@codemirror/legacy-modes/mode/swift";
import { objectiveC, objectiveCpp } from "@codemirror/legacy-modes/mode/clike";
import "./style.css";

type Repo = { root: string; file: string; rev: string; path: string };
type Test = { id: string; strength: string };
type Guard = { line: number; protects: string; reason: string; tests: Test[] };
type Change = {
  date: string;
  commit: string;
  type: string;
  kind: string;
  task?: string;
  title?: string;
  summary?: string;
  lines: number[];
  caused?: string[];
};
type Move = { date: string; from: string; to?: string; kind: string };
type Result = {
  followups: { from: string; to: string; title: string; test: string }[];
  history: {
    events: Change[];
    moves: Move[];
    protected_lines: Guard[];
    warnings: string[];
    truncated?: string;
  };
  experts: string[];
  urls: Record<string, string>;
  technical: { commit: string; date: string; kind: string }[];
};
type Progress = {
  id: string;
  status: "running" | "passed" | "failed";
  message: string;
};

function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  text = "",
  cls = "",
) {
  const node = document.createElement(tag);
  node.className = cls;
  node.textContent = text;
  return node;
}
const app = document.querySelector("#app")!;
const header = el("header");
const file = el("strong", "История кода");
const revision = el("code");
header.append(el("b", "swhy", "brand"), file, revision);
const main = el("main");
const aside = el("aside");
const editor = el("section");
const drop = el("section", "", "drop");
drop.append(
  el("div", "↓"),
  el("h1", "Перетащите файл Swift или ObjC"),
  el("p", "Откроется версия из HEAD локального Git-репозитория"),
);
main.append(drop);
app.append(header, main);

class Shield extends GutterMarker {
  constructor(readonly label: string) {
    super();
  }
  toDOM() {
    const node = el("span", "🛡︎", "shield");
    node.title = this.label;
    node.setAttribute("aria-label", this.label);
    return node;
  }
}
class Commit extends GutterMarker {
  constructor(readonly sha: string) {
    super();
  }
  toDOM() {
    return el("span", this.sha, "commit");
  }
}
const mark = StateEffect.define<Result["history"]>();
const markers = StateField.define<Map<number, GutterMarker[]>>({
  create: () => new Map(),
  update(value, tr) {
    if (tr.selection) return new Map();
    for (const effect of tr.effects) {
      if (!effect.is(mark)) continue;
      const rows = new Map<number, GutterMarker[]>();
      for (const event of effect.value.events)
        for (const line of event.lines)
          rows.set(line, [new Commit(event.commit)]);
      for (const g of effect.value.protected_lines) {
        const row = rows.get(g.line) ?? [];
        row.push(new Shield(g.protects + " · " + g.reason));
        rows.set(g.line, row);
      }
      return rows;
    }
    return value;
  },
});
const selected = StateField.define<DecorationSet>({
  create: () => Decoration.none,
  update(value, tr) {
    if (!tr.selection) return value;
    const { from, to, empty } = tr.selection.main;
    if (empty) return Decoration.none;
    const rows = [];
    for (
      let n = tr.newDoc.lineAt(from).number;
      n <= tr.newDoc.lineAt(to - 1).number;
      n++
    )
      rows.push(
        Decoration.line({ class: "selected" }).range(tr.newDoc.line(n).from),
      );
    return Decoration.set(rows);
  },
  provide: (field) => EditorView.decorations.from(field),
});

// Large responses may arrive after the invoke promise resolves.
function receive<T>(
  command: string,
  args: Record<string, unknown>,
): Promise<T> {
  return new Promise((resolve, reject) => {
    const onData = new Channel<T>((value) => resolve(value));
    invoke(command, { ...args, onData }).catch(reject);
  });
}

function testRow(repo: Repo, test: Test) {
  const row = el("div", "", "test");
  const button = el("button", "Запустить");
  const status = el("small");
  button.onclick = async () => {
    button.disabled = true;
    status.textContent = "Подготовка…";
    const onProgress = new Channel<Progress>();
    onProgress.onmessage = ({ status: state, message }) => {
      status.textContent =
        { running: "Выполняется", passed: "Пройден", failed: "Ошибка" }[state] +
        " " +
        message;
    };
    try {
      await invoke("run_tests", {
        path: repo.path,
        rev: repo.rev,
        ids: [test.id],
        onProgress,
      });
    } catch (error) {
      status.textContent = String(error);
    } finally {
      button.disabled = false;
    }
  };
  row.append(
    el("code", test.id),
    el("span", test.strength, "badge"),
    button,
    status,
  );
  return row;
}

const names: Record<string, string> = {
  bugfix: "Исправление",
  feature: "Новая функция",
  refactor: "Рефакторинг",
  other: "Изменение",
  moved_file: "Перенос файла",
  moved_module: "Смена модуля",
  cross_language: "ObjC → Swift",
  formatting: "Форматирование",
  moves: "Перенос",
};
function render(
  repo: Repo,
  { history, experts, urls, technical, followups }: Result,
  start: number,
  end: number,
) {
  function task(key: string) {
    const url = urls[key];

    const link = el("a", key);
    link.href = url ?? "#task";
    link.title = url ?? "Открыть локальную историю задачи в браузере";
    link.onclick = (e) => {
      e.preventDefault();
      const body = [
        repo.file + " · " + repo.rev.slice(0, 8),
        ...history.events
          .filter((event) => event.task === key || event.caused?.includes(key))
          .map((event) =>
            [
              event.date,
              event.commit,
              event.task,
              event.title,
              ...(event.caused ?? []).map((id) => "→ " + id),
            ]
              .filter(Boolean)
              .join("  "),
          ),
        ...history.protected_lines
          .filter((g) => g.protects === key)
          .map((g) => "Строка " + g.line + " · " + g.reason),
      ].join("\n\n");
      invoke("open_task", { url: url ?? null, key, body }).catch((error) =>
        aside.prepend(el("p", String(error), "error")),
      );
    };
    return link;
  }
  aside.replaceChildren(
    el("h2", "История"),
    el(
      "span",
      start === end ? "Строка " + start : "Строки " + start + "–" + end,
      "range",
    ),
  );
  const timeline = el("div", "", "timeline");
  aside.append(timeline);
  for (const entry of [...history.events, ...history.moves].sort((a, b) =>
    a.date.localeCompare(b.date),
  )) {
    const item = el("article");
    const line = el("div", "", "meta");
    line.append(el("time", entry.date));
    item.append(line);
    if ("from" in entry) {
      line.append(el("b", names[entry.kind] ?? entry.kind));
      item.append(el("code", entry.from + " → " + (entry.to ?? repo.file)));
    } else {
      line.append(
        el("b", names[entry.type] ?? entry.type),
        el("code", entry.commit),
      );
      if (entry.task) item.append(task(entry.task));
      if (entry.title || entry.summary)
        item.append(el("p", entry.title ?? entry.summary));
      for (const key of entry.caused ?? []) {
        const cause = el("div", "вызвал ", "cause");
        cause.append(task(key));
        item.append(cause);
      }
    }
    timeline.append(item);
  }
  for (const link of followups) {
    const item = el("article", "", "followup");
    item.append(
      el("b", "Возможная регрессия · SZZ"),
      el("p", link.from + " → " + link.to),
      el("p", link.title),
    );
    item.title = "Оба коммита меняют тест " + link.test;
    timeline.append(item);
  }
  if (!timeline.childElementCount && !technical.length)
    timeline.append(el("p", "Для выделения нет событий"));
  if (technical.length) {
    const details = el("details");
    const count = technical.length;
    details.open = !timeline.childElementCount;
    const forms = {
      one: "технический коммит",
      few: "технических коммита",
      many: "технических коммитов",
    };
    const plural = new Intl.PluralRules("ru").select(count);
    const noun =
      plural === "one" ? forms.one : plural === "few" ? forms.few : forms.many;
    details.append(
      el("summary", `Скрыт${plural === "one" ? "" : "о"} ${count} ${noun}`),
    );
    for (const t of technical)
      details.append(
        el("p", [t.date, t.commit, names[t.kind] ?? t.kind].join(" · ")),
      );
    aside.append(details);
  }
  const tests = new Map<string, Test>();
  for (const g of history.protected_lines) {
    const note = el("div", "🛡︎  " + g.line + "  ·  ", "guard");
    note.append(task(g.protects), el("p", g.reason));
    aside.append(note);
    for (const test of g.tests) tests.set(test.id + " " + test.strength, test);
  }
  aside.append(el("h3", "Тесты защитных строк"));
  for (const test of tests.values()) aside.append(testRow(repo, test));
  aside.append(
    el(
      "small",
      tests.size
        ? "Запускайте тесты только в доверенных репозиториях."
        : "Связанные тесты не найдены",
    ),
  );
  if (history.warnings.length || history.truncated) {
    const details = el("details");
    details.append(el("summary", "Ограничения анализа"));
    for (const warning of [history.truncated, ...history.warnings])
      if (warning) details.append(el("p", warning));
    aside.append(details);
  }
  aside.append(
    el("h3", "Эксперты"),
    el("p", experts.join(", ") || "Нет данных об авторах исправлений"),
  );
}

let view: EditorView | undefined;
let version = 0;
let timer: number | undefined;
async function openFile(path: string) {
  const current = ++version;
  clearTimeout(timer);
  view?.destroy();
  view = undefined;
  file.textContent = path.split("/").pop()!;
  revision.textContent = "";
  main.replaceChildren(el("p", "Чтение файла…", "notice"));
  try {
    const repo = {
      ...(await invoke<Omit<Repo, "path">>("open_repo", { path })),
      path,
    };
    const doc = await receive<string>("file_at", { path, rev: repo.rev });
    if (current !== version) return;
    file.textContent = repo.file;
    revision.textContent = repo.rev.slice(0, 8);
    editor.replaceChildren();
    const hint = () =>
      aside.replaceChildren(
        el("h2", "История"),
        el(
          "p",
          "Выделите строки в редакторе, чтобы увидеть изменения и связанные тесты.",
        ),
      );
    hint();
    main.replaceChildren(editor, aside);
    const language = /\.swift$/i.test(path)
      ? swift
      : /\.mm$/i.test(path)
        ? objectiveCpp
        : objectiveC;
    let selecting = false;
    function schedule(v: EditorView) {
      const request = ++version;
      clearTimeout(timer);
      const { from, to, empty } = v.state.selection.main;
      if (empty) {
        hint();
        return;
      }
      if (selecting) return;
      const start = v.state.doc.lineAt(from).number;
      const end = v.state.doc.lineAt(to - 1).number;
      timer = window.setTimeout(async () => {
        aside.replaceChildren(el("p", "Поиск изменений…"));
        try {
          const result = await receive<Result>("query", {
            path,
            start,
            end,
            opts: { rev: repo.rev },
          });
          if (request !== version) return;
          v.dispatch({ effects: mark.of(result.history) });
          render(repo, result, start, end);
          aside.scrollTop = 0;
        } catch (error) {
          if (request === version)
            aside.replaceChildren(el("p", String(error), "error"));
        }
      }, 300);
    }
    view = new EditorView({
      doc,
      parent: editor,
      extensions: [
        EditorState.readOnly.of(true),
        EditorView.editable.of(false),
        EditorView.contentAttributes.of({ tabindex: "0" }),
        StreamLanguage.define(language),
        syntaxHighlighting(defaultHighlightStyle),
        markers,
        selected,
        ...[Commit, Shield].map((kind) =>
          gutter({
            class: kind === Shield ? "guards" : "commits",
            lineMarker: (v, line) =>
              v.state
                .field(markers)
                .get(v.state.doc.lineAt(line.from).number)
                ?.find((m) => m instanceof kind) ?? null,
            lineMarkerChange: (u) =>
              u.startState.field(markers) !== u.state.field(markers),
          }),
        ),
        lineNumbers(),
        EditorView.domEventHandlers({
          mousedown(_, v) {
            selecting = true;
            clearTimeout(timer);
            window.addEventListener(
              "mouseup",
              () => {
                selecting = false;
                if (view === v) schedule(v);
              },
              { once: true },
            );
          },
        }),
        EditorView.updateListener.of((u) => {
          if (u.selectionSet) schedule(u.view);
        }),
      ],
    });
  } catch (error) {
    if (current === version)
      main.replaceChildren(drop, el("p", String(error), "error notice"));
  }
}
getCurrentWebview()
  .onDragDropEvent(({ payload }) => {
    if (payload.type === "drop" && payload.paths.length)
      void openFile(payload.paths[0]);
  })
  .catch((error) => drop.append(el("p", String(error), "error")));
