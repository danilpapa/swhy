#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
fx_write A.swift <<<'func f() { use(1) }'
fx_commit "feat(ui): add f" "2024-01-01T10:00:00+00:00"
fx_write A.swift <<<'func f() { use(2) }'
fx_commit "fix(ui): FXIOS-12345" "2024-01-02T10:00:00+00:00"
fx_write A.swift <<<'func f() {   use(2) }'
fx_commit "fix: FXIOS-12345" "2024-01-03T10:00:00+00:00"
fx_write Tests/A.swift <<<'func testF() { f() }'
fx_commit "fix: test" "2024-01-04T10:00:00+00:00"
fx_write App/App.xcodeproj/project.pbxproj <<<'// swift-tools-version: 5.9'
fx_commit "fix: package" "2024-01-05T10:00:00+00:00"
fx_write A.swift <<<'func f() { use(3) }'
fx_commit "update f" "2024-01-06T10:00:00+00:00"
