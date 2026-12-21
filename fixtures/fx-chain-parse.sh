#!/usr/bin/env bash
. "$(dirname "$0")/fx-chain.sh" "$1"
fx_write Broken.swift <<'SWIFT'
func invalid( {
SWIFT
fx_commit 'feat: incomplete declaration' '2024-01-05T00:00:00+00:00'
fx_write Broken.swift <<'SWIFT'
func invalid( { let value =
SWIFT
sed 's/items.count - 1/max(0, items.count - 1)/' "$file" > temp
mv temp "$file"
fx_commit 'fix: IOS-300 limit index' '2024-01-06T00:00:00+00:00'
