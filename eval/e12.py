#!/usr/bin/env python3
"""Measure links on E10 detections and report two test-bearing fixes separately."""
from collections import defaultdict
from datetime import date
import json
import os
from pathlib import Path
from statistics import median
import subprocess as sp
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
SIGNAL = ROOT / "data/repos/Signal-iOS"
SAMPLE = "eval/results/E10-2026-12-19.json"
XCCONFIG = "Config/User.xcconfig.sample"
EXAMPLES = {
    "SignalServiceKit/Messages/BodyRanges/HydratedMessageBody.swift": [167],
    "SignalServiceKit/Upload/UploadEndpointCDN2.swift": [167],
}
CONFIG = """[tests]
workspace = "Signal.xcworkspace"
scheme = "Signal"
destination = "platform=iOS Simulator,name=iPhone 17 Pro"
"""


def measure(repo, files):
    rows, durations, errors = [], [], []
    for path, lines in sorted(files.items()):
        print(path, flush=True)
        cmd = [ROOT / "target/release/swhy", "tests", path, f"{min(lines)}-{max(lines)}"]
        report = json.loads(sp.check_output(cmd, cwd=repo))
        if report["warnings"]:
            errors.extend(report["warnings"])
        for line in sorted(lines):
            hit = next(h for h in report["protected_lines"]
                       if h["line"] <= line <= h.get("end", h["line"]))
            ids = sorted(t["id"] for t in hit["tests"] if t["strength"] == "history")
            row = dict(path=path, line=line, history=ids, guarding=[])
            rows.append(row)
            if not ids:
                continue
            proc = sp.run([*cmd[:-1], f"{line}-{line}", "--verify", "--limit", str(len(ids))], cwd=repo,
                          env=dict(os.environ, SWHY_EVAL_TIMINGS="1",
                                   XCODE_XCCONFIG_FILE=str(repo / XCCONFIG)),
                          capture_output=True, text=True)
            if proc.returncode:
                errors.append(f"{path}:{line} verify exit {proc.returncode}")
                print(proc.stderr[-1500:])
                continue
            verified = json.loads(proc.stdout)
            errors.extend(verified["warnings"])
            row["guarding"] = sorted({t["id"] for h in verified["protected_lines"]
                                      for t in h["tests"] if t["strength"] == "guarding"
                                      and t["id"] in ids})
            durations.extend(float(s.split()[1]) for s in proc.stderr.splitlines()
                             if s.startswith("SWHY_GUARDING_SECONDS "))
    total = sum(len(r["history"]) for r in rows)
    confirmed = sum(len(r["guarding"]) for r in rows)
    linked = sum(bool(r["history"]) for r in rows)
    return dict(lines=len(rows), linked=linked, history_fraction=linked/len(rows),
                history_links=total, guarding_links=confirmed,
                guarding_fraction=confirmed/total if total and len(durations) == total else None,
                completed=len(durations), median_seconds=median(durations) if durations else None,
                warnings=list(dict.fromkeys(errors)), rows=rows)


def main():
    files = defaultdict(list)
    sample = json.loads((ROOT / SAMPLE).read_text())["predictions"]
    rev, = {r["rev"] for r in sample}
    for r in sample:
        if r["predicted"]:
            files[r["path"]].append(r["line"])
    sp.run(["cargo", "build", "--release", "--locked", "-p", "swhy-cli"], cwd=ROOT, check=True)
    head = sp.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    with TemporaryDirectory() as tmp:
        repo = Path(tmp) / "signal"
        sp.run(["git", "worktree", "add", "--detach", repo, rev], cwd=SIGNAL, check=True)
        try:
            with (repo / ".swhy.toml").open("x") as cfg:
                cfg.write(CONFIG)
            metrics = dict(e10=measure(repo, files), examples=measure(repo, EXAMPLES))
        finally:
            sp.run(["git", "worktree", "remove", "--force", repo], cwd=SIGNAL, check=True)
    result = dict(head_sha=head, command="python3 eval/e12.py",
                  params=dict(dataset="Signal-iOS", rev=rev, sample=SAMPLE, tests=CONFIG, xcconfig=XCCONFIG,
                              examples="Two additional fixes changing tests; excluded from E10 rate"),
                  metrics=metrics)
    out = ROOT / f"eval/results/E12-{date.today()}.json"
    out.write_text(json.dumps(result, indent=2, ensure_ascii=False) + "\n")
    print(out)


if __name__ == "__main__":
    main()
