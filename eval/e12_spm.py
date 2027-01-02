"""Run Signal's time formatter regression test without the iOS app."""
from datetime import date
import json
from pathlib import Path
import subprocess as sp
from tempfile import TemporaryDirectory

from e12 import ROOT, SIGNAL, measure

REV = "f3b2118d0e86de78d05de8aa0aac537f98ce318c"
SOURCE = "SignalServiceKit/src/Util/OWSFormat.swift"
TEST = "SignalServiceKit/tests/Util/OWSFormatTest.swift"
PACKAGE = """// swift-tools-version: 5.9
import PackageDescription
let package = Package(name: "Time", targets: [
    .target(name: "SignalServiceKit", path: "SignalServiceKit/src/Util",
            sources: ["OWSFormat.swift"]),
    .testTarget(name: "SignalServiceKitTests", dependencies: ["SignalServiceKit"],
                path: "SignalServiceKit/tests/Util", sources: ["OWSFormatTest.swift"])
])
"""


def prepare(repo):
    source = (repo / SOURCE).read_text()
    test = (repo / TEST).read_text()
    assert source.splitlines()[185].strip() == "case 0:"
    # Preserve the whole Time extension and the entire XCTest method.
    (repo / SOURCE).write_text("""import Foundation
public enum OWSFormat {}
func owsAssertDebug(_ ok: Bool, _ message: String) { assert(ok, message) }
""" + "\n" * 136 + source[source.index("// MARK: - Time"):])
    (repo / TEST).write_text(test[:test.index("    func testDecimals")].replace(
        "SSKBaseTestSwift", "XCTestCase") + "}\n")
    (repo / "Package.swift").write_text(PACKAGE)
    (repo / ".swhy.toml").write_text('[modules]\n"SignalServiceKit/tests" = "SignalServiceKitTests"\n')
    sp.run(["git", "read-tree", "--empty"], cwd=repo, check=True)
    sp.run(["git", "add", SOURCE, TEST, "Package.swift"], cwd=repo, check=True)
    sp.run(["git", "-c", "core.hooksPath=/dev/null", "-c", "user.name=Evaluation",
            "-c", "user.email=eval@example.invalid", "commit", "--no-gpg-sign",
            "-qm", "Package time formatter for SwiftPM"], cwd=repo, check=True)


def main():
    sp.run(["cargo", "build", "--release", "--locked", "-p", "swhy-cli"], cwd=ROOT, check=True)
    with TemporaryDirectory() as tmp:
        repo = Path(tmp) / "signal"
        # Private refs and swhy cache. Only the object database is shared.
        sp.run(["git", "clone", "--shared", "--no-checkout", SIGNAL, repo], check=True)
        sp.run(["git", "checkout", "--detach", REV], cwd=repo, check=True)
        prepare(repo)
        metrics = measure(repo, {SOURCE: [186]})
        print(metrics)
        if metrics["completed"] != 1 or metrics["guarding_links"] != 1:
            raise RuntimeError("expected one verified time formatter regression")
    result = dict(head_sha=sp.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip(),
                  command="python3 eval/e12_spm.py", params=dict(rev=REV, test=TEST,
                  sample="Signal-iOS isolated Time extension, not E10 or full app"), metrics=metrics)
    (ROOT / f"eval/results/E12-spm-{date.today()}.json").write_text(json.dumps(result, indent=2)+"\n")


if __name__ == "__main__":
    main()
