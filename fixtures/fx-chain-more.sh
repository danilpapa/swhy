#!/usr/bin/env bash
. "$(dirname "$0")/fx-chain.sh" "$1"
file=Sources/UI/Cell.swift
sed '/let index/i\
        guard !items.isEmpty else { return 0; }
' "$file" > temp
mv temp "$file"
fx_commit 'fix: IOS-300 handle empty list' '2024-01-05T00:00:00+00:00'
sed 's/return 0;/return -1;/' "$file" > temp
mv temp "$file"
fx_commit "fix: IOS-400 regression from IOS-300, introduced in $(git rev-parse --short=7 HEAD~3)" '2024-01-06T00:00:00+00:00'
