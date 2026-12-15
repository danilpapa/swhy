#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
fx_write Old.swift <<'SWIFT'
class Old {
    func share(_ value: Int) { sender.send(value) }
}
SWIFT
fx_commit 'Add sharing method' '2024-04-01T10:00:00+00:00'
fx_rm Old.swift
fx_write New.swift <<'SWIFT'
class New {
    func share(_ item: Int) { presenter.show(item) }
}
SWIFT
fx_commit 'Move sharing method and update collaborators' '2024-04-02T10:00:00+00:00'
