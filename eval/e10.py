#!/usr/bin/env python3
"""Evaluate E10 without exporting repository source text."""
from collections import Counter, defaultdict
from datetime import date
import hashlib
import json
from pathlib import Path
import subprocess

root = Path(__file__).resolve().parents[1]
repo = root / "data/repos/Signal-iOS"
oracle = root / "eval/oracle/protect.jsonl"
source = oracle.read_bytes()
labels = defaultdict(dict)
for raw in source.splitlines():
    row = json.loads(raw)
    group = labels[row["rev"], row["path"]]
    line = row["line"]
    if (line in group or type(row["protected"]) is not bool
            or row["annotation"] != "agent" or not row["note"]):
        raise ValueError(f"invalid or duplicate label: {raw!r}")
    group[line] = row["protected"]
if sum(map(len, labels.values())) != 100:
    raise ValueError("expected 100 distinct lines")
if (repo / ".swhy.toml").exists():
    raise ValueError("use an unconfigured Signal-iOS checkout for offline evaluation")
head = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
subprocess.run(["cargo", "build", "--release", "--locked", "-p", "swhy-cli"], cwd=root, check=True)
counts = Counter(tp=0, fp=0, tn=0, fn=0)
predictions = []
for (rev, path), rows in sorted(labels.items()):
    print(path, flush=True)
    query = [root / "target/release/swhy", "protected", path,
             f"{min(rows)}-{max(rows)}", "--rev", rev]
    report = json.loads(subprocess.check_output(query, cwd=repo))
    hits = {i: hit for hit in report["protected_lines"]
            for i in range(hit["line"], hit["end"] + 1)}
    for line, actual in sorted(rows.items()):
        pred = line in hits
        counts[("t" if pred == actual else "f") + ("p" if pred else "n")] += 1
        predictions.append(dict(rev=rev, path=path, line=line, expected=actual,
                                predicted=pred, fix=hits.get(line, {}).get("introduced_by"),
                                warnings=report["warnings"]))
tp = counts["tp"]
result = dict(head_sha=head, command="python3 eval/e10.py",
              params=dict(dataset="Signal-iOS", annotation="agent", human_review=False,
                          oracle="eval/oracle/protect.jsonl", sha256=hashlib.sha256(source).hexdigest(),
                          jaccard=0.7, tracker="none"),
              metrics=dict(counts, n=len(predictions), precision=tp/max(1,tp+counts["fp"]),
                           recall=tp/max(1,tp+counts["fn"])), predictions=predictions)
out = root / f"eval/results/E10-{date.today()}.json"
out.write_text(json.dumps(result, indent=2, ensure_ascii=False) + "\n")
print(out, result["metrics"])
