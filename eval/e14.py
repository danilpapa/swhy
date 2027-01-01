#!/usr/bin/env python3
"""Replay the E14 fixture snapshots twice and measure compact UTF-8 output."""
import datetime
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SNAPS = ROOT / "crates/swhy-cli/tests/snapshots"
TARGET = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")).resolve()


def measure(script, directory):
    repo = directory / script.stem
    subprocess.run(["bash", script, repo], cwd=ROOT, check=True, stdout=subprocess.DEVNULL)
    snapshot = SNAPS / f"formats__{script.stem}.snap"
    expected = snapshot.read_bytes().split(b"\n---\n", 1)[1]
    sample = json.loads(expected)
    start, end = sample["lines"]
    args = [TARGET / "debug/swhy", sample["file"], f"{start}-{end}", "--format", "compact"]
    env = os.environ.copy()
    env.pop("SWHY_SWIFTSYNTAX", None)
    first, second = [subprocess.check_output(args, cwd=repo, env=env) for _ in range(2)]
    size = len(first.removesuffix(b"\n"))
    return dict(fixture=script.stem, file=sample["file"], lines=[start, end],
                bytes=size, tokens=round(size / 3.5, 2), stable=first == second,
                snapshot=first == expected, within_budget=size <= 5250)


if __name__ == "__main__":
    subprocess.run(["cargo", "build", "--locked", "-p", "swhy-cli"], cwd=ROOT, check=True)
    with tempfile.TemporaryDirectory() as tmp:
        rows = [measure(path, Path(tmp)) for path in sorted((ROOT / "fixtures").glob("fx-*.sh"))]
    passed = sum(r["stable"] and r["snapshot"] and r["within_budget"] for r in rows)
    result = dict(fixtures=len(rows), passed=passed, max_bytes=max(r["bytes"] for r in rows),
                  max_tokens=max(r["tokens"] for r in rows), rows=rows)
    dest = ROOT / f"eval/results/E14-{datetime.date.today()}.json"
    dest.write_text(json.dumps(result, indent=2) + "\n")
    print(f"{passed}/{len(rows)} passed, {result['max_bytes']} bytes maximum, {dest.name}")
    raise SystemExit(passed != len(rows))
