#!/usr/bin/env bash
# E7: fixed test labels, both tools on the same body lines, no network.
set -euo pipefail
cd "$(dirname "$0")/.."
swift build -c release --package-path tools/swhy-swiftsyntax >&2
export SWHY_SWIFTSYNTAX="$PWD/tools/swhy-swiftsyntax/.build/release/swhy-swiftsyntax"
export SWHY_EVAL_HEAD="$(git rev-parse HEAD)"
cargo run --quiet --release --locked -p swhy-eval --bin swhy-e7 -- "eval/results/E7-$(date +%F).json"
