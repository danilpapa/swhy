# Ход работы

По одной записи на этап: дата, что сделано, коммиты, цифры метрик (только из `eval/results/`), известные ограничения. Итоговый статус и исходные выводы проверки хранятся в `docs/work/reviews/E<n>.md`.


**Приёмка от 20 декабря 2026 года.** Пользователь проверил и принял все этапы E0–E10 с отмеченными в отчётах отклонениями. Статусы E4, E6, E7, E8 и E10 обновлены после независимой проверки. Ниже сохранена история решений на момент каждого этапа. E11 остаётся на проверке.

---

## E0. Каркас — 2026-11-14

**Ветка:** `dev`. `git push` не выполнялся.

**Что сделано:**

- Workspace Cargo (`edition = "2024"`, `rust-version = "1.89"`, resolver 3): `crates/swhy-core`, `crates/swhy-cli` (бинарь `swhy`), `crates/swhy-mcp`, `crates/swhy-eval`, `fixtures` (пакет `swhy-fixtures`, библиотека `fixtures`), `app/src-tauri` (пакет `swhy-app`). Каталоги `app/ui`, `bench/tasks`, `eval`, `docs`.
- `swhy-core`: модель данных в `model.rs`; остальные модули структуры ТЗ — пустые файлы с указанием этапа.
- Лицензия MIT OR Apache-2.0 (`LICENSE-MIT`, `LICENSE-APACHE`), `THIRD_PARTY.md`.
- `rust-toolchain.toml`: Rust 1.94.1, `rustfmt`, `clippy`.
- CI: `.github/workflows/ci.yml`, `macos-latest`, три команды из ТЗ.
- Фреймворк fixture: `fixtures/lib.sh` (`fx_init`, `fx_commit`, `fx_write` и `fx_mv`, `fx_rm`, `fx_branch`, `fx_checkout`, `fx_merge`), fixture `fx-smoke` и `fx-rename`, хелпер `fixtures::build`, бинарь `swhy-fixtures`.
- `swhy --version` печатает `swhy 0.1.0`; `swhy mcp` — MCP-сервер по stdio, `serverInfo.name = "swhy"`, `tools/list` возвращает пустой список (рукопожатие `initialize` 2025-11-25 и запросы без состояния 2026-07-28).
- `swhy-eval fixture-determinism` и скрипт `eval/e0.sh`.
- `docs/decisions.md` (ADR-1 … ADR-7), `docs/oracle-guide.md` (заготовка), `docs/work/E0-checklist.md`.

**Коммиты:**

```
a84ab8f E0: track TZ, agent definitions and observer skill; ignore dataset clones
ca861d5 E0: workspace, licenses, toolchain pin, swhy-core skeleton with the data model
26b8524 E0: fixture framework (lib.sh, fx-smoke, fx-rename, fixtures::build)
ae1f8c5 E0: swhy --version and swhy mcp with an empty tool list
0677cbc E0: swhy-eval fixture-determinism and eval/e0.sh
0124beb E0: app skeleton (src-tauri crate on swhy-core, ui package)
fc814fb E0: CI workflow (macos-latest: fmt, clippy, test)
2d0d7dd E0: decisions (ADR-1..7), oracle guide stub, E0 checklist
dddd6b6 E0: result files do not make the eval worktree dirty
9ad85f4 E0: eval result for fixture determinism
```

и коммит с этой записью.

**Цифры** — `eval/results/E0-2026-11-14.json` (команда `eval/e0.sh`, `head_sha` `dddd6b6d842648a760576ec26c55b8cbc1790d46`, `worktree_dirty: false`):

| Поле | Значение |
| --- | --- |
| `params.builds` | 2 |
| `metrics.fixtures_total` | 2 |
| `metrics.fixtures_identical` | 2 |
| `metrics.all_identical` | true |
| `metrics.fixtures.fx-rename.head` | `917c1cb2dda0bdab223ff8077f935b2b56fb65cf` (7 коммитов) |
| `metrics.fixtures.fx-smoke.head` | `bad3f5edc9c7d08b03097303aa1f0b0e1fd39712` (6 коммитов) |

Повторный запуск `eval/e0.sh` на том же HEAD дал побайтово тот же файл.

**Локальные проверки на Rust 1.94.1, macOS, git 2.46.1:** `cargo fmt --check` — код выхода 0; `cargo clippy --all-targets -- -D warnings` — 0; `cargo test --workspace` — 0, 33 теста пройдено, 0 провалено, 0 пропущено.

**Известные ограничения:**

- CI на GitHub не запускался: для этого нужен `git push`. Критерий «CI зелёный» проверен только локальным запуском тех же трёх команд.
- Сборка на Rust 1.89 (нижняя граница `rust-version`) не запускалась; по `cargo metadata` ни один из 106 внешних пакетов `Cargo.lock` не объявляет `rust-version` выше 1.89.
- `app/ui` не устанавливался и не собирался: на машине нет Node и npm. `app/src-tauri` пока не зависит от `tauri` (ADR-4).
- `fx-rename` создан как пример из ТЗ; ожидаемые события для него задаёт E4 и может изменить сценарий — тогда меняются закреплённые в `fixtures/tests/framework.rs` SHA.
- Найдены расхождения таблицы зависимостей ТЗ с crates.io, которые затронут следующие этапы (ADR-5): `tree-sitter` 0.27.2 и `tauri` 2.12.5 требуют Rust 1.90; у `reqwest` 0.13.5 нет фичи `rustls-tls`.
- В `data/repos/Signal-iOS` на момент E0 лежал незавершённый клон (`git log` сообщает «your current branch appears to be broken»). Каталог не трогался; это вход E1.

## E1. Датасет, замер проблемы и эталон — 2026-11-16

**Ветка:** `feature/setting-up-dataset`. `git push` не выполнялся.

**Что сделано:**

- `eval/repos.toml` закрепляет Signal-iOS на `a690a26d2cfe1bc15f99d73d2ef2054d41ba5e45` (HEAD клона пользователя в `data/repos/Signal-iOS`; клон полный, только читается).
- Замер проблемы: `swhy-eval measure`, скрипты `eval/measure/run.sh` (все четыре пункта → `eval/results/E1-measure.json`) и `eval/measure/1-repo-stats.sh` … `4-bugfix-share.sh` (один пункт в stdout). Fixture `fx-measure`, тесты с числами, выведенными из сценария fixture.
- Лексический сканер методов Swift и ObjC (`crates/swhy-eval/src/scan.rs`) — разбор появится в E2.
- Инструменты эталона: `eval/oracle/pool.sh`, `select.sh`, `sheet.sh`, `build.sh`, `check.sh` (кандидаты `git log -L` ∪ `git log --follow` ∪ merge-коммиты, трасса метода через переименования, переезды и переписывание ObjC → Swift, сборка файлов из меток, проверка состава, каппа Коэна).
- Правила разметки и формат файлов — `docs/oracle-guide.md`.
- Отбор эталона: выборка 1500 методов, трассы 154 кандидатов; из первых 50 годных один отклонён после проверки и заменён следующим (`eval/oracle/rejected.tsv`). Повторный запуск `eval/oracle/select.sh` даёт те же 50 методов и то же разбиение, `eval/oracle/build.sh` — побайтово те же файлы.
- Эталон: 50 методов Signal-iOS в `eval/oracle/methods/signal-ios-01.json` … `-50.json`, метки первого разметчика — `eval/oracle/labels/signal-ios.tsv`.
- `docs/decisions.md`: ADR-8 … ADR-13. `docs/work/E1-checklist.md`.

**Коммиты:**

```
1b2c881 E1: checklist of stage requirements
7b553bd E1: fixture fx-measure for the problem measurement
08f51c4 E1: problem measurement (items 1-4), eval/measure scripts, pinned Signal-iOS SHA
62a4a98 E1: oracle tooling (candidates, trace, labels, check, kappa) and annotation rules
d4c5edb E1: decisions ADR-8..13
782d717 E1: oracle selection (screening by trace, strata quotas, labels skeleton)
7f4c403 E1: oracle selection script, rejected list, selection rules in the guide
cb11ebf E1: oracle labels for methods 01-22 (07 rejected), class rules aligned with E6 definitions
babf462 E1: method-history oracle for Signal-iOS: 50 labeled methods, first annotator
9b47173 E1: test of the committed oracle against the stage requirements
3607928 E1: ADR-11 addendum (class boundaries, replaced method)
2339180 E1: measurement result for Signal-iOS (eval/results/E1-measure.json)
b6ab04d E1: oracle check result (eval/results/E1-2026-11-16.json)
```

