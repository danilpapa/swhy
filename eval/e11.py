#!/usr/bin/env python3
"""Compare raw E7 origins with B-SZZ, without feeding message hints into SZZ."""
from concurrent.futures import ThreadPoolExecutor
from datetime import date
import hashlib
import json
from pathlib import Path
import re
import subprocess as sp

root = Path(__file__).resolve().parents[1]
repo = root / "data/repos/Signal-iOS"
rev = re.search(r'sha = "(\w+)"', (root / "eval/repos.toml").read_text())[1]


def git(*args):
    return sp.check_output(["git", *args], cwd=repo, text=True, errors="replace")


def baseline(sha):
    """Blame every removed line in the first parent. Break time ties by SHA."""
    parent = sha + "^"
    files = git("diff", "--no-renames", "--name-only", "-z", "--diff-filter=MD",
                parent, sha, "--", "*.swift").split("\0")
    origins = set()
    for path in filter(None, files):
        diff = git("diff", "--no-renames", "-U0", parent, sha, "--", path)
        ranges = []
        for start, count in re.findall(r"^@@ -(\d+)(?:,(\d+))? ", diff, re.M):
            if count != "0":
                ranges.extend(["-L", f"{start},+{count or 1}"])
        if ranges:
            blame = git("blame", "--porcelain", *ranges, parent, "--", path)
            origins.update(re.findall(r"^([a-f0-9]{40}) \d+ \d+", blame, re.M))
    return max(origins, key=lambda a: (int(git("show", "-s", "--format=%ct", a)), a),
               default=None)


def scores(rows, field):
    tp = sum(r[field] == r["expected"] for r in rows)
    found = sum(r[field] is not None for r in rows)
    return dict(correct=tp, predicted=found, precision=tp/found if found else None,
                recall=tp/len(rows))


def main():
    if (repo / ".swhy.toml").exists():
        raise ValueError("use an unconfigured checkout")
    head = sp.check_output(["git", "rev-parse", "HEAD"], cwd=root, text=True).strip()
    sp.run(["cargo", "build", "--release", "--locked", "-p", "swhy-eval",
            "--bin", "swhy-e11"], cwd=root, check=True)
    records = git("log", "--no-merges", "--format=%H%x09%B%x00", rev, "--", "*.swift")
    messages = dict(r.strip().split("\t", 1) for r in records.split("\0") if r.strip())
    pairs = []
    max_removed = 250
    for sha, msg in messages.items():
        match = re.search(r"(?i)\b(reverts commit|introduced in|fixes:|caused by|regression in|introduced a bug in|regression from) +([a-f0-9]{7,40})\b", msg)
        if match:
            try:
                expected = git("rev-parse", "--verify", "-q", match[2] + "^{commit}").strip()
            except sp.CalledProcessError:
                continue
            if expected not in messages:
                continue
            # Limit the size of diffs for independent human review.
            stats = git("show", "--format=", "--numstat", "--no-renames", sha, "--", "*.swift")
            removed = sum(int(n) for n in re.findall(r"^\d+\t(\d+)\t", stats, re.M))
            if removed > max_removed:
                continue
            pairs.append(dict(sha=sha, expected=expected, hint=match[1].lower()))
        if len(pairs) == 100:
            break
    assert len(pairs) == 100
    binary = root / "target/release/swhy-e11"
    sample = []
    with sp.Popen([binary], cwd=root, stdin=sp.PIPE, stdout=sp.PIPE, text=True) as proc:
        for sha in sorted(messages, key=lambda s: hashlib.sha256(s.encode()).digest()):
            print("classify", sha, file=proc.stdin, flush=True)
            if json.loads(proc.stdout.readline())["fix"]:
                sample.append(dict(sha=sha))
            if len(sample) == 100:
                break
        proc.stdin.close()
        if proc.wait():
            raise RuntimeError("batch failed")
    assert len(sample) == 100

    def trace(row):
        sha = row["sha"]
        result = sp.check_output([binary], cwd=root, text=True, input=f"trace {sha}\n")
        row.update(json.loads(result))
        if "expected" in row:
            row["blame"] = baseline(sha)
        print(sha, flush=True)

    with ThreadPoolExecutor(5) as pool:
        list(pool.map(trace, sample + pairs))
    n = sum(r["prior_fix"] for r in sample)
    metrics = dict(n_fixes=len(sample), prior_fixes=n, share=n/len(sample),
                   with_origin=sum(r["origin"] is not None for r in sample),
                   n_pairs=len(pairs), blame=scores(pairs,"blame"), anchors=scores(pairs,"origin"))
    # Published intervals quoted in docs/TZ.md, E11. Denominators differ.
    metrics["comparison"] = {}
    for paper, low, high, measure in [
        ("Yin et al.", .148, .244, "incorrect fixes"),
        ("Park et al.", .225, .328, "bugs requiring multiple fixes"),
    ]:
        share = metrics["share"]
        metrics["comparison"][paper] = dict(
            measure=measure, interval=[low, high],
            position="below" if share < low else "above" if share > high else "within",
            directly_comparable=False)
    result = dict(head_sha=head, command="python3 eval/e11.py",
                  params=dict(dataset="Signal-iOS", rev=rev, tracker="none",
                              population="non-merge Swift commits", sample="first 100 E8 bugfixes by SHA256(SHA)",
                              max_removed_swift_in_pair=max_removed,
                              annotation="message references", human_review=False),
                  metrics=metrics, pairs=pairs, sample=sample)
    out = root / f"eval/results/E11-{date.today()}.json"
    out.write_text(json.dumps(result, indent=2) + "\n")
    print(metrics)


if __name__ == "__main__":
    main()
