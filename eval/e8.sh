#!/usr/bin/env bash
# ADR-43. Use an empty in-memory cache and no tracker network access.
set -euo pipefail
cd "$(dirname "$0")/.."
export SWHY_EVAL_HEAD="$(git rev-parse HEAD)"
cargo run --quiet --release --locked -p swhy-eval --bin swhy-e8 -- "eval/results/E8-$(date +%F).json"