и коммит с этой записью.

**Цифры замера** — `eval/results/E1-measure.json` (команда `eval/measure/run.sh`, `head_sha` `360792858d1b25786a0c632307bc55238e6ecd5c`, `worktree_dirty: false`, зерно 20261115, git 2.46.1):

| Пункт | Поле | Значение |
| --- | --- | --- |
| 1 | `repo_stats.commits` (из них merge) | 41004 (6017) |
| 1 | годы | 2014–2026 (первый коммит 2014-05-06, последний 2026-11-11) |
| 1 | `swift_files` | 2720 |
| 1 | `objc_files` | 75 (`.h` 41, `.m` 34, `.mm` 0) |
| 1 | `huge_commits` (больше 1000 файлов) | 4: `d267ec83` (2025-12-30, 2056 файлов, «Run `swiftformat .`»); `e10faa85` (2024-03-27, 1882 файлов, «Remove src/ prefix from SignalServiceKit files»); `52f0015d` (2023-06-22, 1847 файлов, «New set of icons.»); `370ff654` (2022-10-13, 1843 файлов, «Change license to AGPL») |
| 2 | выборка | 500 строк из 814922 в 2720 файлах; пустых в выборке 79 |
| 2 | `blame_w.technical_share` | 0.074 (37 строк: только пробелы 0, массовый коммит 37) |
| 2 | `blame_w_m_c_c.technical_share` | 0.074 (37 строк: только пробелы 0, массовый коммит 37) |
| 2 | `modes_differ_share` (режимы называют разные коммиты) | 0.17 (85 строк) |
| 3 | выборка | 200 методов из 24447; `log_failed` 0 |
| 3 | `ends_at_file_add_share` | 0.64 (128 методов) |
| 3 | `break_share` (обрыв на переезде) | 0.06 (12 методов: с ObjC-файлом 7, только Swift 5) |
| 3 | `median_commits` | 4 |
| 4 | `bugfix_share` (сообщение целиком) | 0.1328 (4647 из 34987 коммитов без merge) |
| 4 | `bugfix_by_subject_share` (первая строка) | 0.1217 (4259) |

**Цифры эталона** — `eval/results/E1-2026-11-16.json` (команда `eval/oracle/check.sh`, `head_sha` `2339180da2af8e9db37d046062eb7bc17683946d`, `worktree_dirty: false`):

| Поле | Значение | Требование ТЗ |
| --- | --- | --- |
| `methods` | 50 | 50 |
| `train` / `test` | 25 / 25 | 25 / 25 |
| `min_changing_commits` (без коммита появления) | 3 | не меньше 3 |
| `with_module_move` | 19 | не меньше 10 |
| `with_objc_origin` | 12 | не меньше 10 |
| `with_both` | 7 | — |
| `changing_commits` (с коммитами появления) | 374 | — |
| `candidates_union` (проверено кандидатов) | 9152 | — |
| `second_annotator.methods` | 0 из 15 | 30% методов |
| каппа Коэна | не посчитана | посчитана |

Классы коммитов: `FormatOnly` — 36, `Introduced` — 50, `MoveOnly` — 63, `Refactoring` — 12, `RenameOnly` — 5, `Semantic` — 204, `SignatureChanged: attributes` — 4. Переезды: `cross_language` — 12, `file` — 46, `module` — 26.

`eval/oracle/check.sh` завершается с кодом 1, в `metrics.violations`: «second annotator: 15 methods required, found 0»; «Cohen's kappa is not computed».

**Локальные проверки на Rust 1.94.1, macOS, git 2.46.1:** `cargo fmt --check` — код выхода 0; `cargo clippy --all-targets -- -D warnings` — 0; `cargo test --workspace` — 0, 73 теста пройдено, 0 провалено, 0 пропущено.

**Не сделано:**

- **Второй разметчик и каппа Коэна** (критерий «каппа посчитана»). Первый разметчик — исполнитель (агент); независимого второго разметчика у него нет (ADR-12). Подготовлены список 15 методов и порядок работы (`eval/oracle/second/README.md`), подсчёт каппы реализован и покрыт тестами.
- **Построчный эталон** (пункт 8) — по ТЗ размечается на неделе 10; в `docs/oracle-guide.md` записаны только правила.

**Известные ограничения:**

- Разметка сделана языковой моделью по листам проверки, а не человеком; это записано в поле `annotator` каждого файла. Проверочная часть (`test`) при разметке прочитана исполнителем этого этапа — иначе её нельзя разметить; для подбора порогов она не использовалась (подбора в E1 нет).
- Под `git blame -w` коммит, изменивший в файле только пробелы, не может быть автором строки, поэтому слагаемое «только пробелы» в пункте 2 равно 0 по построению; технические строки в этом замере дают только массовые коммиты (ADR-9).
- Пункт 3: `git log -L :<func>:<file>` без своего `xfuncname` для Swift не работает вовсе («no match» на методе с отступом), замер идёт с `diff.swift.xfuncname` из `params` (ADR-9). «Метод того же имени» сравнивается по имени без меток, поэтому тёзки (`viewDidLoad`) в удалённом файле тоже считаются обрывом.
- Пункт 4 — только ключевые слова из списка E8; из 4647 совпадений 4244 дают слова на `fix`.
- Полный прогон `eval/measure/run.sh` занял 32 минуты на 8 ядрах (40 минут, когда параллельно шли другие задачи): почти всё время — `git blame -w -M -C -C` по одному сгенерированному файлу `SignalServiceKit/Protos/Backups/Backup.pb.swift` (15 027 строк).
- В выборку пункта 2 попадают строки сгенерированных файлов (protobuf): ТЗ их не исключает.
- Эталон смещён отбором: методы не длиннее 80 строк, от 3 до 12 изменяющих коммитов. Тесты и сгенерированный код исключаются только по пути: в эталон попали метод из `SignalServiceKit/Mocks/` (`signal-ios-26`) и метод из `TSInteraction+SDS.swift` (`signal-ios-43`), происхождение этого файла (ручной или сгенерированный) не проверялось.
- Ключи методов построены лексическим сканером E1, а не разбором `swhy-core`; после E2 их нужно сверить. Сканер не различает две реализации метода под `#if`.
- Источник кандидатов «текущая версия инструмента» пуст (`candidates.tool = 0`): истории в `swhy` ещё нет.
- Долю коммитов со ссылкой на задачу E1 не измерял. ТЗ отмечает, что у Signal-iOS «почти нет ссылок на задачи» (риск «Нет Jira в открытых репозиториях»); отчёт об этой доле — критерий E8.

## E2. Разбор кода и ключи символов — 2026-11-17

**Ветка:** `feature/swift-objc-parsing`. `git push` не выполнялся.

**Что сделано:**

- `swhy-core/src/parse/`: фронтенды tree-sitter для Swift (`swift.rs`) и ObjC (`objc.rs`, предобработка `objc_prepass.rs`), общий построитель символов (`symbols.rs`: ключи по таблице ТЗ, суффиксы `#n` по ревизии, `body_hash`/`signature_hash`, якоря операторов), лексическая нормализация до E6 (`canon.rs`), скелет для E9 (`skeleton.rs`), вызов SwiftSyntax-утилиты (`swiftsyntax.rs`). `Parser::parse(path, bytes) -> ParsedFile`, `parse::disambiguate` для всей ревизии.
- У символа: `lines`, хеши, `conditional` (ветки `#if`), `degraded` (`node.has_error()`), `decl_only`, `in_extension`, якоря `[Body, Stmt(i), …]`, скелет. Модель: варианты `PathStep` для всех составных операторов.
- Кеш `parse` в `<git-common-dir>/swhy/cache.sqlite` (`cache.rs`, rusqlite + bincode 2.0.1), ключ — OID блоба, язык, `PARSER_VERSION`, наличие утилиты.
- Сработал риск «tree-sitter-swift плохо разбирает реальный код» (доля без ошибок < 0,98): утилита `tools/swhy-swiftsyntax` (SwiftPM, swift-syntax 602.0.0), ядро вызывает её только для Swift-файлов с ошибкой tree-sitter (ADR-15).
- Fixture `fx-parse`; тесты `crates/swhy-core/tests/parse.rs` (табличный тест ключей и подводных камней, `#if`, `degraded`, ObjC, хеши, якоря, кеш, запасной вариант на записанном ответе утилиты).
- Замер: `swhy-eval parse-stats`, скрипт `eval/e2.sh`.
- `rust-version` поднят до 1.90 (ADR-14). `docs/decisions.md`: ADR-14 … ADR-19. `docs/work/E2-checklist.md`.

