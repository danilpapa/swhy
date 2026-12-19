#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
cargo run --quiet --release --locked -p swhy-eval --bin swhy-e9 -- "eval/results/E9-$(date +%F).json"
