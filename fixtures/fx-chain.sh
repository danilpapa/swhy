#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
file=Sources/App/Row.swift
row() {
    fx_write "$file" <<SWIFT
struct Row {
    func last(_ items: [Int]) -> Int {
        let index = $1
        return items[index]
    }
}
SWIFT
}
# The pre-A fix has no tracker ticket. E10 uses its SHA. E11 only
# links fixes with tasks and still sees IOS-100 -> IOS-200.
row '-1'
fx_commit 'feat: select row' '2023-12-31T00:00:00+00:00'
row 0
fx_commit 'fix: prevent negative array index' '2024-01-01T00:00:00+00:00'
row 'items.count'
fx_commit 'fix: IOS-100 select last row' '2024-01-02T00:00:00+00:00'
mkdir Sources/UI
git mv "$file" Sources/UI/Cell.swift
file=Sources/UI/Cell.swift
fx_commit 'Move row' '2024-01-03T00:00:00+00:00'
row 'items.count - 1'
fx_commit 'fix: IOS-200 prevent index out of bounds crash' '2024-01-04T00:00:00+00:00'