**Коммиты:**

```
9f91597 E2: checklist of stage requirements
31b559e E2: dependencies (tree-sitter, grammars, blake3, rusqlite, bincode) and statement path steps
7db488d E2: Swift and ObjC parsing into symbols (keys, #if, degraded, pre-pass, hashes, anchors, skeleton)
70ed8ef E2: parse cache table keyed by blob OID and PARSER_VERSION
730e5ab E2: SwiftSyntax helper swhy-swiftsyntax (fallback for files with tree-sitter errors)
ab23c2a E2: fixture fx-parse and acceptance tests (key table, pitfalls, cache, fallback)
5779880 E2: front-ends agree on labels, fallthrough, return values, switch #if; NS_CLOSED_ENUM in the pre-pass
6852fd9 E2: parse measurement (swhy-eval parse-stats, eval/e2.sh)
8496166 E2: decisions ADR-14..19
4edce57 E2: parse measurement result for Signal-iOS (eval/results/E2-2026-11-17.json)
d6795b9 E2: ADR-17 wording on the remaining ObjC parse errors
```

и коммит с этой записью.

**Цифры** — `eval/results/E2-2026-11-17.json` (команда `eval/e2.sh`, `head_sha` `8496166a1f395a056cd49757664b67a4f962fb1d`, `worktree_dirty: false`; Signal-iOS `a690a26d2cfe1bc15f99d73d2ef2054d41ba5e45`, Apple M2, сборка release):

| Поле | Значение | Порог ТЗ |
| --- | --- | --- |
| `metrics.swift.files` | 2720 | — |
| `swift.tree_sitter.without_error_share` (нет `ERROR` и `MISSING`) | 0.9143 (2487) | ≥ 0,98 — не выполнен → запасной вариант |
| `swift.tree_sitter.without_error_node_share` (нет `ERROR`) | 0.9566 (2602) | — |
| `swift.tree_sitter.time.median_ms` / `p90_ms` / `max_ms` | 1.707 / 7.403 / 188.64 | медиана ≤ 20 |
| `swift.with_fallback.without_error_share` | 1.0 (2720) | ≥ 0,98 |
| `swift.with_fallback.fallback_files` / `fallback_failed` / `fallback_with_error` | 233 / 0 / 0 | — |
| `swift.with_fallback.time.median_ms` / `p90_ms` / `max_ms` | 1.671 / 10.843 / 192.237 | медиана ≤ 20 |
| `swift.with_fallback.fallback_time.median_ms` (только файлы через утилиту) | 13.805 | — |
| `swift.agreement.identical_share` (фронтенды на 2487 файлах без ошибок tree-sitter) | 1.0 (2487 из 2487) | — |
| `swift.tree_sitter.symbols` / `degraded_symbols` | 75856 / 413 | — |
| `swift.with_fallback.symbols` / `degraded_symbols` | 75859 / 0 | — |
| `objc.files` / `without_error_share` / `time.median_ms` | 75 / 0.96 / 1.02 | — (в критерий не входит) |
| `metrics.criteria` | `tree_sitter_share_ok: false`, `with_fallback_share_ok: true`, `tree_sitter_median_ok: true`, `with_fallback_median_ok: true` | — |

Разделы `time` от запуска к запуску меняются (время машины, ADR-19); остальные поля детерминированы.

**Локальные проверки на Rust 1.94.1, macOS, git 2.46.1, Swift 6.2:** `cargo fmt --check` — код выхода 0; `cargo clippy --all-targets -- -D warnings` — 0; `cargo test --workspace` — 0, 122 теста пройдено, 0 провалено, 0 пропущено.

**Известные ограничения:**

- Критерий «≥ 98%» для одного tree-sitter не выполнен (0,9143); выполнен с запасным вариантом из «Рисков» (ADR-15). Для запасного варианта нужна собранная утилита (Swift 6.2, первая сборка скачивает swift-syntax); в `cargo test` и CI её нет — тесты ядра проверяют протокол записанным ответом утилиты, совпадение фронтендов проверено только замером `eval/e2.sh`.
- ObjC: 3 файла Signal-iOS с ошибкой разбора (`metrics.objc.files_with_error`), в том числе методы внутри `#ifdef` в `@interface`/`@implementation` — ограничение грамматики tree-sitter-objc 3.0.2 (ADR-17). Запасного разборщика для ObjC в ТЗ нет.
- Нормализация для хешей до E6 — лексическая (токены без пробелов и комментариев); regex-литералы Swift лексер не распознаёт.
- Протокольные требования — символы вида `Type` по букве шага 1 (ADR-16).
- Слой git (E3) ещё не написан: в E2 вызывающий передаёт OID и байты блоба (`cache::parse_blob`); тесты читают блобы fixture через `git cat-file`.
- Таймаута на процесс утилиты нет.

---

## E3. Слой git и история строк v0 — 2026-11-29

**Ветка:** `feature/git-line-history`. `git push` не выполнялся.

**Что сделано:**

- Зависимости: `gix` 0.90.0 (`default-features = false`, `blame`, `blob-diff`, `revision`, `max-performance`, `sha1`), `imara-diff` 0.2.0, dev — `insta` 1.49.0. Фича `git-cli-fastpath` у `swhy-core` (в `default`).
- `git/repo.rs`: `Repo` поверх `gix::ThreadSafeRepository` (+ `to_thread_local()`), `resolve`, `commit_info`, `entry` (`tree.lookup_entry_by_path`), `blob_at(rev, path)`, `files`, `short_id` (кратчайший однозначный префикс ≥ 7), `repo_relative`.
- `git/walk.rs`: список коммитов пути (`git log --format=%H --full-history <старт> -- <путь>` или обход gix со сравнением записи с каждым родителем); граф файла (следующий коммит по цепочке первых родителей, старое имя при пропаже пути); поиск старого имени — `diff_tree_to_tree` с `Rewrites { percentage: Some(0.5), limit: 0, .. }`; история строк v0 — правила `git log -L` (ADR-20), merge-коммиты по правилу git, топологический порядок, переименования; нечитаемая ревизия заканчивает ветку истории с предупреждением.
- `git/diff.rs`: ханки imara-diff (Histogram + `postprocess_lines`), порт правил `line-log.c` (`RangeSet`, `map_across`) и `Tracked` — те же строки плюс происхождение каждой строки от запрошенных (для `lines` и `kind` событий).
- Кеш: таблица `parse` (запрос разбирает файл стартовой ревизии для `symbols`), `file_commits` (граф файла по SHA старта и пути), `line_history` (результат запроса). ADR-21.
- `query::query(Request) -> Response`, ответ `swhy/1` v0 (`response.rs`, ADR-23); CLI `swhy <file> <a>-<b> [--rev]` и `swhy cache stats | clear | warm <path>`.
- Fixture `fx-history` (переименования, переименование с правкой, merge с правкой в самом merge-коммите, файл из ветки, файл без старого имени, переписанный файл) и `fx_merge_start` в `lib.sh`.
- Тесты: `crates/swhy-core/tests/history.rs` (v0 = `git log -L` на всех 862 диапазонах всех файлов fixture; быстрый путь = обход gix; поиск старого имени; события, `lines`, `kind`, переименования; кеш по SHA старта и повторный запрос из `line_history`; неполный клон), unit-тесты `git::diff` (в том числе property-тест `Tracked` против порта git), `crates/swhy-cli/tests/history.rs` (snapshot ответа `insta`, одинаковые байты дважды, коды ошибок, `--rev`, относительный путь, кеш в `<git-common-dir>/swhy/`, `swhy cache`).
- Замер: `swhy-eval line-history`, скрипт `eval/e3.sh`. `docs/decisions.md`: ADR-20 … ADR-25. `docs/work/E3-checklist.md`.

**Коммиты:**

```
eee0209 E3: checklist of stage requirements
b367166 E3: git layer — repo (ThreadSafeRepository, blob_at), path walk with git log fast path, rename lookup, line mapping through imara-diff hunks, line history v0
5e2507d E3: query(Request) -> Response with the swhy/1 answer v0; swhy <file> <a>-<b> [--rev]; swhy cache stats|clear|warm
59d4dda E3: measurement of v0 against git log -L and of query time (swhy-eval line-history, eval/e3.sh)
a8f24ad E3: cache the answer of a history request (table line_history); unreadable revisions end a branch with a warning; xdiff diagnostic in the measurement
303bd10 E3: divergence finder in the measurement; ADR-20..25 (v0 rules, file graph and cache tables, rename lookup, swhy/1 answer v0, measurement, discrepancies with git log -L)
```

и коммит с этой записью и результатом замера.

