#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
fx_write A.swift <<'SWIFT'
class Worker {
    func unchanged() { work() }
    func changed() { save(1) }
    func signature() { work() }
}
SWIFT
fx_commit 'Add worker methods' '2024-05-01T10:00:00+00:00'
fx_write A.swift <<'SWIFT'
class Worker {}
extension Worker {
    func unchanged() { work() }
    func changed() { save(1) }
    func signature() { work() }
}
SWIFT
fx_commit 'Move methods to extension' '2024-05-02T10:00:00+00:00'
fx_write A.swift <<'SWIFT'
class Worker {
    func unchanged() { work() }
    func changed() { save(2) }
    public func signature() { work() }
}
SWIFT
fx_commit 'Inline extension and edit two methods' '2024-05-03T10:00:00+00:00'
