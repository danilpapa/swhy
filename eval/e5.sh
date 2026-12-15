#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
swift build -c release --package-path tools/swhy-swiftsyntax >&2
export SWHY_SWIFTSYNTAX="$PWD/tools/swhy-swiftsyntax/.build/release/swhy-swiftsyntax"
export SWHY_EVAL_HEAD="$(git rev-parse HEAD)"
cargo run --quiet --release --locked -p swhy-eval --bin swhy-e5 -- "eval/results/E5-$(date +%F).json"
