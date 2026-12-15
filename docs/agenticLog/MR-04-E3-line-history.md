[← MR #3](MR-03-E2-parsing.md) · [Все MR](README.md) · [Для человека](../changelog/MR-04-E3-line-history.md) · [MR #5 →](MR-05-E4-symbol-history.md)

# MR #4 · E3 — Слой git и история строк v0

> **Одной фразой:** `swhy <file> <a>-<b>` впервые отвечает на главный вопрос — какие коммиты меняли эти строки. Пока на уровне текста, как `git log -L`, но со своим обходом, переносом строк, кешем и ответом `swhy/1` с JSON-схемой.

| | |
|---|---|
| Влит | `6be9ca7` (локальный merge, 2026-11-29) |
| Ветка | `feature/git-line-history` |
| Коммиты | 17 (`39b2f6c..a506289`): правка ТЗ, 13 коммитов этапа, 2 отчёта проверки, changelog |
| Объём | 39 файлов, около 12 700 строк; из них 3900 — JSON замера |
| Проверка | раунд 1 — 29 из 31, провалы №14 (нет JSON-схемы, лишний `moves[].commit`) и №18 (нет `confidence: low`); раунд 2 — 22 из 22 — [отчёт](../work/reviews/E3.md) |

## Коротко

- **Слой git на gix.** Открытие репозитория, чтение файла в любой ревизии, список коммитов файла (быстрый путь через `git log`), поиск старого имени при переименовании.
- **История строк v0.** Порт правил `git log -L` из `line-log.c` поверх ханков imara-diff: какие коммиты задели строки, куда строки сдвигались, merge — по каждому родителю.
- **Команда `swhy <file> <a>-<b> [--rev]`** и `swhy cache stats|clear|warm`. Ответ — JSON `swhy/1`, ошибки — `{"schema","error"}` с кодом выхода 3.
- **Кеш.** Таблицы `file_commits` (граф файла по SHA старта) и `line_history` (готовый ответ) рядом с `parse` из E2.
- **JSON-схема ответа** генерируется из типов (schemars), каждый ответ в тестах проверяется по ней.
- **ТЗ поправлено** решением пользователя: оба критерия — на Signal-iOS вместо трёх репозиториев и WordPress-iOS (`39b2f6c`).

## Было → стало

```
crates/swhy-core/src/
~ git/repo.rs      заглушка → Repo: discover/open через ThreadSafeRepository, blob_at, commit_info
~ git/walk.rs      заглушка → path_commits, find_rename, build_graph (FileGraph), line_history
~ git/diff.rs      заглушка → hunks (imara-diff), RangeSet, порт line-log.c: touched, map_across
~ git/mod.rs       объявления модулей
~ query.rs         заглушка → Request, run_history, history_response, query, warm
~ response.rs      заглушка → ответ swhy/1: History, EventOut, MoveOut, ErrorResponse
+ schema.rs        генерация JSON-схемы и свой валидатор
~ cache.rs         + таблицы file_commits, line_history
~ model.rs         + derive JsonSchema
crates/swhy-core/tests/history.rs          + 12 приёмочных тестов
crates/swhy-cli/
~ src/main.rs      + история строк, подкоманда cache
+ tests/history.rs, tests/snapshots/       7 тестов, 2 snapshot (insta)
crates/swhy-eval/
+ src/linelog.rs   замер v0 против git log -L и времени запроса
~ src/main.rs      + line-history

+ docs/schema/swhy-1.schema.json           схема ответа
+ fixtures/fx-history.sh                   18 коммитов: сдвиги, переименования, merge
~ fixtures/lib.sh                          + fx_merge_start
+ eval/e3.sh, eval/results/E3-2026-11-29.json
~ Cargo.toml       + gix 0.90.0, imara-diff 0.2.0, schemars 1, insta 1.49.0
~ docs/TZ.md       критерии E3 на Signal-iOS
~ docs/decisions.md  + ADR-20…27
```

Используются разбор и кеш `parse` из [MR #3](MR-03-E2-parsing.md): поле `symbols` ответа — символы, которые пересекают запрошенные строки.

## Как это работает

### Запрос истории

```mermaid
flowchart TD
    CLI["swhy file a-b --rev"] --> Q["query::query → run_history"]
    Q --> R["Repo::discover, resolve(rev)"]
    Q --> LH{"line_history<br/>в кеше?"}
    LH -- да --> OUT["history_response → JSON swhy/1"]
    LH -- нет --> G{"file_commits<br/>в кеше?"}
    G -- нет --> B["build_graph:<br/>path_commits + find_rename"] --> W
    G -- да --> W["walk::line_history:<br/>перенос строк по графу"]
    W --> S["запись line_history"] --> OUT
```

1. **Вход.** `history` (`crates/swhy-cli/src/main.rs:106`) собирает `Request` и вызывает `query::query` (`query.rs:270`) → `run_history` (`query.rs:152`). Ошибка → `ErrorResponse` и код выхода 3.
2. **Список коммитов файла** — `path_commits` (`walk.rs:108`). С фичей `git-cli-fastpath` (по умолчанию) — `git log --format=%H --full-history <старт> -- <путь>` (`git_log_path`, `walk.rs:127`); без неё — `gix_path_commits` (`walk.rs:186`): коммит берётся, если запись по пути отличается хотя бы от одного родителя.
3. **Граф файла** — `build_graph` (`walk.rs:356`): у каждого коммита списка — рёбра к родителям. Если в родителе файла нет, `find_rename` (`walk.rs:236`) ищет старое имя через `diff_tree_to_tree` с `Rewrites { percentage: Some(0.5), limit: 0 }`. Граф кешируется в `file_commits` по (SHA старта, путь, `WALK_VERSION` = 2).
4. **Перенос строк** — `walk::line_history` (`walk.rs:1180`). Коммиты обходятся в топологическом порядке. Для каждого: ханки `diff::hunks` (`diff.rs:69`, Histogram + `postprocess_lines`) → `touched` (`diff.rs:149`) — какие ханки задели строки → `map_across` (`diff.rs:221`) — где строки были в родителе. Задетые строки дают событие коммита (`TextChange`, `walk.rs:486`): `introduced`, если все задевшие ханки только добавляют строки, иначе `body_changed`.
5. **Merge** — по правилу `process_ranges_merge_commit` из git: если относительно какого-то родителя строки не задеты, идём только по нему, merge в историю не попадает.
6. **Ответ** — `history_response` (`query.rs:222`): события по дате автора, SHA сокращён до ≥ 7 знаков, `moves` — переименования файла, `symbols` — символы E2 на этих строках. Результат пишется в `line_history`.

### Нечитаемые ревизии

Если родитель не читается (граница неглубокого клона), коммит сравнивается только с читаемыми родителями, а событие получает `confidence: low`. Если не считается диф самого коммита — событие `body_changed`/`low` на все дошедшие строки (ADR-27). Предупреждения `revision_unreadable` хранятся в узлах графа (`GraphNode::warnings`, `walk.rs:297`), поэтому ответ одинаков при свежем графе и при графе из кеша.

### Замер

`eval/e3.sh` → `swhy-eval line-history` (`crates/swhy-eval/src/linelog.rs`): 100 случайных диапазонов (зерно `20261129`, длина 1–40 строк) по всем Swift/ObjC-файлам Signal-iOS на `a690a26d`. Для каждого сравниваются множества коммитов v0 и `git log -L`, время первого запроса (после `swhy cache clear`) и повторного.

| Метрика | Значение | Порог ТЗ |
|---|---|---|
| совпадение множеств с `git log -L` | 88 из 100; 12 разобраны в ADR-25 | совпадение, расхождения разобраны |
| первый запрос: медиана / максимум | 1354 мс / 3135 мс | ≤ 10 с |
| повторный запрос: медиана / максимум | 11 мс / 25 мс | ≤ 200 мс |
| `git log -L` на тех же диапазонах: медиана | 574 мс | — |
| ответы первого и повторного запроса побайтово равны | да | — |

## Разберёмся

<details>
<summary><b>Как <code>git log -L</code> переносит строки и что значит «порт <code>line-log.c</code>»</b></summary>

`git log -L 40,45:file` идёт от нового коммита к старому. В каждом коммите он сравнивает файл с родителем и получает ханки — куски «было N строк здесь → стало M строк там». Дальше три правила:

- ханк **задевает** строки, если его новая сторона пересекается с ними — коммит попадает в историю;
- в родителе отслеживается **вся старая сторона** задетых ханков: строки «пришли» оттуда;
- незадетые строки просто **сдвигаются** на сумму размеров ханков выше.

`diff.rs` повторяет эти правила построчно по исходнику git 2.46.1 — включая неочевидную особенность цикла `diff_ranges_filter_touched`: ханк, который начинается ровно на конце одного диапазона и заходит в следующий, не считается задевающим (ADR-20). Property-тест `tracked_gives_the_same_lines_as_the_port_of_git` (`diff.rs:602`) сверяет перенос на 3000 случайных пар файлов.
</details>

<details>
<summary><b>Почему 12 диапазонов из 100 расходятся с git — и почему это не ошибка</b></summary>

Правила те же, а ханки разные. ТЗ требует считать ханки алгоритмом Histogram из imara-diff, а `git log -L` использует свой xdiff с Myers без эвристики отступов. Один и тот же переход «было → стало» два алгоритма иногда режут по-разному: Histogram видит «вставили 26 строк», Myers — «заменили 3 строки на 9». От этого зависит, куда история уходит дальше.

Замер проверяет это прямо: на каждом расхождении v0 запускается ещё раз, но на ханках самого git (`git diff --no-index --diff-algorithm=myers --no-indent-heuristic`). Во всех 12 случаях множество становится ровно как у git (`mismatches_explained_by_xdiff`). Значит, обход, merge, переименования и перенос совпадают с git на всех 100 диапазонах. В части случаев ответ Histogram даже ближе к смыслу: в диапазоне 28 git приписывает новому `switch` историю тела другой функции (ADR-25).
</details>

<details>
<summary><b>Граф файла и топологический порядок</b></summary>

Список коммитов из `git log -- path` — это не цепочка: у merge два родителя, а коммиты, не трогавшие файл, пропущены. `build_graph` превращает список в граф: для каждого коммита — ребро к ближайшему коммиту списка ниже по цепочке первых родителей, или пометка «в родителе файла нет» с найденным старым именем.

Обход идёт в топологическом порядке (алгоритм Кана): коммит обрабатывается только после всех детей. Иначе строки, пришедшие в коммит из двух веток, учитывались бы дважды или терялись. Граф кешируется целиком в `file_commits`, поэтому второй запрос к тому же файлу не строит граф и не вызывает `git log` заново (тест `the_list_of_commits_of_a_file_is_cached_by_start_sha`).
</details>

<details>
<summary><b>Два уровня кеша: почему повторный запрос — 11 мс</b></summary>

`file_commits` хранит граф файла: список коммитов и рёбра. Его одного не хватило: на больших файлах повторный запрос всё равно читал бы блобы и считал ханки по всем коммитам и не укладывался в 200 мс. Поэтому есть второй уровень — `line_history`: готовый ответ по ключу (старт, путь, строки, алгоритм, `WALK_VERSION`). Это прямо следует из постоянного правила ТЗ «всё считается по запросу, результат кешируется» (ADR-21).

Ключ по SHA старта, а не по `HEAD`, поэтому записи не устаревают: новый коммит — новый старт и новая запись. Устареть может только алгоритм, для этого в ключе `WALK_VERSION`.
</details>

<details>
<summary><b>JSON-схема из типов и свой валидатор</b></summary>

Постоянное правило ТЗ: формат ответа меняется только вместе с JSON-схемой, версией `schema` и snapshot-тестами. В раунде 1 схемы не было — это провал №14.

Теперь схема генерируется из Rust-типов ответа крейтом `schemars` (`schema.rs:24`) и лежит в `docs/schema/swhy-1.schema.json`. Тест `the_schema_file_is_the_schema_of_the_response_types` падает, если файл разошёлся с типами, — значит, любое изменение формата видно в диффе. У каждого объекта `additionalProperties: false`, поэтому лишний ключ (как `moves[].commit` в раунде 1) не пройдёт.

Валидатор свой, около 165 строк (`validate`, `schema.rs:47`): он понимает ровно те ключевые слова, которые выдаёт schemars, а незнакомое считает ошибкой. Крейт `jsonschema` отвергнут: его нет в ТЗ, и он тянет десятки зависимостей (ADR-26).
</details>

## Изменено и удалено

| Файл | Было | Стало |
|---|---|---|
| `git/*.rs`, `query.rs`, `response.rs` | заглушки из MR #1 | реализация, около 3400 строк |
| `cache.rs` | таблица `parse` | + `file_commits`, `line_history`; `TABLES` |
| `crates/swhy-cli/src/main.rs` | `--version`, `mcp` | + `swhy <file> <a>-<b> [--rev]`, `swhy cache stats|clear|warm` |
| `model.rs` | — | `derive(JsonSchema)` на типах, которые входят в ответ |
| `fixtures/lib.sh` | `fx_merge` | + `fx_merge_start`: merge без коммита, чтобы merge-коммит сам менял строки |
| `docs/TZ.md` | критерии E3: 3 репозитория, WordPress-iOS | Signal-iOS на SHA из `eval/repos.toml` (`39b2f6c`) |

Удалено: ничего.

## Решения (ADR)

| ADR | Суть |
|---|---|
| ADR-20 | v0 = построчный порт правил `line-log.c` на ханках imara-diff; merge по `process_ranges_merge_commit`; топологический порядок |
| ADR-21 | граф файла; таблицы `file_commits` и `line_history`; `fx_merge_start` |
| ADR-22 | поиск старого имени: `diff_tree_to_tree` без копий, по каждому родителю merge |
| ADR-23 | поля ответа v0, SHA ≥ 7 знаков, коды ошибок и код выхода 3, `swhy cache` |
| ADR-24 | определения замера: выборка, базовая линия, как мерится время |
| ADR-25 | разбор 12 расхождений: все из-за алгоритма диффа, Histogram оставлен по ТЗ |
| ADR-26 | JSON-схема из типов (schemars), свой валидатор, `moves` без `commit` |
| ADR-27 | когда событие получает `confidence: low`; предупреждения хранятся в графе |

## Тесты

169 тестов (+47).

| Где | Сколько | Что проверяют |
|---|---|---|
| `crates/swhy-core/tests/history.rs` | 12 | `blob_at` против `git show`; быстрый путь = обход gix = `git log`; merge; поиск старого имени; все 862 диапазона `fx-history` = `git log -L`; кеш графа; неглубокий клон и потерянный блоб → `low` |
| `crates/swhy-core/src/git/diff.rs` | 12 | правила переноса, включая особенность git; property-тест на 3000 пар |
| `crates/swhy-cli/tests/history.rs` | 7 | snapshot ответа; одинаковые байты; все коды ошибок; `--rev`; путь кеша и `swhy cache`; `low` в CLI |
| `crates/swhy-core/src/schema.rs` | 5 | файл схемы = схема из типов; ответы всех форм проходят; пример из ТЗ проходит; 12 неверных ответов отвергнуты |
| `crates/swhy-eval/src/linelog.rs` | 5 | выборка диапазонов, разбор ханков git |
| прочее | 6 | `repo.rs`, `response.rs`, `query.rs`, разбор аргументов CLI |

Каждый ответ `swhy` в тестах CLI дополнительно проверяется по JSON-схеме (`answer_of`, `crates/swhy-cli/tests/history.rs:72`).

## Ключевые файлы

| Файл | Зачем |
|---|---|
| `crates/swhy-core/src/git/walk.rs` | список коммитов, граф файла, история строк |
| `crates/swhy-core/src/git/diff.rs` | ханки и перенос строк по правилам git |
| `crates/swhy-core/src/query.rs` | запрос → ответ, связь с кешем и разбором |
| `crates/swhy-core/src/response.rs` | формат ответа `swhy/1` |
| `docs/schema/swhy-1.schema.json` | JSON-схема ответа |
| `fixtures/fx-history.sh` | история с известным ответом для v0 |
| `crates/swhy-eval/src/linelog.rs` | замер против `git log -L` |

## Осталось на потом

- 12 из 100 диапазонов расходятся с `git log -L` из-за алгоритма диффа; учёт строк по смыслу — задача E7.
- Первый запрос мерился без сброса файлового кеша ОС.
- Событие `body_changed`/`low` у коммита с нечитаемым диффом может стоять на строках, которые коммит не трогал. На Signal-iOS этот случай не встречается, он покрыт только тестами на fixture.
- Две ветки истории, сходящиеся на разных путях, обходятся отдельно.
- `type` у событий пока всегда `unknown`: тип коммита — этап E8.

---

[← MR #3](MR-03-E2-parsing.md) · [Все MR](README.md) · [Для человека](../changelog/MR-04-E3-line-history.md) · [MR #5 →](MR-05-E4-symbol-history.md)
