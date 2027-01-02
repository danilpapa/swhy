[← MR #16](MR-16-E15-tauri.md) · [PR #15](https://github.com/danilpapa/swhy/pull/15) · [Для человека](../changelog/MR-17-E11-E12-E15-signal.md)

# MR #17 · E11, E12, E15 — повторная проверка Signal-iOS

Ветка `bugfix/e11-e12-e15` → `main` · [Решения ADR-66–68](../decisions.md) · [Снимок](../screenshots/E15-signal-time.png)

## Коротко

Добавлены отдельная оценка разметки E11, проверка одного исторического теста Signal через SwiftPM и цепочка по SHA для окна Tauri. Исходные замеры сохранены.

## Разбор пар

В [таблице](../../eval/oracle/e11.tsv) ключом служит пара полного SHA и ссылки из сообщения. В `eval/e11_review.py:15` функция review проверяет полноту и пересчитывает две оценки по предсказаниям от 20 декабря. Из 100 пар агент отнёс 46 к конфигурации, 1 к чистке кода, для 47 не подтвердил причинность. У 6 оставшихся [precision и recall](../../eval/results/E11-review-2027-01-02.json) равны 1 для swhy и 0,8333 для B-SZZ. Единственный разметчик видел историю проекта. Эти оценки нельзя переносить на всю выборку. Пример исправленной ссылки — 26cfaf61. В паре c0249b8e и 67e1a4af есть и обратный дифф, и объяснение сбоя PushKit.

## Проверка теста

В `crates/swhy-core/src/tests/history.rs:90` continuous ищет тот же ключ в истории файла с учётом переезда. Если 32 записей недостаточно или ключ менялся, остаётся полный обход символов. В `eval/e12_spm.py:24` prepare упаковывает расширение Time и testTimeIntervals из f3b2118. [Результат](../../eval/results/E12-spm-2027-01-02.json) — 1/1 guarding, 15,769 с на шесть запусков без сборки. Эта выборка не пересекается с замером 13 связей E12 в приложении.

## Цепочка в окне

В `crates/swhy-core/src/query.rs:348` followup сопоставляет последнюю версию по SZZ с защитным коммитом и ищет изменение связанного теста. В `app/ui/src/main.ts:275` окно выводит результат отдельно от связей по ключам. В `app/ui/smoke.mjs:113` проверяются выбранная строка, цепочка f3b2118 → 919e744, IOS-2364 и testTimeIntervals. Транспорт Tauri заменён mockIPC, данные выдаёт Rust. На a690a26d уровень теста history. В ответе есть предупреждения разбора исторических файлов. Причинность для дробных секунд не доказана.

## Воспроизведение

Нужны локальный клон из eval/repos.toml, Xcode, зависимости app/ui и Chrome. Обе команды Python пишут JSON с датой в eval/results. Последняя команда сохраняет снимок во временной папке. Первый обход истории может занять несколько минут.

```sh
python3 -B -m unittest discover -s eval -p test_e11_review.py
python3 -B eval/e11_review.py
python3 -B eval/e12_spm.py
cargo test -p swhy-core --test test_links
cargo build --release -p swhy-app --example history
(cd app/ui && node smoke.mjs ../../data/repos/Signal-iOS SignalServiceKit/Util/OWSFormat.swift 170 /tmp/E15-signal-time.png)
```
