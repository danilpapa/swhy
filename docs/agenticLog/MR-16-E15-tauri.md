[← MR #15](MR-15-E14-response.md) · [PR #14](https://github.com/danilpapa/swhy/pull/14) · [Все этапы](README.md) · [Для человека](../changelog/MR-16-E15-tauri.md)

# MR #16 · E15 — Окно истории на Tauri 2

Ветка `feature/tauri-history` → `main` · [ТЗ](../TZ.md#e15-приложение-на-tauri-неделя-19) · [Проверка](../work/reviews/E15.md)

## Коротко

Окно показывает исходник и историю одной ревизии. Выделение связывает события E14 с защитными строками E10, цепочками E11 и тестами E12. Для запуска теста нужен явный клик. Скриншоты [fx-chain](../screenshots/E15-chain.png) и [Signal-iOS](../screenshots/E15-signal.png) сняты в Chrome с реальными данными Rust и имитацией транспорта Tauri.

## Было → стало

```text
app/src-tauri/
~ src/lib.rs         команды вместо заготовки
+ src/main.rs        запуск Tauri
+ src/tests.rs       история, канал и ссылки
+ examples/history.rs  входные данные браузерной проверки
+ tauri.conf.json, build.rs, icons/   упаковка macOS
app/ui/
~ src/main.ts        CodeMirror, история и тесты
+ src/style.css      оформление редактора и панели
+ smoke.mjs          перенос файла и выделение строки в Chrome
```

## Как это работает

```mermaid
flowchart LR
    Drop[Файл] --> Open[open_repo] --> Rev[SHA HEAD]
    Rev --> Text[file_at] --> CM[CodeMirror]
    CM -->|300 мс| Query[query]
    Query --> Core[query_with_details]
    Core --> UI[История и щиты]
    UI -->|клик| Tests[run_tests]
    Tests -->|Channel| UI
```

| Вход | Что происходит |
|---|---|
| [main.ts:330](../../app/ui/src/main.ts#L330), [lib.rs:96](../../app/src-tauri/src/lib.rs#L96) | Путь из события drop передаётся в open_repo. Ядро находит корень, file_at читает Git blob. |
| [main.ts:364](../../app/ui/src/main.ts#L364) | Последняя включённая позиция равна to − 1. Если выделение заканчивается в начале следующей строки, она не попадёт в диапазон. Счётчик запросов отбрасывает запоздавшие ответы. |
| [query.rs:339](../../crates/swhy-core/src/query.rs#L339) | query_with_details возвращает историю, имена авторов исправлений, URL и сведения о скрытых коммитах. Схема swhy/1 прежняя. |
| [lib.rs:125](../../app/src-tauri/src/lib.rs#L125), [guarding.rs:208](../../crates/swhy-core/src/tests/guarding.rs#L208) | run_selected проверяет ID по найденным тестам и запускает его в отдельном worktree. Канал передаёт running, затем passed или failed. |

## Разберёмся

<details><summary>Чем отличаются щит и метка коммита?</summary>

В [main.ts:81](../../app/ui/src/main.ts#L81) два поля CodeMirror. Одно хранит метки последнего события и защиты для строк, второе подсвечивает выделенный диапазон. Подсказка щита содержит ключ и причину. В smoke.mjs проверяются номер строки, текст подсказки, подсветка и SHA.
</details>

<details><summary>Куда ведёт ссылка без трекера?</summary>

[Tracker::browser_url](../../crates/swhy-core/src/tracker/mod.rs#L184) использует адрес Jira из конфигурации или URL самой задачи. Команда open_task отклоняет переданные извне локальные ссылки и URL с учётными данными. Когда адреса нет, [local_card](../../app/src-tauri/src/lib.rs#L177) создаёт временную HTML-страницу с данными истории. Тест offline_card_escapes_git_text_and_expires_on_drop проверяет экранирование и удаление файла. Решение описано в ADR-65.
</details>

<details><summary>Откуда берётся guarding?</summary>

Вариант fx-chain с флагом --with-test добавляет SwiftPM и XCTest. Перед демонстрацией команда tests --verify подтверждает связь откатом. Обычный запуск из окна проверяет открытую версию. Исходная fixture сохраняет SHA для старых тестов. См. [ADR-63 и ADR-64](../decisions.md#adr-63-одна-ревизия-для-редактора-и-тестов-e15-2027-01-01).
</details>

## Проверка и ограничения

После [подготовки временного проекта](../changelog/MR-16-E15-tauri.md#как-проверить-самому) переменная DEMO указывает на проверенный fx-chain. Для повторения снимков нужен Google Chrome.

```bash
cargo build --release -p swhy-app --example history
(
  cd app/ui
  npm run typecheck
  node smoke.mjs "$DEMO" Sources/UI/Cell.swift 3 ../../docs/screenshots/E15-chain.png
  node smoke.mjs ../../data/repos/Signal-iOS SignalServiceKit/Messages/BodyRanges/HydratedMessageBody.swift 167 ../../docs/screenshots/E15-signal.png
)
```

В workspace прошли 285 тестов, падений нет. Пять проверок приложения заменили одну проверку версии ядра из E0. В [тестах приложения](../../app/src-tauri/src/tests.rs) проверяются история и ревизия, отклонение неизвестного теста, успешный запуск XCTest на macOS и фильтрация ссылок. Браузерная проверка передаёт в окно результат [snapshot](../../app/src-tauri/src/lib.rs#L246) и воспроизводит событие drop. Она не проверяет перетаскивание из Finder.

В двух раундах проверки пройдены 35 из 36 пунктов. Открыт пункт 35. В Signal-iOS на строке 167 видны исправление Fix mention overflow handling и тест HydratedMessageBodyTest уровня history. На этой строке нет цепочки задач. Подтверждение guarding ограничено сборкой Signal на Xcode 26.0, см. [E12](MR-13-E12-tests.md).
