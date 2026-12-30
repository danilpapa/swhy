# Подключение swhy по stdio

Установите CLI из корня проекта через `cargo install --path crates/swhy-cli --locked`. Запускайте клиент в корне нужного git-репозитория, где `swhy --version` доступен в PATH.

## Codex

Для проверки E14 используйте Codex. Добавьте секцию в `~/.codex/config.toml` или в `.codex/config.toml` доверенного проекта.

```toml
[mcp_servers.swhy]
command = "swhy"
args = ["mcp"]
```

Проверьте регистрацию через `codex mcp list`. В новой сессии из корня репозитория fx-chain попросите Codex вызвать `swhy.code_history` с аргументами `{"file":"Sources/UI/Cell.swift","line_start":3,"line_end":3}`. В результате виден фикс IOS-200.

## Cursor

Поместите [пример .mcp.json](../.mcp.json) в `.cursor/mcp.json`. Если уже подключены другие серверы, добавьте только запись `swhy` в существующий объект `mcpServers`.

```json
{ "mcpServers": { "swhy": { "command": "swhy", "args": ["mcp"] } } }
```

## Инструменты

- `code_history` показывает до 20 событий по умолчанию. Укажите `include_diffs: true`, чтобы увидеть изменения выбранных строк.
- `protected_lines` без границ рассматривает весь файл.
- `related_tests` возвращает тесты и команды запуска.
- `check_change` принимает unified diff или `staged: true`.

Включайте `verify` у `related_tests` и `run_tests` у `check_change` только в доверенном репозитории. Эти параметры разрешают запуск кода проекта.
