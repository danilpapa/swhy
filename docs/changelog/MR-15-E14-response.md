[← MR #14](MR-14-E13-guard.md) · [PR #13](https://github.com/danilpapa/swhy/pull/13) · [Все этапы](README.md) · [Техника](../agenticLog/MR-15-E14-response.md) · [MR #16 →](MR-16-E15-tauri.md)

# MR #15 · E14 — Почему эту строку опасно менять

> Формат `text` — человекочитаемый таймлайн, как в примере приложения.

В истории тестового проекта разработчик берёт последний элемент массива. Сначала он использовал количество элементов как индекс. Для массива из трёх элементов это дало бы индекс 3, хотя последний допустимый индекс равен 2.

## Что увидит разработчик

Запрос истории одной строки показывает два связанных исправления. Между ними метод переехал в другой модуль. Хронология сохраняет связь задач и объясняет, почему удалять вычитание единицы рискованно.

```text
2024-01-02  e2615c2  Bugfix · body changed  IOS-100  → caused IOS-200
2024-01-03  Module changed  App → UI
2024-01-04  c51d0bc  Bugfix · body changed  IOS-200
```

В полном ответе видно само исправление.

```diff
-        let index = items.count
+        let index = items.count - 1
```

## Что увидит агент

В режиме `compact` агент получает историю без фрагментов кода. Когда места не хватает, первыми уходят старые события, которые не исправляли ошибки. Поле `truncated` показывает, что пришлось убрать.

В проверке Codex вызвал `code_history` для этой строки и назвал **IOS-200**. [Инструкция по подключению](../mcp.md) содержит настройки Codex и Cursor.

## Как проверить самому

Из корня проекта соберите программу и создайте отдельный репозиторий с этой историей.

```sh
cargo build -p swhy-cli
export PATH="$PWD/target/debug:$PATH"
demo=$(mktemp -d)
bash fixtures/fx-chain.sh "$demo/repo"
cd "$demo/repo"
swhy Sources/UI/Cell.swift 3-3 --format text
```

В конце вывода видны причина защиты и предыдущее исправление.

```text
Protected line 3  IOS-200  fix: IOS-200 prevent index out of bounds crash
  Previous fixes: IOS-100
```

[← MR #14](MR-14-E13-guard.md) · [PR #13](https://github.com/danilpapa/swhy/pull/13) · [Все этапы](README.md) · [Техника](../agenticLog/MR-15-E14-response.md)
