#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
fx_write A.swift <<'SWIFT'
func larger() {
    first()
    second()
    third()
    fourth()
}
#if DEBUG
func same() { debug(1) }
#else
func same() { release(1) }
#endif
SWIFT
fx_commit 'Initial methods' '2024-01-01T10:00:00+00:00'
fx_write A.swift <<'SWIFT'
func larger() {
    helper()
    third()
    fourth()
}
func helper() {
    first()
    second()
}
#if DEBUG
func same() { debug(1) }
#else
func same() { release(2) }
#endif
SWIFT
fx_commit 'Extract helper and update second namesake' '2024-01-02T10:00:00+00:00'
cat >> A.swift <<'SWIFT'
func copied() { release(2) }
SWIFT
fx_commit 'Add copied method while source remains live' '2024-01-03T10:00:00+00:00'