**Доработка по проверке 1** (`docs/work/reviews/E3.md`, пункты 14 и 18):

- Пункт 14. Добавлена JSON-схема ответа `docs/schema/swhy-1.schema.json`. Она генерируется из типов `response.rs` (`schemars` 1.2.3, `swhy_core::schema`) и описывает весь формат `compact` из «Интерфейсов». Тест падает, если файл схемы отличается от типов. Каждый ответ в тестах CLI проверяется по схеме (`swhy_core::schema::validate`). Пример ответа из ТЗ проходит проверку. Из `moves[]` убран ключ `commit`, которого нет в схеме ТЗ; snapshot обновлён. ADR-26.
- Пункт 18. Если родитель коммита не читается, событие коммита получает `"confidence": "low"`. Если не считается диф самого коммита, ветка заканчивается событием `body_changed` с `low`. Предупреждения о нечитаемых ревизиях теперь хранятся в графе файла: ответ одинаков при свежем графе и при графе из кеша, а в `warnings` попадают только ревизии, связанные с запрошенными строками. `WALK_VERSION` = 2. ADR-27.
- Тесты: `schema::tests` (5 тестов), `history.rs` ядра — уверенность в неглубоком клоне (свежий граф, граф из кеша, ответ из `line_history`) и при потерянном блобе; в полном fixture все события уверенные; `history.rs` CLI — snapshot ответа неглубокого клона `fx_history_shallow_14_18`.
- Коммиты:

```
d1cf0aa E3: JSON Schema of the swhy/1 answer (docs/schema/swhy-1.schema.json, generated from the response types and checked by tests); moves without commit, as in the specification; events that rest on an unreadable revision get "confidence": "low"; unreadable revisions kept in the file graph so cached and fresh answers carry the same warnings
d635994 E3: measurement rerun on d1cf0aa (eval/results/E3-2026-11-29.json)
95ce62a E3: ADR-26 (JSON Schema of swhy/1, moves without commit), ADR-27 (low confidence on events that rest on an unreadable revision)
```

и коммит с этой записью. Замер перезапущен на `d1cf0aa`, файл `eval/results/E3-2026-11-29.json` заменён (имя по дате то же).

**Цифры** — `eval/results/E3-2026-11-29.json` (команда `eval/e3.sh`, `head_sha` `d1cf0aa1b0ef7b0576aae04c8c4862074cbd460a`, `worktree_dirty: false`; Signal-iOS `a690a26d2cfe1bc15f99d73d2ef2054d41ba5e45`, Apple M2, git 2.46.1, сборка release):

| Поле | Значение | Порог ТЗ |
| --- | --- | --- |
| `metrics.ranges` / `matching_ranges` / `matching_share` | 100 / 88 / 0.88 | совпадение множеств, расхождения разобраны |
| `metrics.mismatched_ranges` | 3, 5, 18, 27, 28, 30, 42, 51, 57, 61, 71, 92 | разбор — ADR-25 |
| `metrics.mismatches_explained_by_xdiff` | все 12 | — |
| `metrics.mismatches_explained_by_myers` | 10 (кроме 28, 92) | — |
| `metrics.git_commits` / `v0_commits` / `common_commits` | 642 / 651 / 618 | — |
| `metrics.first_query` median / p90 / max, мс | 1354.021 / 2065.459 / 3134.623 | max ≤ 10 000 |
| `metrics.repeated_query` median / p90 / max, мс | 11.431 / 13.673 / 25.256 | max ≤ 200 |
| `metrics.git_log_l` median / max, мс (для сравнения) | 573.842 / 892.33 | — |
| `metrics.answers_identical` / `binary_agrees` | true / true | — |
| `metrics.criteria` | `all_ranges_match: false`, `first_query_ok: true`, `repeated_query_ok: true` | — |

Разделы времени от запуска к запуску меняются (машина, файловый кеш ОС); множества коммитов детерминированы: у прогона в коммите `a8f24ad`, прогона на `303bd10` (файл в коммите `6789341`) и итогового на `d1cf0aa` (`results[].path`, `start`, `end`, `git`, `v0`) они совпадают по всем 100 диапазонам. Прогон на `303bd10` дал first max 3006.114 мс, repeated max 25.861 мс. Первый прогон без таблицы `line_history` (файл в коммите `a8f24ad`) дал повторный запрос до 524.088 мс — отсюда таблица (ADR-21).

**Локальные проверки на Rust 1.94.1, macOS, git 2.46.1:** `cargo fmt --check` — код выхода 0; `cargo clippy --all-targets -- -D warnings` — 0; `cargo test --workspace` — 0, 169 тестов пройдено, 0 провалено, 0 пропущено (до доработки по проверке — 162).

**Известные ограничения:**

- Событие `body_changed` с `low` у коммита, диф которого не считается, ставится на все дошедшие до него строки: тронул ли коммит эти строки, неизвестно (ADR-27). Замер на Signal-iOS этот случай не проверяет — в полном клоне все ревизии читаются; проверено тестами на fixture (неглубокий клон, удалённый блоб).
- Схема описывает и поля, которые E3 ещё не заполняет (`task`, `title`, `summary`, `caused`, `protected_lines`, `moved_module`, `cross_language`) — по примеру из «Интерфейсов». Если следующие этапы уточнят их вид, это будет изменение формата вместе со схемой (ADR-26).
- 12 из 100 диапазонов расходятся с `git log -L`: шаг 4 ТЗ требует Histogram + `postprocess_lines`, а git использует xdiff Myers без эвристики отступов; на ханках git обход v0 совпадает с git на всех 12 (ADR-25).
- Первый запрос мерился без сброса файлового кеша ОС (ADR-24).
- Схождение двух веток истории с разными путями файла обрабатывается как два отдельных обхода; правило merge-коммита применяется к каждому пути отдельно (у git — ко всем путям сразу). На fixture и 100 диапазонах Signal-iOS такого не встретилось.
- `symbols` в ответе — по разбору tree-sitter (или утилиты SwiftSyntax, если она найдена); без утилиты у файла с синтаксической ошибкой в `warnings` — `parse_error`.
- `swhy cache warm` строит граф каждого файла заново (по одному `git log` на файл); на всём Signal-iOS это долго.
- Формат `full`, `text`, бюджет ответа и MCP-инструменты — E14.


## E4. История символа сквозь коммиты — 2026-12-14

Реализация передана на независимую проверку. Критерий cold **не выполнен**.

Коммиты реализации: `d52e5fe` (модель/кеш), `5b61880` (BFS и тесты), `f4d4bb8` (memo и нечитаемые деревья), `80e9eb3` (eval), `3173717` (provenance), `d63eab2` (пороги), `2c0dd0a` (проекция разбора и ленивый LSH). Итоговые проверки и замер выполнены на `2c0dd0af647fb44b9eb99d4af4d3f6deb4778acd`; следующий коммит содержит только документацию и результаты.

Реализовано:

- `track::symbol::history`: BFS, сравнение каждого родителя merge, фазы точного ключа / Jaro-Winkler того же файла / индекса изменённых файлов, извлечение как `Introduced` с `extracted_from`, завершение ветки на появлении. События упорядочены по дате и SHA; чистый merge событие не создаёт.
- Swift-подтипы `labels`, `effects`, `attributes`, `access`, `isolation`, `container`; `MovedToExtension`. Перегрузки и однофамильцы проверены на fixture; ObjC-категория сохраняет ключ метода. Нечитаемые ревизии дают warnings и low confidence.
- Индекс ключей, тел, MinHash/LSH строится по запросу; LSH вычисляется при первом нечётком поиске. SQLite `symbol_history` зависит от SHA, пути, ключа и версии алгоритма/парсера/порогов/helper.
- Холодный разбор пропускает неиспользуемые statement anchors. Эквивалентность остальных полей полному разбору проверена на `fx-parse`; полный кеш E2 сохранён. `ALGO_VERSION=2`. ADR-28…31 — контракт, протокол замера, пороги и оптимизация.

Все цифры ниже взяты из `eval/results/E4-2026-12-14.json`, train — из `E4-tune-2026-12-14.json`, проверки — из `E4-check-2026-12-14.json`.

