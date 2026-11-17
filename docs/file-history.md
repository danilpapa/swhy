# File History

Индекс по файлам: в каком MR файл появился, как менялся и для чего нужен сейчас. Подробности каждого MR — в `docs/changelog.md`.

Удалённых файлов нет; отчёты проверки перенесены из `docs/reviews/` в `docs/work/reviews/` в MR #3. В список не входят результаты замеров и данные эталона по одному: они перечислены группами.

## Сборка и процесс

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `Cargo.toml` | MR #1 | MR #2 — `toml`; MR #3 — `rust-version` 1.89 → 1.90, зависимости разбора и кеша | workspace, общие метаданные, закреплённые версии зависимостей |
| `Cargo.lock` | MR #1 | MR #2, MR #3 — вместе с зависимостями | точные версии зависимостей |
| `rust-toolchain.toml` | MR #1 | — | Rust 1.94.1 с `rustfmt` и `clippy` |
| `.gitignore` | до MR #1 | MR #1 — `target/`, `data/repos/`, артефакты UI; MR #3 — `tools/swhy-swiftsyntax/.build/` | исключения git |
| `.github/workflows/ci.yml` | MR #1 | — | CI: fmt, clippy, test на `macos-latest` |
| `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD_PARTY.md` | MR #1 | — | лицензии и уведомления о заимствованиях |
| `skills/swhy-observer/SKILL.md` | MR #1 | MR #1 (`9c5f829`) — ветки `feature/<описание>`, коммит отчёта, merge в `main`; MR #3 (`bfc91ed`) — changelog после принятия, «Решения пользователя», путь `docs/work/reviews/` | скилл наблюдателя: ведёт этап через исполнителя и проверяющего, обновляет changelog |
| `.claude/agents/swhy-implementer.md` | MR #1 | MR #1 (`9c5f829`) — коммитить только в текущую ветку; MR #3 — путь `docs/work/reviews/` | определение агента-исполнителя |
| `.claude/agents/swhy-verifier.md` | MR #1 | MR #3 — путь `docs/work/reviews/`, changelog не является доказательством | определение агента-проверяющего |

## `crates/swhy-core` — ядро

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `Cargo.toml` | MR #1 | MR #3 — `tree-sitter`, грамматики, `rusqlite`, `blake3`, `bincode`; `serde_json` из dev в обычные; dev `swhy-fixtures` | манифест ядра |
| `src/lib.rs` | MR #1 | MR #3 — `allow(clippy::single_range_in_vec_init)` на `parse` | объявление модулей, `VERSION` |
| `src/model.rs` | MR #1 | MR #3 — 11 новых вариантов `PathStep` и тест на них | модель данных из ТЗ |
| `src/parse/mod.rs` | MR #1 (заглушка) | MR #3 — реализация | `Parser`, `ParsedFile`, `ParsedSymbol`, `PARSER_VERSION` |
| `src/parse/swift.rs` | MR #1 (заглушка) | MR #3 — реализация | фронтенд tree-sitter-swift |
| `src/parse/objc.rs` | MR #1 (заглушка) | MR #3 — реализация | фронтенд tree-sitter-objc |
| `src/parse/objc_prepass.rs` | MR #1 (заглушка) | MR #3 — реализация | предобработка ObjC с сохранением смещений |
| `src/parse/symbols.rs` | MR #1 (заглушка) | MR #3 — реализация | ключи, хеши, якоря, суффиксы `#n` |
| `src/parse/canon.rs` | MR #1 (заглушка) | MR #3 — реализация до E6 (без пробелов и комментариев) | нормализация текста и blake3; в E6 станет канонической формой |
| `src/parse/skeleton.rs` | MR #1 (заглушка) | MR #3 — сбор элементов скелета | скелет метода для E9 |
| `src/parse/swiftsyntax.rs` | MR #3 | — | вызов утилиты `swhy-swiftsyntax` |
| `src/cache.rs` | MR #1 (заглушка) | MR #3 — таблица `parse` | кеш в `<git-common-dir>/swhy/cache.sqlite` |
| `src/git/{mod,repo,walk,diff,blame}.rs` | MR #1 (заглушки) | — | слой git, этап E3 |
| `src/track/{mod,symbol,moves,lines,lhdiff,crosslang}.rs` | MR #1 (заглушки) | — | отслеживание, этапы E4, E5, E7, E9 |
| `src/tracker/{mod,jira,github}.rs` | MR #1 (заглушки) | — | трекеры задач, этап E8 |
| `src/tests/{mod,discover,coverage,guarding,history}.rs` | MR #1 (заглушки) | — | связь с тестами, этап E12 |
| `src/classify.rs`, `protect.rs`, `chains.rs`, `guard.rs`, `response.rs`, `query.rs` | MR #1 (заглушки) | — | этапы E6, E10, E11, E13, E14, E3 |
| `tests/parse.rs` | MR #3 | — | приёмочные тесты разбора и кеша |
| `tests/data/preview.swift`, `preview.swiftsyntax.json` | MR #3 | — | записанный ответ утилиты SwiftSyntax |

