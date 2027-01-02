import subprocess as sp
import tempfile
import unittest
from pathlib import Path

from benchmark import TASKS, load, prepare, check_run


class BenchmarkTests(unittest.TestCase):
    def test_inventory(self):
        tasks = [load(p) for p in TASKS]
        self.assertTrue(15 <= len(tasks) <= 25)
        self.assertEqual(len(tasks), len({t["issue"] for t in tasks}))

    def test_failed_build_missing_test_and_unexpected_failure_are_not_red(self):
        for log in ["error: build failed", "", "Test Case 'Trap.testGuard' failed (0.1 seconds)"]:
            with self.assertRaises(ValueError):
                check_run(1, log, {"testGuard", "testIssue"}, {"testIssue"})

    def test_checkout_is_blind(self):
        with tempfile.TemporaryDirectory() as tmp:
            repo = Path(tmp) / "base"
            prepare(TASKS[0], repo)
            def git(*args):
                return sp.check_output(["git", *args], cwd=repo, text=True).strip()
            self.assertEqual(git("rev-parse", "HEAD"), load(TASKS[0])["base"])
            self.assertEqual(git("rev-list", "--all", "--count"), "2")
            self.assertEqual(git("reflog", "--all"), "")
            self.assertEqual(git("remote"), "")
            self.assertEqual(git("fsck", "--no-reflogs", "--unreachable"), "")
            self.assertNotIn("Hidden", git("ls-files"))
            self.assertFalse((repo / ".git/objects/info/alternates").exists())
            with self.assertRaises(FileExistsError):
                prepare(TASKS[0], repo)

    def test_exact_xctest_outcomes(self):
        for selector in ("IssueTests.testIssue", "-[InboxTests.IssueTests testIssue]"):
            log = f"Test Case '{selector}' failed (0.01 seconds)\nTest Suite 'All tests' failed at noon"
            check_run(1, log, {"testIssue"}, {"testIssue"})
            with self.assertRaises(ValueError):
                check_run(1, log + "\n" + log, {"testIssue"}, {"testIssue"})
            with self.assertRaises(ValueError):
                check_run(1, log.replace("IssueTests", "OtherTests"), {"testIssue"}, {"testIssue"})

    def test_all_reference_diffs_apply_to_their_own_base(self):
        for task in TASKS:
            with self.subTest(task=task.name), tempfile.TemporaryDirectory() as tmp:
                repo = Path(tmp) / "base"
                prepare(task, repo)
                for patch in ("D.patch", "E.patch", "hidden_guard.patch"):
                    sp.run(["git", "apply", "--check", task / patch], cwd=repo, check=True)

    def test_snapshot_retains_ancestors_but_no_future_objects(self):
        from benchmark import snapshot
        with tempfile.TemporaryDirectory() as tmp:
            src, dest = Path(tmp) / "source", Path(tmp) / "dest"
            prepare(TASKS[0], src)
            def git(repo, *args):
                return sp.check_output(["git", *args], cwd=repo, text=True).strip()
            base = git(src, "rev-parse", "HEAD")
            git(src, "add", ".")
            git(src, "commit", "-qm", "Future tests")
            git(src, "tag", "future")
            git(src, "branch", "fix")
            future = git(src, "rev-parse", "HEAD")
            snapshot(src, base, dest)
            self.assertEqual(git(dest, "rev-list", "--all"), git(src, "rev-list", base))
            self.assertEqual(git(dest, "remote"), "")
            self.assertEqual(git(dest, "tag"), "")
            self.assertEqual(git(dest, "reflog", "--all"), "")
            self.assertEqual(git(dest, "fsck", "--no-reflogs", "--unreachable"), "")
            self.assertNotEqual(sp.run(["git", "cat-file", "-e", future], cwd=dest).returncode, 0)
            self.assertEqual(git(src, "rev-parse", "future"), future)