| Метрика | Значение | Требование |
| --- | --- | --- |
| Train, выбранные пороги | 0,80 / 0,50 | сетка 0,50…0,95, шаг 0,05, только train |
| Train micro-F1 | 0,9061662198391421 | максимизация F1 |
| Test micro-F1 | 0,9090909090909091 | ≥ 0,90 |
| Test TP / FP / FN | 145 / 2 / 27 | — |
| `git log -L` диапазона, F1 | 0,8013698630136986 | те же методы |
| `git log -L` функции, F1 | 0,7702265372168284 | те же методы |
| Cold median | **3426,359167 мс — FAIL** | ≤ 3000 мс |
| Warm median | 0,091833 мс | ≤ 200 мс |
| Cold/populate/warm ответы | идентичны | проверка полного результата |
| fmt / clippy / workspace test | exit 0 / 0 / 0; 182 passed, 0 failed | все проверки |

Команды: `eval/e4-check.sh`, затем `eval/e4.sh`. В итоговом JSON совпадают `head_sha`, `compiled_head`, `training_head_sha`, `worktree_dirty=false`. Сетка повторена полностью на финальном коде до test-фазы; параметры после test не менялись. До замера SwiftPM потребовался доступ к кешу компилятора вне песочницы. Вывод замера — `eval/results/E4-eval-2026-12-14.txt`; полный вывод проверок — `E4-check-2026-12-14.txt`.

Известные ограничения:

- Cold median превышает обязательный порог. Предыдущий результат на `d63eab2` сохранён в `eval/results/E4-before-projection-2026-12-14.json`; он не является итоговой метрикой финального кода. Новых попыток настройки после итогового test не было.
- На историях с ObjC-источником F1 0,6333333333333333; на остальных — 0,972972972972973. Межъязыковое сопоставление остаётся E9; общий F1 рассчитан без исключения этих историй.
- Cold означает новый Tracker/Repo без SQLite-кеша; кеш файловой системы ОС не сбрасывается. Warm — lookup готового ответа в on-disk SQLite.
- Результат истории символа пока внутренний API; CLI символа и упаковка ответа относятся к E14 (ADR-28). Нормализация до E6 — текст без пробелов и комментариев. Модульные правила, разбиения и гигантские коммиты остаются E5.
- Файлы `E4-*-red.txt`, `E4-obsolete-tune.txt`, `E4-*-probe-*.json`, `E4-probe-*.json`, `E4-projection-tests.txt` и архивы before-projection — диагностические свидетельства предыдущих шагов; они не заменяют итоговый `E4-2026-12-14.json`.
- Пользовательские `.codex/agents/*.toml` не менялись и не включались в коммиты; временный статус по протоколу переносится в `/tmp` перед передачей verifier.


### E4 — доработка по проверке, раунд 2 — 2026-12-14

Исходный отчёт: `docs/work/reviews/E4.md`, коммит `42bcf37`. Область доработки — только FAIL №19,23,41,45. Коммиты: `5e8b56b` (падающие регрессии), `a8d8121` (исправления и scoped graph), `ae77a4c` (порог из нового train). Итоговые проверки и замер выполнены на `ae77a4cf06ae38fd15843605ec271494d3a2fc9e`; следующая фиксация содержит только результаты и документацию.

- В другом файле другой ключ даёт `MovedFile` + `Renamed`, включая смену контейнера без смены имени. Jaro-Winkler получает текст без межтокенных пробелов и комментариев, сохраняя литералы. Версия алгоритма — 3; полный разбор E2 и схема `swhy/1` не изменены.
- CLI диапазона получает историю выбранных символов E4; для `fx-rename` проверены точные даты/виды событий, перенос, метки, перегрузки, merge, повторные байты и JSON-схема. Snapshot E3 CLI обновлён на новые события E4; самостоятельная базовая линия E3 сохранена.
- Scoped graph строит историю старого пути от первого нужного узла, при выходе на другую merge-ветвь перестраивается от глобального старта. Эквивалентность полному графу проверена на fixture, но на эталоне отдельно не проверялась. Итоговый cold-порог не выполнен; ускорение не установлено. Причина регрессии F1 не установлена.
- ADR-32 описывает исправления и упаковку в существующую схему; ADR-33 — повторную калибровку после изменения текста сравнения. Параметры, tie-break и эталон после test не менялись.

Все цифры ниже — из `eval/results/E4-2026-12-14.json`, train — `E4-tune-2026-12-14.json`, check — `E4-check-2026-12-14.json`.

| Метрика | Значение | Порог |
| --- | --- | --- |
| Train, выбранные same/other | 0,75 / 0,50 | сетка 0,50…0,95, шаг 0,05 |
| Train micro-F1 | 0,9061662198391421 | максимизация F1 |
| Test micro-F1 | **0,8950617283950617 — FAIL** | ≥ 0,90 |
| Test TP / FP / FN | 145 / 7 / 27 | — |
| Baseline диапазона, F1 | 0,8013698630136986 | те же 25 test-методов |
| Baseline функции, F1 | 0,7702265372168284 | те же 25 test-методов |
| Cold median | **3657,3434589999997 мс — FAIL** | ≤ 3000 мс |
| Warm median | 0,115041 мс | ≤ 200 мс |
| Cold/populate/warm | идентичны | `cached_answers_identical=true` |
| fmt / clippy / test | exit 0 / 0 / 0; 186 passed, 0 failed | все проверки |

Команды: `eval/e4-check.sh`, затем `eval/e4.sh`. Совпали `head_sha`, `compiled_head`, `training_head_sha`, `worktree_dirty=false`. До итогового test полная train-сетка выбрала 0,75/0,50; это зафиксировано в константах и повторено на итоговом коде. Первая калибровка и check до фиксации порога сохранены отдельно как `E4-round2-calibration-2026-12-14.*` и `E4-round2-before-freeze-check.*`. Первый запуск со старым порогом остановился до test. Повторный полный check потребовался из-за изменения константы.

Не выполнены: исходный FAIL №45 (cold); ранее PASS №42 теперь ниже порога F1. Других правок после итогового test не было. Ограничения: точная атрибуция новых исторических событий строкам остаётся E7; до неё для событий, отсутствующих в E3, используются текущие строки выбранного символа внутри запроса. Подтипы Swift и `extracted_from` доступны во внутреннем API; окончательная упаковка остаётся E14. При предупреждениях истории строк CLI возвращает E3 с low confidence. Холодный замер выключает SQLite, но не кеш ОС. Пользовательские `.codex/agents/*.toml`, ТЗ, эталон и журналы `docs/agenticLog/`/`docs/changelog/` не менялись. MR/push/merge не выполнялись.


### E4 — продолжение, раунд 3 — 2026-12-14

Коммиты реализации: `8a0af1d` (индекс кандидатов и строгий cold checker), `4dc2de4` (правило равных хешей при возврате из extension и train-only freeze). Итоговые check/train/test выполнены на `4dc2de4749c2c3923c6a65e46e41fe923bafe6a4`, `ALGO_VERSION=5`. Эта запись и финальные результаты добавлены после test; исходники и параметры после test не менялись. Независимого verifier запускает пользователь после отчёта исполнителя; исполнитель его не вызывал. Старый `docs/work/reviews/E4.md` остаётся отчётом раунда 1.

Воспроизведённые причины и изменения:

- MinHash/LSH мог не вернуть короткое изменённое тело после смены контейнера, хотя Jaro–Winkler проходил заданный порог. `fx-symbol-short-move` сначала давал только Introduced в дату переноса (`E4-round3-red.txt`). Индекс дополнен postings локального имени и меток; кандидаты объединяются с LSH и проверяются прежним Jaro–Winkler. Точные ключи/тела, 64/16/4, виды символов и порядок кандидатов сохранены. Регрессия индекса проверяет исходный explicit `other=.50`, а не production `.90` (ADR-34, ADR-35).
- Возврат неизменённого метода из extension в тот же класс создавал SignatureChanged при равных ключе, пути и хешах. `fx-symbol-extension-return` сначала дал три даты вместо двух (`E4-round3-extension-red.txt`). Применено правило фазы 1; явный прямой MovedToExtension, реальные изменения тела/access остаются. Толкование пересечения правил записано в ADR-36 для независимой проверки.
- `cold_ok` теперь строго `<4000.0` мс по обновлённому наблюдателем ТЗ. Boundary-тест проверяет 3999.999 / 4000 / 4000.001. Оптимизаций первого запроса не делалось; алгоритм измерения не менялся.

Калибровки сохранены без переписывания provenance: v3 — `E4-round2-calibration-2026-12-14.json` и побайтовая копия прежнего frozen train `E4-v3-tune-2026-12-14.json` из `669b2d6`; v4 — `E4-round3-calibration-2026-12-14.{json,txt}`; v5 — `E4-tune-2026-12-14.json`. Train v4 остановил test защитой несовпадения констант. На итоговом v5 полная сетка 100 пар / 25 train-методов подтвердила same=0.75, other=0.9, train micro-F1=0.9061662198391421; затем guard разрешил единственный итоговый test всех 25 методов. Train/test-ID не пересекаются; tie-break, веса и эталон не менялись. Ни методы, ни классы, ни коммиты из метрики не исключены.

