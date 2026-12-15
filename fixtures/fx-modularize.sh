#!/usr/bin/env bash
. "$(dirname "$0")/lib.sh"
fx_init "$1"
mkdir -p Sources/Legacy
for ((i=0;i<3000;i++)); do
    echo "func value$i() -> Int { return $i }" > "Sources/Legacy/F$i.swift"
done
fx_commit 'Legacy' '2024-01-01T00:00:00+00:00'
for ((i=0;i<12;i++)); do mkdir -p "Sources/M$i"; done
for ((i=0;i<3000;i++)); do
    path="Sources/M$((i%12))/F$i.swift"
    if ((i<20)); then
        echo "func value$i() -> Int { return $i + 1 }" > "$path"
    else
        echo "func value$i() -> Int { return $i }" > "$path"
    fi
done
fx_rm Sources/Legacy
fx_commit 'Create twelve modules' '2024-02-01T00:00:00+00:00'
