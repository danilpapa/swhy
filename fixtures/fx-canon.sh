#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
fx_write A.swift <<'SWIFT'
func f() -> Int { let n = 1; return n + 2 }
func g() -> Int { 42 }
SWIFT
fx_commit Add '2024-01-01T00:00:00+00:00'
fx_write A.swift <<'SWIFT'
func f() -> Int { let n = 1; return n + 2 } // comment
func g() -> Int { 42 }
SWIFT
fx_commit Comment '2024-01-02T00:00:00+00:00'
fx_write A.swift <<'SWIFT'
func f() -> Int { let number = 1; return number + 2 }
func g() -> Int { 42 }
SWIFT
fx_commit Rename '2024-01-03T00:00:00+00:00'
fx_write A.swift <<'SWIFT'
func f() -> Int { let number = 1; return number + 2 }
@MainActor func g() -> Int { 42 }
SWIFT
fx_commit Actor '2024-01-04T00:00:00+00:00'
fx_write A.swift <<'SWIFT'
func f() -> Int { let number = 1; return number + 2 }
@MainActor func g() -> Int {  42  }
SWIFT
echo changed > README
fx_commit Mixed '2024-01-05T00:00:00+00:00'
fx_mv A.swift B.swift
fx_commit Move '2024-01-06T00:00:00+00:00'