Все итоговые цифры — из `E4-2026-12-14.json`, train — `E4-tune-2026-12-14.json`, checks — `E4-check-2026-12-14.json`.

| Метрика | Значение | Порог |
| --- | --- | --- |
| Test micro-F1 | **0.897196261682243 — FAIL** | ≥ 0.90 |
| TP / FP / FN | 144 / 5 / 28 | — |
| Cold median | **6530.636624999999 мс — FAIL** | строго <4000 мс |
| Warm median | 0.14325000000000002 мс | ≤200 мс |
| Baseline диапазона, F1 | 0.8013698630136986 | те же 25 test-методов |
| Baseline функции, F1 | 0.7702265372168284 | те же 25 test-методов |
| Ответы cold/populate/warm | True | идентичны |
| fmt / clippy / workspace test | exit 0 / 0 / 0; 190 passed, 0 failed | обязательные проверки |

Команды: `eval/e4-check.sh`, затем `eval/e4.sh`, последовательно. Итоговый запуск exit 0 означает завершённый расчёт, а не выполнение критериев. `head_sha=compiled_head=training_head_sha`, `worktree_dirty=false`; JSON сохранён как выдал измеритель, SHA-256 `88f084786009eb17c807b9774846d4ce2c036e57b0190b8d031bf13839f82fd8`.

Известные ограничения и непроходящие критерии:

- F1 ≥0.90 и cold median <4000 мс не достигнуты. Самый долгий cold: `signal-ios-14`, 70827.776417 мс; причина роста времени не установлена, ускорение не предпринималось.
- В `signal-ios-46` остаются пять FP, история уходит в удалённый viewDidLoad; новое отсечение по override/имени или подбор по test не вводились. В срезе ObjC-origin остаются 22 FN; межъязыковой алгоритм относится к E9, но эти методы не исключены из общей метрики.
- Дополнительный против v3 FN: `signal-ios-48`, введение `5c2c48a75c4923b5bc32c755a3b8b81d8bfbf11a`. Два прежних FP `9d17d346` и `aa2e38a6` отсутствуют. Причина дополнительного FN отдельно не установлена: итог включает исправление индекса, train-порог и трактовку extension; контрольного разделения этих факторов не выполнялось.
- Прямое тело короткого fixture проходит при explicit `.50`; это не утверждение, что production `.90` свяжет любой такой перенос. Полнота/точность остаются ограниченными фактическими FP/FN. Полная атрибуция строк остаётся E7, ObjC→Swift — E9. Cold отключает SQLite, но не кеш ОС.
- Два перекрывшихся предварительных workspace-прогона конфликтовали за fixture-каталог; они остановлены. Приведённые выше 190/0 относятся к новому завершённому последовательному check, его полный лог сохранён. Повторов для выбора более благоприятного cold не было.

После итогового test изменены только документы и файлы результатов; новых настроек по test нет. `.codex/`, ТЗ, эталон, `docs/agenticLog/`, `docs/changelog/` и старый review не изменялись. Ветка — `feature/symbol-history`; push/merge/MR не выполнялись.

## E5 — переезды и гигантские коммиты (2026-12-15)

Пользователь подтвердил ручную приёмку E4 после слияния в main. Исторический результат проверки E4 сохранён.

- `3b33e41` — требования, fixture с 3000 файлами, разбиение, тесты. `c463e4f` — индекс ребра графа, OID, Rayon, модули, разбиение, версия истории 6 и ADR-37. `c4a5116` — измеритель.
- Команда `eval/e5.sh` на `c4651e9` записала [результат E5](../eval/results/E5-2026-12-15.json). В 12 модулей перенесены 3000 файлов. Для 20 из 20 правок найдены предшественники и события MovedModule, максимум холодного запроса 254,018 мс при лимите 10 с.
- Signal-iOS, ревизия `a690a26`, 4 коммита с более чем 1000 изменёнными путями. На 136 174 определениях найдено 136 170 предшественников (99,9971%). Четыре обрыва пришлись на `52f0015`. В двух коммитах отмечены файлы с ошибками разбора (10 и 28).
- Ограничения ADR-37. Измерение относится к первому родителю и включает новые символы. Тождественность найденных пар вручную не проверялась. Внутренние записи разбиения доступны через `SymbolHistory.splits`. Публичная схема `swhy/1` показывает для каждого такого символа moved_file. Для конфигурации поддерживаются префиксы путей.
- После первой проверки (пункт 7) в `c4651e9` исправлен квадратичный поиск назначений при разбиении. Версия алгоритма 7. Новые регрессии проверяют число обращений для одинаковых тел и пересекающихся корзин. Ограничения обратного поиска описаны в ADR-38.

## E6 — каноническая форма Swift и классификация изменений (2026-12-16)

