"""Rebuild the form A file sample at the E1 pin. Run from the workspace root."""
from pathlib import Path
import subprocess
import tomllib

repos = tomllib.loads(Path("eval/repos.toml").read_text())["repo"]
repo = next(x for x in repos if x["name"] == "Signal-iOS")
log = subprocess.check_output([
    "git", "-C", repo["path"], "log", repo["sha"], "--no-merges",
    "--no-renames", "--diff-filter=AD", "--name-status", "--format=@%H",
    "--", "*.m", "*.swift",
], text=True)
rows = []
for commit in log.split("@")[1:]:
    sha, *paths = commit.splitlines()
    old = [p[2:] for p in paths if p.startswith("D\t") and p.endswith(".m")]
    new = [p[2:] for p in paths if p.startswith("A\t") and p.endswith(".swift")]
    for m in old:
        for swift in new:
            if Path(m).stem == Path(swift).stem:
                rows.append((sha, m, swift))

for row in sorted(rows):
    print(*row, sep="\t")
