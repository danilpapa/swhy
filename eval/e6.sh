#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$PWD/target/e6-tools:$PATH"
cargo build --quiet --release --locked -p swhy-eval --bin e6
python3 eval/e6.py "${CARGO_TARGET_DIR:-target}/release/e6" "${1:-eval/results/E6-$(date +%F).json}"
