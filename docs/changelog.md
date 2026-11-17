# Project Changelog

История реализации `swhy` по Merge Request. Каждая секция описывает, что MR добавил, изменил и удалил относительно состояния `main` до него, и как работает добавленное. Требования этапов — в `docs/TZ.md`, решения вне ТЗ — в `docs/decisions.md` (ADR), отчёты проверки — в `docs/work/reviews/E<n>.md`.

Номер MR совпадает с номером pull request на GitHub. Номера строк в секции MR указаны по состоянию сразу после этого MR.

## Общая история

| MR | Этап | Основная цель | Основные изменения | Статус |
|---|---|---|---|---|
| MR #1 | E0 | Каркас проекта | workspace из 6 пакетов `swhy-*`, модель данных, `swhy --version` и `swhy mcp`, фреймворк fixture-репозиториев, CI, замер детерминизма | влит: `feee606` (PR #1), `3ffa9d0` |
| MR #2 | E1 | Датасет, замер проблемы, эталон | Signal-iOS как единственный датасет, замер шума `git blame` и обрывов `git log -L`, инструменты эталона истории методов, 50 размеченных методов | влит: `683a752` (PR #2), `715cfa3` |
| MR #3 | E2 | Разбор кода и ключи символов | разбор Swift и ObjC в символы на tree-sitter, запасной разборщик на SwiftSyntax, хеши, якоря операторов, скелет, кеш разбора в SQLite, замер качества разбора; changelog | влит: merge ветки `feature/swift-objc-parsing` |

```mermaid
gitGraph
    commit id: "2d9e44e initial"
    branch dev
    commit id: "E0: 11 коммитов"
    checkout main
    merge dev id: "feee606 PR #1"
    branch feature/setting-up-workspace
    commit id: "E0: обзор, отчёт, ветки"
    checkout main
    merge feature/setting-up-workspace id: "3ffa9d0"
    branch feature/setting-up-dataset
    commit id: "E1: 15 коммитов"
    checkout main
    merge feature/setting-up-dataset id: "683a752 PR #2"
    commit id: "715cfa3 E1 принят"
    branch feature/swift-objc-parsing
    commit id: "E2: 18 коммитов"
    checkout main
    merge feature/swift-objc-parsing id: "MR #3"
```

## MR #1 — E0. Каркас проекта

