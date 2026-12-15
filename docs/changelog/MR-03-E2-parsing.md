[← MR #2](MR-02-E1-dataset.md) · [Все этапы](README.md) · [Техника](../agenticLog/MR-03-E2-parsing.md) · [MR #4 →](MR-04-E3-line-history.md)

# MR #3 · E2 — Разбор кода

> **Зачем:** git видит в файле только строки текста. Чтобы следить за историей метода, `swhy` должен видеть в файле классы, методы и свойства и узнавать один и тот же метод, даже если вокруг всё поменялось. Этот этап научил ядро читать Swift и Objective-C именно так.

## Что требовало ТЗ

> «Все символы из таблицы „Формат ключа символа“: типы …, члены, вложенные типы, члены extension приписываются расширяемому типу, глобальные функции.»

> «Предобработка, `@interface`, `@implementation`, категории, селекторы, `-`/`+`, `.h`.»

> «Для каждого символа: `lines`, `signature_hash`, `body_hash` …, якоря операторов …, скелет для E9.»

> «Результат разбора блоба — в кеш.»

> Критерий приёмки: «Доля Swift-файлов без `ERROR` ≥ 98% (иначе — запасной вариант из „Рисков“); медиана разбора ≤ 20 мс на файл.»

**Итог:** выполнено, проверка прошла по всем 31 пункту. Первый раунд проверки отклонили: в ТЗ было два требования, которые нельзя выполнить вместе, — версия Rust и версия библиотеки разбора. Ты поправил ТЗ, второй раунд прошёл.

## Как это работает

**Файл → символы.** Ядро берёт текст файла и строит дерево разбора: вот класс, внутри него метод, внутри метода операторы. Для этого используется tree-sitter — готовая библиотека разбора с грамматиками Swift и ObjC. Из дерева достаются символы — всё, у чего может быть своя история.

**У каждого символа — ключ.** Это его «имя по смыслу»: язык, тип, имя метода, метки аргументов. В ключ не входят ни номер строки, ни файл, ни модуль. Поэтому метод сохраняет ключ, когда выше вставили 100 строк или когда его унесли в extension в другом модуле. Если два символа совпали по ключу — например, две реализации под разными `#if`, — они получают суффиксы `#2`, `#3`.

**Отпечатки.** У каждого метода считаются два хеша — «отпечатка»: сигнатуры и тела. Перед подсчётом из текста убираются пробелы и комментарии. Значит, переформатирование отпечаток не меняет, а смена логики — меняет. По этому следующие этапы поймут, менялся ли метод по смыслу.

**Якоря.** Адрес оператора внутри метода без номера строки: «второй оператор тела, в нём первое замыкание, в нём первый оператор». Такой адрес переживает правки выше по файлу. Он понадобится, чтобы следить за отдельными строками внутри метода.

**Запасной разборщик.** tree-sitter спотыкается на части современного Swift — например, на макросе `#Preview`. Без ошибок он разобрал только 91% файлов Signal-iOS, а ТЗ требует 98%. На этот случай в ТЗ был запасной вариант, и он сработал. Файлы с ошибками отдаются маленькой отдельной программе на SwiftSyntax — официальном парсере Swift от Apple. Она находит только имена и границы символов. Ключи и отпечатки всё равно считает общий код, чтобы метод не получил разные отпечатки в зависимости от того, какой разборщик его прочитал.

**Кеш.** Результат разбора сохраняется по отпечатку содержимого файла, который git и так хранит. Одинаковое содержимое не разбирается второй раз, даже в другом коммите и под другим именем.

## Пример работы

### Как отличить два метода с одним именем?

Представим, что экран карточек умеет загружать карточку двумя способами. Разработчик выделяет второй метод и хочет узнать, какой именно вариант попал в запрос.

```swift
func load(id: String) { /* загрузка */ }
func load(id: String, completion: () -> Void) { /* загрузка с уведомлением */ }
```

**Ожидаемый результат разбора** для методов внутри `CardViewModel` — два разных ключа.

| Объявление | Ключ |
|---|---|
| С одним параметром | `swift:CardViewModel.load(id:)` |
| С уведомлением о завершении | `swift:CardViewModel.load(id:completion:)` |

По метке `completion:` видно, что выбран второй вариант. На E2 ядро различает их в текущем коде. Чтобы выяснить, когда появился второй вариант, ещё понадобится обход коммитов.

### Что ещё видно в файле

Код на входе:

```swift
final class CardViewModel {
    init(api: API) { … }
    func load(id: String, completion: @escaping ([Card]) -> Void) { … }
    var isEmpty: Bool { … }
}

// в другом файле, в другом модуле
extension CardViewModel {
    func reloadCards() { … }
}

func formatAmount(_ value: Double) -> String { … }
```

Ключи символов на выходе:

```
swift:CardViewModel
swift:CardViewModel.init(api:)
swift:CardViewModel.load(id:completion:)
swift:CardViewModel.isEmpty
swift:CardViewModel.reloadCards()          ← тот же тип, хотя файл другой
swift:<global>.formatAmount(_:)
```

С Objective-C то же самое: `- (void)loadCardsWithId:…` в классе `CardsController` получает ключ `objc:CardsController.-loadCardsWithId:completion:`.

Отпечаток не замечает оформления. Эти два тела дают один и тот же хеш:

```swift
{ return a + 1 }

{
    return a+1   // comment
}
```

## Цифры

На всех Swift-файлах Signal-iOS:

| Что меряли | Получилось | Порог ТЗ |
|---|---|---|
| файлов без ошибок разбора, только tree-sitter | 91,4% | ≥ 98% или запасной вариант |
| файлов без ошибок вместе с запасным разборщиком | 100% (233 файла ушли в него) | ≥ 98% |
| медиана времени разбора одного файла | 1,7 мс | ≤ 20 мс |
| тестов в проекте | 122 | — |

## Что это даёт дальше

На символах и ключах строится вся история: слой git и история строк (E3), отслеживание методов через переименования и переезды (E4–E5), отделение смысловых изменений от технических (E6), история отдельных строк (E7), пары ObjC → Swift (E9).

## Что осталось

- Разбор пока доступен только изнутри: команды `swhy`, которая показывает символы файла, ещё нет.
- Запасной разборщик не собирается в CI, и у него нет ограничения по времени.
- 3 ObjC-файла из 75 разбираются с ошибкой.

## Как проверить самому

Сразу после E2 разбор был виден только в тестах и в замере. С E3 его видно и в ответе `swhy`: поле `symbols` — ключи самых глубоких символов, которые задевает диапазон строк.

Всё запускается из корня проекта. Подготовка — один раз, около минуты:

```bash
ROOT=$PWD
cargo build --release -p swhy-cli
export PATH="$ROOT/target/release:$PATH"   # теперь `swhy` работает в этом окне терминала
```

**1. Пример выше — своими руками.** Скрипт строит во временной папке тестовый репозиторий с кодом из примера:

```bash
bash fixtures/fx-parse.sh /tmp/fx-parse
cd /tmp/fx-parse
swhy Cards/CardViewModel.swift 1-45 | jq -r '.symbols[]'
```

```
swift:CardViewModel.isEmpty
swift:CardViewModel.items
swift:CardViewModel.init(api:)
swift:CardViewModel.reloadCards()
swift:CardViewModel.load(id:completion:)
…
swift:CardViewModel.State.reset()
swift:CardViewModel.dump()
swift:CardViewModel.dump()#2
```

`1-45` — весь файл. `dump()#2` — второй `dump()`: в файле две его версии, под `#if DEBUG` и под `#else`.

**2. Extension в другом модуле и Objective-C.**

```bash
swhy Network/CardViewModel+Network.swift 1-5 | jq -r '.symbols[]'
swhy Legacy/CardsController.h 1-18 | jq -r '.symbols[]'
```

```
swift:CardViewModel.refresh()
objc:CardsController.cards
objc:CardsController.-initWithName:
objc:CardsController.-loadCardsWithId:completion:
objc:CardsController.+sharedInstance
objc:CardsController.-reset
```

Метод из extension в модуле `Network` получил ключ того же типа `CardViewModel`, без модуля и файла.

**3. Настоящий Objective-C из Signal-iOS.**

```bash
cd "$ROOT/data/repos/Signal-iOS"
swhy SignalServiceKit/Messages/Interactions/TSUnreadIndicatorInteraction.m 1-54 | jq -r '.symbols[]'
```

```
objc:TSUnreadIndicatorInteraction.-initWithGrdbId:uniqueId:receivedAtTimestamp:sortId:timestamp:uniqueThreadId:
objc:TSUnreadIndicatorInteraction.-shouldUseReceiptDateForSorting
objc:TSUnreadIndicatorInteraction.-isDynamicInteraction
objc:TSUnreadIndicatorInteraction.-interactionType
```

Первый метод в файле записан на 7 строках, по строке на каждую часть селектора. В ключе они собраны в одно имя. Кеш остаётся внутри `.git` клона, убрать — `swhy cache clear`.

**4. Отпечаток не замечает оформления.** Команды, которая показывает хеши, нет. Зато есть тест: он сравнивает метод с его копией с другими пробелами и комментариями, с изменённым телом и с другим атрибутом.

```bash
cd "$ROOT"
cargo test -p swhy-core --test parse hashes_ignore
```

```
test hashes_ignore_whitespace_and_comments_until_e6 ... ok
```

**5. Повторить замер приёмки.** Около 3 минут. При самой первой сборке запасного разборщика скачивается SwiftSyntax — это ещё несколько минут.

```bash
eval/e2.sh
jq '.metrics.swift | {tree_sitter: .tree_sitter.without_error_share, with_fallback: .with_fallback.without_error_share, fallback_files: .with_fallback.fallback_files, median_ms: .with_fallback.time.median_ms}' eval/results/E2-$(date +%F).json
```

```
{
  "tree_sitter": 0.9143,
  "with_fallback": 1.0,
  "fallback_files": 233,
  "median_ms": 3.092
}
```

Доли и 233 файла совпадут точно. Медиана зависит от загрузки машины: в замере этапа было 1,7 мс, у меня при параллельной нагрузке вышло 3,1 мс. Порог — 20 мс. Скрипт пишет файл результата с сегодняшней датой.

---

[← MR #2](MR-02-E1-dataset.md) · [Все этапы](README.md) · [Техника](../agenticLog/MR-03-E2-parsing.md) · [MR #4 →](MR-04-E3-line-history.md)
