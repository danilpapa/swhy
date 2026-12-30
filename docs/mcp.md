# Подключение swhy по stdio

Установите CLI из корня проекта через `cargo install --path crates/swhy-cli --locked`. Запускайте клиент в корне нужного git-репозитория, где `swhy --version` доступен в PATH.

В Claude Code положите [пример .mcp.json](../.mcp.json) в корень проекта. В Cursor поместите тот же JSON в `.cursor/mcp.json`. Если уже подключены другие серверы, добавьте только запись `swhy` в существующий объект `mcpServers`.

```json
{ "mcpServers": { "swhy": { "command": "swhy", "args": ["mcp"] } } }
```

В Codex добавьте секцию в `~/.codex/config.toml`.

```toml
[mcp_servers.swhy]
command = "swhy"
args = ["mcp"]
```

Перезапустите клиент и проверьте список инструментов. Для примера в репозитории fx-chain попросите вызвать `code_history` с аргументами `{"file":"Sources/UI/Cell.swift","line_start":3,"line_end":3}`. В результате виден фикс IOS-200.

- `code_history` показывает до 20 событий по умолчанию. Укажите `include_diffs: true`, чтобы увидеть изменения выбранных строк.
- `protected_lines` без границ рассматривает весь файл.
- `related_tests` возвращает тесты и команды запуска.
- `check_change` принимает unified diff или `staged: true`.

Включайте `verify` у `related_tests` и `run_tests` у `check_change` только в доверенном репозитории. Эти параметры разрешают запуск кода проекта.
