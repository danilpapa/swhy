# E2 — чек-лист требований

Источник: `docs/TZ.md`. Каждый пункт — с точной цитатой. Этапы-входы: у E2 в ТЗ нет раздела «Входы»; предыдущие этапы приняты — `docs/reviews/E0.md` и `docs/reviews/E1.md`: `VERDICT: ACCEPTED`. Ветка этапа: `feature/swift-objc-parsing`.

## Шаги

| № | Цитата ТЗ | Что должно существовать |
| --- | --- | --- |
| S1.1 | «`parse/swift.rs`: обход дерева tree-sitter-swift.» | `crates/swhy-core/src/parse/swift.rs` на `tree-sitter-swift` 0.7.4 |
| S1.2 | «Все символы из таблицы «Формат ключа символа»» | каждая строка таблицы ключей даёт ровно указанный ключ (табличный тест) |
| S1.3 | «типы по `declaration_kind`» | class, struct, enum, extension, actor различаются по полю `declaration_kind` |
| S1.4 | «члены, вложенные типы» | методы, init, deinit, subscript, свойства; ключ вложенного типа — цепочка контейнеров |
| S1.5 | «члены extension приписываются расширяемому типу» | `extension T` (в том числе в другом файле) даёт члены с контейнером `T`; имя extension — узел `user_type` |
| S1.6 | «глобальные функции» | `swift:<global>.<имя>(<метки>)` |
| S1.7 | «Протокольные требования — отдельные символы вида `Type`.» | `protocol_function_declaration`, `protocol_property_declaration` и прочие требования — отдельные символы вида `Type` |
| S2.1 | «`#if`: символы между соседними `directive` получают пометку условной компиляции» | у символа поле условной компиляции; директивы — плоские соседние узлы |
| S2.2 | «две реализации под разными ветками различаются суффиксом `#n`» | второй символ с тем же ключом получает `#2` |
| S3 | «Символ с `node.has_error()` — признак `degraded`, для него E7 переключается на LHDiff.» | у символа поле `degraded = node.has_error()` |
| S4.1 | «`parse/objc_prepass.rs` и `parse/objc.rs`: предобработка» | предобработка из «Подводных камней API» |
| S4.2 | «`@interface`, `@implementation`, категории, селекторы, `-`/`+`, `.h`» | ключи ObjC по таблице; категория в ключ не входит; `.h` разбирается грамматикой ObjC |
| S5.1 | «Для каждого символа: `lines`» | 1-based, включительно |
| S5.2 | «`signature_hash`, `body_hash` (до E6 — по тексту без пробелов и комментариев; после — по канонической форме)» | blake3 нормализованного текста; пробелы и комментарии на хеш не влияют |
| S5.3 | «якоря операторов (путь в дереве + хеш)» | `Anchor` для операторов тела: `tree_path` + `canon_hash` |
| S5.4 | «скелет для E9» | `Skeleton` у каждого символа |
| S6 | «Результат разбора блоба — в кеш `parse` по OID.» | таблица `parse` в SQLite, ключ — OID блоба + `PARSER_VERSION` (раздел «Кеш»: «`parse` \| OID блоба + `PARSER_VERSION` \| символы, якоря, канонические хеши файла (bincode)») |
| S7 | «Замер на HEAD всех репозиториев E1: доля файлов без `ERROR`, время разбора на файл. После сужения датасета E1 (решение @danilpapa, 2026-11-14) это один репозиторий — Signal-iOS на SHA из `eval/repos.toml`.» | скрипт в `eval/`, результат `eval/results/E2-<дата>.json` на SHA `a690a26d2cfe1bc15f99d73d2ef2054d41ba5e45` |

## Критерии приёмки

| № | Цитата ТЗ | Проверка |
| --- | --- | --- |
| A1 | «Табличный тест на каждый пример из таблицы ключей и на все подводные камни tree-sitter из раздела стека (поле `name` у типов, subscript без имени, extension в другом файле, `#if`).» | табличный тест: 12 строк таблицы ключей + поле `name` (тип результата и тип параметра не путаются с именем), subscript без имени, extension в другом файле, `#if` |
| A2 | «Доля Swift-файлов без `ERROR` ≥ 98% (иначе — запасной вариант из «Рисков»)» | `metrics` в `eval/results/E2-<дата>.json`; порог 0,98 |
| A3 | «медиана разбора ≤ 20 мс на файл» | `metrics` в `eval/results/E2-<дата>.json`; порог 20 мс |