| | |
|---|---|
| Merge-коммиты | `feee606` «Merge pull request #1 from danilpapa/dev» (родители `2d9e44e`, `5a0a802`); `3ffa9d0` «Merge branch 'feature/setting-up-workspace'» (родители `feee606`, `9c5f829`) |
| Коммиты | `a84ab8f..5a0a802` (11 коммитов `E0:`), затем `4ed2ad8`, `9c5f829` |
| Период | 2026-11-14 (PR #1), 2026-11-15 (доработка `3ffa9d0`) |
| Объём | `2d9e44e..feee606`: 76 файлов, +5741; `feee606..3ffa9d0`: 4 файла, +228 / −6 |

### Контекст и цель

До MR в репозитории был один коммит `2d9e44e` с `.gitignore`. MR создаёт основу, на которой строятся следующие этапы: структуру workspace из ТЗ, модель данных, бинарь с двумя командами, тестовые git-репозитории с постоянными SHA, CI и место для замеров. Анализа истории кода в MR нет.

MR состоит из двух вливаний. PR #1 — весь код этапа. `3ffa9d0` — обзор этапа `docs/stages/E0.md`, отчёт проверки и правило веток `feature/<описание>` для агентов.

### Добавлено

**Workspace и сборка**
- `Cargo.toml` — workspace из шести пакетов: `crates/swhy-core`, `crates/swhy-cli`, `crates/swhy-mcp`, `crates/swhy-eval`, `fixtures`, `app/src-tauri`. Общие `version = "0.1.0"`, `edition = "2024"`, `rust-version = "1.89"`, лицензия `MIT OR Apache-2.0`, `unsafe_code = "forbid"`. Зависимости закреплены через `=`: `clap` 4.6.7, `rmcp` 3.9.0, `serde` 1.0.229, `serde_json` 1.0.154, а также `tokio` 1.
- `rust-toolchain.toml` — Rust 1.94.1 с `rustfmt` и `clippy`.
- `.github/workflows/ci.yml` — на каждый push и pull request, `macos-latest`: `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`.
- `LICENSE-MIT`, `LICENSE-APACHE`, `THIRD_PARTY.md` (уведомление для списков слов из компилятора Swift, которые понадобятся позже).

**`swhy-core`**
- `src/model.rs` — типы из раздела ТЗ «Термины и модель данных»: `Lang` (:22), `SymbolKey` (:42), `SymbolKind` (:92), `SymbolSnapshot` (:140), `PathStep` (:160, варианты `Body`, `Stmt`, `IfThen`), `Anchor` (:169), `EventKind` (:180), `CommitType` (:195), `Event` (:208), `Task` (:223), `RegressionLink` (:233), `TestStrength` (:249), `TestLink` (:266), `ProtectedLine` (:281). Типы, которые ТЗ называет без определения, — `CommitId` (:59), `TaskKey` (:76), `Confidence` (:106), `ControlShape` (:114), `Skeleton` (:123), `TestFramework` (:257) — описаны в ADR-3. Все типы `Serialize + Deserialize + Eq + Hash`, перечисления пишутся в JSON в `snake_case`.
- Заглушки по одной строке с номером будущего этапа: `parse/{mod,swift,objc,objc_prepass,symbols,canon,skeleton}.rs`, `git/{mod,repo,walk,diff,blame}.rs`, `track/{mod,symbol,moves,lines,lhdiff,crosslang}.rs`, `tracker/{mod,jira,github}.rs`, `tests/{mod,discover,coverage,guarding,history}.rs`, `classify.rs`, `protect.rs`, `chains.rs`, `guard.rs`, `response.rs`, `cache.rs`, `query.rs`. Они нужны только для того, чтобы структура каталогов совпадала с ТЗ.

**`swhy-cli`** — бинарь `swhy` на `clap` (`src/main.rs`): `--version` печатает `swhy 0.1.0`, подкоманда `mcp` запускает сервер, ошибка сервера даёт код выхода 3 (`EXIT_ERROR`, :11).

**`swhy-mcp`** — MCP-сервер на `rmcp` поверх stdio (`src/lib.rs`): `SwhyServer` с переопределённым `get_info` (:24), чтобы сервер представлялся как `swhy`, а не `rmcp`. Инструментов нет, на `tools/list` приходит `{"tools": []}`. `run_stdio` (:42) создаёт tokio-runtime и вызывает `serve_stdio` (:34).

**`fixtures/` — тестовые git-репозитории**
- `lib.sh` — функции для скриптов fixture: `fx_init` (:71), `fx_write` (:91), `fx_commit` (:102), а также `fx_mv`, `fx_rm`, `fx_branch`, `fx_checkout`, `fx_merge` (ADR-1).
- `fx-smoke.sh` (6 коммитов, задействует каждую функцию `lib.sh`) и `fx-rename.sh` (7 коммитов под будущие тесты E4: переименование, смена меток, вынос в extension, перегрузки, merge).
- `src/lib.rs` — Rust-хелпер (пакет `swhy-fixtures`, библиотека `fixtures`): `build` (:121), `build_fresh` (:217), `names` (:75), `root` (:63), функции чтения `head_sha` (:281), `commit_shas` (:286), `refs` (:296), `git` (:250).
- `src/main.rs` — бинарь `swhy-fixtures` с командами `list` и `build`.

**`swhy-eval` и `eval/`**
- `crates/swhy-eval` — бинарь `swhy-eval` с одной командой `fixture-determinism`. Библиотека: `fixture_determinism` (:104), `result_for_workspace` (:40), `write_result` (:56), тип результата `EvalResult` с полями `head_sha`, `worktree_dirty`, `command`, `params`, `metrics`.
- `eval/e0.sh` и результат `eval/results/E0-2026-11-14.json`.

**`app/`** — заготовка приложения E15: крейт `swhy-app` (`app/src-tauri`) зависит от `swhy-core` и возвращает его версию; зависимости `tauri` нет (ADR-4). `app/ui` — `package.json` с закреплёнными версиями CodeMirror, Vite, TypeScript и `src/main.ts` с одной строкой текста.

**Документы и процесс**
- `docs/TZ.md`, `.claude/agents/swhy-implementer.md`, `.claude/agents/swhy-verifier.md`, `skills/swhy-observer/SKILL.md` — добавлены в git без изменений содержимого (ADR-7).
- `docs/progress.md`, `docs/decisions.md` (ADR-1…ADR-7), `docs/oracle-guide.md` (заготовка), `docs/work/E0-checklist.md`.
- В `3ffa9d0`: `docs/stages/E0.md` — обзор этапа; отчёт проверки E0 (сейчас `docs/work/reviews/E0.md`).

### Изменено

- `.gitignore`: кроме `.DS_Store` теперь исключает `/target/`, `/data/repos/` (клоны датасета E1), `node_modules/`, `/app/ui/dist/`.
- `skills/swhy-observer/SKILL.md` и `.claude/agents/swhy-implementer.md` (в `9c5f829`): раньше работа шла в любой ветке — фактически в `dev`. Стало: у каждого этапа своя ветка `feature/<описание>` от `main`; наблюдатель коммитит отчёт проверки после каждого раунда и вливает ветку в `main` после принятия; исполнитель коммитит только в текущую ветку и веток не создаёт.

### Удалено

Ничего.

### Реализация

**Детерминированные fixture-репозитории.** SHA коммита зависит от автора, почты, дат и содержимого; `lib.sh` фиксирует всё, кроме содержимого:
- автор и коммиттер — `Fixture Author <fixture@swhy.test>`;
- дата коммита — второй аргумент `fx_commit`, идёт в `GIT_AUTHOR_DATE` и `GIT_COMMITTER_DATE`; дата без явного смещения отклоняется;
- глобальный и системный конфиг git заменены на `/dev/null`, `TZ=UTC`, `LC_ALL=C`, подпись коммитов выключена.

**`fixtures::build(name)` — одна сборка за прогон тестов.**

```mermaid
flowchart TD
    A["fixtures::build(name)"] --> B{"путь уже есть в памяти процесса?"}
    B -- да --> R["PathBuf target/fixtures/name"]
    B -- нет --> C["build_shared: блокировка target/fixtures/name.lock"]
    C --> D{"штамп name.stamp совпал:<br/>run id + хеш lib.sh и fx-name.sh"}
    D -- да --> R
    D -- нет --> E["удалить каталог, запустить fx-name.sh,<br/>записать штамп"]
    E --> R
```

Идентификатор прогона — PID родителя, то есть `cargo test`, или переменная `SWHY_FIXTURES_RUN_ID` (ADR-2). Тест не должен менять общий репозиторий; для личной копии есть `build_fresh`.

**`swhy mcp`.** `main` (`swhy-cli/src/main.rs:31`) → `swhy_mcp::run_stdio` → `SwhyServer.serve(stdio())`. В stdout идёт только JSON-RPC, в крейте нет ни одного `println!`.

**Замер E0.** `eval/e0.sh` → `swhy-eval fixture-determinism --builds 2` → `fixture_determinism`: каждый fixture собирается дважды с нуля в `target/fixtures/.eval/`, сравниваются HEAD, SHA всех коммитов и refs → `write_result` пишет JSON без времени генерации. Результат: 2 из 2 fixture идентичны.

### Ключевые файлы

| Путь | Назначение | Что сделано в MR |
|---|---|---|
| `Cargo.toml` | workspace и закреплённые версии | создан |
| `crates/swhy-core/src/model.rs` | модель данных | создан, рабочий код |
| `crates/swhy-core/src/{parse,git,track,tracker,tests}/`, `classify.rs` … `query.rs` | модули ядра | созданы как заглушки |
| `crates/swhy-cli/src/main.rs` | бинарь `swhy` | создан: `--version`, `mcp` |
| `crates/swhy-mcp/src/lib.rs` | MCP-сервер | создан, без инструментов |
| `fixtures/lib.sh`, `fixtures/src/lib.rs` | тестовые репозитории | созданы |
| `crates/swhy-eval/src/lib.rs`, `eval/e0.sh` | замеры | созданы: детерминизм fixture |
| `.github/workflows/ci.yml` | CI | создан |
| `skills/swhy-observer/SKILL.md` | процесс этапа | добавлен в git, затем правило веток |

### Тесты

33 теста, все в этом MR:

| Набор | Тестов | Что проверяет |
|---|---|---|
| `fixtures/tests/framework.rs` | 15 | одинаковые SHA при повторной сборке, закреплённые SHA `fx-rename` (`917c1cb2…`) и `fx-smoke` (`bad3f5ed…`), независимость от окружения машины, одна сборка за прогон (потоки и процессы), отказ на неверных датах и путях |
| `crates/swhy-core/src/model.rs` | 8 | сериализация в JSON и обратно, `Eq + Hash` у каждого типа |
| `crates/swhy-cli/tests/cli.rs` | 6 | точный вывод `--version`, справка, неизвестная команда, `swhy mcp` по протоколам 2025-11-25 и 2026-07-28, вызов несуществующего инструмента |
| `crates/swhy-eval/src/lib.rs` | 2 | состав полей файла результата |
| `app/src-tauri/src/lib.rs` | 1 | приложение собрано на `swhy-core` |
| doc-тест `fixtures` | 1 | пример из документации |

Проверка этапа (`docs/work/reviews/E0.md`) кроме кода MR сверяла окружение (macOS 26.7, Xcode 26.0, git 2.46.1) и отсутствие сети в тестах — это проверки, а не изменения MR. Пункт «CI зелёный» проверяющий подтвердить не смог: на машине нет `gh`. Этап принят решением пользователя после зелёного прогона GitHub Actions.

## MR #2 — E1. Датасет, замер проблемы и эталон

| | |
|---|---|
| Merge-коммит | `683a752` «Merge pull request #2 from danilpapa/feature/setting-up-dataset» (родители `3ffa9d0`, `8e9a410`); затем `715cfa3` прямо в `main` — отметка о принятии в отчёте проверки |
| Коммиты | `ac4c601..8e9a410` (15 коммитов) |
| Период | 2026-11-15 — 2026-11-16, влит 2026-11-17 |
| Объём | `3ffa9d0..683a752`: 88 файлов, +14266 / −16 (из них 50 JSON-файлов эталона) |

### Контекст и цель

Этап «до появления инструмента»: показать на реальном репозитории, что отвечает стоковый git (шум `blame`, обрывы `log -L`), и подготовить эталон истории методов, по которому позже оцениваются алгоритмы. По решению пользователя датасет сужен с 7 репозиториев до одного — Signal-iOS (`ac4c601`). Весь код этапа живёт в `swhy-eval`; ядро `swhy-core` не менялось.

### Добавлено

**Датасет**
- `eval/repos.toml` — один репозиторий: Signal-iOS, `sha = "a690a26d2cfe1bc15f99d73d2ef2054d41ba5e45"`, клон в `data/repos/Signal-iOS` (в git не входит).
- `crates/swhy-eval/src/repos.rs` — разбор `repos.toml`: `Repo` (:12), `Repo::find` (:56), `Repo::open` (:74), `Repo::measured` (:93).

**Инфраструктура `swhy-eval`**
- `src/gitx.rs` — доступ к git только на чтение через командную строку: `Git` (:47), `Git::open` (:57), `bytes`/`text` (:121, :140), пакетное чтение блобов `blobs` (:162), параллельный `par_map` (:232). Конфигурация git машины отключена, `GIT_OPTIONAL_LOCKS=0`. `SWIFT_XFUNCNAME` (:21) — правило поиска Swift-метода для `git log -L` (ADR-9).
- `src/rng.rs` — детерминированные выборки: `SplitMix64` (:6), `sample` (:37). Зерно — `E1_SEED = 20_261_115` (`lib.rs`).
- `src/scan.rs` — лексический сканер методов Swift и ObjC: `methods` (:83), `Method::key` (:57), `mask_comments` (:97). Комментарии и строки заменяются пробелами, объявления ищутся по `func` и по `-`/`+`, тело — по парным скобкам. Сканер сознательно не использует tree-sitter: эталон не должен строиться кодом, который по нему потом оценивается (ADR-10).

**Замер проблемы** — `src/measure.rs`, четыре пункта ТЗ:
1. `repo_stats` (:155) — коммиты, годы, файлы Swift и ObjC, коммиты больше 1000 файлов.
2. `blame_noise` (:327) — 500 случайных строк Swift; для каждой коммит из `git blame -w` и `git blame -w -M -C -C`; доля технических коммитов (только пробелы — `is_whitespace_only` (:303), или больше 200 файлов).
3. `history_ends` (:670) и `BreakFinder` (:551) — 200 случайных методов; история `git log -L :<func>:<file>` (`log_funcname`, :487) заканчивается на добавлении файла; обрыв — если тем же коммитом удалён файл с методом того же имени; итог в `history_breaks` (:684).
4. `bugfix_share` (:735) — доля коммитов с ключевыми словами из `BUGFIX_KEYWORDS` (:22).

`measure` (:821) собирает всё вместе. Скрипты: `eval/measure/run.sh` (все пункты в файл) и `1-repo-stats.sh` … `4-bugfix-share.sh` (один пункт в stdout).

**Эталон истории методов**
- `src/trace.rs` — сбор кандидатов: `Tracer::trace` (:563) объединяет `git log --follow`, `git log -L` и merge-коммиты; для каждого коммита сканер извлекает текст метода до и после. Коммиты без изменения текста и пути отбрасываются, остальное — шаги `Step` (:70) с подсказкой `Hint` (:58). Если метода до коммита нет, трасса предлагает источник (переименованный метод, метод удалённого файла, ObjC-метод) и продолжает там. `module_of` (:238) — модуль как каталог верхнего уровня. `sheet` (:822) печатает лист проверки для разметчика.
- `src/oracle.rs` — отбор, сборка, проверка: `pool` (:645), `screen` (:721), `select` (:808) с квотами `QUOTA_OBJC = 12`, `QUOTA_MODULE = 12`, `QUOTA_GENERAL = 26`; `parse_labels` (:137), `trace_block` (:191), `build_method` (:202); `check` (:508), `second_annotator` (:427), `cohen_kappa` (:370). Классы — `CLASSES` (:30), схема файла — `swhy-oracle-method/1`.
- Скрипты `eval/oracle/`: `pool.sh`, `select.sh`, `sheet.sh`, `build.sh`, `check.sh`.
- Данные: `eval/oracle/labels/signal-ios.tsv` (метки первого разметчика), `eval/oracle/methods/signal-ios-01.json` … `-50.json`, `eval/oracle/rejected.tsv` (один отклонённый метод), `eval/oracle/second/README.md` (15 методов для второго разметчика).

**Команды `swhy-eval`** (`src/main.rs`): `measure`, `oracle-pool`, `oracle-select`, `oracle-sheet`, `oracle-build`, `oracle-check`.

**Зависимости:** `toml = "=1.2.1"` (ADR-13).

**Результаты:** `eval/results/E1-measure.json` (замер), `eval/results/E1-2026-11-16.json` (проверка эталона).

**Fixture:** `fixtures/fx-measure.sh` — 10 коммитов с известными ответами для всех четырёх пунктов замера: пробельный коммит, массовый коммит, переписывание ObjC → Swift, переезд с переписыванием.

### Изменено

| Файл | До MR | После MR |
|---|---|---|
| `crates/swhy-eval/src/main.rs` | одна команда `fixture-determinism` | ещё 6 команд E1; ошибки выводятся через `fail` с кодом 3 |
| `crates/swhy-eval/src/lib.rs` | только `EvalResult` и замер E0 | модули `gitx`, `measure`, `oracle`, `repos`, `rng`, `scan`, `trace`, константа `E1_SEED` |
| `Cargo.toml`, `crates/swhy-eval/Cargo.toml` | — | зависимость `toml` |
| `docs/TZ.md` | E1 — на 7 репозиториях | в начале E1 пометка о сужении до Signal-iOS, критерий «для Signal-iOS» (`ac4c601`) |
| `docs/oracle-guide.md` | заготовка с заголовками | правила разметки: состав, отбор, разбиение, кандидаты, ручная проверка, классы, формат файлов, второй разметчик |
| `docs/decisions.md` | ADR-1…7 | ADR-8…13 |

### Удалено

Ничего. 16 удалённых строк — заменённые места в `docs/TZ.md`, `docs/oracle-guide.md` и `crates/swhy-eval/src/main.rs`.

### Реализация

**Замер проблемы.**

```mermaid
flowchart LR
    S["eval/measure/run.sh"] --> C["swhy-eval measure --repo Signal-iOS"]
    C --> R["Repo::find → Repo::open → Git"]
    R --> M["measure::measure"]
    M --> H["commits: история от закреплённого SHA"]
    M --> SRC["swift_sources → swift_method_refs (scan)"]
    H --> I1["repo_stats"]
    H --> I2["blame_noise"]
    SRC --> I2
    SRC --> I3["history_ends / BreakFinder → history_breaks"]
    H --> I4["bugfix_share"]
    I1 & I2 & I3 & I4 --> W["result_for_workspace → write_result<br/>eval/results/E1-measure.json"]
```

Все цифры считаются на SHA из `eval/repos.toml`, а не на том, что выгружено в клоне. Выборки строк и методов идут через `SplitMix64` с записанным зерном, поэтому повторный запуск даёт тот же файл. Blame запускается по файлу целиком, не `-L n,n` (ADR-9).

Результат на Signal-iOS: 41 004 коммита за 2014–2026; 2720 Swift-файлов и 75 ObjC; доля технических строк 0,074 в обоих режимах blame; обрывы истории на переезде — 12 из 200 методов (0,06); доля багфиксов по ключевым словам — 0,1328.

**Эталон.**

```mermaid
flowchart TD
    P["pool.sh → oracle::pool<br/>случайные методы → target/eval/E1/pool.json"] --> SE["select.sh → screen + select<br/>трасса каждого метода, квоты слоёв"]
    SE --> SK["skeleton.tsv + sheets/id.txt<br/>листы проверки для разметчика"]
    SK --> L["разметчик → eval/oracle/labels/signal-ios.tsv"]
    L --> B["build.sh → parse_labels → trace_block (Tracer::trace)<br/>→ build_method → eval/oracle/methods/*.json"]
    B --> CH["check.sh → check: 50 методов, 25/25,<br/>≥ 3 изменяющих коммита, квоты, каппа"]
    CH --> RES["eval/results/E1-date.json"]
```

`oracle-build` заново строит трассу каждого метода и требует метку для каждого её шага, поэтому JSON-файлы нельзя рассинхронизировать с историей. Поле `annotator` фиксирует разметчика; сейчас это `agent:claude-fable-5-2` (ADR-12).

Что уже работает: 50 методов (25 `train` / 25 `test`), из них 19 с переездом между модулями и 12 с ObjC-происхождением. Чего нет: разметки второго разметчика, каппы Коэна (`check.sh` завершается с кодом 1) и построчного эталона (по ТЗ — неделя 10).

### Технические решения

- ADR-8 — замер пишется в `E1-measure.json`, проверка эталона — в `E1-<дата>.json`.
- ADR-9 — доопределения замера: своё `diff.swift.xfuncname`, blame по файлу целиком, база доли багфиксов — коммиты без merge.
- ADR-10 — лексический сканер в `swhy-eval` вместо tree-sitter.
- ADR-11 — устройство эталона: модуль — каталог верхнего уровня, дополнительные классы `Introduced`, `MoveOnly`, `NotChanging`, границы классов по определениям E6.
- ADR-12 — первый разметчик — агент, второй должен быть независимым.
- ADR-13 — зависимость `toml`.

### Ключевые файлы

| Путь | Назначение | Что сделано в MR |
|---|---|---|
| `eval/repos.toml` | закреплённый датасет | создан |
| `crates/swhy-eval/src/measure.rs` | замер проблемы | создан |
| `crates/swhy-eval/src/trace.rs` | кандидаты для эталона | создан |
| `crates/swhy-eval/src/oracle.rs` | отбор, сборка, проверка эталона, каппа | создан |
| `crates/swhy-eval/src/scan.rs` | лексический поиск методов | создан |
| `crates/swhy-eval/src/gitx.rs` | git только на чтение | создан |
| `crates/swhy-eval/src/main.rs` | команды `swhy-eval` | изменён: +6 команд |
| `eval/measure/*.sh`, `eval/oracle/*.sh` | запуск одной командой | созданы |
| `eval/oracle/methods/*.json` | эталон, 50 методов | созданы |
| `docs/oracle-guide.md` | правила разметки | наполнен |

### Тесты

Всего в workspace 73 теста (+40 к MR #1).

| Набор | Тестов | Что проверяет |
|---|---|---|
| `crates/swhy-eval/tests/measure.rs` | 11 | все четыре пункта замера на `fx-measure` с конкретными числами; стоковый `git log -L` не находит Swift-метод с отступом; детерминизм и параметры результата |
| `crates/swhy-eval/tests/oracle.rs` | 7 | трасса через переезд, который git не видит, через ObjC-метод, через вынос в extension на `fx-rename`; сборка файла из трассы и меток; каждая точка трассы требует ровно одну метку; каппа и нарушения в `check` |
| `crates/swhy-eval/tests/oracle_files.rs` | 5 | закоммиченный эталон: 50 методов на закреплённой ревизии, 25/25, не меньше 3 изменяющих коммитов, квоты переездов и ObjC |
| unit-тесты `oracle.rs`, `scan.rs`, `rng.rs`, `repos.rs` | 17 | каппа на таблицах 2×2 и 3×3, сканер, генератор, разбор `repos.toml` |

## MR #3 — E2. Разбор кода и ключи символов

| | |
|---|---|
| Ветка | `feature/swift-objc-parsing` от `715cfa3`, влита в `main` через `git merge --no-ff` |
| Коммиты | 18 коммитов от `597534f`: 12 коммитов кода этапа (`9f91597..8817a88`), правка ТЗ (`597534f`, `c62a689`), changelog и процесс (`bfc91ed`), отчёты проверки и запись changelog |
| Период | 2026-11-17 |
| Объём | код этапа `597534f..8817a88`: 31 файл, +6783 / −11; весь MR — 41 файл |
| Проверка | раунд 1 — отклонён по одному пункту: `rust-version = "1.90"` при `"1.89"` в ТЗ; пользователь поправил ТЗ (`c62a689`); раунд 2 — принят, 31 пункт из 31 (`docs/work/reviews/E2.md`) |

### Контекст и цель

Первый этап, который наполняет ядро `swhy-core`. Файл Swift или ObjC превращается в список символов с ключами из ТЗ («Формат ключа символа»), строками, хешами сигнатуры и тела, якорями операторов и скелетом для E9. Результат разбора кешируется по OID блоба. Следующие этапы — история строк (E3), отслеживание символа (E4) — строятся на этом разборе.

### Добавлено

**Разбор** (`crates/swhy-core/src/parse/`)
- `mod.rs` — точка входа: `Parser` (:162) с `new` (:181), `with_fallback` (:200), `from_env` (:208), `parse` (:227); `parse_source` (:291); `lang_for_path` (:34); `PARSER_VERSION = 1` (:29). Результат — `ParsedFile` (:91): путь, язык, `Frontend` (:46, `TreeSitter` или `SwiftSyntax`), признаки ошибок, `symbols`, `warnings`. Символ — `ParsedSymbol` (:61): `SymbolSnapshot` из модели плюс `base_key`, `decl_only`, `in_extension`, `conditional` (ветки `#if`), `degraded`, нормализованные тексты, `anchors`. Промежуточный формат обоих фронтендов — `RawSymbol` (:140), `RawStatement` (:119), `RawParam` (:129).
- `swift.rs` — фронтенд tree-sitter-swift: `parse` (:68), `declaration` (:220) различает class/struct/enum/extension/actor по `declaration_kind`; `members` (:93), `extended_type` (:162) приписывает члены extension расширяемому типу; `properties` (:363); `Directives` (:43) отслеживает `#if`; `body_statements` (:422), `block` (:553), `sub_blocks` (:602) строят пути операторов.
- `objc_prepass.rs` — предобработка ObjC с сохранением смещений: `prepass` (:109) заменяет пробелами макросы `BLANKED_MACROS` (:12) и `__attribute__((…))`, переписывает `typedef NS_ENUM/NS_OPTIONS/NS_CLOSED_ENUM(T, Name)` в `enum Name : T`.
- `objc.rs` — фронтенд tree-sitter-objc: `parse` (:43), `@interface`/`@implementation`/категории (`is_category`, :116), `selector` (:232), `method` (:273, знак `-`/`+`), `property` (:324), C-функции (`function`, :354).
- `symbols.rs` — общий для фронтендов шаг: `build` (:43) строит ключ `base_key` (:18), хеши, якоря и скелет из байтовых диапазонов; `disambiguate` (:106) нумерует однофамильцев `#2`, `#3` в порядке «путь, затем смещение», отдельно для объявлений и определений.
- `canon.rs` — нормализация «текст без пробелов и комментариев» до E6: лексер `tokens` (:160), `normalize` (:298), `hash` (:312, blake3).
- `skeleton.rs` — скелет метода для E9: `build` (:367), `split_words` (:200); собирается из токенов тела.
- `swiftsyntax.rs` — запасной разборщик: `run` (:149) запускает утилиту, `convert` (:100) проверяет JSON и диапазоны, `discover` (:32) ищет утилиту по `SWHY_SWIFTSYNTAX` или рядом с исполняемым файлом.

**Кеш** — `crates/swhy-core/src/cache.rs`: таблица `parse` в `<git-common-dir>/swhy/cache.sqlite` (`cache_path`, :56), `Cache` (:61) с `get_parse` (:100) и `put_parse` (:123), функция `parse_blob` (:158) возвращает `(ParsedFile, Lookup::Hit | Lookup::Miss)`.

**Утилита SwiftSyntax** — `tools/swhy-swiftsyntax/`: пакет SwiftPM, `swift-syntax` 602.0.0 (`exact`), `Sources/swhy-swiftsyntax/main.swift` (423 строки). Читает исходник из stdin и пишет в stdout JSON объявлений и операторов в той же форме, что `RawSymbol`. Обход повторяет `parse/swift.rs`.

**Замер** — `crates/swhy-eval/src/parsing.rs`: `measure` (:247), пороги `MIN_SHARE_WITHOUT_ERROR = 0.98` (:22), `MAX_MEDIAN_MS = 20.0` (:23). Команда `swhy-eval parse-stats`, скрипт `eval/e2.sh`, результат `eval/results/E2-2026-11-17.json`.

**Зависимости:** `tree-sitter` 0.27.2, `tree-sitter-swift` 0.7.4, `tree-sitter-objc` 3.0.2, `rusqlite` 0.41.1 (`bundled`), `blake3` 1.8.7, `bincode` 2.0.1.

**Тестовые данные:** `fixtures/fx-parse.sh` (2 коммита: все примеры таблицы ключей и подводные камни tree-sitter), `crates/swhy-core/tests/data/preview.swift` и `preview.swiftsyntax.json` (записанный ответ утилиты).

### Изменено

| Файл | До MR | После MR |
|---|---|---|
| `crates/swhy-core/src/parse/{mod,swift,objc,objc_prepass,symbols,canon,skeleton}.rs` | заглушки по одной строке (MR #1) | реализация разбора, около 3100 строк |
| `crates/swhy-core/src/cache.rs` | заглушка | кеш разбора в SQLite |
| `crates/swhy-core/src/model.rs` | `PathStep`: `Body`, `Stmt`, `IfThen` | ещё 11 вариантов: `IfElse`, `GuardElse`, `LoopBody`, `Case(u32)`, `DoBody`, `Catch(u32)`, `Finally`, `DeferBody`, `Closure(u32)`, `Accessor(u32)`, `Nested` — пути операторов во всех составных конструкциях Swift и ObjC (ADR-16) |
| `crates/swhy-core/src/lib.rs` | — | `#[allow(clippy::single_range_in_vec_init)]` на модуле `parse` |
| `crates/swhy-core/Cargo.toml` | зависимость только `serde`; `serde_json` — dev | зависимости разбора и кеша; `serde_json` стал обычной зависимостью (JSON утилиты); dev-зависимость `swhy-fixtures` |
| `Cargo.toml` | `rust-version = "1.89"` | `"1.90"`: этого требует `tree-sitter` 0.27.2 (ADR-14); новые зависимости |
| `docs/TZ.md` (структура и зависимости) | `rust-version = "1.89"`, у `rusqlite` — «из-за него MSRV 1.89» | `"1.90"`, у `tree-sitter` — «из-за него MSRV 1.90» (`c62a689`, решение пользователя): ТЗ требовало обе версии одновременно |
| `crates/swhy-eval/{Cargo.toml,src/lib.rs,src/main.rs}` | замеры E0 и E1 | модуль `parsing`, команда `parse-stats`; `swhy-eval` впервые зависит от `swhy-core` |
| `.gitignore` | — | `/tools/swhy-swiftsyntax/.build/` |
| `docs/TZ.md` | шаг 7 E2 — «все репозитории E1» | уточнено: после сужения это Signal-iOS (`597534f`) |
| `docs/decisions.md` | ADR-1…13 | ADR-14…19 |
| `docs/reviews/E0.md`, `E1.md`, `E2.md` | отчёты проверки в `docs/reviews/` | перенесены в `docs/work/reviews/` (`bfc91ed`): это рабочие файлы цикла исполнитель ↔ проверяющий, историю для людей ведёт `docs/changelog.md` |
| `skills/swhy-observer/SKILL.md` | после принятия — merge | после принятия — обновление `docs/changelog.md` и `docs/file-history.md`, затем merge; раздел «Решения пользователя»: правка ТЗ при противоречии и этап, принятый пользователем (`bfc91ed`) |
| `.claude/agents/swhy-implementer.md`, `swhy-verifier.md` | путь `docs/reviews/` | путь `docs/work/reviews/`; проверяющему запрещено использовать changelog как доказательство (`bfc91ed`) |

Добавлены также `docs/changelog.md` и `docs/file-history.md` (`bfc91ed`) — история MR #1…#3 и индекс файлов.

### Удалено

Ничего. Отчёты из `docs/reviews/` не удалены, а перенесены. Заглушки `parse/*.rs` и `cache.rs` не удалены, а заменены реализацией. `serde_json` перенесён из `[dev-dependencies]` в `[dependencies]` крейта `swhy-core`.

### Реализация

**Разбор одного файла.**

```mermaid
flowchart TD
    IN["Parser::parse(path, src)"] --> L["lang_for_path"]
    L -- Swift --> TS["swift::parse (tree-sitter-swift)"]
    TS --> E{"у корня has_error()<br/>и есть утилита?"}
    E -- нет --> RAW["Vec&lt;RawSymbol&gt;"]
    E -- да --> SS["swiftsyntax::run → convert<br/>(процесс swhy-swiftsyntax)"]
    SS -- ok --> RAW
    SS -- сбой --> W["символы tree-sitter +<br/>warning swiftsyntax_failed"] --> RAW
    L -- ObjC --> PP["objc_prepass::prepass"] --> OC["objc::parse (tree-sitter-objc)"] --> RAW
    RAW --> B["symbols::build:<br/>base_key, canon::normalize → blake3,<br/>anchors, skeleton::build"]
    B --> D["disambiguate: суффиксы #n"]
    D --> OUT["ParsedFile"]
```

1. **Фронтенд** находит объявления и операторы и возвращает только имена и байтовые диапазоны (`RawSymbol`). Swift: `class_declaration` различается по `declaration_kind`; имя берётся только через `child_by_field_name("name")`; extension даёт членам контейнер расширяемого типа и пометку `in_extension`; протокольные требования — отдельные символы `kind = Type`. ObjC: перед разбором `prepass`, иначе `NS_ASSUME_NONNULL_BEGIN` и `NS_ENUM` ломают весь `@interface`; длина текста и переводы строк сохраняются.
2. **Запасной вариант.** Если tree-sitter нашёл ошибку в Swift-файле и путь к утилите задан, файл разбирается процессом `swhy-swiftsyntax`. Сбой утилиты не роняет разбор: остаются символы tree-sitter, причина пишется в `warnings`.
3. **`symbols::build`** — один код для обоих фронтендов. Ключ: `swift:CardViewModel.load(id:completion:)`, у глобальных — `swift:<global>.formatAmount(_:)`, у типа — без контейнера (ADR-16). `signature_hash` и `body_hash` — blake3 от нормализованного текста (без пробелов и комментариев), поэтому смена отступов хеш не меняет. Якорь оператора — путь в дереве (`[Body, Stmt(2), Closure(0), Stmt(0)]`) плюс `canon_hash`.
4. **`disambiguate`** нумерует однофамильцев. `Parser::parse` нумерует внутри файла; для ревизии целиком функцию вызывают на всех файлах.
5. **`degraded`** — у узла объявления `has_error()` или перед ним стоит узел `ERROR`. Для таких символов E7 будет переключаться на LHDiff.

**Кеш.** `cache::parse_blob(parser, cache, oid, path, src)`: ключ — `(oid, lang, parser_version, fallback)`. При попадании `ParsedFile` из bincode получает запрошенный путь (`set_path`); при промахе файл разбирается и записывается. Ошибка кеша не роняет разбор (`cache_unavailable` в `warnings`). Запись появляется только при разборе по запросу, фоновой индексации нет.

**Замер.** `eval/e2.sh` собирает утилиту (`swift build -c release`), затем `swhy-eval parse-stats` разбирает все `.swift` на закреплённом SHA Signal-iOS дважды: только tree-sitter и с запасным вариантом. Заодно сравнивает фронтенды на файлах, которые tree-sitter разбирает без ошибок.

| Метрика (`eval/results/E2-2026-11-17.json`) | Значение |
|---|---|
| Swift без ошибок, только tree-sitter | 0,9143 (2487 из 2720) |
| Swift без ошибок, с утилитой SwiftSyntax | 1,0 (233 файла через утилиту) |
| Медиана разбора: tree-sitter / с утилитой | 1,707 / 1,671 мс |
| Совпадение фронтендов на чистых файлах | 1,0 (2487 из 2487) |
| ObjC без ошибок | 0,96 (72 из 75) |

Что работает: разбор любого файла в символы, кеш по OID. Чего нет: CLI-команды, которая показывает разбор (в `swhy` по-прежнему только `--version` и `mcp`); утилита не собирается в `cargo test` и CI; на процесс утилиты нет таймаута; 3 ObjC-файла разбираются с ошибкой.

### Технические решения

- ADR-14 — `rust-version` 1.90. В раунде 1 проверка не засчитала: ТЗ требовало 1.89 и при этом закрепляло `tree-sitter` 0.27.2, которому нужен 1.90. Пользователь поправил ТЗ на 1.90 (`c62a689`), в раунде 2 пункт прошёл.
- ADR-15 — сработал риск ТЗ «tree-sitter-swift плохо разбирает реальный код»: утилита на SwiftSyntax только для файлов с ошибками; общий код ключей и хешей для обоих фронтендов.
- ADR-16 — формат ключей там, где ТЗ молчит: ключ типа, extension и категория не являются символами, `deinit`, C-функции, свойства, `#if`, новые варианты `PathStep`.
- ADR-17 — `NS_CLOSED_ENUM` в предобработке ObjC.
- ADR-18 — ключ и формат кеша, `bincode` 2.0.1.
- ADR-19 — определения замера: «без ошибок» строже буквы ТЗ (ни `ERROR`, ни `MISSING`), что входит во время разбора.

### Ключевые файлы

| Путь | Назначение | Что сделано в MR |
|---|---|---|
| `crates/swhy-core/src/parse/mod.rs` | `Parser`, `ParsedFile`, `ParsedSymbol` | заглушка → реализация |
| `crates/swhy-core/src/parse/swift.rs` | фронтенд Swift | заглушка → реализация |
| `crates/swhy-core/src/parse/objc.rs`, `objc_prepass.rs` | фронтенд ObjC | заглушки → реализация |
| `crates/swhy-core/src/parse/symbols.rs` | ключи, хеши, якоря, `#n` | заглушка → реализация |
| `crates/swhy-core/src/parse/canon.rs`, `skeleton.rs` | нормализация, скелет | заглушки → реализация |
| `crates/swhy-core/src/parse/swiftsyntax.rs` | вызов утилиты | создан |
| `crates/swhy-core/src/cache.rs` | кеш разбора | заглушка → реализация |
| `crates/swhy-core/src/model.rs` | модель данных | изменён: `PathStep` |
| `tools/swhy-swiftsyntax/` | утилита SwiftSyntax | создана |
| `crates/swhy-eval/src/parsing.rs`, `eval/e2.sh` | замер разбора | созданы |

### Тесты

Всего в workspace 122 теста (+49 к MR #2).

| Набор | Тестов | Что проверяет |
|---|---|---|
| `crates/swhy-core/tests/parse.rs` | 23 | `key_table` — все 12 строк таблицы ключей ТЗ на `fx-parse`; все виды объявлений Swift; поле `name` у типов результата и параметров; `#if` и суффиксы `#n` по ревизии; `degraded`; мусорный ввод не паникует; хеши не зависят от пробелов и комментариев; пути операторов Swift и ObjC; предобработка и селекторы ObjC; скелет; побайтовый детерминизм; кеш по OID и `PARSER_VERSION`; вызов утилиты только для файлов с ошибками (записанный ответ и поддельная утилита-скрипт) |
| unit-тесты `parse/*.rs` | 23 | `canon` 8, `objc_prepass` 5, `skeleton` 4, `swiftsyntax` 3, `mod` 2, `symbols` 1 |
| `crates/swhy-core/src/model.rs` | +1 | `every_path_step_round_trips` — все варианты `PathStep` в JSON |
| `crates/swhy-eval/src/parsing.rs` | 2 | статистика времени, замер на `fx-parse` |

## Текущее состояние проекта

После трёх MR проект состоит из ядра, которое уже разбирает код в символы, но ещё не строит историю, и набора инструментов замера, которые описывают проблему на Signal-iOS.

```mermaid
flowchart LR
    CLI["swhy-cli<br/>bin swhy"] --> MCP["swhy-mcp"]
    CLI --> CORE
    MCP --> CORE["swhy-core<br/>model, parse, cache"]
    APP["swhy-app<br/>(заготовка)"] --> CORE
    EVAL["swhy-eval<br/>bin swhy-eval"] --> CORE
    EVAL --> FX["swhy-fixtures<br/>fixtures::build"]
    CORE -. dev .-> FX
    CORE -. процесс .-> SS["tools/swhy-swiftsyntax"]
    EVAL --> DATA[("data/repos/Signal-iOS<br/>SHA из eval/repos.toml")]
```

**Что работает**
- `swhy --version`; `swhy mcp` отвечает на рукопожатие с пустым списком инструментов.
- Разбор Swift и ObjC в символы с ключами ТЗ, хешами, якорями операторов и скелетом (`swhy_core::parse`), с запасным разборщиком на SwiftSyntax. Пока доступен только как библиотека.
- Кеш разбора по OID блоба в `<git-common-dir>/swhy/cache.sqlite`.
- Тестовые git-репозитории с постоянными SHA: `fx-smoke`, `fx-rename`, `fx-measure`, `fx-parse`.
- Замеры одной командой: `eval/e0.sh` (детерминизм fixture), `eval/measure/run.sh` (шум blame и обрывы истории на Signal-iOS), `eval/oracle/check.sh` (эталон), `eval/e2.sh` (качество и скорость разбора).
- Эталон истории 50 методов Signal-iOS, первый разметчик — агент.

**Чего ещё нет**
- Слоя git и истории строк (E3), отслеживания символа сквозь коммиты (E4) и всего, что на нём строится (E5–E17). Модули `git/`, `track/`, `tracker/`, `tests/`, `classify.rs`, `protect.rs`, `chains.rs`, `guard.rs`, `response.rs`, `query.rs` — заглушки из MR #1.
- Команд анализа в `swhy` и инструментов MCP.
- Второго разметчика и каппы Коэна для эталона.

**Как связаны части.** Модель данных из MR #1 впервые используется в MR #3: разбор выдаёт `SymbolSnapshot`, `Anchor` и `Skeleton`. Код замеров E1 намеренно независим от ядра: сканер `swhy-eval/src/scan.rs` не использует tree-sitter, чтобы эталон не строился оцениваемым кодом. Замер E2 — первый случай, когда `swhy-eval` зависит от `swhy-core`.

## Как вести changelog

После каждого следующего MR:

1. Определить diff относительно `main` до MR: `git diff -M --name-status <main до MR>..<ветка или merge-коммит>`; если MR — merge-коммит, это его первый родитель.
2. Добавить секцию `## MR #<n> — E<k>. <название>` с той же структурой: шапка (merge-коммит, коммиты, период, объём), «Контекст и цель», «Добавлено», «Изменено» (таблица «до / после»), «Удалено», «Реализация», «Технические решения», «Ключевые файлы», «Тесты».
3. Отделять новые компоненты от изменений существующих; заглушку, заменённую реализацией, записывать в «Изменено».
4. В «Реализации» описывать путь вызовов по реальным именам функций, типов и файлов с номерами строк на момент MR; если функциональность готова частично — писать, какая часть работает.
5. Обновить `docs/file-history.md`: новые файлы, новые изменения существующих, удалённые файлы.
6. Обновить таблицу «Общая история» и диаграмму веток.
7. Переписать раздел «Текущее состояние проекта».

Секции прошлых MR не переписывать, кроме исправления фактических ошибок. Статус MR, который был в ветке, обновить после вливания.
