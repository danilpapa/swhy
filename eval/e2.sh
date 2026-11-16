#!/usr/bin/env bash
# E2, step 7 and acceptance criterion: «Доля Swift-файлов без `ERROR` ≥ 98%
# (иначе — запасной вариант из «Рисков»); медиана разбора ≤ 20 мс на файл.»
#
# Measures Signal-iOS at the commit pinned in eval/repos.toml: tree-sitter
# alone and with the SwiftSyntax fallback (tools/swhy-swiftsyntax, built here
# with `swift build`; the first build fetches swift-syntax 602.0.0), and the
# agreement of the two front-ends on files tree-sitter parses cleanly.
# Writes eval/results/E2-<date>.json (head_sha, command, params, metrics).
# Reads the clone in data/repos/Signal-iOS, never writes to it.
#
#     eval/e2.sh
set -euo pipefail

cd "$(dirname "$0")/.."
swift build -c release --package-path tools/swhy-swiftsyntax >&2
helper="tools/swhy-swiftsyntax/.build/release/swhy-swiftsyntax"
out="eval/results/E2-$(date +%Y-%m-%d).json"
cargo run --quiet --release --locked -p swhy-eval -- \
    parse-stats --repo Signal-iOS --swiftsyntax "$helper" \
    --out "$out" --command "eval/e2.sh"
