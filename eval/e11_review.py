"""Rescore frozen E11 predictions against a separate, agent-reviewed TSV."""
from collections import Counter
import csv
from datetime import date
import json
import re
import subprocess as sp

from e11 import root, scores

SOURCE = "eval/results/E11-2026-12-20.json"
LABELS = "eval/oracle/e11.tsv"


def review(pairs, labels):
    index = {(r["sha"], r["expected"]): r for r in pairs}
    selected = []
    counts = Counter()
    for row in labels:
        prediction = index.pop((row["fix"], row["reference"]))
        label = row["label"]
        if label not in {"regression", "configuration", "cleanup", "unconfirmed"} or not row["reason"]:
            raise ValueError(row)
        counts[label] += 1
        if label == "regression":
            if not re.fullmatch("[0-9a-f]{40}", row["origin"]):
                raise ValueError(row)
            selected.append(dict(prediction, expected=row["origin"]))
        elif row["origin"]:
            raise ValueError(row)
    if index or not selected:
        raise ValueError("incomplete labels or no confirmed regressions")
    return dict(labels=counts, n_pairs=len(selected), anchors=scores(selected, "origin"),
                blame=scores(selected, "blame")), selected


def main():
    source = json.loads((root / SOURCE).read_text())
    with (root / LABELS).open() as f:
        metrics, pairs = review(source["pairs"], csv.DictReader(f, delimiter="\t"))
    result = dict(head_sha=sp.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip(),
                  command="python3 eval/e11_review.py",
                  params=dict(predictions=SOURCE, labels=LABELS, annotation="single agent diff review",
                              human_review=False, rev=source["params"]["rev"]),
                  metrics=metrics, pairs=pairs)
    (root / f"eval/results/E11-review-{date.today()}.json").write_text(json.dumps(result, indent=2)+"\n")
    print(metrics)


if __name__ == "__main__":
    main()
