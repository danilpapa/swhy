#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
fx_write Limits.swift <<'SWIFT'
func update() {
    check(user, account, token, server, retry, 1)
    cancel(1)
}
SWIFT
fx_commit 'fix: retry limit' '2024-02-01T00:00:00+00:00'
sed 's/1)/2)/g' Limits.swift > tmp
mv tmp Limits.swift
fx_commit 'feat: raise limits' '2024-02-02T00:00:00+00:00'
