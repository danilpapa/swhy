# File History

Индекс по файлам: в каком MR файл появился, как менялся и для чего нужен сейчас. Подробности каждого MR — по ссылке в таблице или в [README](README.md).

Удалён один файл — `docs/changelog.md` (разбит на файлы по MR). Технические файлы MR, этот индекс и шаблон перенесены из `docs/changelog/` в `docs/agenticLog/` в служебном merge `feature/human-changelog`; в `docs/changelog/` теперь человеческая версия. Отчёты проверки перенесены из `docs/reviews/` в `docs/work/reviews/` в [MR #3](MR-03-E2-parsing.md). В список не входят результаты замеров и данные эталона по одному: они перечислены группами.

## Сборка и процесс

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `Cargo.toml` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md) — `toml`; [MR #3](MR-03-E2-parsing.md) — `rust-version` 1.89 → 1.90, зависимости разбора и кеша; [MR #4](MR-04-E3-line-history.md) — `gix`, `imara-diff`, `schemars`, `insta`; [MR #5](MR-05-E4-symbol-history.md), в ветке — прямая зависимость strsim для сопоставления | workspace, общие метаданные, закреплённые версии зависимостей |
| `Cargo.lock` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md), [MR #3](MR-03-E2-parsing.md), [MR #4](MR-04-E3-line-history.md) — вместе с зависимостями; [MR #5](MR-05-E4-symbol-history.md), в ветке — strsim отражён в зависимостях ядра | точные версии зависимостей |
| `rust-toolchain.toml` | [MR #1](MR-01-E0-workspace.md) | — | Rust 1.94.1 с `rustfmt` и `clippy` |
| `.gitignore` | до [MR #1](MR-01-E0-workspace.md) | [MR #1](MR-01-E0-workspace.md) — `target/`, `data/repos/`, артефакты UI; [MR #3](MR-03-E2-parsing.md) — `tools/swhy-swiftsyntax/.build/` | исключения git |
| `.github/workflows/ci.yml` | [MR #1](MR-01-E0-workspace.md) | — | CI: fmt, clippy, test на `macos-latest` |
| `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD_PARTY.md` | [MR #1](MR-01-E0-workspace.md) | — | лицензии и уведомления о заимствованиях |
| `skills/swhy-observer/SKILL.md` | [MR #1](MR-01-E0-workspace.md) | [MR #1](MR-01-E0-workspace.md) (`9c5f829`) — ветки `feature/<описание>`, коммит отчёта, merge в `main`; [MR #3](MR-03-E2-parsing.md) (`bfc91ed`) — changelog после принятия, «Решения пользователя», путь `docs/work/reviews/`; `feature/human-changelog` — два журнала: `docs/changelog/` и `docs/agenticLog/` | скилл наблюдателя: ведёт этап через исполнителя и проверяющего, пишет человеческий changelog и технический agenticLog |
| `.claude/agents/swhy-implementer.md` | [MR #1](MR-01-E0-workspace.md) | [MR #1](MR-01-E0-workspace.md) (`9c5f829`) — коммитить только в текущую ветку; [MR #3](MR-03-E2-parsing.md) — путь `docs/work/reviews/`; `feature/human-changelog` — `docs/agenticLog/` как справка о прошлых этапах | определение агента-исполнителя |
| `.claude/agents/swhy-verifier.md` | [MR #1](MR-01-E0-workspace.md) | [MR #3](MR-03-E2-parsing.md) — путь `docs/work/reviews/`, changelog не является доказательством; `feature/human-changelog` — `docs/agenticLog/` тоже | определение агента-проверяющего |

## `crates/swhy-core` — ядро

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `Cargo.toml` | [MR #1](MR-01-E0-workspace.md) | [MR #3](MR-03-E2-parsing.md) — `tree-sitter`, грамматики, `rusqlite`, `blake3`, `bincode`; `serde_json` из dev в обычные; dev `swhy-fixtures`; [MR #5](MR-05-E4-symbol-history.md), в ветке — прямая зависимость strsim для сопоставления | манифест ядра |
| `src/lib.rs` | [MR #1](MR-01-E0-workspace.md) | [MR #3](MR-03-E2-parsing.md) — `allow(clippy::single_range_in_vec_init)` на `parse` | объявление модулей, `VERSION` |
| `src/model.rs` | [MR #1](MR-01-E0-workspace.md) | [MR #3](MR-03-E2-parsing.md) — 11 новых вариантов `PathStep` и тест на них; [MR #4](MR-04-E3-line-history.md) — `derive(JsonSchema)`; [MR #5](MR-05-E4-symbol-history.md), в ветке — SymbolHistory, SymbolEvent, SignatureChange, MovedToExtension | модель данных из ТЗ |
| `src/parse/mod.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — реализация; [MR #5](MR-05-E4-symbol-history.md), в ветке — parse_for_history без якорей и тест эквивалентности | `Parser`, `ParsedFile`, `ParsedSymbol`, `PARSER_VERSION` |
| `src/parse/swift.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — реализация; [MR #5](MR-05-E4-symbol-history.md), в ветке — режим разбора без якорей | фронтенд tree-sitter-swift |
| `src/parse/objc.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — реализация | фронтенд tree-sitter-objc |
| `src/parse/objc_prepass.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — реализация | предобработка ObjC с сохранением смещений |
| `src/parse/symbols.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — реализация | ключи, хеши, якоря, суффиксы `#n` |
| `src/parse/canon.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — реализация до E6 (без пробелов и комментариев) | нормализация текста и blake3; в E6 станет канонической формой |
| `src/parse/skeleton.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — сбор элементов скелета | скелет метода для E9 |
| `src/parse/swiftsyntax.rs` | [MR #3](MR-03-E2-parsing.md) | — | вызов утилиты `swhy-swiftsyntax` |
| `src/cache.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — таблица `parse`; [MR #4](MR-04-E3-line-history.md) — таблицы `file_commits`, `line_history`; [MR #5](MR-05-E4-symbol-history.md), в ветке — таблица symbol_history и stats четырёх таблиц | кеш в `<git-common-dir>/swhy/cache.sqlite` |
| `src/git/mod.rs`, `repo.rs` | [MR #1](MR-01-E0-workspace.md) (заглушки) | [MR #4](MR-04-E3-line-history.md) — реализация | `Repo` на `gix::ThreadSafeRepository`, `blob_at`, `commit_info` |
| `src/git/walk.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #4](MR-04-E3-line-history.md) — реализация | список коммитов файла, поиск старого имени, граф файла, история строк v0 |
| `src/git/diff.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #4](MR-04-E3-line-history.md) — реализация | ханки imara-diff и перенос строк по правилам `line-log.c` |
| `src/git/blame.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | — | `git blame` |
| `src/track/symbol.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #5](MR-05-E4-symbol-history.md), в ветке — BFS, сравнение, события, кеш | история символа |
| `src/track/moves.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #5](MR-05-E4-symbol-history.md), в ветке — ключи, тела, MinHash/LSH | индекс кандидатов изменённых файлов |
| `src/track/{mod,lines,lhdiff,crosslang}.rs` | [MR #1](MR-01-E0-workspace.md) (заглушки) | — | объявления модулей; оставшиеся механизмы этапов E7, E9 |
| `src/tracker/{mod,jira,github}.rs` | [MR #1](MR-01-E0-workspace.md) (заглушки) | — | трекеры задач, этап E8 |
| `src/tests/{mod,discover,coverage,guarding,history}.rs` | [MR #1](MR-01-E0-workspace.md) (заглушки) | — | связь с тестами, этап E12 |
| `src/query.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #4](MR-04-E3-line-history.md) — реализация; [MR #5](MR-05-E4-symbol-history.md), в ветке — symbol_response проецирует E4 в swhy/1, E3 остаётся fallback | `query(Request) -> Response`, `run_history`, `warm` |
| `src/response.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #4](MR-04-E3-line-history.md) — реализация | типы ответа `swhy/1` и ошибок |
| `src/schema.rs` | [MR #4](MR-04-E3-line-history.md) | — | генерация JSON-схемы ответа и валидатор |
| `src/classify.rs`, `protect.rs`, `chains.rs`, `guard.rs` | [MR #1](MR-01-E0-workspace.md) (заглушки) | — | этапы E6, E10, E11, E13 |
| `tests/parse.rs` | [MR #3](MR-03-E2-parsing.md) | — | приёмочные тесты разбора и кеша |
| `tests/history.rs` | [MR #4](MR-04-E3-line-history.md) | — | приёмочные тесты слоя git и истории строк v0 |
| `tests/data/preview.swift`, `preview.swiftsyntax.json` | [MR #3](MR-03-E2-parsing.md) | — | записанный ответ утилиты SwiftSyntax |

## `crates/swhy-cli`, `crates/swhy-mcp`, `app/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `crates/swhy-cli/src/main.rs` | [MR #1](MR-01-E0-workspace.md) | [MR #4](MR-04-E3-line-history.md) — история строк, `swhy cache` | бинарь `swhy`: `--version`, `mcp`, `<file> <a>-<b>`, `cache` |
| `crates/swhy-cli/tests/cli.rs` | [MR #1](MR-01-E0-workspace.md) | — | тесты бинаря и диалога MCP |
| `crates/swhy-cli/tests/history.rs`, `tests/snapshots/*.snap` | [MR #4](MR-04-E3-line-history.md) | — | тесты истории строк через бинарь, snapshot ответа, проверка по схеме |
| `crates/swhy-mcp/src/lib.rs` | [MR #1](MR-01-E0-workspace.md) | — | MCP-сервер на `rmcp`, пустой список инструментов |
| `app/src-tauri/src/lib.rs` | [MR #1](MR-01-E0-workspace.md) (заготовка) | — | крейт `swhy-app`, только версия ядра; приложение — E15 |
| `app/ui/*` | [MR #1](MR-01-E0-workspace.md) (заготовка) | — | `package.json` с версиями, одна строка текста |

## `fixtures/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `fixtures/lib.sh` | [MR #1](MR-01-E0-workspace.md) | [MR #4](MR-04-E3-line-history.md) — `fx_merge_start` | функции `fx_*` для скриптов fixture |
| `fixtures/src/lib.rs` | [MR #1](MR-01-E0-workspace.md) | — | `fixtures::build`, `build_fresh`, чтение репозитория |
| `fixtures/src/main.rs` | [MR #1](MR-01-E0-workspace.md) | — | бинарь `swhy-fixtures` (`list`, `build`) |
| `fixtures/tests/framework.rs` | [MR #1](MR-01-E0-workspace.md) | — | тесты фреймворка fixture |
| `fixtures/fx-smoke.sh` | [MR #1](MR-01-E0-workspace.md) | — | проверка функций `lib.sh` |
| `fixtures/fx-rename.sh` | [MR #1](MR-01-E0-workspace.md) | — | история под E4; в [MR #2](MR-02-E1-dataset.md) используется в тестах трассы |
| `fixtures/fx-measure.sh` | [MR #2](MR-02-E1-dataset.md) | — | известные ответы для замера E1 |
| `fixtures/fx-parse.sh` | [MR #3](MR-03-E2-parsing.md) | — | таблица ключей и подводные камни tree-sitter |
| `fixtures/fx-history.sh` | [MR #4](MR-04-E3-line-history.md) | — | 18 коммитов: сдвиги строк, переименования, merge, merge с правкой |

## `crates/swhy-eval` и `eval/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `crates/swhy-eval/Cargo.toml` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md) — `toml`; [MR #3](MR-03-E2-parsing.md) — `swhy-core`, `tree-sitter`, `tree-sitter-swift` | манифест |
| `crates/swhy-eval/src/lib.rs` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md) — 7 модулей, `E1_SEED`; [MR #3](MR-03-E2-parsing.md) — модуль `parsing`; [MR #4](MR-04-E3-line-history.md) — модуль `linelog` | `EvalResult`, запись результата, замер E0 |
| `crates/swhy-eval/src/main.rs` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md) — 6 команд E1; [MR #3](MR-03-E2-parsing.md) — `parse-stats`; [MR #4](MR-04-E3-line-history.md) — `line-history` | бинарь `swhy-eval` |
| `crates/swhy-eval/src/gitx.rs` | [MR #2](MR-02-E1-dataset.md) | — | git только на чтение, пакетное чтение блобов |
| `crates/swhy-eval/src/repos.rs` | [MR #2](MR-02-E1-dataset.md) | — | разбор `eval/repos.toml` |
| `crates/swhy-eval/src/rng.rs` | [MR #2](MR-02-E1-dataset.md) | — | `SplitMix64`, детерминированные выборки |
| `crates/swhy-eval/src/scan.rs` | [MR #2](MR-02-E1-dataset.md) | — | лексический сканер методов (без tree-sitter) |
| `crates/swhy-eval/src/measure.rs` | [MR #2](MR-02-E1-dataset.md) | — | замер проблемы E1, пункты 1–4 |
| `crates/swhy-eval/src/trace.rs` | [MR #2](MR-02-E1-dataset.md) | — | кандидаты и трасса метода для эталона |
| `crates/swhy-eval/src/oracle.rs` | [MR #2](MR-02-E1-dataset.md) | — | отбор, сборка, проверка эталона, каппа Коэна |
| `crates/swhy-eval/src/parsing.rs` | [MR #3](MR-03-E2-parsing.md) | — | замер качества и скорости разбора |
| `crates/swhy-eval/src/linelog.rs` | [MR #4](MR-04-E3-line-history.md) | — | замер v0 против `git log -L` и времени запроса, разбор расхождений |
| `crates/swhy-eval/tests/{measure,oracle,oracle_files}.rs` | [MR #2](MR-02-E1-dataset.md) | — | тесты замера, трассы и закоммиченного эталона |
| `eval/e0.sh` | [MR #1](MR-01-E0-workspace.md) | — | замер детерминизма fixture |
| `eval/repos.toml` | [MR #2](MR-02-E1-dataset.md) | — | Signal-iOS, закреплённый SHA |
| `eval/measure/run.sh`, `1-…4-*.sh` | [MR #2](MR-02-E1-dataset.md) | — | замер E1 целиком и по пунктам |
| `eval/oracle/{pool,select,sheet,build,check}.sh` | [MR #2](MR-02-E1-dataset.md) | — | конвейер эталона |
| `eval/oracle/labels/signal-ios.tsv` | [MR #2](MR-02-E1-dataset.md) | — | метки первого разметчика, источник эталона |
| `eval/oracle/methods/signal-ios-01…50.json` | [MR #2](MR-02-E1-dataset.md) | — | эталон истории 50 методов (собирается из меток) |
| `eval/oracle/rejected.tsv`, `eval/oracle/second/README.md` | [MR #2](MR-02-E1-dataset.md) | — | отклонённые методы; задание второму разметчику |
| `eval/e2.sh` | [MR #3](MR-03-E2-parsing.md) | — | замер разбора, собирает утилиту SwiftSyntax |
| `eval/e3.sh` | [MR #4](MR-04-E3-line-history.md) | — | замер истории строк v0 |
| `eval/results/E0-2026-11-14.json` | [MR #1](MR-01-E0-workspace.md) | — | результат E0 |
| `eval/results/E1-measure.json`, `E1-2026-11-16.json` | [MR #2](MR-02-E1-dataset.md) | — | результаты замера и проверки эталона |
| `eval/results/E2-2026-11-17.json` | [MR #3](MR-03-E2-parsing.md) | — | результат замера разбора |
| `eval/results/E3-2026-11-29.json` | [MR #4](MR-04-E3-line-history.md) | [MR #4](MR-04-E3-line-history.md) — перезапуск после раунда 1 | результат замера истории строк |

## `tools/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `tools/swhy-swiftsyntax/Package.swift`, `Package.resolved` | [MR #3](MR-03-E2-parsing.md) | — | пакет SwiftPM, `swift-syntax` 602.0.0 |
| `tools/swhy-swiftsyntax/Sources/swhy-swiftsyntax/main.swift` | [MR #3](MR-03-E2-parsing.md) | — | запасной разборщик Swift: stdin → JSON символов |

## `docs/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `docs/guide.md` | служебный merge `feature/project-guide` | — | путеводитель: структура, данные, скрипты, как проверить |
| `docs/TZ.md` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md) — сужение E1 до Signal-iOS; [MR #3](MR-03-E2-parsing.md) — уточнение шага 7 E2, `rust-version` 1.89 → 1.90; [MR #4](MR-04-E3-line-history.md) — критерии E3 на Signal-iOS | техническое задание |
| `docs/decisions.md` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md) — ADR-8…13; [MR #3](MR-03-E2-parsing.md) — ADR-14…19; [MR #4](MR-04-E3-line-history.md) — ADR-20…27; [MR #5](MR-05-E4-symbol-history.md), в ветке — ADR-28…36 | решения вне ТЗ |
| `docs/progress.md` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md), [MR #3](MR-03-E2-parsing.md), [MR #4](MR-04-E3-line-history.md) — запись этапа; [MR #3](MR-03-E2-parsing.md) — путь к отчётам; [MR #5](MR-05-E4-symbol-history.md), в ветке — записи E4 и открытые критерии | журнал этапов от исполнителя |
| `docs/oracle-guide.md` | [MR #1](MR-01-E0-workspace.md) (заготовка) | [MR #2](MR-02-E1-dataset.md) — правила разметки эталона | правила разметки эталонов |
| `docs/stages/E0.md` | [MR #1](MR-01-E0-workspace.md) (`3ffa9d0`) | [MR #3](MR-03-E2-parsing.md) — путь к отчёту | обзор этапа E0; дальше вместо таких обзоров — файлы MR в `docs/changelog/` и `docs/agenticLog/` |
| `docs/work/E<n>-checklist.md` | [MR #1](MR-01-E0-workspace.md), [MR #2](MR-02-E1-dataset.md), [MR #3](MR-03-E2-parsing.md), [MR #4](MR-04-E3-line-history.md) | — | рабочие чек-листы исполнителя |
| `docs/work/reviews/E0.md` | [MR #1](MR-01-E0-workspace.md) (`3ffa9d0`) как `docs/reviews/E0.md` | [MR #3](MR-03-E2-parsing.md) — перенесён в `docs/work/reviews/` | отчёт проверки E0 |
| `docs/work/reviews/E1.md` | [MR #2](MR-02-E1-dataset.md) как `docs/reviews/E1.md` | `715cfa3` — отметка о принятии; [MR #3](MR-03-E2-parsing.md) — перенесён | отчёт проверки E1 |
| `docs/work/reviews/E2.md` | [MR #3](MR-03-E2-parsing.md) как `docs/reviews/E2.md` | [MR #3](MR-03-E2-parsing.md) — перенесён, перезаписан раундом 2 | отчёт проверки E2 |
| `docs/work/reviews/E3.md` | [MR #4](MR-04-E3-line-history.md) | [MR #4](MR-04-E3-line-history.md) — перезаписан раундом 2 | отчёт проверки E3 |
| `docs/schema/swhy-1.schema.json` | [MR #4](MR-04-E3-line-history.md) | — | JSON-схема ответа `swhy/1`, генерируется из типов |
| `docs/agenticLog/README.md`, `MR-*.md`, `_template.md` | служебный merge `feature/changelog-per-merge` как `docs/changelog/…` | служебный merge `feature/human-changelog` — перенесены в `docs/agenticLog/`, добавлены ссылки на человеческую версию | технический журнал по MR: пути, функции, замеры, ADR |
| `docs/agenticLog/file-history.md` | [MR #3](MR-03-E2-parsing.md) (`bfc91ed`) как `docs/file-history.md` | `feature/changelog-per-merge` — в `docs/changelog/`; `feature/human-changelog` — в `docs/agenticLog/` | этот индекс |
| `docs/changelog/README.md`, `MR-*.md`, `_template.md` | служебный merge `feature/human-changelog` (новые) | — | человеческая версия: какое требование ТЗ закрыто и как это работает, без путей |
| `docs/changelog.md` | [MR #3](MR-03-E2-parsing.md) (`bfc91ed`) | **удалён** в служебном merge `feature/changelog-per-merge`: разбит на файлы `docs/changelog/MR-*.md` | — |

## E4 — новые файлы и дополнительные изменения в ветке

Этот раздел относится к невлитому [MR #5](MR-05-E4-symbol-history.md), а не к текущему `main`. Прежние строки выше сохраняют историю появления файлов.

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `crates/swhy-core/tests/symbol_history.rs` | MR #5 | раунд 2 — разные ключи при переносе | 13 сценариев истории символа |
| `crates/swhy-cli/tests/symbol_history.rs` | MR #5 | — | публичные события E4 через CLI |
| `crates/swhy-cli/tests/history.rs`, `snapshots/history__fx_history_reload_14_18.snap` | MR #4 | MR #5 — stats и проекция E4 | проверки публичного ответа |
| `crates/swhy-eval/Cargo.toml` | MR #1 | MR #5 — default-run при втором бинаре | прежний запуск измерителя остаётся совместимым |
| `crates/swhy-eval/src/bin/swhy-e4.rs` | MR #5 | — | train-сетка, test, baselines, cold/warm, проверка SHA |
| `fixtures/fx-symbol-{edges,merge,objc}.sh`, `fixtures/fx-e4-review.sh` | MR #5 | — | извлечение/копирование, merge, ObjC и регрессии |
| `eval/e4.sh`, `eval/e4-check.sh` | MR #5 | — | воспроизводимые замер и проверки |
| `eval/results/E4-*` | MR #5 | калибровки и результаты двух раундов | история измерений; итог — E4-2026-12-14.json, head 4dc2de4 |
| `docs/work/E4-checklist.md`, `docs/work/reviews/E4.md` | MR #5 | свежий независимый отчёт на 95626d4 | план исполнителя и независимый REJECTED |
| `docs/{changelog,agenticLog}/MR-05-E4-symbol-history.md` | MR #5 | — | человеческий и технический срез реализации без отметки о приёмке |

В E4 файлов не удаляли. `fixtures/fx-rename.sh` не создан этим этапом: он существует с MR #1.

### Исправления E4 после первого черновика

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `fixtures/fx-symbol-short-move.sh` | MR #5 | — | короткий перенос с другим контейнером и изменённым телом |
| `fixtures/fx-symbol-extension-return.sh` | MR #5 | — | обратный перенос без ложного события, реальные body/access изменения |
| `crates/swhy-core/src/track/moves.rs` | MR #1, заглушка | MR #5 — индекс; затем local_keys дополняет LSH | выдача кандидатов для Jaro–Winkler |
| `crates/swhy-core/src/track/symbol.rs` | MR #1, заглушка | MR #5 — история; затем правило равных хешей при extension→класс, версия 5 | история символа без ложного события обратного переноса |
| `crates/swhy-eval/src/bin/swhy-e4.rs` | MR #5 | cold_ok <4000 и граничный тест | замер по обновлённому ТЗ |
| `docs/TZ.md` | MR #1 | MR #5 — cold median <4 с вместо ≤3 с, решение пользователя 2026-12-14 | требование производительности; F1 ≥0.90 не менялся |

## [MR #6 · E5](MR-06-E5-moves.md)

| Файл | Изменение |
|---|---|
| `crates/swhy-core/src/track/edge.rs` | Добавлены OID-пары и параллельный разбор изменённых файлов |
| `crates/swhy-core/src/track/modules.rs` | Добавлены правила путей и поиск маркеров в историческом дереве |
| `crates/swhy-core/src/track/{moves,symbol}.rs` | Индекс пары коммитов и ограниченный обратный поиск назначений |
| `crates/swhy-core/src/{model,query}.rs` | Сведения о разбиении файла и вывод смены модуля |
| `crates/swhy-core/tests/giant_moves.rs`, `fixtures/fx-{modularize,module-rules,split}.sh` | Добавлены тесты массовых переездов, конфигурации и разделения файла |
| `eval/e5.sh`, `crates/swhy-eval/src/bin/swhy-e5.rs` | Добавлен замер E5 на fixture и наборе E1 |

## [MR #7 · E6](MR-07-E6-canon.md)

| Файл | Изменение |
|---|---|
| `crates/swhy-core/src/parse/{canon/swift,symbols,swift,mod}.rs` | Каноническая форма Swift, текст объявления и хеши, версия кеша разбора 4 |
| `crates/swhy-core/src/{classify,model,track/symbol,query}.rs` | Четыре класса, признак concurrency и подсчёт пропущенных коммитов, версия истории 12 |
| `crates/swhy-core/src/git/ignore.rs`, `crates/swhy-cli/src/main.rs` | Проверка всех изменённых путей для команды ignore-revs |
| `fixtures/fx-canon.sh`, `crates/swhy-{core,cli}/tests/canon.rs` | Канонизация, классификация и фильтрация истории |
| `eval/e6.sh`, `eval/e6.py`, `eval/e6-format.py`, `eval/e6.tsv`, `crates/swhy-eval/src/bin/e6.rs` | Замеры на 200 парах из E1 и проверка двух форматтеров |

## [MR #8 · E7](MR-08-E7-line-origins.md)

| Файл | Изменение |
|---|---|
| `crates/swhy-core/src/{model,cache}.rs` | Цепочки версий строк и таблица line_origin |
| `crates/swhy-core/src/track/{symbol,lines,lhdiff}.rs`, `track/lines/statements.rs` | Переходы к родителям, сопоставление операторов и текста |
| `crates/swhy-core/src/query.rs` | Отбор событий для строк HEAD с учётом удалений при запросе всего символа |
| `fixtures/fx-lines.sh`, `crates/swhy-core/tests/lines.rs`, `crates/swhy-cli/tests/{history,symbol_history}.rs` | История до и после рефакторинга, пути ObjC, выбор строк в CLI и кеш |
| `eval/e7.sh`, `crates/swhy-eval/src/bin/swhy-e7.rs`, `eval/oracle/lines/` | Эталон 20 методов из E1 и сравнение с Git |

## [MR #9 · E8](MR-09-E8-commit-types.md)

| Файлы | Изменение |
|---|---|
| `Cargo.toml`, `Cargo.lock`, `crates/swhy-core/Cargo.toml` | Зависимости HTTP, регулярных выражений и тестового сервера |
| `crates/swhy-core/src/{model,classify,query,cache}.rs`, `git/ignore.rs` | Классификация коммита, повторное использование проверки форматирования, кеш и проекция в историю |
| `crates/swhy-core/src/tracker/{mod,github,jira}.rs`, новый `http.rs` | Настройки, GitHub, Jira, ограничение запросов и запуск локальной модели |
| `fixtures/fx-commit-types.sh`, `crates/swhy-core/tests/commit_types.rs`, `recordings/` | Новый сценарий истории, wiremock и проверка доверенного адреса |
| `crates/swhy-cli/tests/history.rs` и снимки reload и shallow | Проверка типа слияния, предупреждений и статистики кеша |
| `crates/swhy-eval/src/bin/swhy-e8.rs`, `eval/e8.sh`, `eval/e8.tsv`, `eval/results/E8-2026-12-18.json` | Новый замер, метки и результаты для 200 коммитов |
| `docs/TZ.md`, `docs/decisions.md`, `docs/progress.md`, `docs/work/E8-checklist.md`, `docs/work/reviews/E8.md` | Единый датасет, ADR, статус и независимая проверка |

## [MR #10 · E9](MR-10-E9-crosslang.md)

| Файлы | Изменение |
|---|---|
| `crates/swhy-core/src/track/crosslang.rs`, `crosslang/{candidates,generated,names,words}.rs` | Выбор метода ObjC, фильтрация, правила имён и словарь Swift |
| `track/{symbol,moves,modules}.rs`, `query.rs` | Возобновление истории, доступ к индексу, настройки и выдача |
| `fixtures/fx-objc.sh`, `crates/swhy-core/tests/crosslang.rs` | Сценарии A/B/C, окно, фильтрация и граница строк |
| `crates/swhy-eval/src/bin/swhy-e9.rs`, `eval/e9*`, `eval/results/E9-2026-12-19.json` | Пары файлов и методов, подбор на train и три режима на test |
| `THIRD_PARTY.md`, `docs/decisions.md`, `docs/progress.md`, `docs/work/E9-checklist.md`, `docs/work/reviews/E9.md` | Атрибуция исходников Swift, ADR-47/48, состояние и проверка |

## [MR #11 · E10](MR-11-E10-protect.md)

| Файлы | Изменение |
|---|---|
| `crates/swhy-core/src/{protect,model,query}.rs` | Анализ цепочек E7, причина, уверенность, диапазоны и записи истории |
| `crates/swhy-cli/src/main.rs`, `crates/swhy-{cli,core}/tests/protect.rs` | Команда `protected`, JSON, проверка четырёх ревизий и низкой уверенности |
| `fixtures/fx-protect.sh`, `fixtures/fx-protect-low.sh` | Добавленная проверка и более позднее изменение литерала |
| `eval/oracle/protect.jsonl`, `eval/e10.py`, `eval/results/E10-2026-12-19.json` | 100 предварительных меток агента и прогнозы по строкам |
| `docs/decisions.md`, `docs/progress.md`, `docs/work/E10-checklist.md`, `docs/work/reviews/E10.md` | ADR-49/50, состояние и проверка |

## [MR #12 · E11](MR-12-E11-chains.md)

| Файлы | Изменение |
|---|---|
| `crates/swhy-core/src/{chains,query,cache,track/lines}.rs` | Выбор источника регрессии, кеш SZZ и вывод связей по задаче |
| `crates/swhy-core/src/tracker/{mod,jira,github}.rs` | Дата создания, метки и направление связи |
| `crates/swhy-core/tests/chains.rs`, `fixtures/fx-chain*.sh`, `crates/swhy-cli/tests/history.rs` | Переезд, вставки, подтверждения, статистика кеша |
| `crates/swhy-eval/src/bin/swhy-e11.rs`, `eval/e11.py`, `eval/results/E11-2026-12-20.json` | Две выборки Signal-iOS, сравнение с git blame |
| `docs/decisions.md`, `docs/progress.md`, `docs/work/E11-checklist.md`, `docs/work/reviews/E11.md` | ADR-51/52, состояние и проверка |

## [MR #13 · E12](MR-13-E12-tests.md)

| Файлы | Изменение |
|---|---|
| `crates/swhy-core/src/tests/{mod,discover,history,coverage,guarding}.rs` | Обнаружение тестов, привязка по истории, покрытие и проверка откатом |
| `crates/swhy-core/src/{cache,query,tracker/github}.rs` | Хранение связей, ответ по строке и коммиты одного PR |
| `crates/swhy-cli/src/main.rs`, `crates/swhy-mcp/src/lib.rs` | Команда tests и порядок запуска для агента |
| `fixtures/fx-tests.sh`, `crates/swhy-cli/tests/related_tests.rs`, `crates/swhy-core/tests/test_links.rs` | Проверка SwiftPM, переезда и устаревания |
| `eval/e12.py` | Воспроизводимый замер на Signal-iOS |

## [MR #14 · E13](MR-14-E13-guard.md)

| Файлы | Изменение |
|---|---|
| `crates/swhy-core/src/guard.rs` | Сопоставление diff с историей защитных строк |
| `crates/swhy-cli/src/main.rs`, `crates/swhy-mcp/src/lib.rs` | Команда guard и инструмент check_change |
| `fixtures/fx-chain{,-more}.sh`, `crates/swhy-cli/tests/guard{,_replay}.rs` | Исправление до A, проверка индекса, кода выхода и хука |
| `eval/e13.py` | Повтор правок на истории первого родителя |

## [MR #15 · E14](MR-15-E14-response.md)

| Файлы | Изменение |
|---|---|
| `crates/swhy-core/src/response.rs`, `query.rs`, `query/diff.rs`, `schema.rs`, `guard.rs` | Бюджет, история символа, диффы и формат ответа |
| `crates/swhy-cli/src/main.rs`, `crates/swhy-mcp/src/lib.rs` | Выбор формата и четыре инструмента |
| `crates/swhy-cli/tests/{cli,formats}.rs`, `snapshots/`, `eval/e14.py` | Снимки, проверка stdio и повтор запросов |
| `.mcp.json`, `docs/mcp.md`, `docs/schema/swhy-1.schema.json` | Настройка клиентов и поле diff |

## [MR #16 · E15](MR-16-E15-tauri.md)

| Файлы | Изменение |
|---|---|
| `app/src-tauri/` | Команды Tauri, конфигурация сборки, тесты IPC, пример history |
| `app/ui/` | CodeMirror 6, таймлайн, прогресс тестов, проверка в Chrome |
| `crates/swhy-core/src/{query,tracker/mod,tests/guarding}.rs` | Данные для окна и запуск выбранного теста |
| `fixtures/fx-chain.sh`, `docs/screenshots/` | Вариант со SwiftPM и снимки интерфейса |
