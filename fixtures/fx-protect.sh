#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
file=Sources/App/Card.swift
fx_write "$file" <<'SWIFT'
class Card {
 func show(_ value:Int?){
  render(value)
 }
}
SWIFT
fx_commit 'feat: show card' '2024-01-01T00:00:00+00:00'
fx_write "$file" <<'SWIFT'
class Card {
 @MainActor
 func show(_ value:Int?){
  guard value != nil else { return }
  DispatchQueue.main.async { [weak self] in
   self?.render(value)
  }
  // diagnostics
  Logger.error("test")
  print(value)
  trace(value)
 }
}
SWIFT
fx_commit 'fix: IOS-123 prevent missing value crash' '2024-01-02T00:00:00+00:00'
# Frozen output of SwiftFormat 0.64.8 --swiftversion 5.9
fx_write "$file" <<'SWIFT'
class Card {
    @MainActor
    func show(_ value: Int?) {
        guard value != nil else { return }
        DispatchQueue.main.async { [weak self] in
            self?.render(value)
        }
        // diagnostics
        Logger.error("test")
        print(value)
        trace(value)
    }
}
SWIFT
fx_commit swiftformat '2024-01-03T00:00:00+00:00'
sed 's/func show/func display/' "$file" > tmp
mv tmp "$file"
fx_commit Rename '2024-01-04T00:00:00+00:00'
mkdir Sources/UI
git mv "$file" Sources/UI/
fx_commit Move '2024-01-05T00:00:00+00:00'
