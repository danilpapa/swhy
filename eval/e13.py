#!/usr/bin/env python3
"""Replay E11 message pairs and a deterministic control sample at A^."""
from concurrent.futures import ThreadPoolExecutor
from datetime import date
import hashlib
import json
from pathlib import Path
import re
import subprocess as sp

ROOT = Path(__file__).resolve().parents[1]
REPO = ROOT / "data/repos/Signal-iOS"
SOURCE = "eval/results/E11-2026-12-20.json"
BINARY = ROOT / "target/release/swhy"


def controls(data):
    excluded = {row[key] for row in data["pairs"] + data["sample"]
                for key in ("expected", "sha", "origin", "blame") if row.get(key)}
    records = sp.check_output([
        "git", "log", "--no-merges", "--min-parents=1", "--format=%H%x09%B%x00",
        data["params"]["rev"], "--", "*.swift"
    ], cwd=REPO, text=True, errors="replace")
    eligible = []
    for record in records.split("\0"):
        if not record.strip():
            continue
        sha, msg = record.strip().split("\t", 1)
        if sha not in excluded and not re.search(
                r"regress|revert|introduced (?:a bug )?in|caused by|fixes:", msg, re.I):
            eligible.append(sha)
    if len(eligible) < 500:
        raise ValueError("insufficient control commits")
    return sorted(eligible, key=lambda s: hashlib.sha256(s.encode()).digest())[:500]


def replay(sha):
    parent = sp.check_output(["git", "rev-parse", sha + "^"], cwd=REPO, text=True).strip()
    run = sp.run([BINARY, "guard", "--diff", f"{parent}..{sha}"],
                 cwd=REPO, stdout=sp.PIPE, text=True)
    if run.returncode not in (0, 1):
        raise RuntimeError(f"guard failed for {sha}: {run.returncode}")
    json.loads(run.stdout)
    print(sha, run.returncode, flush=True)
    return dict(parent=parent, warned=bool(run.returncode))


def main():
    if (REPO / ".swhy.toml").exists():
        raise ValueError("use an unconfigured checkout")
    head = sp.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    sp.run(["cargo", "build", "--release", "--locked", "-p", "swhy-cli"],
           cwd=ROOT, check=True)
    data = json.loads((ROOT / SOURCE).read_text())
    cases = [row["expected"] for row in data["pairs"]]
    control = controls(data)
    commits = sorted(set(cases + control))
    with ThreadPoolExecutor(5) as pool:
        results = dict(zip(commits, pool.map(replay, commits)))
    hits = sum(results[a]["warned"] for a in cases)
    alerts = sum(results[a]["warned"] for a in control)
    metrics = dict(pairs=len(cases), unique_a=len(set(cases)), hits=hits,
                   candidate_recall=hits / len(cases), controls=len(control),
                   alerts=alerts, control_alert_rate=alerts / len(control),
                   gold_recall=None, verified_false_positive_rate=None)
    result = dict(head_sha=head, command="python3 eval/e13.py",
                  params=dict(source=SOURCE, rev=data["params"]["rev"], human_review=False,
                              cases="E11 expected SHA per message pair, including repeated A",
                              control="first 500 non-merge Swift commits by SHA256(SHA), "
                                      "excluding E11 rows and regression hints",
                              history="first parent of A via guard --diff A^..A"),
                  metrics=metrics, control=control, results=results)
    out = ROOT / f"eval/results/E13-{date.today()}.json"
    out.write_text(json.dumps(result, indent=2) + "\n")
    print(metrics)


if __name__ == "__main__":
    main()