## `crates/swhy-cli`, `crates/swhy-mcp`, `app/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `crates/swhy-cli/src/main.rs` | MR #1 | — | бинарь `swhy`: `--version`, `mcp` |
| `crates/swhy-cli/tests/cli.rs` | MR #1 | — | тесты бинаря и диалога MCP |
| `crates/swhy-mcp/src/lib.rs` | MR #1 | — | MCP-сервер на `rmcp`, пустой список инструментов |
| `app/src-tauri/src/lib.rs` | MR #1 (заготовка) | — | крейт `swhy-app`, только версия ядра; приложение — E15 |
| `app/ui/*` | MR #1 (заготовка) | — | `package.json` с версиями, одна строка текста |

## `fixtures/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `fixtures/lib.sh` | MR #1 | — | функции `fx_*` для скриптов fixture |
| `fixtures/src/lib.rs` | MR #1 | — | `fixtures::build`, `build_fresh`, чтение репозитория |
| `fixtures/src/main.rs` | MR #1 | — | бинарь `swhy-fixtures` (`list`, `build`) |
| `fixtures/tests/framework.rs` | MR #1 | — | тесты фреймворка fixture |
| `fixtures/fx-smoke.sh` | MR #1 | — | проверка функций `lib.sh` |
| `fixtures/fx-rename.sh` | MR #1 | — | история под E4; в MR #2 используется в тестах трассы |
| `fixtures/fx-measure.sh` | MR #2 | — | известные ответы для замера E1 |
| `fixtures/fx-parse.sh` | MR #3 | — | таблица ключей и подводные камни tree-sitter |