## Подводные камни API (раздел «Архитектура и стек»), которые касаются E2

| № | Цитата ТЗ | Проверка |
| --- | --- | --- |
| P1 | «Грамматика подключается как `let lang: Language = tree_sitter_swift::LANGUAGE.into();`» | так в коде |
| P2 | «`class_declaration` — это и class, и struct, и enum, и extension, и actor; различать по полю `declaration_kind`. У extension имя — узел `user_type`. Протокол — `protocol_declaration`, его члены — `protocol_function_declaration`, `protocol_property_declaration`. Остальное: `function_declaration`, `init_declaration`, `deinit_declaration`, `subscript_declaration`, `property_declaration`, замыкание — `lambda_literal`.» | тест на каждый вид |
| P3 | «Поле `name` навешано и на тип результата, и на тип параметра. Имя брать только через `child_by_field_name("name")` (вернёт первое — само имя), тип — через `return_type` и `type`. У `subscript_declaration` имени нет вовсе: ключ строится как `subscript(<метки>:)`.» | тест: `func make(x: Foo) -> Bar` даёт `make(x:)`; subscript |
| P4 | «параметры — прямые дети объявления, без обёртки. Внешняя метка — поле `external_name` (для `_` это `simple_identifier` с текстом `_`). Нет `external_name` — метка равна внутреннему имени.» | тест `load(_:)`, `load(id:completion:)` |
| P5 | «Директивы — плоские соседние узлы `directive`, не контейнеры. Символы внутри `#if DEBUG … #endif` находить, проходя соседей между директивами.» | тест `#if` |
| P6 | «Три известных сбоя разбора: `#if` между `case` внутри `switch`, `#if` вокруг одного атрибута, `do`-выражение (`let x = do { … } catch { … }`). Для символа с `node.has_error()` — откат на построчное отслеживание (LHDiff), в ответе `confidence: low`.» | тест: символ с такими сбоями помечен `degraded`, соседние символы — нет |
| P7 | «Перед разбором заменить пробелами той же длины `NS_ASSUME_NONNULL_BEGIN`, `NS_ASSUME_NONNULL_END`, `NS_DESIGNATED_INITIALIZER`, `NS_REQUIRES_SUPER`, `NS_UNAVAILABLE`, `__attribute__((…))`; `typedef NS_ENUM(T, Name)` и `NS_OPTIONS` переписать в `enum Name : T` с выравниванием пробелами. Байтовые смещения и номера строк не меняются.» | тест: длина и переводы строк сохраняются; `@interface` после предобработки без ошибок |
| P8 | «`method_definition` и `method_declaration` без полей, дети позиционные: `method_type`, затем чередуются `identifier` (кусок селектора) и `method_parameter`. Селектор — склейка `кусок:` для каждого `identifier`, за которым идёт параметр; для метода без аргументов — одиночный `identifier`. Знак `-`/`+` — анонимный токен. `.h` разбирать грамматикой ObjC.» | тест селекторов |
| P9 | «Блоб по пути: `commit.tree()?.lookup_entry_by_path(p)?` → `entry.object()?.data`.» | слой git — E3; в E2 вызывающий передаёт OID и байты блоба |

## Формат ключа символа (раздел «Термины и модель данных»)