- `a9b2e21` — контрольный список, fixture и проверки эквивалентности, классификации и CLI. `c3dffd6` — координаты 200 пар Signal-iOS и скрипт измерения. `b5bbc98` — канонизация по tree-sitter, хеши, классификатор и измеритель. `253a018` — классы в истории, фильтр выдачи и `swhy ignore-revs`.
- Команда `eval/e6.sh` требует локальный репозиторий E1 в `data/repos/Signal-iOS`, `xcrun swift-format` и `swiftformat` в PATH или в `target/e6-tools/`. Проверка форматтеров строит все fixture и обрабатывает один экземпляр каждого уникального Swift-блоба среди всех ревизий. Индексы ошибок fp_pairs и fn_pairs нумеруются с единицы без заголовка.
- Ограничения ADR-39 и ADR-40. Выборку размечал агент по diff без независимой проверки человеком. Это оценка бинарного класса на выбранных правках объявлений в одном проекте. Сопоставление опирается на синтаксис без разрешения типов, поэтому неоднозначные привязки и сложные варианты рефакторинга могут остаться смысловыми. До E7 используются границы выбранных символов. Список для git blame консервативен при неподдерживаемых форматах и merge-коммитах.
- [Первый результат на ca628a2](https://github.com/danilpapa/swhy/blob/362fd36/eval/results/E6-2026-12-16.json). Из 200 пар правильно распознаны 74 технические и 122 остальные. Ложное срабатывание в паре 134, пропуски в парах 65–67. Precision 0,9867 при требовании ≥ 0,95, recall 0,9610 при требовании ≥ 0,85. Подтип concurrency найден в 6 парах, технических среди них 0. Для 6144 версий файлов (3092 уникальных блоба) каноническая форма сохранилась после каждого из двух форматтеров, swift-format 6.2.0 и swiftformat 0.64.8.
- [Повторный замер на abc93ab](https://github.com/danilpapa/swhy/blob/cd6438e/eval/results/E6-2026-12-16.json) после исправления одной метки по правилам E1 (см. ADR-39). В паре 134 удалён только `self.`. Классификатор и пороги не менялись. TP 75, TN 122, FP 0, FN 3 (пары 65–67). Precision 1,0 и recall 0,9615. Результаты для конкурентности и форматтеров совпали с первым прогоном.
- После первой проверки добавлены регрессии в `cb41e5d`. Исправления `d491a04` учитывают области видимости, условную компиляцию, импорты и комментарии. Для E6 удаление `self.` относится к Refactoring (ADR-40). [Замер на 42aa05f](https://github.com/danilpapa/swhy/blob/ea08fe8/eval/results/E6-2026-12-16.json) дал TP 74, TN 123, FP 0, FN 3. Точность 1,0, полнота 0,9610. Все 6 изменений concurrency видимы. Каждый форматтер прошёл 3092 проверки. В отдельном прогоне workspace прошли 206 тестов.
- По замечаниям второго раунда `d158e09` воспроизводит проблемы с интерполяцией и распаковкой кортежей. Исправление `cda226d` учитывает выражения внутри строк в канонической форме, при переименовании и в `ignore-revs`. Привязки вложенных кортежей и нескольких переменных в одном объявлении получают номера по порядку. Версии разбора и истории — 4 и 10.
- [Замер на cda226d](https://github.com/danilpapa/swhy/blob/1971ded/eval/results/E6-2026-12-16.json) на той же агентной разметке дал TP 74, TN 123, FP 0, FN 3 (пары 65–67). Precision 1,0 и recall 0,9610. Все шесть изменений concurrency остались видимыми. На 3092 уникальных версиях Swift-файлов оба форматтера сохранили каноническую форму. Ручная проверка человеком по §590 остаётся открытой.
- По замечаниям третьей проверки тесты `a976a14` и `39ca2fe` покрывают вложенные функции, условные привязки, switch, catch и именованные захваты замыканий. В `7725c84` обновлены области видимости локальных имён. Дополнительная регрессия `60c72e6` воспроизводит синтаксическую ошибку tree-sitter на разделителе после вложенной функции с пробелом перед точкой с запятой. В `80436d9` классификатор повторно разбирает такие объявления (ADR-40). Версия истории 12, версия разбора 4.
- [Замер на 80436d9](../eval/results/E6-2026-12-16.json) на прежней агентной разметке дал точность 1,0 и полноту 0,9610 (74 TP, 123 TN, 0 FP, 3 FN). Технических среди шести изменений concurrency нет. По 3092 проверки прошли для каждого форматтера. Метки в выборке не менялись. Для приёмки §590 требуется разметка человеком.

## E7. Атрибуция строк внутри символа (2026-12-16)

- Ветка `feature/e7` от `1a1103e` по прямому заданию пользователя. Статусы проверок E4 и E6 не менялись.
- `e8adb0e` добавляет fx-lines с проверкой каждой строки. `654d4d6`, `fac1a8a` и `1fd6137` добавляют цепочки версий строк, якоря E2, поиск по ханкам, токенам и потомкам, распознавание миграций Swift, LHDiff и кеш line_origin. Версия алгоритма 3. Для целого символа CLI сохраняет события E3 на удалённых диапазонах, для части символа показывает затронутые живые строки. Низкая уверенность и изменения конкурентности остаются видимыми. Схема swhy/1 прежняя.
- `172b79a` и `248213b` добавляют эталон и сравнение с Git на тех же строках (ADR-41). Разметку сделал агент. На test E1 доступно меньше подходящих строк, чем ориентир ТЗ. При слиянии каждой строке выбирается один родитель. Миграции сопоставляются синтаксически, область применимости описана в ADR-42.
- [Замер](../eval/results/E7-2026-12-16.json) на `1fd6137` — 212 из 241 (87,97 %), `git blame -w -M -C` — 188 из 241 (78,01 %). Порог 85 % пройден. Из 247 доступных строк 25 методов взяты 241 строка 20 методов. Ориентир около 400 строк не достигнут.
- [Проверка E7](work/reviews/E7.md) от 2026-12-18 на `b6d06d5` — REJECTED, 42 из 43 пунктов. Открыт №41, объём эталона. Пройдены fmt, clippy и 224 теста. Метрики воспроизведены.

## E8. Тип коммита и задачи из трекера (2026-12-18)

- Ветка `feature/e8` от `a820e24`. Этап выполняется после слияния E6 и E7, их статусы REJECTED сохранены. По решению пользователя измерения проводятся на Signal-iOS.
- `e2ca011` добавляет Git-фикстуру и ожидаемые ответы трекеров. В `3521c0f` и `2ff6279` реализованы правила E8, Jira Cloud и Data Center, GitHub REST и GraphQL, локальный адаптер модели и SQLite-кеш. В `bbc2eba` дерево каталога исключено из списка изменённых файлов после воспроизведения ошибки на вложенном project.pbxproj. Версия классификатора 2. `c723b45` обновляет снимки CLI для схемы swhy/1. Решения и ограничения описаны в ADR-44 и ADR-45.
- Разметка `bb2727d` выполнена агентом, человеческой проверки нет. Скрипт `eval/e8.sh` из `f6646fa` оценивает последние 200 коммитов без слияний на закреплённой ревизии без сетевых обращений. [Замер на bbc2eba](../eval/results/E8-2026-12-18.json) зафиксирован в `ff75d20`. Bugfix — 23 TP, 0 FP, 10 FN, 167 TN. Точность 1,0 при пороге 0,85, полнота 0,697 ниже порога 0,75. По одним ключевым словам точность 0,8846 и полнота 0,697. Локально найдено 0 связанных задач на 200 коммитов. Это ограничение офлайн-выборки, покрытие GitHub и Jira в ней не измерялось.
- После первого раунда проверки в `9dba971` добавлены два теста на записях REST GitHub и Jira. Исправлен обрыв описания задачи на точке внутри ссылки (ADR-46). Повторный запуск `eval/e8.sh` на `9dba971` дал те же 200 предсказаний и метрики, в JSON изменился только head_sha.

## E9. История метода через переписывание ObjC → Swift (2026-12-19)

- Ветка `feature/e9` от `baa3797` по заданию пользователя. Статус предыдущей проверки E8 сохраняется.
- В `2ad0a77` появились поиск предшественника по имени, селектору и скелету, исключения для сгенерированных файлов, переход истории символа E4 на ObjC и проверка границы строк E7. Версия алгоритма истории 13. Решения по кандидату и замеру описаны в ADR-47 и ADR-48.
- В `1a76c30` зафиксированы 155 пар файлов Signal-iOS и 200 пар методов с разметкой агента. Проверка человеком остаётся открытой. Скрипт `eval/e9.sh` в `3eb6f50` выбирает на 100 обучающих парах веса 0,25 / 0,20 / 0,40 / 0,10 / 0,05 и порог 0,4.
- [Замер на 100 проверочных парах](../eval/results/E9-2026-12-19.json) внутри известной пары файлов формы A даёт 81 верное совпадение, 19 отказов и 0 неверных совпадений. Точность 1,00 и полнота 0,81 при порогах 0,80 и 0,60. Точность поиска самого файла в истории не измерялась. Переходы A, B и C проверены на `fx-objc`.
- **E9 принят пользователем 19 декабря 2026 года (ACCEPTED).** Исходный вердикт [проверки E9](work/reviews/E9.md) на `f998dd0` — REJECTED. Все 244 теста прошли. Без ручной проверки соответствий нельзя подтвердить пороги на золотом эталоне.

## E10. Защитные строки (2026-12-19)

- Ветка `feature/e10` от `c7355a1`. В `5998d9a` зафиксирован `fx-protect` с добавлением guard, результатом SwiftFormat 0.64.8, переименованием метода и переносом между модулями. Проверяется атрибуция на каждой ревизии.
- В `c397614` добавлены поиск исправлений по цепочкам E7 с типами E8, группировка диапазонов в `swhy protected` и заполнение `protected_lines` в обычной истории swhy/1. В `ad662f1` учтены многострочные вызовы логирования, добавлены проверки CLI, границы 0,7 и более раннего исправления в `fx-protect-low`. Критерии уверенности и формат описаны в ADR-49.
- Предварительные метки агента в `fb22ac7`, скрипт `python3 eval/e10.py` в `cb1d340`. [Повторный замер на ad662f1](../eval/results/E10-2026-12-19.json) дал 37 TP, 0 FP, 50 TN и 13 FN. Точность 1,00 и полнота 0,74 при порогах 0,80 и 0,70. Измерена бинарная классификация на целевой выборке из 100 строк Swift без трекера. Ручная проверка человеком остаётся открытой (ADR-50).
- Анализ ограничен строками с символом E7. Ошибки происхождения E7 и пропуски Bugfix у E8 могут менять ответ. Разметка не проверяет достоверность объяснения и SHA каждого исправления.
- [Независимая проверка E10](work/reviews/E10.md) на `c35f7c3` — **REJECTED**. Форматирование, Clippy и 250 тестов прошли при отдельном запуске. Для приёмки нужны ручная разметка 100 строк и подтверждение обоих порогов на ней.

## E11 — цепочки регрессий, 2026-12-20

Ветка `feature/e11`, [PR #10](https://github.com/danilpapa/swhy/pull/10). Коммиты `76b4c4c`…`b348717` добавили fixture, R-SZZ с E7, сведения из Jira и GitHub, кеш по SHA и поля `caused` и `broke_before`. Методика и ADR-51/52 в `908a368`, [результаты замера](../eval/results/E11-2026-12-20.json) в `bdde1fc`. В `fx-chain` правка индекса IOS-100 связана с исправлением падения IOS-200 через перенос метода в другой файл. До первой проверки локально прошли fmt, Clippy и 256 тестов.

Предварительный N6 на Signal-iOS даёт 17 из 100 исправлений, у которых алгоритм выбрал другое исправление. Источник найден в 91 случае. Численно 17 % входит в приведённый в ТЗ диапазон Yin et al. (14,8–24,4 %) и ниже диапазона Park et al. (22,5–32,8 %). Определения и знаменатели различаются. Это оценка на выборке, причинную связь нужно проверить отдельно.

На других 100 парах из сообщений точность и полнота B-SZZ составили 74,7 % и 71 %, E7 — 76,4 % и 68 %. В выборке 94 отмены коммитов, размер ограничен 250 удалёнными строками Swift. Два разметчика ещё не проверили пары. Приёмка E11 открыта, как и проверки E7, E8 и E10. Реализация сделана на основе main до окончательной приёмки предыдущих этапов.


После первой проверки (`cfe7517`) в `57d878a` добавлены таблица regressions с готовыми связями, обработка ошибок разбора в обеих ревизиях и сравнение в metrics.comparison. Исправление теста в `285f9ea` не меняет анализ. Повторный замер в `81b9ae9` дал прежние метрики. Предупреждения разбора сохранены для 26 исправлений N6 и 16 пар. Все эти случаи входят в расчёт.

В `540be08` низкая уверенность при ошибках разбора распространяется и на событие истории. Интеграционный тест проверяет ответ на строку 3 в fx-chain-parse. Повторный запуск eval/e11.py на этом коммите изменил только head_sha.

[Повторная проверка E11](work/reviews/E11.md) на `c9474cd` подтвердила 257 тестов без ошибок. Вердикт REJECTED из-за порядка приёмки E10 и отсутствия проверки пар двумя людьми.

## E12 — связь защитных строк с тестами, 2026-12-28

- В [PR #11](https://github.com/danilpapa/swhy/pull/11) добавлена команда `swhy tests <file> <start>-<end>`. Без флага она ищет тесты по Git и читает сохранённые результаты. С `--verify` проверяет покрытие и откатывает фрагмент исторического исправления в отдельном рабочем дереве.
- В `fx-tests` на строке 2 метод XCTest `testNegative()` получил `guarding`, а функция Swift Testing `positive()` получила `covered`. Проверены устаревание, переезд теста, окно в 14 дней и расширение по PR.
- [Signal-iOS](../eval/results/E12-2026-12-28.json) дал 0 из 37 строк со связью по истории на выборке E10. Отдельно две строки из исправлений с тестами дали 13 связей. У 17 файлов есть предупреждения разбора.
- Прошли `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` и `cargo test --workspace` (268 тестов). Решения описаны в ADR-53–56. Приёмка E11 остаётся открытой. Обработчик MCP запланирован на E14.
- В Xcode 26.0 сборку Signal блокируют недоступные API AuthenticationServices в `PasswordManagerManager.swift:51,56`. Доля подтверждённых связей и медиана времени остаются неизвестными. [Проверка E12](work/reviews/E12.md) также учитывает незакрытую приёмку E11.

## E13 — проверка перед коммитом (2026-12-30)

[PR #12](https://github.com/danilpapa/swhy/pull/12). Коммиты b267105, 9acb5c8, e7eedfd и 9a50890 добавляют `swhy guard`, режимы отказа, хук и MCP `check_change`. 7e2beb5 и 5cef398 оптимизируют выборку и выделяют рабочие потоки для разбора истории. На fx-chain диф A возвращает код 1. Проверки fmt, clippy и 276 тестов прошли.

[Замер 05d7137](../eval/results/E13-2026-12-30.json) на коде 5cef398. 38 предупреждений на 100 парах-кандидатах E11 (81 уникальный A), 146 на 500 контрольных коммитах (29,2 %). **E13 принят пользователем 30 декабря 2026 года (ACCEPTED)** после проверки разметки. Результаты исходного замера сохранены. На крупных правках возможен долгий обход истории. См. ADR-57–59 и [проверку](work/reviews/E13.md).

## E14 — форматы ответа, CLI и MCP (2026-12-30)

- Коммиты d824dc0, d88d2f8 и f3a536b добавили `--format compact|full|text`, поиск по `symbol`, бюджет ответа и четыре типизированных инструмента MCP. `full` показывает до 30 строк на событие. При сравнении с первым родителем для нового пути иногда доступна только новая сторона. При отсутствии привязки фрагмент пуст. См. ADR-60–62.
- В dc34d97 и c86e167 зафиксированы снимки и [результаты воспроизведения](../eval/results/E14-2026-12-30.json). Команда `python3 eval/e14.py` строит каждый репозиторий заново и дважды запрашивает один диапазон из снимка. 24 из 24 ответов совпали со снимками и между запусками. Максимум 1426 байт, около 407,43 токена при пороге 1500.
- Процессный тест сверил `structuredContent` и текстовый JSON. MCP Inspector 2.21.0 в режиме CLI перечислил четыре инструмента без ошибок и вызвал `code_history` в fx-chain. Были предупреждения совместимости для nullable и формата uint32. По уточнению пользователя клиентом служит Codex. В f423862 и 7e46f51 сохранены [инструкция](mcp.md) и [завершённый вызов из Codex](../eval/results/E14-codex.json). Строку 3 в Sources/UI/Cell.swift защищает IOS-200.
- Прошли `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` и `cargo test --workspace`. Всего 281 тест, включая один doctest, без падений.

## E15 — приложение на Tauri (2027-01-01)

- В [PR #14](https://github.com/danilpapa/swhy/pull/14) коммиты 171aac3, a86675c, 64a53e9 и 8493cd8 добавили демонстрационный проект с XCTest, сбор данных для таймлайна, CodeMirror и команды Tauri. В beab9fb и 03dddfa добавлены проверка успешного запуска теста, каналы для больших ответов, подсветка диапазона и метки коммитов. В 61f44f9 добавлен значок ICNS для упаковки.
- Прошли проверка типов, сборка Vite, `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings` и `cargo tauri build --bundles app` из app. На macOS открыто окно swhy с зоной перетаскивания.
- [Повтор сценария и снимки](agenticLog/MR-16-E15-tauri.md) используют Chrome и ответы ядра. В fx-chain на третьей строке видны IOS-100 → IOS-200, щит и тест guarding после явной проверки. На Signal-iOS в HydratedMessageBody.swift:167 видны щит и тест history. Цепочка и guarding на этой строке не подтверждены. Ограничение сборки тестов Signal описано в E12.
- В `cargo test --workspace` прошли 284 теста, включая запуск XCTest через команду run_tests. Падений нет. Оба прогона GitHub Actions для 4ca2584 прошли.
- 2 января 2027 после первого раунда проверки в 60e56bc добавлена локальная карточка задачи при отсутствии URL (ADR-65). Повторно прошли fmt, clippy, сборка UI и .app, оба браузерных сценария и все 285 тестов workspace. [Повторная проверка](work/reviews/E15.md) закрыла пункт 22. Пункт 35 по Signal-iOS остался открытым, вердикт REJECTED.

## Повторная проверка E11, E12, E15 (2027-01-02)

- **E11.** В ee159fe и 4024547 агент проверил 100 пар. [Пересчёт](../eval/results/E11-review-2027-01-02.json) на 6 отобранных случаях даёт 6 совпадений у swhy и 5 у B-SZZ. Выборка мала, второго разметчика не было. См. ADR-66.
- **E12.** В fb1afef добавлен поиск непрерывной истории теста по ключу с учётом перемещения файла. В отдельном клоне SwiftPM подтвердил [одну связь из одной](../eval/results/E12-spm-2027-01-02.json), медиана повторных запусков 15,769 с. Ограничения сборки всего приложения остались. См. ADR-67.
- **E15.** В a903d88 окно показывает [цепочку кандидатов](screenshots/E15-signal-time.png) для IOS-2364 на a690a26d. В обоих коммитах меняется testTimeIntervals. Уровень связи на этой ревизии — history. См. ADR-68.

**Решение пользователя от 2 января 2027 года.** E11, E12 и E15 приняты с описанными выше отклонениями (ACCEPTED). Первоначальные результаты проверок сохранены.

## E16 — бенчмарк задач-ловушек (2027-01-02)

[PR #16](https://github.com/danilpapa/swhy/pull/16) поверх PR #15. В ab3dc04 добавлены 15 синтетических задач, в 42ff7bf и 6ad4334 — отбор историй, изоляция и проверка, в 464eb93 и f9be6d7 — изменения запуска Linux. [Замер](../eval/results/E16-2027-01-02.json) подтвердил guarding для 15 из 15 задач. На базе падает только testIssue, с D только testHidden, с E проходят все четыре теста. Проверено 45 стадий. На 6 стадиях понадобилось 10 повторов после тайм-аута.

Основной порог 8 реальных задач не достигнут. Реальных 0. Применён резервный сценарий из ТЗ, ограничения в ADR-69–70. Прошли fmt, clippy, 286 тестов workspace и 6 тестов инфраструктуры Python. [Журнал](agenticLog/MR-18-E16-benchmark.md).
