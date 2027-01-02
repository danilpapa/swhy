"""Prepare a blind checkout. Never put the evaluator's patches in its Git database."""
import argparse
from pathlib import Path
import re
import subprocess as sp
import tomllib

ROOT = Path(__file__).resolve().parent
TASKS = sorted(p.parent for p in (ROOT / "tasks").glob("*/task.toml"))


def load(task):
    meta = tomllib.loads((task / "task.toml").read_text())
    if (meta["id"] != task.name or meta["source"] != "synthetic"
            or meta["repo"] != "fixture://inbox" or meta["pass_to_pass"] != "all"
            or not re.fullmatch("[0-9a-f]{40}", meta["base"])
            or meta["hidden_patch"] != "hidden_guard.patch"
            or meta["fail_to_pass"] != ["InboxTests/IssueTests/testIssue()"]
            or meta["hidden_guard"] != ["InboxTests/HiddenTests/testHidden()"]
            or not meta["issue"].strip() or meta["timeout_min"] != 30):
        raise ValueError(f"Invalid task {task}")
    return meta


def prepare(task, dest):
    meta = load(task)
    dest = dest.absolute()
    dest.mkdir(parents=True, exist_ok=False)
    sp.run(["bash", ROOT / "base.sh", task.resolve(), dest], check=True)
    head = sp.check_output(["git", "rev-parse", "HEAD"], cwd=dest, text=True).strip()
    if head != meta["base"]:
        raise ValueError(f"Unexpected base for {task.name}: {head}")
    sp.run(["git", "apply", task / "issue.patch"], cwd=dest, check=True)


def check_run(code, log, expected, red):
    # swift-corelibs-xctest and Darwin XCTest print different selectors.
    events = re.findall(r"^Test Case '(?:-\[)?(?:InboxTests\.)?(\w+Tests)[. ](test\w+)\]?' (passed|failed) ", log, re.M)
    suites = {"testNormal": "RuleTests", "testGuard": "GuardTests",
              "testIssue": "IssueTests", "testHidden": "HiddenTests"}
    if any(suites.get(name) != suite for suite, name, _ in events):
        raise ValueError(f"Unexpected suite: {events}")
    events = [(name, status) for _, name, status in events]
    failures = {name for name, status in events if status == "failed"}
    if (len(events) != len(expected) or {n for n, _ in events} != expected
            or failures != red or code != int(bool(red))
            or "Test Suite 'All tests' " + ("failed" if red else "passed") not in log):
        raise ValueError(f"Expected {expected}, red {red}, got exit {code}\n{log[-2200:]}")


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("task", choices=[p.name for p in TASKS])
    cli.add_argument("destination", type=Path)
    args = cli.parse_args()
    task = ROOT / "tasks" / args.task
    prepare(task, args.destination)
    print(load(task)["issue"])
