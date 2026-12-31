[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [T](./tools.md) · [W](./widgets.md) · [P](./preferences.md) · [N](./chats.md) · [A](./android.md) · [V](./visuals.md)

# M. Текст ответа, Markdown, код и выделение

**Сценарий для сверки.** Один и тот же ответ с H1–H6, списками, вложенными цитатами, ссылкой, картинкой, таблицей и кодом. Повторить при размерах текста 12, 16, 22. Для копирования сравнивать содержимое буфера вплоть до последнего перевода строки.

Версия 0.2.26. Источники приведены в каждом пункте. Замеры показаны отдельно. Оценка «Заметно» означает приоритет для проверки, не обязательно ошибку.

[Образец разметки для сравнения](./sample.md)

## M01

**Как собирается ответ** · Адаптация

- **Android:** Локальный парсер GFM и несколько видов блоков Android. [markup.rs:3432](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/markup.rs#L3432)
- **ПК:** Подключаемый обработчик text/markdown. Без соответствующего расширения возможен простой текст; ниже сравнение с включённым Markdown. [replies.rs:193](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/replies.rs#L193)

## M02

**Абзацы и списки** · Отличие

- **Android:** Внешний интервал 14, для соседних элементов списка компенсация −8. Вложенность добавляет по 14, максимум четыре добавки. [transcript.rs:1804](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1804)
- **ПК:** Интервал формируется по типу блока и стилю документа. Это отдельная шкала, не отступ между сообщениями. [node.rs:3765](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/node.rs#L3765)

## M03

**Заголовки H1–H6** · Заметно

- **Android:** H1 имеет размер 21, все остальные 18. При основном тексте 22 даже H1 меньше абзаца. [transcript.rs:1839](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1839)
- **ПК:** Шесть коэффициентов: 1,8 / 1,33 / 1,13 / 1 / 0,93 / 0,87. При тексте 16 первый заголовок около 29. H6 приглушён, заголовки полужирные. [node.rs:3736](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/node.rs#L3736)

## M04

**Жирный, курсив и зачёркивание** · Отличие

- **Android:** Полужирное начертание, курсив, зачёркивание толщиной 1. [transcript.rs:1825](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1825)
- **ПК:** Жирное вместо полужирного; курсив и зачёркивание аналогичны. [node.rs:3287](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/node.rs#L3287)

## M05

**Код внутри строки** · Заметно

- **Android:** У фрагмента меняется фон на edge, шрифт остаётся как у текста. [transcript.rs:1831](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1831)
- **ПК:** Моноширинное начертание; в чате для такого фрагмента фон сделан прозрачным. [rich_text.rs:87](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/rich_text.rs#L87)

См. также: [моношрифт](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/node.rs#L3307).


## M06

**Вложенные цитаты** · Отличие

- **Android:** Один флаг quote, граница 2 и отступ 10; глубина не различается. [transcript.rs:1748](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1748)
- **ПК:** Рекурсивное оформление цитат с отдельной границей. [node.rs:4867](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/node.rs#L4867)

## M07

**Список задач** · Отличие

- **Android:** Текстовые символы ☑ и ☐. [markup.rs:318](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/markup.rs#L318)
- **ПК:** Нарисованные флажки и приглушение выполненного пункта. [node.rs:4237](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/node.rs#L4237)

## M08

**Ссылка в ответе** · Заметно

- **Android:** Метка выделяется цветом ссылки. В разметке остаётся признак, но не адрес для перехода. [markup.rs:242](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/markup.rs#L242)
- **ПК:** Адрес доступен для подсказки и открытия. Для путей к файлам участвует контекст проекта; нельзя просто открывать произвольный URI. [rich_text.rs:76](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/rich_text.rs#L76)

## M09

**Markdown-изображение** · Заметно

- **Android:** Остаётся альтернативный текст, не загружается картинка по адресу. [markup.rs:243](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/markup.rs#L243)
- **ПК:** Для изображения есть узел с адресом, названием и альтернативным текстом. Отображение зависит от доступности источника. [html.rs:636](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/format/html.rs#L636)

## M10

**Уже отправленное фото** · Заметно

- **Android:** В своей реплике рисуется только полученный текст; галереи фото нет. [transcript.rs:1217](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1217)
- **ПК:** Отдельные миниатюры перед текстом и просмотр изображения. [thread.rs:664](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/thread.rs#L664)

## M11

**Формулы** · Отличие

- **Android:** Нет отдельной отрисовки формул, обработка как обычного GFM. [markup.rs:3432](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/markup.rs#L3432)
- **ПК:** При наличии обработчика latex/tex возможны встроенные формулы, иначе для блока есть текстовый вариант. [content.rs:158](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/content.rs#L158)

## M12

**Диаграммы и вложенные форматы** · Только ПК

- **Android:** Именованные блоки идут в обычную карточку кода. [transcript.rs:1845](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1845)
- **ПК:** При зарегистрированном обработчике можно отрисовать вложенное содержимое и открыть исходник. Не каждый язык даёт визуализацию. [content.rs:873](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/content.rs#L873)

## M13

**Код с языком программирования** · Заметно

- **Android:** Обычный выделяемый текст, без номеров, подсветка Bash команд инструмента сюда не относится. [transcript.rs:1919](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1919)
- **ПК:** Для программного кода, направленного в редактор: только чтение, подсветка поддерживаемых языков и номера строк. Простой текст и встроенные форматы идут другим путём. [fields.rs:597](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/fields.rs#L597)

## M14

**Длинные строки программного кода** · Заметно

- **Android:** Текст в доступной колонке, нет собственного горизонтального скроллбара редактора. [transcript.rs:1918](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1918)
- **ПК:** Встроенный редактор отключает мягкий перенос и учитывает горизонтальную полосу. К простым текстовым блокам это не относится. [fields.rs:604](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/fields.rs#L604)

## M15

**Шрифт блока кода** · Отличие

- **Android:** Размер 13, высота строки 19. Использует найденный моношрифт при его наличии. [transcript.rs:1920](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1920)
- **ПК:** Высота строки равна 1,5 размера моношрифта темы. [rich_text.rs:260](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/rich_text.rs#L260)

## M16

**Длинные текстовые блоки** · Заметно

- **Android:** Карточка передаёт весь полученный текст. Нет отдельной кнопки раскрытия такого блока. [transcript.rs:1918](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1918)
- **ПК:** Без языка, md, markdown, text, plaintext, txt, text/plain, text/markdown: перенос, нет номеров, предпросмотр 12 строк / 2 000 байт → до 400 строк / 40 000 байт без пагинации. [plain_code.rs:17](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/plain_code.rs#L17)

См. также: [список языков](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/code_block.rs#L17).


## M17

**Пустая шапка без языка** · Отличие

- **Android:** Шапка и копирование есть всегда. При отсутствии названия остаётся ряд ради одной кнопки. [transcript.rs:1901](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1901)
- **ПК:** Без языка нет кнопки копирования блока; без дополнительных действий и раскрытия нет и шапки. Для именованного блока кнопка появляется по наведению или фокусу. [code_block.rs:184](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/code_block.rs#L184)

## M18

**Последний перевод строки при копировании** · Отличие

- **Android:** У закрытого именованного блока верхнего уровня копируется текст без обрамляющего перевода строки. В примере sh результат «ls -l». [markup.rs:4338](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/markup.rs#L4338)
- **ПК:** Сохраняет физический перевод строки перед закрытием: «ls -l» и LF. Незакрытый блок обрабатывается иначе. Сверять содержимое буфера. [fences.rs:166](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/markdown-render/src/fences.rs#L166)

## M19

**Широкие таблицы** · Заметно

- **Android:** Каждому столбцу равная доля, переполнение скрывается. Сжатие не зависит от длины заголовков. [transcript.rs:1847](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1847)
- **ПК:** Измерение содержимого, минимумы ширины и горизонтальная прокрутка. [node.rs:4458](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/node.rs#L4458)

## M20

**Стили в ячейках** · Отличие

- **Android:** Содержимое сводится к строке, нет обычной обработки стилей абзаца. [markup.rs:176](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/markup.rs#L176)
- **ПК:** Ячейка разбирается как форматируемый абзац. [html.rs:379](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/format/html.rs#L379)

## M21

**Копирование из таблицы** · Заметно

- **Android:** Текст в ячейке выводится без selectable. Жест выделения из обычного ответа не подключён. [transcript.rs:1871](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1871)
- **ПК:** Выделение пересекает ячейки. В буфер попадает текст с пробелами между ячейками и переводами строки между рядами, не Markdown или TSV. [node.rs:824](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/node.rs#L824)

См. также: [выделение на ПК](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/extensions/declarative/rich_text.rs#L85) · [ответ на Android](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/session.rs#L2127).


## M22

**Выделить всё** · Адаптация

- **Android:** Удержание и протягивание по словам. Команда в шапке относится к текущему блоку, не ко всему ответу. [transcript.rs:1986](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1986)
- **ПК:** Двойной и тройной клик выбирают слово или абзац, доступны действия мышью. [inline.rs:2349](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/inline.rs#L2349)

## M23

**Копирование целого ответа** · Заметно

- **Android:** Работает с доступной историей. Если начало не загружено, возможны частичная копия и подпись «Скопирована часть ответа» либо просьба загрузить историю. [transcript.rs:1725](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1725)
- **ПК:** Может дочитать недостающие страницы в фоне, отдельно для Core и Codex. Это различие содержимого буфера, не значка. [turn_copy.rs:242](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/turn_copy.rs#L242)

## M24

**Горизонтальная черта** · Отличие

- **Android:** У разделителя та же толщина 1, но интервалы как у соседних блоков Markdown. [transcript.rs:1876](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1876)
- **ПК:** Размер просвета зависит от шрифта, предыдущего блока и уровня вложенности. Черта отделяет разделы сильнее, чем обычный абзац. [node.rs:5022](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/node.rs#L5022)

## M25

**Размер текста таблицы** · Отличие

- **Android:** Всегда 14, не следует размеру сообщений. [transcript.rs:1870](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1870)
- **ПК:** 14/15 кегля основного текста. Значения совпадают при размере 15, расходятся на других размерах. [node.rs:5010](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/node.rs#L5010)

## M26

**Поля ячеек и разделители** · Отличие

- **Android:** Выравнивание сверху, по 6 со всех сторон. Нет вертикальных линий между ячейками. [transcript.rs:1858](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1858)
- **ПК:** Центрирование по вертикали, по горизонтали 0,75 rem, по вертикали 7. Есть разделители толщиной 1. [node.rs:4701](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/text/node.rs#L4701)

## M27

**Блок кода внутри цитаты или списка** · Отличие

- **Android:** Карточка с собственной кнопкой копирования внутри обёртки цитаты или списка. [transcript.rs:1845](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1845)
- **ПК:** Такой блок остаётся в форматированном документе без отдельной кнопки карточки верхнего уровня. [README.md:53](https://github.com/Proteus-harness/Proteus-desktop-extensions/blob/c6ba55a64a6223b0f271997085456e48e72d32a0/packages/markdown-render/README.md#L53)

[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [T](./tools.md) · [W](./widgets.md) · [P](./preferences.md) · [N](./chats.md) · [A](./android.md) · [V](./visuals.md)
