#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
fx_write A.swift <<'SWIFT'
func end(){}
func show(_ value:Int?){
 if let x=value {
  print(x)
  print(x+1)
 }
}
SWIFT
fx_commit Add '2024-01-01T00:00:00+00:00'
{ echo 'func other(){print(0)}'; cat A.swift; } > tmp
mv tmp A.swift
fx_commit Insert '2024-01-02T00:00:00+00:00'
{ head -1 A.swift; tail -n +3 A.swift; sed -n 2p A.swift; } > tmp
mv tmp A.swift
fx_commit Reorder '2024-01-03T00:00:00+00:00'
# Frozen output of SwiftFormat 0.64.8 A.swift --swiftversion 5.9
fx_write A.swift <<'SWIFT'
func other() { print(0) }
func show(_ value: Int?) {
    if let x = value {
        print(x)
        print(x + 1)
    }
}

func end() {}
SWIFT
fx_commit swiftformat '2024-01-04T00:00:00+00:00'
fx_write A.swift <<'SWIFT'
func other() { print(0) }
func show(_ value: Int?) {
    guard let x = value else { return }
    print(x)
    print(x + 1)
}

func end() {}
SWIFT
fx_commit Guard '2024-01-05T00:00:00+00:00'
sed 's/x + 1/x + 2/' A.swift > tmp
mv tmp A.swift
fx_commit Fix '2024-01-06T00:00:00+00:00'
