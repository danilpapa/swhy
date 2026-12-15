#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
fx_write All.swift <<'SWIFT'
func one() { print(1) }
func two() { print(2) }
SWIFT
fx_commit 'Together' '2024-01-01T00:00:00+00:00'
head -1 All.swift > One.swift
tail -1 All.swift > Two.swift
fx_rm All.swift
fx_commit 'Apart' '2024-02-01T00:00:00+00:00'
