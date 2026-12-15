"""Property test on every Swift blob of every fixture, including historical versions."""
import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile


def git(repo, *args, **kwargs):
    return subprocess.check_output(["git", "-C", repo, *args], **kwargs)


def collect(root):
    original = root / "original"
    original.mkdir()
    sources = {}
    files = 0
    for script in sorted(Path("fixtures").glob("fx-*.sh")):
        repo = root / script.stem
        subprocess.run(["bash", script, repo], stdout=sys.stderr, check=True)
        needed = {}
        for rev in git(repo, "rev-list", "--all").splitlines():
            for record in git(repo, "ls-tree", "-r", "-z", rev).split(b"\0"):
                if not record.endswith(b".swift"):
                    continue
                meta, path = record.split(b"\t", 1)
                oid = meta.split()[2].decode()
                files += 1
                if oid not in sources:
                    needed[oid] = f"{script.stem}:{rev[:8].decode()}:{path.decode()}"
        data = git(repo, "cat-file", "--batch", input="".join(k+"\n" for k in needed).encode())
        offset = 0
        for oid in needed:
            stop = data.index(b"\n", offset)
            size = int(data[offset:stop].split()[-1])
            (original / (oid + ".swift")).write_bytes(data[stop+1:stop+1+size])
            offset = stop + size + 2
        sources.update(needed)
    assert files and sources
    return original, sources, files


def main(binary):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        original, sources, files = collect(root)
        metrics = {"file_versions": files, "unique_blobs": len(sources)}
        for name, args in [
            ("swift-format", ["xcrun", "swift-format", "format", "-i", "-r"]),
            ("swiftformat", ["swiftformat"]),
        ]:
            folder = root / name
            shutil.copytree(original, folder)
            subprocess.run([*args, folder], cwd=root, stdout=sys.stderr, check=True)
            rows = [
                json.dumps({"source": source, "before": (original / (oid+".swift")).read_text(),
                            "after": (folder / (oid+".swift")).read_text()})
                for oid, source in sources.items()
            ]
            subprocess.run([binary, "--property"], input="\n".join(rows), text=True, check=True)
            metrics[name] = len(rows)
        print(json.dumps(metrics))


if __name__ == "__main__":
    main(sys.argv[1])