## `crates/swhy-eval` и `eval/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `crates/swhy-eval/Cargo.toml` | MR #1 | MR #2 — `toml`; MR #3 — `swhy-core`, `tree-sitter`, `tree-sitter-swift` | манифест |
| `crates/swhy-eval/src/lib.rs` | MR #1 | MR #2 — 7 модулей, `E1_SEED`; MR #3 — модуль `parsing` | `EvalResult`, запись результата, замер E0 |
| `crates/swhy-eval/src/main.rs` | MR #1 | MR #2 — 6 команд E1; MR #3 — `parse-stats` | бинарь `swhy-eval` |
| `crates/swhy-eval/src/gitx.rs` | MR #2 | — | git только на чтение, пакетное чтение блобов |
| `crates/swhy-eval/src/repos.rs` | MR #2 | — | разбор `eval/repos.toml` |
| `crates/swhy-eval/src/rng.rs` | MR #2 | — | `SplitMix64`, детерминированные выборки |
| `crates/swhy-eval/src/scan.rs` | MR #2 | — | лексический сканер методов (без tree-sitter) |
| `crates/swhy-eval/src/measure.rs` | MR #2 | — | замер проблемы E1, пункты 1–4 |
| `crates/swhy-eval/src/trace.rs` | MR #2 | — | кандидаты и трасса метода для эталона |
| `crates/swhy-eval/src/oracle.rs` | MR #2 | — | отбор, сборка, проверка эталона, каппа Коэна |
| `crates/swhy-eval/src/parsing.rs` | MR #3 | — | замер качества и скорости разбора |
| `crates/swhy-eval/tests/{measure,oracle,oracle_files}.rs` | MR #2 | — | тесты замера, трассы и закоммиченного эталона |
| `eval/e0.sh` | MR #1 | — | замер детерминизма fixture |
| `eval/repos.toml` | MR #2 | — | Signal-iOS, закреплённый SHA |
| `eval/measure/run.sh`, `1-…4-*.sh` | MR #2 | — | замер E1 целиком и по пунктам |
| `eval/oracle/{pool,select,sheet,build,check}.sh` | MR #2 | — | конвейер эталона |
| `eval/oracle/labels/signal-ios.tsv` | MR #2 | — | метки первого разметчика, источник эталона |
| `eval/oracle/methods/signal-ios-01…50.json` | MR #2 | — | эталон истории 50 методов (собирается из меток) |
| `eval/oracle/rejected.tsv`, `eval/oracle/second/README.md` | MR #2 | — | отклонённые методы; задание второму разметчику |
| `eval/e2.sh` | MR #3 | — | замер разбора, собирает утилиту SwiftSyntax |
| `eval/results/E0-2026-11-14.json` | MR #1 | — | результат E0 |
| `eval/results/E1-measure.json`, `E1-2026-11-16.json` | MR #2 | — | результаты замера и проверки эталона |
| `eval/results/E2-2026-11-17.json` | MR #3 | — | результат замера разбора |

## `tools/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `tools/swhy-swiftsyntax/Package.swift`, `Package.resolved` | MR #3 | — | пакет SwiftPM, `swift-syntax` 602.0.0 |
| `tools/swhy-swiftsyntax/Sources/swhy-swiftsyntax/main.swift` | MR #3 | — | запасной разборщик Swift: stdin → JSON символов |

## `docs/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `docs/TZ.md` | MR #1 | MR #2 — сужение E1 до Signal-iOS; MR #3 — уточнение шага 7 E2, `rust-version` 1.89 → 1.90 | техническое задание |
| `docs/decisions.md` | MR #1 | MR #2 — ADR-8…13; MR #3 — ADR-14…19 | решения вне ТЗ |
| `docs/progress.md` | MR #1 | MR #2, MR #3 — запись этапа; MR #3 — путь к отчётам | журнал этапов от исполнителя |
| `docs/oracle-guide.md` | MR #1 (заготовка) | MR #2 — правила разметки эталона | правила разметки эталонов |
| `docs/stages/E0.md` | MR #1 (`3ffa9d0`) | MR #3 — путь к отчёту | обзор этапа E0; дальше вместо таких обзоров — `docs/changelog.md` |
| `docs/work/E<n>-checklist.md` | MR #1, MR #2, MR #3 | — | рабочие чек-листы исполнителя |
| `docs/work/reviews/E0.md` | MR #1 (`3ffa9d0`) как `docs/reviews/E0.md` | MR #3 — перенесён в `docs/work/reviews/` | отчёт проверки E0 |
| `docs/work/reviews/E1.md` | MR #2 как `docs/reviews/E1.md` | `715cfa3` — отметка о принятии; MR #3 — перенесён | отчёт проверки E1 |
| `docs/work/reviews/E2.md` | MR #3 как `docs/reviews/E2.md` | MR #3 — перенесён, перезаписан раундом 2 | отчёт проверки E2 |
| `docs/changelog.md` | MR #3 (`bfc91ed`) | — | история реализации по MR |
| `docs/file-history.md` | MR #3 (`bfc91ed`) | — | этот индекс |