| № | Код (цитата) | Ключ (цитата) |
| --- | --- | --- |
| K1 | `func reloadCards()` в `class CardViewModel` | `swift:CardViewModel.reloadCards()` |
| K2 | `func load(id: String, completion: …)` | `swift:CardViewModel.load(id:completion:)` |
| K3 | `func load(_ id: String)` | `swift:CardViewModel.load(_:)` |
| K4 | `init(api: API)` | `swift:CardViewModel.init(api:)` |
| K5 | `subscript(index: Int)` | `swift:CardViewModel.subscript(index:)` |
| K6 | `var isEmpty: Bool { … }` | `swift:CardViewModel.isEmpty` |
| K7 | метод в `extension CardViewModel` в другом файле | `swift:CardViewModel.reloadCards()` — тот же контейнер |
| K8 | вложенный тип `CardViewModel.State.reset()` | `swift:CardViewModel.State.reset()` |
| K9 | глобальная функция | `swift:<global>.formatAmount(_:)` |
| K10 | `- (void)loadCardsWithId:(NSString *)id completion:…` | `objc:CardsController.-loadCardsWithId:completion:` |
| K11 | `+ (instancetype)sharedInstance` | `objc:CardsController.+sharedInstance` |
| K12 | метод в категории `CardsController (Network)` | `objc:CardsController.-…` — категория в ключ не входит |
| K13 | «Модуль и файл в ключ не входят: при переезде между модулями ключ не меняется.» | ключ не зависит от пути |
| K14 | «Однофамильцы в одной ревизии (две глобальные функции с одним ключом в разных модулях, `#if` с двумя реализациями) различаются суффиксом `#2`, `#3` в порядке «путь файла, затем позиция». Суффикс считается в каждой ревизии заново.» | функция суффиксов по всей ревизии, порядок «путь, позиция» |

## Постоянные правила и требования из других разделов

| № | Цитата ТЗ | Проверка |
| --- | --- | --- |
| C1 | «Все типы живут в крейте `why-core`, модуль `model`. Все они `Serialize + Deserialize` (serde) и `Eq + Hash`, где это возможно.» | новые варианты `PathStep` — в `model`, round-trip тест |
| C2 | «`tree-sitter` \| 0.27.2 \| единая версия на весь workspace»; «`tree-sitter-swift` \| 0.7.4»; «`tree-sitter-objc` \| 3.0.2»; «`rusqlite` \| 0.41.1 \| `bundled`»; «`blake3` \| 1.8.7 \| хеши тел и якорей» | `Cargo.lock` |
| C3 | «Кеш. Файл `<git-common-dir>/swhy/cache.sqlite`: внутри `.git`, общий для всех worktree, в репозиторий не попадает.» | путь кеша |
| C4 | «Любое изменение алгоритма — повышение соответствующей `*_VERSION`, старые записи игнорируются.» | `PARSER_VERSION` в ключе |
| C5 | «Никакой фоновой индексации. Всё считается по запросу, результат кешируется.» | разбор только по вызову |
| C6 | «Каждая метрика считается скриптом из `eval/`, запускается одной командой и пишет результат в `eval/results/<этап>-<дата>.json`.» | `eval/e2.sh` → `eval/results/E2-<дата>.json` с `head_sha`, `command`, `params`, `metrics` |
| C7 | «Детерминизм: одинаковый вход даёт побайтово одинаковый JSON (сортировка, без времени генерации в теле ответа).» | разбор одного блоба дважды даёт побайтово одинаковый результат |
| C8 | «Ошибка разбора одного файла или одной ревизии не роняет запрос: событие помечается `"confidence": "low"`, причина пишется в `warnings`.» | разбор не паникует на сломанном коде; ошибки — в пометках и предупреждениях разбора |
| C9 | «Любое решение, которого нет в ТЗ, записывается в `docs/decisions.md` в формате ADR» | ADR этапа |
| C10 | «Целевая производительность … разбор одного файла ≤ 20 мс.» | совпадает с A3 |
| C11 | Риск: «tree-sitter-swift плохо разбирает реальный код \| E2: доля файлов без `ERROR` < 98% на репозиториях E1 \| Вспомогательная утилита на SwiftSyntax (`swhy-swiftsyntax`, Swift CLI), которую ядро вызывает как процесс и получает JSON символов. Только для файлов с ошибками» | если доля < 98%: утилита, вызов из ядра только для файлов с ошибками, ADR |
| C12 | Цикл этапа: «Прогнать `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test --workspace`.» «Обновить `docs/progress.md`» «Коммит с префиксом `E<n>:`» | три команды, запись в `docs/progress.md`, коммиты `E2:` |
