#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
fx_write A.swift <<'SWIFT'
func work() {
    first(1)
    unchanged()
    second(1)
}
SWIFT
fx_commit 'Introduce work' '2024-01-01T10:00:00+00:00'
fx_branch side
fx_write A.swift <<'SWIFT'
func work() {
    first(2)
    unchanged()
    second(1)
}
SWIFT
fx_commit 'Change first on side' '2024-01-02T10:00:00+00:00'
fx_checkout main
fx_write A.swift <<'SWIFT'
func work() {
    first(1)
    unchanged()
    second(2)
}
SWIFT
fx_commit 'Change second on main' '2024-01-03T10:00:00+00:00'
fx_merge side 'Merge both body changes' '2024-01-04T10:00:00+00:00'
fx_mv A.swift B.swift
fx_write B.swift <<'SWIFT'
func renamedWork() {
    first(2)
    unchanged()
    second(2)
}
SWIFT
fx_commit 'Move and rename work' '2024-01-05T10:00:00+00:00'
