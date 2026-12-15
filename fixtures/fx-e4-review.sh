#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
fx_write Old.swift <<'SWIFT'
class Old {
    func load(id: Int) { consume(id) }
    func same() { consume(42) }
}
SWIFT
fx_commit 'Original methods' '2024-03-01T10:00:00+00:00'
rm Old.swift
fx_write New.swift <<'SWIFT'
class New {
    func load(for id: Int) { consume(id) }
    func same() { consume(42) }
}
SWIFT
fx_commit 'Move and change keys' '2024-03-02T10:00:00+00:00'
