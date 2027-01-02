"""Reproduce E16 on the pinned Signal sample and isolated Swift packages."""
import argparse
from concurrent.futures import ThreadPoolExecutor
from datetime import date
import json
import re
from pathlib import Path
import subprocess as sp
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "bench"))
from benchmark import TASKS, check_run, load, prepare

IMAGE = "swift:6.0-jammy"
SOURCE = "Sources/Inbox/Rule.swift"
GUARD = "InboxTests/GuardTests/testGuard()"
TESTS = {"testNormal", "testGuard", "testIssue", "testHidden"}


def guarding(task):
    with tempfile.TemporaryDirectory() as tmp:
        repo = Path(tmp) / "base"
        prepare(task, repo)
        data = json.loads(sp.check_output([ROOT / "target/release/swhy", "tests", SOURCE,
                          "2-2", "--verify", "--limit", "1"], cwd=repo, timeout=1800))
        links = [t for line in data["protected_lines"] if line["line"] == 2
                 for t in line["tests"] if t["id"] == GUARD and t["strength"] == "guarding"]
        if len(links) != 1 or data["warnings"]:
            raise ValueError(f"{task.name}: {data}")
        print(task.name, "guarding", flush=True)
        return links[0]["id"]


def matrix(task, image):
    meta = load(task)
    with tempfile.TemporaryDirectory() as tmp:
        repo = Path(tmp) / "base"
        prepare(task, repo)
        sp.run(["git", "apply", task / meta["hidden_patch"]], cwd=repo, check=True)
        source = repo / SOURCE
        base = source.read_bytes()
        result = {}
        for stage, red in [("base", {"testIssue"}), ("D", {"testHidden"}), ("E", set())]:
            if stage != "base":
                source.write_bytes(base)
                sp.run(["git", "apply", task / f"{stage}.patch"], cwd=repo, check=True)
            cmd = ["swift", "test", "--jobs", "2"]
            if image:
                # Keep artifacts and XCTest event files on the Linux filesystem.
                # Retry only a timeout, never a test failure or build error.
                script = """set -eu
cp -R /input/Package.swift /input/Sources /input/Tests .
cpu=$(awk '/^Cpus_allowed_list:/{print $2}' /proc/self/status | cut -d, -f1 | cut -d- -f1)
for attempt in 1 2 3; do
    rc=0
    timeout -k 3 45 taskset -c "$cpu" swift test --jobs 2 --disable-swift-testing >run.log 2>&1 || rc=$?
    if [ "$rc" != 124 ]; then cat run.log; exit "$rc"; fi
    echo "XCTest timeout"
done
cat run.log
exit 124"""
                cmd = ["docker", "run", "--rm", "--network=none", "--cap-drop=ALL",
                       "-v", f"{repo}:/input:ro", "-w", "/work", image, "sh", "-c", script]
            proc = sp.run(cmd, cwd=repo, text=True, stdout=sp.PIPE, stderr=sp.STDOUT,
                          timeout=meta["timeout_min"] * 60)
            try:
                check_run(proc.returncode, proc.stdout, TESTS, red)
            except ValueError as exc:
                raise ValueError(f"{task.name} {stage}: {exc}") from exc
            result[stage] = dict(timeouts=proc.stdout.count("XCTest timeout"), passed=sorted(TESTS-red), failed=sorted(red))
            print(task.name, stage, sorted(red), flush=True)
        return result


def signal():
    sample = json.loads((ROOT / "eval/results/E11-review-2027-01-02.json").read_text())
    def git(*args):
        return sp.check_output(["git", *args], cwd=ROOT / "data/repos/Signal-iOS", text=True)
    rev = sample["params"]["rev"]
    files = git("ls-tree", "-r", "--name-only", rev).splitlines()
    packages = [str(Path(p).parent) for p in files if p.endswith("/Package.swift")]
    raw = json.loads((ROOT / "eval/results/E11-2026-12-20.json").read_text())
    if raw["params"]["rev"] != rev:
        raise ValueError("different E11 revisions")
    # Screen both streams. A positive marker requires manual inspection of X/D/E.
    def markers(sha):
        diff = git("diff", "-U0", sha+"^", sha, "--", "*.swift")
        return len(re.findall(r"^\+[^+].*(?:@Test\b|func test|XCTAssert|XCTFail|#expect|#require)", diff, re.M))

    def pair(d, e):
        return dict(d=d, e=e, added_in_d=markers(d), added_in_e=markers(e))

    reviewed = [pair(row["expected"], row["sha"]) for row in sample["pairs"]]
    inferred = [pair(r["origin"], r["sha"]) for r in raw["pairs"] + raw["sample"] if r["prior_fix"]]
    targets = [p for p in packages if ".testTarget" in git("show", f"{rev}:{p}/Package.swift")]
    return dict(rev=rev, reviewed=reviewed, inferred=inferred, packages=packages, test_targets=targets,
                package_tests=[p for p in files if p.endswith(".swift") and "test" in p.lower()
                               and any(p.startswith(d+"/") for d in packages)])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native", action="store_true", help="local smoke only, no results")
    parser.add_argument("--guards", action="store_true", help="only check E12, no results")
    args = parser.parse_args()
    if not 15 <= len(TASKS) <= 25:
        raise ValueError("expected 15–25 tasks")
    with ThreadPoolExecutor(2) as pool:
        if args.native:
            list(pool.map(lambda task: matrix(task, None), TASKS))
            return
        sp.run(["cargo", "build", "--release", "--locked", "-p", "swhy-cli"], cwd=ROOT, check=True)
        if args.guards:
            list(pool.map(guarding, TASKS))
            return
        verified = {task: pool.submit(guarding, task) for task in TASKS}
        image = sp.check_output(["docker", "image", "inspect", IMAGE, "--format",
                                 "{{.Id}}"], text=True).strip()
        sample = signal()
        def run(task):
            meta = load(task)
            return dict(id=task.name, base=meta["base"], source=meta["source"],
                        stages=matrix(task, image), guarding=verified[task].result())
        with ThreadPoolExecutor(3) as linux:
            results = list(linux.map(run, TASKS))
    counts = {kind: sum(row["source"] == kind for row in results) for kind in ("real", "synthetic")}
    data = dict(head_sha=sp.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
                command="python3 -B eval/e16.py", params=dict(image=IMAGE, image_id=image,
                signal=sample, fallback=True), metrics=dict(**counts, total=len(results),
                verified=len(results), real_threshold_met=counts["real"] >= 8), tasks=results)
    path = ROOT / f"eval/results/E16-{date.today()}.json"
    path.write_text(json.dumps(data, indent=2, sort_keys=True)+"\n")
    print(path, data["metrics"])


if __name__ == "__main__":
    main()
