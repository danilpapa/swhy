# File History

Индекс по файлам: в каком MR файл появился, как менялся и для чего нужен сейчас. Подробности каждого MR — по ссылке в таблице или в [README](README.md).

Удалён один файл — `docs/changelog.md` (разбит на файлы по MR). Технические файлы MR, этот индекс и шаблон перенесены из `docs/changelog/` в `docs/agenticLog/` в служебном merge `feature/human-changelog`; в `docs/changelog/` теперь человеческая версия. Отчёты проверки перенесены из `docs/reviews/` в `docs/work/reviews/` в [MR #3](MR-03-E2-parsing.md). В список не входят результаты замеров и данные эталона по одному: они перечислены группами.

## Сборка и процесс

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `Cargo.toml` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md) — `toml`; [MR #3](MR-03-E2-parsing.md) — `rust-version` 1.89 → 1.90, зависимости разбора и кеша | workspace, общие метаданные, закреплённые версии зависимостей |
| `Cargo.lock` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md), [MR #3](MR-03-E2-parsing.md) — вместе с зависимостями | точные версии зависимостей |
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
| `Cargo.toml` | [MR #1](MR-01-E0-workspace.md) | [MR #3](MR-03-E2-parsing.md) — `tree-sitter`, грамматики, `rusqlite`, `blake3`, `bincode`; `serde_json` из dev в обычные; dev `swhy-fixtures` | манифест ядра |
| `src/lib.rs` | [MR #1](MR-01-E0-workspace.md) | [MR #3](MR-03-E2-parsing.md) — `allow(clippy::single_range_in_vec_init)` на `parse` | объявление модулей, `VERSION` |
| `src/model.rs` | [MR #1](MR-01-E0-workspace.md) | [MR #3](MR-03-E2-parsing.md) — 11 новых вариантов `PathStep` и тест на них | модель данных из ТЗ |
| `src/parse/mod.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — реализация | `Parser`, `ParsedFile`, `ParsedSymbol`, `PARSER_VERSION` |
| `src/parse/swift.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — реализация | фронтенд tree-sitter-swift |
| `src/parse/objc.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — реализация | фронтенд tree-sitter-objc |
| `src/parse/objc_prepass.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — реализация | предобработка ObjC с сохранением смещений |
| `src/parse/symbols.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — реализация | ключи, хеши, якоря, суффиксы `#n` |
| `src/parse/canon.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — реализация до E6 (без пробелов и комментариев) | нормализация текста и blake3; в E6 станет канонической формой |
| `src/parse/skeleton.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — сбор элементов скелета | скелет метода для E9 |
| `src/parse/swiftsyntax.rs` | [MR #3](MR-03-E2-parsing.md) | — | вызов утилиты `swhy-swiftsyntax` |
| `src/cache.rs` | [MR #1](MR-01-E0-workspace.md) (заглушка) | [MR #3](MR-03-E2-parsing.md) — таблица `parse` | кеш в `<git-common-dir>/swhy/cache.sqlite` |
| `src/git/{mod,repo,walk,diff,blame}.rs` | [MR #1](MR-01-E0-workspace.md) (заглушки) | — | слой git, этап E3 |
| `src/track/{mod,symbol,moves,lines,lhdiff,crosslang}.rs` | [MR #1](MR-01-E0-workspace.md) (заглушки) | — | отслеживание, этапы E4, E5, E7, E9 |
| `src/tracker/{mod,jira,github}.rs` | [MR #1](MR-01-E0-workspace.md) (заглушки) | — | трекеры задач, этап E8 |
| `src/tests/{mod,discover,coverage,guarding,history}.rs` | [MR #1](MR-01-E0-workspace.md) (заглушки) | — | связь с тестами, этап E12 |
| `src/classify.rs`, `protect.rs`, `chains.rs`, `guard.rs`, `response.rs`, `query.rs` | [MR #1](MR-01-E0-workspace.md) (заглушки) | — | этапы E6, E10, E11, E13, E14, E3 |
| `tests/parse.rs` | [MR #3](MR-03-E2-parsing.md) | — | приёмочные тесты разбора и кеша |
| `tests/data/preview.swift`, `preview.swiftsyntax.json` | [MR #3](MR-03-E2-parsing.md) | — | записанный ответ утилиты SwiftSyntax |

## `crates/swhy-cli`, `crates/swhy-mcp`, `app/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `crates/swhy-cli/src/main.rs` | [MR #1](MR-01-E0-workspace.md) | — | бинарь `swhy`: `--version`, `mcp` |
| `crates/swhy-cli/tests/cli.rs` | [MR #1](MR-01-E0-workspace.md) | — | тесты бинаря и диалога MCP |
| `crates/swhy-mcp/src/lib.rs` | [MR #1](MR-01-E0-workspace.md) | — | MCP-сервер на `rmcp`, пустой список инструментов |
| `app/src-tauri/src/lib.rs` | [MR #1](MR-01-E0-workspace.md) (заготовка) | — | крейт `swhy-app`, только версия ядра; приложение — E15 |
| `app/ui/*` | [MR #1](MR-01-E0-workspace.md) (заготовка) | — | `package.json` с версиями, одна строка текста |

## `fixtures/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `fixtures/lib.sh` | [MR #1](MR-01-E0-workspace.md) | — | функции `fx_*` для скриптов fixture |
| `fixtures/src/lib.rs` | [MR #1](MR-01-E0-workspace.md) | — | `fixtures::build`, `build_fresh`, чтение репозитория |
| `fixtures/src/main.rs` | [MR #1](MR-01-E0-workspace.md) | — | бинарь `swhy-fixtures` (`list`, `build`) |
| `fixtures/tests/framework.rs` | [MR #1](MR-01-E0-workspace.md) | — | тесты фреймворка fixture |
| `fixtures/fx-smoke.sh` | [MR #1](MR-01-E0-workspace.md) | — | проверка функций `lib.sh` |
| `fixtures/fx-rename.sh` | [MR #1](MR-01-E0-workspace.md) | — | история под E4; в [MR #2](MR-02-E1-dataset.md) используется в тестах трассы |
| `fixtures/fx-measure.sh` | [MR #2](MR-02-E1-dataset.md) | — | известные ответы для замера E1 |
| `fixtures/fx-parse.sh` | [MR #3](MR-03-E2-parsing.md) | — | таблица ключей и подводные камни tree-sitter |

## `crates/swhy-eval` и `eval/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `crates/swhy-eval/Cargo.toml` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md) — `toml`; [MR #3](MR-03-E2-parsing.md) — `swhy-core`, `tree-sitter`, `tree-sitter-swift` | манифест |
| `crates/swhy-eval/src/lib.rs` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md) — 7 модулей, `E1_SEED`; [MR #3](MR-03-E2-parsing.md) — модуль `parsing` | `EvalResult`, запись результата, замер E0 |
| `crates/swhy-eval/src/main.rs` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md) — 6 команд E1; [MR #3](MR-03-E2-parsing.md) — `parse-stats` | бинарь `swhy-eval` |
| `crates/swhy-eval/src/gitx.rs` | [MR #2](MR-02-E1-dataset.md) | — | git только на чтение, пакетное чтение блобов |
| `crates/swhy-eval/src/repos.rs` | [MR #2](MR-02-E1-dataset.md) | — | разбор `eval/repos.toml` |
| `crates/swhy-eval/src/rng.rs` | [MR #2](MR-02-E1-dataset.md) | — | `SplitMix64`, детерминированные выборки |
| `crates/swhy-eval/src/scan.rs` | [MR #2](MR-02-E1-dataset.md) | — | лексический сканер методов (без tree-sitter) |
| `crates/swhy-eval/src/measure.rs` | [MR #2](MR-02-E1-dataset.md) | — | замер проблемы E1, пункты 1–4 |
| `crates/swhy-eval/src/trace.rs` | [MR #2](MR-02-E1-dataset.md) | — | кандидаты и трасса метода для эталона |
| `crates/swhy-eval/src/oracle.rs` | [MR #2](MR-02-E1-dataset.md) | — | отбор, сборка, проверка эталона, каппа Коэна |
| `crates/swhy-eval/src/parsing.rs` | [MR #3](MR-03-E2-parsing.md) | — | замер качества и скорости разбора |
| `crates/swhy-eval/tests/{measure,oracle,oracle_files}.rs` | [MR #2](MR-02-E1-dataset.md) | — | тесты замера, трассы и закоммиченного эталона |
| `eval/e0.sh` | [MR #1](MR-01-E0-workspace.md) | — | замер детерминизма fixture |
| `eval/repos.toml` | [MR #2](MR-02-E1-dataset.md) | — | Signal-iOS, закреплённый SHA |
| `eval/measure/run.sh`, `1-…4-*.sh` | [MR #2](MR-02-E1-dataset.md) | — | замер E1 целиком и по пунктам |
| `eval/oracle/{pool,select,sheet,build,check}.sh` | [MR #2](MR-02-E1-dataset.md) | — | конвейер эталона |
| `eval/oracle/labels/signal-ios.tsv` | [MR #2](MR-02-E1-dataset.md) | — | метки первого разметчика, источник эталона |
| `eval/oracle/methods/signal-ios-01…50.json` | [MR #2](MR-02-E1-dataset.md) | — | эталон истории 50 методов (собирается из меток) |
| `eval/oracle/rejected.tsv`, `eval/oracle/second/README.md` | [MR #2](MR-02-E1-dataset.md) | — | отклонённые методы; задание второму разметчику |
| `eval/e2.sh` | [MR #3](MR-03-E2-parsing.md) | — | замер разбора, собирает утилиту SwiftSyntax |
| `eval/results/E0-2026-11-14.json` | [MR #1](MR-01-E0-workspace.md) | — | результат E0 |
| `eval/results/E1-measure.json`, `E1-2026-11-16.json` | [MR #2](MR-02-E1-dataset.md) | — | результаты замера и проверки эталона |
| `eval/results/E2-2026-11-17.json` | [MR #3](MR-03-E2-parsing.md) | — | результат замера разбора |

## `tools/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `tools/swhy-swiftsyntax/Package.swift`, `Package.resolved` | [MR #3](MR-03-E2-parsing.md) | — | пакет SwiftPM, `swift-syntax` 602.0.0 |
| `tools/swhy-swiftsyntax/Sources/swhy-swiftsyntax/main.swift` | [MR #3](MR-03-E2-parsing.md) | — | запасной разборщик Swift: stdin → JSON символов |

## `docs/`

| Файл | MR появления | Последующие изменения | Текущее назначение |
|---|---|---|---|
| `docs/guide.md` | служебный merge `feature/project-guide` | — | путеводитель: структура, данные, скрипты, как проверить |
| `docs/TZ.md` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md) — сужение E1 до Signal-iOS; [MR #3](MR-03-E2-parsing.md) — уточнение шага 7 E2, `rust-version` 1.89 → 1.90 | техническое задание |
| `docs/decisions.md` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md) — ADR-8…13; [MR #3](MR-03-E2-parsing.md) — ADR-14…19 | решения вне ТЗ |
| `docs/progress.md` | [MR #1](MR-01-E0-workspace.md) | [MR #2](MR-02-E1-dataset.md), [MR #3](MR-03-E2-parsing.md) — запись этапа; [MR #3](MR-03-E2-parsing.md) — путь к отчётам | журнал этапов от исполнителя |
| `docs/oracle-guide.md` | [MR #1](MR-01-E0-workspace.md) (заготовка) | [MR #2](MR-02-E1-dataset.md) — правила разметки эталона | правила разметки эталонов |
| `docs/stages/E0.md` | [MR #1](MR-01-E0-workspace.md) (`3ffa9d0`) | [MR #3](MR-03-E2-parsing.md) — путь к отчёту | обзор этапа E0; дальше вместо таких обзоров — файлы MR в `docs/changelog/` и `docs/agenticLog/` |
| `docs/work/E<n>-checklist.md` | [MR #1](MR-01-E0-workspace.md), [MR #2](MR-02-E1-dataset.md), [MR #3](MR-03-E2-parsing.md) | — | рабочие чек-листы исполнителя |
| `docs/work/reviews/E0.md` | [MR #1](MR-01-E0-workspace.md) (`3ffa9d0`) как `docs/reviews/E0.md` | [MR #3](MR-03-E2-parsing.md) — перенесён в `docs/work/reviews/` | отчёт проверки E0 |
| `docs/work/reviews/E1.md` | [MR #2](MR-02-E1-dataset.md) как `docs/reviews/E1.md` | `715cfa3` — отметка о принятии; [MR #3](MR-03-E2-parsing.md) — перенесён | отчёт проверки E1 |
| `docs/work/reviews/E2.md` | [MR #3](MR-03-E2-parsing.md) как `docs/reviews/E2.md` | [MR #3](MR-03-E2-parsing.md) — перенесён, перезаписан раундом 2 | отчёт проверки E2 |
| `docs/agenticLog/README.md`, `MR-*.md`, `_template.md` | служебный merge `feature/changelog-per-merge` как `docs/changelog/…` | служебный merge `feature/human-changelog` — перенесены в `docs/agenticLog/`, добавлены ссылки на человеческую версию | технический журнал по MR: пути, функции, замеры, ADR |
| `docs/agenticLog/file-history.md` | [MR #3](MR-03-E2-parsing.md) (`bfc91ed`) как `docs/file-history.md` | `feature/changelog-per-merge` — в `docs/changelog/`; `feature/human-changelog` — в `docs/agenticLog/` | этот индекс |
| `docs/changelog/README.md`, `MR-*.md`, `_template.md` | служебный merge `feature/human-changelog` (новые) | — | человеческая версия: какое требование ТЗ закрыто и как это работает, без путей |
| `docs/changelog.md` | [MR #3](MR-03-E2-parsing.md) (`bfc91ed`) | **удалён** в служебном merge `feature/changelog-per-merge`: разбит на файлы `docs/changelog/MR-*.md` | — |
