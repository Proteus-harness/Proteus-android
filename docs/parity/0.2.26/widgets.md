[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [M](./text.md) · [T](./tools.md) · [P](./preferences.md) · [N](./chats.md) · [A](./android.md) · [V](./visuals.md)

# W. Виджеты и выбор модели

**Сценарий для сверки.** Модель A завершила ответ, у B ещё не было хода. Сверить TPS до и после смены. Для Cache hit сделать два запроса с разной долей кэша и разным входом. Виджеты проверить сверху и у поля, с пустыми значениями, в длинном формате, после закрепления и скрытия.

Версия 0.2.26. Источники приведены в каждом пункте. Замеры показаны отдельно. Оценка «Заметно» означает приоритет для проверки, не обязательно ошибку.

## W01

**Названия пяти виджетов** · Отличие

- **Android:** «Модель», «Токены и кэш», «Скорость», «Контекст», «Лимиты модели». [layout.rs:17](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/layout.rs#L17)
- **ПК:** Названия пакетов: Model, «Объём сессии», TPS, Context, «Лимиты модели». У четырёх из пяти названия различаются. Это названия настроек, не динамические значения. [extension.json:4](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/usage/extension.json#L4)

## W02

**Позиции по умолчанию** · Адаптация

- **Android:** Шесть мест. Слева над полем модель, токены, лимиты; справа скорость и контекст. [layout.rs:60](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/layout.rs#L60)
- **ПК:** Есть ещё два места в боковой полосе. Context изначально у её края, а не над вводом. Сохранённая раскладка важнее начальной. [extension.json:14](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/context/extension.json#L14)

## W03

**Закрепить и скрыть** · Заметно

- **Android:** Булавка не запрещает переключателем скрыть уже закреплённый виджет. [widgets.rs:81](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/widgets.rs#L81)
- **ПК:** В меню запрет скрытия закреплённого; для скрытого виджета сначала восстановление. Полезно выбрать единое правило. [badge.rs:203](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/badge.rs#L203)

## W04

**Перемещение** · Адаптация

- **Android:** Удержание, копия со смещением от пальца, раздвигание соседей, сохранение при отпускании, отмена вне цели. [arrange.rs:240](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/arrange.rs#L240)
- **ПК:** Перетаскивание мышью, место вставки по серединам. Принцип одинаков, начало жеста и смещение разные. [arrange.rs:134](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/badges/arrange.rs#L134)

## W05

**Масштаб значков виджетов** · Адаптация

- **Android:** Отдельно 80–125%, не увеличивает «+» и ↑. [settings.rs:962](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L962)
- **ПК:** Виджеты следуют общему масштабу. Сравнивать сначала на 100%. [badge.rs:69](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/badge.rs#L69)

## W06

**Предпросмотр** · Отличие

- **Android:** Актуальные значения чата, горизонтальная прокрутка; без чата вне примера общий образец недоступен. [widgets.rs:139](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/widgets.rs#L139)
- **ПК:** У расширений раскрываемый «Предпросмотр» с демонстрационными данными, в том числе интерактивный у Model. [extension.rs:193](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/extension.rs#L193)

## W07

**Настройка Model** · Отличие

- **Android:** Строка «Модель» ведёт прямо к провайдерам. В чате при отсутствии названия есть «Модель». [widgets.rs:43](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/widgets.rs#L43)
- **ПК:** У пакета нет отдельной страницы формата. Резервное название Model, доступность зависит от источника. [main.rs:353](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/model/src/main.rs#L353)

## W08

**Длинное имя модели** · Отличие

- **Android:** Стрелка в шапке, в поле без неё. Шапка ограничивает ширину до 146, внизу до 240 × масштаб, текст обрезается. [widgets.rs:179](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets.rs#L179)
- **ПК:** Внизу также до 240 и без стрелки. Другое поведение длинных подписей, включая затухание. [badge.rs:336](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/badge.rs#L336)

## W09

**Первый тап по модели** · Отличие

- **Android:** Ширина до 332. Сводка при регулируемом Effort или отложенной смене, иначе сразу список. [layout.rs:177](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/layout.rs#L177)
- **ПК:** Тот же базовый размер, но сводка возможна ещё при наличии tier или других настроек. [popup.rs:55](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/model/src/popup.rs#L55)

## W10

**Параметры модели** · Заметно

- **Android:** В мобильном каталоге только model и reasoning_effort. [session.rs:1474](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/session.rs#L1474)
- **ПК:** Может быть service tier в виде коротких кнопок или селектора и дополнительные параметры сессии. Одинакового вида без этих данных не добиться. [popup.rs:184](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/model/src/popup.rs#L184)

## W11

**Группы и выбор** · Совпадает

- **Android:** Список берёт исходные индексы и значения вариантов из упорядоченного каталога ПК, не позицию после фильтра. [model.rs:287](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/model.rs#L287)
- **ПК:** Группировка по провайдеру и устранение совпадений имён формируются на хосте. [options.rs:185](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/options.rs#L185)

## W12

**Скрытые модели** · Совпадает

- **Android:** Получает отфильтрованный каталог, при заблокированной модели предлагает смену и не отправляет. [composer.rs:307](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L307)
- **ПК:** Хост фильтрует и перепроверяет выбор при применении. Список управления видимостью и список доступных моделей намеренно различны. [options.rs:241](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/options.rs#L241)

## W13

**Поиск модели** · Адаптация

- **Android:** Поле видно сразу, клавиатура по касанию; слова могут совпасть в названии и группе. [model.rs:240](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/model.rs#L240)
- **ПК:** Та же логика поиска, дополнительно клавиатурная активация. [picker.rs:321](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/picker.rs#L321)

## W14

**Строки выбора** · Адаптация

- **Android:** Виртуальный список, группы, выделение и галочка; в режиме крупных строк высота от 44. [model.rs:380](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/model.rs#L380)
- **ПК:** Те же основные элементы с рамкой фокуса клавиатуры. [picker.rs:441](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/picker.rs#L441)

## W15

**Курсор в списке** · Совпадает

- **Android:** Стрелки, PageUp, PageDown, Enter. При той же версии запроса пытается восстановить курсор по значению, не позиции. [model.rs:385](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/model.rs#L385)
- **ПК:** Тоже запоминает значение при обновлении каталога; клавиатурная навигация и текущий выбор разделены. [picker.rs:183](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/picker.rs#L183)

## W16

**Возврат из моделей** · Совпадает

- **Android:** Сначала очищается запрос, потом сводка или закрытие. Клавиатура Android может потребовать ещё один «Назад». [mod.rs:837](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L837)
- **ПК:** Аналогичная последовательность через Escape без экранной клавиатуры. [picker.rs:519](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/picker.rs#L519)

## W17

**Ошибка каталога** · Отличие

- **Android:** Пусто, недоступно или загрузка. [model.rs:359](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/model.rs#L359)
- **ПК:** Возможны частичная недоступность и раскрытие подробностей. [popup.rs:76](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/model/src/popup.rs#L76)

## W18

**Выбор во время ответа** · Отличие

- **Android:** Изменение может ожидать завершения хода; отложенная цель отмечается стрелкой. [link.rs:678](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/link.rs#L678)
- **ПК:** Условия зависят от маршрута, может показывать уровни новой цели до применения. [main.rs:298](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/model/src/main.rs#L298)

## W19

**Effort без совпадения** · Отличие

- **Android:** Когда единственный уровень уже выбран, регулятор скрывается. Иначе возможно «Effort не выбран». [layout.rs:181](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/layout.rs#L181)
- **ПК:** Учитывается значение каталога по умолчанию и вариант «Уровень выбирает провайдер». [settings.rs:845](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/model/src/settings.rs#L845)

## W20

**Шаги Effort** · Адаптация

- **Android:** Деления, предварительный выбор, применение после отпускания. [settings.rs:1068](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L1068)
- **ПК:** Тот же принцип с дополнительным перемещением стрелками клавиатуры. [steps.rs:64](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/steps.rs#L64)

## W21

**Пустые значения и кольца** · Совпадает

- **Android:** Скрытие пустого значения, кольцо с числом, только кольцо или процент; настройка нулевых кредитов для лимитов. [choices.rs:67](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/choices.rs#L67)
- **ПК:** Аналогичные варианты настроек метрик. [metric_badge.rs:55](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/sdk/src/ui/metric_badge.rs#L55)

## W22

**Цвет контекста** · Отличие

- **Android:** Доля used/max; цвет дуги по 80% и 100% от trigger. Цифра внутри всегда ink, отдельный процент наследует цвет полосы. [metric.rs:23](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/metric.rs#L23)
- **ПК:** Цвет состояния передаётся и тексту. Сравнивать с одинаковым порогом автосжатия. [badge.rs:392](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/badge.rs#L392)

См. также: [пороги](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/context/src/main.rs#L193) · [значение в центре](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/metric.rs#L13).


## W23

**Карта контекста** · Отличие

- **Android:** Панель до 296, занято, свободно, автокомпакт, пояснение по тапу. [metric.rs:147](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/metric.rs#L147)
- **ПК:** До 288, подсказки при наведении и возможна оценка истории без точного замера. [view.rs:92](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/context/src/view.rs#L92)

## W24

**Лимиты модели** · Совпадает

- **Android:** Минимальный остаток применимых окон, без справочных. Пороги 25 и 10%. Отказ или исчерпание важнее процента. [quota.rs:8](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/quota.rs#L8)
- **ПК:** Та же логика выбора. При запрете или исчерпании вместо кольца статусная иконка. [main.rs:402](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/quota/src/main.rs#L402)

## W25

**Панель лимитов** · Отличие

- **Android:** До 360, план, окна, время сброса, кредиты. Нет полноценной диагностики источника. [quota.rs:29](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/quota.rs#L29)
- **ПК:** Та же исходная ширина; есть дополнительные уведомления, ошибки и повтор. [view.rs:39](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/quota/src/view.rs#L39)

## W26

**Формат TPS** · Отличие

- **Android:** «Точность» перед «При отсутствии данных». Целое или один знак, пустое по умолчанию скрыто. [choices.rs:75](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/choices.rs#L75)
- **ПК:** Порядок настроек обратный. Есть оценка текущей скорости со знаком ≈. [main.rs:21](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/tps/src/main.rs#L21)

## W27

**Что означает скорость** · Заметно

- **Android:** До 282. Если нет текущего TPS, берётся последний ход. Панель в этом случае честно подписана «Последний ответ»; по самому значку источник не виден. [widgets.rs:220](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets.rs#L220)
- **ПК:** До 320, текущая оценка ≈ или последний замер, при наличии данных — среднее и время до первого токена. [main.rs:375](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/tps/src/main.rs#L375)

См. также: [live_usage](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/projection.rs#L250).


## W28

**Шесть режимов токенов** · Совпадает

- **Android:** Название с иконкой, иконка, Cache hit, вход, выход, все показатели. Есть длина чисел и подписи. [choices.rs:79](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/choices.rs#L79)
- **ПК:** Аналогичный набор параметров отображения, но значение и источник по умолчанию отличаются. [badge.rs:16](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/usage/src/badge.rs#L16)

## W29

**Значок токенов** · Заметно

- **Android:** По умолчанию Cache hit. Числа текущего запроса или последнего хода. Без обоих счётчиков исчезает, при наличии входа без замера кэша виден прочерк. [widgets.rs:76](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets.rs#L76)
- **ПК:** Исходно иконка и «Объём». Числа из итогов сессии. Если в режиме Cache нечего показать, возврат к иконке и «Объём». [badge.rs:74](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/usage/src/badge.rs#L74)

См. также: [видимость](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets.rs#L100) · [исходно Android](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/indicators.rs#L50) · [исходно ПК](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/usage/src/badge.rs#L20).


## W30

**Панель токенов** · Заметно

- **Android:** До 282, «Последний запрос» либо «Последний ответ», модель, вход, из кэша, выход, Cache hit и TPS при наличии. [widgets.rs:223](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets.rs#L223)
- **ПК:** До 390. Итоги сессии, оценка стоимости при наличии. Для нескольких запросов возможны средний Cache hit, значение за последние 20 и последний процент; не список запросов. [main.rs:382](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/usage/src/main.rs#L382)

## W31

**TPS после смены модели** · Заметно

- **Android:** Возможен TPS предыдущей модели: поиск последнего хода не сверяет модель. В live_usage хост оставляет поле tps пустым. [widgets.rs:110](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets.rs#L110)
- **ПК:** Для выбранной модели последний замер фильтруется по провайдеру и модели среди завершённых прямых запросов. [sample.rs:101](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/tps/src/sample.rs#L101)

См. также: [предыдущий ход](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/projection.rs#L250).


## W32

**Контекст без известной ёмкости** · Отличие

- **Android:** Значок database перед сокращённым количеством, без процента. [widgets.rs:174](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets.rs#L174)
- **ПК:** При поддержке count — только число. Отличается ширина виджета. [main.rs:175](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/context/src/main.rs#L175)

## W33

**Длинный ряд «Все показатели»** · Отличие

- **Android:** У прокручиваемой полосы остаётся полная строка, её можно сдвинуть пальцем. [widgets.rs:179](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets.rs#L179)
- **ПК:** В поле ввода длинная подпись ограничена 240, край затухает. [badge.rs:356](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/badge.rs#L356)

## W34

**Восстановить скрытый виджет** · Отличие

- **Android:** Меняет visible, возвращает прежнее расположение. [widgets.rs:91](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/widgets.rs#L91)
- **ПК:** Удаляет переопределение, возвращая позицию из описания пакета. [extension.rs:288](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/extension.rs#L288)

[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [M](./text.md) · [T](./tools.md) · [P](./preferences.md) · [N](./chats.md) · [A](./android.md) · [V](./visuals.md)
