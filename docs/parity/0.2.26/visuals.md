[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [M](./text.md) · [T](./tools.md) · [W](./widgets.md) · [P](./preferences.md) · [N](./chats.md) · [A](./android.md)

# V. Примитивы, границы, окна и обновление данных

**Сценарий для сверки.** Одинаковая палитра, 100%, одинаковые данные и позиции виджетов. Сравнить поверхность, слот, границу нажатия и край текста раздельно. Для меню измерить расстояние от фактической цели при достаточном пространстве и затем в тесном окне.

Версия 0.2.26. Источники приведены в каждом пункте. Замеры показаны отдельно. Оценка «Заметно» означает приоритет для проверки, не обязательно ошибку.

## V01

**Слой отрисовки** · Адаптация

- **Android:** GPUI Mobile и gpui-pre 0.3.12. Мост между Activity, IME и нативной поверхностью. В APK нет набора отдельных XML-экранов чата. [Cargo.toml:33](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/Cargo.toml#L33)
- **ПК:** gpui-kit с gpui-fast. Разные движки шрифтов, событий и окон, даже когда дерево элементов совпадает. [Cargo.toml:37](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/Cargo.toml#L37)

## V02

**Иконки** · Совпадает

- **Android:** 44 SVG каталога Proteus-ui найдены целиком в нативной библиотеке каждой APK. Имена выбираются через glyph. [icons.rs:10](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/icons.rs#L10)
- **ПК:** Та же папка в общей библиотеке ПК. Это сверка ресурсов, а не утверждение, что любая кнопка ПК выбирает тот же значок. [icons.rs:16](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/proteus-ui/icons.rs#L16)

## V03

**Палитры** · Совпадает

- **Android:** 21 встроенная схема: 13 тёмных, 8 светлых. Для каждой 35 ролей интерфейса и 7 ролей синтаксиса. Таблица встраивается при сборке. [build.rs:12](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/build.rs#L12)
- **ПК:** Снимок рассчитывается из реальных тем. phone.json в двух исходных деревьях совпадает побайтно; это не сравнение каждого отрисованного пикселя. [phone.rs:15](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/theme/palettes/phone.rs#L15)

## V04

**Базовая типографика** · Отличие

- **Android:** Корневой текст 16/24, стиль второстепенного текста small задаёт 13/18. Позже компоненты могут переопределять размер. [mod.rs:718](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L718)
- **ПК:** Роли темы и отдельные гарнитуры, в полях и подписях есть переопределения. Поменять один глобальный размер недостаточно. [client.rs:402](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L402)

## V05

**Поиск моношрифта** · Отличие

- **Android:** Первое доступное семейство из Droid Sans Mono и Roboto Mono. Если оба не найдены, у кода остаётся унаследованный шрифт. [mod.rs:278](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L278)
- **ПК:** Используется свойство mono_font_family темы. Проверять на устройстве без обеих мобильных гарнитур. [kit.rs:225](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/kit.rs#L225)

## V06

**Разделитель строк настроек** · Совпадает

- **Android:** У последующих ячеек оставлен прозрачный верхний бордюр 1. [settings.rs:119](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L119)
- **ПК:** row_rule тоже оставляет прозрачный 1. Убирать этот пиксель только на телефоне не следует. [frame.rs:59](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/kit/frame.rs#L59)

## V07

**Внутренние поля строк** · Отличие

- **Android:** Обычная form_line сбрасывает вертикальную отбивку shared::setting_line. Высоту держит зона нажатия. Строка виджета использует setting_line напрямую. [settings.rs:126](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L126)
- **ПК:** Используется общая геометрия строки с собственными полями. Расхождение проявляется при переносе заголовка, а не на всех строках. [settings_row.rs:80](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/kit/settings_row.rs#L80)

## V08

**Граница карточки настроек** · Совпадает

- **Android:** Общий card и цвет group с тем же радиусом большой поверхности. [settings.rs:204](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L204)
- **ПК:** Тот же примитив card. Отдельно проверяется цвет подложки и структура содержимого. [widgets.rs:134](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/widgets.rs#L134)

## V09

**Расстояние между виджетами** · Совпадает

- **Android:** Половина зазора в слоте: 1 в шапке и 2 в панели ввода. Получается 2 и 4 при 100%. Внутри каждого ещё по 4 слева и справа. [widgets.rs:8](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/vendor/proteus-ui/gpui/widgets.rs#L8)
- **ПК:** Та же формула. Между внешними границами слотов, фоном, буквами и штрихами векторного значка будут разные расстояния. [control_metrics.rs:60](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/proteus-ui/control_metrics.rs#L60)

## V10

**Поле вставки при переносе** · Совпадает

- **Android:** Однопиксельная рамка, в ожидании 45% непрозрачности, при наведении полная. Заливка 12 или 35%. [widgets.rs:29](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/vendor/proteus-ui/gpui/widgets.rs#L29)
- **ПК:** Общий drop_zone. Временный зазор изменяет ширину, но не размер текста. [widgets.rs:56](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/proteus-ui/gpui/widgets.rs#L56)

## V11

**Вызов панели у виджета** · Адаптация

- **Android:** Нужен тап. Срабатывание запрещено во время выделения, переноса и при открытой другой панели. [widgets.rs:189](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets.rs#L189)
- **ПК:** Есть ещё предварительный просмотр по наведению, щелчок переводит его в интерактивную панель. [popup.rs:44](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/popup.rs#L44)

## V12

**Отступ панели от виджета** · Заметно

- **Android:** Под шапкой меню начинается на 4 ниже её нижней границы или края виджета. Над полем меню заканчивается на 5 выше виджета. При нехватке места положение корректируется. [widgets.rs:51](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets.rs#L51)
- **ПК:** Базовое расстояние от виджета до панели — 8. Это разные формулы привязки, не замер до букв. Сверять на одном виджете в обоих местах. [popup.rs:226](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/motion/popup.rs#L226)

См. также: [widget_panel](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/motion/popup.rs#L93) · [фактическая привязка](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/motion/popup.rs#L282).


## V13

**Горизонтальная привязка панели** · Адаптация

- **Android:** Центрирование по сохранённому прямоугольнику. С каждой стороны экрана резервируется безопасная область плюс 8. [widgets.rs:268](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets.rs#L268)
- **ПК:** У панели расширения сохраняется ширина точки привязки на момент открытия, если в процессе меняется текст внизу. Позицию рассчитывает Positioner. [popup.rs:132](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/popup.rs#L132)

## V14

**Цвет подписи в панели** · Отличие

- **Android:** У поверхности свойство ink, которое экспортируется из foreground. Явные цвета дочерних элементов приоритетнее. [widgets.rs:298](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets.rs#L298)
- **ПК:** Основа цвета текста popover_foreground. Отличие роли не означает, что цвета различимы во всех палитрах. [kit.rs:202](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/kit.rs#L202)

## V15

**Выход из панели** · Совпадает

- **Android:** Общее затухание popup_fade без изменения высоты, поверх закрывающегося содержимого блокируются нажатия. [motion.rs:136](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/motion.rs#L136)
- **ПК:** То же затухание у панелей с анимацией. При выходе поверхность блокирует мышь, прокрутку и запоминает геометрию. [popup.rs:246](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/motion/popup.rs#L246)

## V16

**Блик на активной надписи** · Совпадает

- **Android:** Текстовые пробеги с яркостью из caption_runs. Нет самостоятельной анимации в каждой букве. [activity.rs:41](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/activity.rs#L41)
- **ПК:** Тот же расчёт caption_runs. Источник времени и палитра передаются отдельно. [shimmer.rs:31](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/motion/shimmer.rs#L31)

## V17

**Фоновая анимация** · Адаптация

- **Android:** Активность, видимость окна и состояние Activity проверяются до расчёта фазы. На паузе задачи индикатора останавливаются. [indicator_tick.rs:36](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/indicator_tick.rs#L36)
- **ПК:** Таймер отдельно для каждого окна: 30 обновлений в секунду в активном состоянии и 8 в неактивном. Это частота индикаторов, не кадров свайпа. [ticker.rs:13](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/motion/ticker.rs#L13)

## V18

**Поток текста во время ответа** · Отличие

- **Для телефона на хосте:** При активной сессии после публикации снимка для телефона на хосте пауза 130 мс. Android хранит последний непрочитанный снимок. Буквы могут приходить группами даже при плавном скролле. [projection.rs:1219](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/projection.rs#L1219)
- **ПК:** Локальный поток применяет доступные события пакетами без этой паузы пересылки. Отдельно от частоты анимаций и прокрутки. [pump.rs:83](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/pump.rs#L83)

См. также: [интервал](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/projection.rs#L30) · [последний снимок](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/watch.rs#L31).


## V19

**Окно передаваемого текста** · Адаптация

- **Для телефона на хосте:** Бюджет снимка 100 записей и 96 КиБ текста; длинный ответ может прийти с конца. Это не 100 экранных строк и не предел всей доступной истории. [projection.rs:28](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/projection.rs#L28)
- **ПК:** Локальные пакеты ограничены по событиям и объёму, а не этим размером снимка. Не путать с пределом оформления одного блока в T16. [stream_batch.rs:12](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/stream_batch.rs#L12)

## V20

**Защита от устаревшего переключателя** · Совпадает

- **Android:** Изменение видимости, порядка или уровня привязано к версии списка и текущему окну. Пример меняет только демонстрационные данные. [providers.rs:30](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/providers.rs#L30)
- **ПК:** До применения на хосте сравнивается версия и проверяются индексы. Устаревшее действие не должно менять другую модель. [options.rs:334](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/options.rs#L334)

[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [M](./text.md) · [T](./tools.md) · [W](./widgets.md) · [P](./preferences.md) · [N](./chats.md) · [A](./android.md)
