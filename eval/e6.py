"""Measure Swift change classification on pinned Signal-iOS revisions."""
import csv
import functools
import json
from pathlib import Path
import subprocess
import sys

REPO = "data/repos/Signal-iOS"
LABELS = "eval/e6.tsv"


def run(*cmd, **kwargs):
    return subprocess.check_output(cmd, text=True, **kwargs).strip()


@functools.lru_cache(maxsize=32)
def lines(revision, path):
    return subprocess.check_output(
        ["git", "-C", REPO, "show", f"{revision}:{path}"]
    ).decode().split("\n")


def snippet(revision, path, span):
    start, end = map(int, span.split("-"))
    source = lines(revision, path)
    if not 1 <= start <= end <= len(source):
        raise ValueError((revision, path, span))
    return "\n".join(source[start - 1:end]) + "\n"


def main(binary, output):
    with open(LABELS, encoding="utf-8") as file:
        labels = list(csv.DictReader(file, delimiter="\t"))
    if len(labels) != 200 or len({(r["commit"], r["path"], r["before"]) for r in labels}) != 200:
        raise ValueError("Expected 200 distinct Signal-iOS changes")
    pairs = []
    for row in labels:
        commit, path = row["commit"], row["path"]
        before = snippet(commit + "^", path, row["before"])
        after = snippet(commit, path, row["after"])
        if before == after:
            raise ValueError(row)
        pairs.append(json.dumps({"before": before, "after": after, "class": row["class"]}))
    metrics = json.loads(run(binary, input="\n".join(pairs) + "\n"))
    metrics["formatters"] = json.loads(run(sys.executable, "eval/e6-format.py", binary))
    result = {
        "head_sha": run("git", "rev-parse", "HEAD"),
        "command": "eval/e6.sh",
        "params": {
            "repo": REPO, "labels": LABELS,
            "swift-format": run("xcrun", "swift-format", "--version"),
            "swiftformat": run("swiftformat", "--version"),
        },
        "metrics": metrics,
    }
    encoded = json.dumps(result, indent=2, sort_keys=True)
    Path(output).write_text(encoded + "\n", encoding="utf-8")
    print(encoded)
    if (metrics["total"] != 200 or metrics["precision"] < 0.95
            or metrics["recall"] < 0.85 or metrics["concurrency_technical"] != 0):
        raise SystemExit("E6 thresholds not met")


if __name__ == "__main__":
    main(*sys.argv[1:])
