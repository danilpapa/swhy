#!/usr/bin/env bash
# E4: train-only 10x10 grid, frozen constants, then the untouched test split.
# One command writes head_sha, command, params, metrics. No network.
set -euo pipefail
cd "$(dirname "$0")/.."
swift build -c release --package-path tools/swhy-swiftsyntax >&2
export SWHY_SWIFTSYNTAX="$PWD/tools/swhy-swiftsyntax/.build/release/swhy-swiftsyntax"
stage_head="$(git rev-parse HEAD)"
export SWHY_EVAL_HEAD="$stage_head"
mode="${1:-evaluate}"
day="$(date +%Y-%m-%d)"
training="eval/results/E4-tune-${day}.json"
if [ "$mode" = evaluate ]; then
    cargo run --quiet --release --locked -p swhy-eval --bin swhy-e4 -- \
        --expected-head "$stage_head" --mode tune --out "$training" --command "eval/e4.sh"
    cargo run --quiet --release --locked -p swhy-eval --bin swhy-e4 -- \
        --expected-head "$stage_head" --mode evaluate --training "$training" --out "eval/results/E4-${day}.json" \
        --command "eval/e4.sh"
else
    cargo run --quiet --release --locked -p swhy-eval --bin swhy-e4 -- \
        --expected-head "$stage_head" --mode "$mode" --out "eval/results/E4-${mode}-${day}.json" \
        --command "eval/e4.sh $mode"
fi
