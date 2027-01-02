#!/usr/bin/env bash
. "$(dirname "$0")/../fixtures/lib.sh"
task=$1
fx_init "$2"
fx_write Package.swift <<'EOF'
// swift-tools-version: 5.9
import PackageDescription
let package = Package(name: "Inbox", targets: [
    .target(name: "Inbox"),
    .testTarget(name: "InboxTests", dependencies: ["Inbox"])
])
EOF
fx_write .gitignore <<'EOF'
.build/
.swiftpm/
EOF
fx_write Sources/Inbox/Rule.swift < "$task/before.swift"
fx_write Tests/InboxTests/RuleTests.swift < "$task/RuleTests.swift"
fx_commit "Add initial behaviour" "2024-02-01T10:00:00+00:00"
git apply "$task/guard.patch"
fx_commit "$(cat "$task/fix.txt")" "2024-02-02T10:00:00+00:00"
git reflog expire --expire=now --all
git gc --quiet --prune=now
