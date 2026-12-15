#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
fx_write Root/Old/Package.swift <<'SWIFT'
// package
SWIFT
fx_write Root/Old/Sub/F.swift <<'SWIFT'
func greet() { print("Hi") }
SWIFT
fx_commit 'Original package' '2024-01-01T00:00:00+00:00'
fx_mv Root/Old/Sub/F.swift Root/App/F.swift
fx_rm Root/Old/Package.swift
fx_write Root/App/Main.xcodeproj/project.pbxproj <<'PROJECT'
// project
PROJECT
fx_commit 'Xcode project' '2024-02-01T00:00:00+00:00'
fx_mv Root/App/F.swift Root/Next/F.swift
fx_write Root/Next/Project.swift <<'SWIFT'
// tuist
SWIFT
fx_commit 'Tuist' '2024-03-01T00:00:00+00:00'
