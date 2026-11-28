#!/usr/bin/env bash
# E3 acceptance criteria: «На 100 случайных диапазонах из Signal-iOS на SHA из
# `eval/repos.toml` … множество коммитов v0 совпадает с
# `git log -L <a>,<b>:<file>` (расхождения разобраны в `docs/decisions.md`)»
# and «На Signal-iOS на SHA из `eval/repos.toml` …: первый запрос ≤ 10 с,
# повторный ≤ 200 мс».
#
# Builds the release `swhy` and the SwiftSyntax helper, draws 100 ranges with
# a fixed seed and, for each, times `swhy <file> <a>-<b>` right after
# `swhy cache clear` and once more, and compares the commits with
# `git log -L`. Writes eval/results/E3-<date>.json (head_sha, command,
# params, metrics). The clone in data/repos/Signal-iOS is only read, except
# for the cache of swhy in its .git/swhy/, which is cleared at the end.
#
#     eval/e3.sh
set -euo pipefail

cd "$(dirname "$0")/.."
swift build -c release --package-path tools/swhy-swiftsyntax >&2
helper="tools/swhy-swiftsyntax/.build/release/swhy-swiftsyntax"
cargo build --quiet --release --locked -p swhy-cli
out="eval/results/E3-$(date +%Y-%m-%d).json"
cargo run --quiet --release --locked -p swhy-eval -- \
    line-history --repo Signal-iOS --swhy target/release/swhy \
    --swiftsyntax "$helper" --out "$out" --command "eval/e3.sh"
