[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [M](./text.md) · [W](./widgets.md) · [P](./preferences.md) · [N](./chats.md) · [A](./android.md) · [V](./visuals.md)

# T. Инструменты, рассуждения, запросы и субагенты

**Сценарий для сверки.** Раскрыть группу, затем вложенный Code Mode, команду и вывод в 401 короткую строку. Проверить последнюю строку через интерфейс и буфер отдельно. Во время запроса отключить сеть. Проверить отдельный вопрос и несколько одновременных запросов.

Версия 0.2.26. Источники приведены в каждом пункте. Замеры показаны отдельно. Оценка «Заметно» означает приоритет для проверки, не обязательно ошибку.

## T01

**Раскрытие вызова** · Адаптация

- **Android:** Нажимается вся ширина, минимум 23 или 44 в крупном режиме. [transcript.rs:1418](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1418)
- **ПК:** Зона по подписи, наведение и клавиатурный фокус. [kit.rs:255](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/kit.rs#L255)

## T02

**Короткие рассуждения** · Совпадает

- **Android:** Короткая сводка выводится текстом, остальное раскрывается как «Рассуждения». [transcript.rs:1425](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1425)
- **ПК:** Та же базовая эвристика для заголовков; обработчик пустого состояния отдельный. [reasoning.rs:17](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/reasoning.rs#L17)

## T03

**Сжатие контекста** · Только ПК

- **Android:** Системная заметка, копируется полученный текст. Отдельного просмотра сводки нет. [transcript.rs:1233](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1233)
- **ПК:** Архив, «Показать сводку» / «Скрыть сводку», отдельное копирование или сообщение о недоступности. [reasoning.rs:126](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/reasoning.rs#L126)

## T04

**Сводная строка инструментов** · Отличие

- **Android:** Счётчики Tools и Reasoning, статус, архив, таймер и стрелка. Значок различает частичное и полное исключение. [transcript.rs:1473](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1473)
- **ПК:** Дополнительно доступна подсказка с количеством исключённых записей. [tool_chain.rs:218](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_chain.rs#L218)

## T05

**Исчезла связь с ПК** · Отличие

- **Android:** Значок зависит от последнего статуса сообщения. У таймера есть проверка ready, у глифа нет. Риск устаревшего статуса, нужен тест с разрывом. [transcript.rs:1512](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1512)
- **ПК:** Running и WaitingApproval при разрыве становятся Interrupted. [tool_row.rs:108](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_row.rs#L108)

## T06

**Иерархия вложенных вызовов** · Заметно

- **Android:** При наличии родителя добавляется один отступ 16, независимо от глубины и открытости родителя. Отступ общей группы отдельный. [transcript.rs:1538](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1538)
- **ПК:** До четырёх уровней по 12. Свёрнутый Code Mode скрывает дочерние вызовы. [nesting.rs:136](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_chain/nesting.rs#L136)

## T07

**Code Mode** · Заметно

- **Android:** Универсальная подпись без счётчика вложенных вызовов, сначала код, потом результат. [transcript.rs:1571](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1571)
- **ПК:** «Code Mode», число вызовов при положительном счётчике, «Вывод», затем «JavaScript». [tool_row.rs:640](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_row.rs#L640)

## T08

**Доступность деталей** · Адаптация

- **Android:** Нужен доступный текст или подписка. При запросе деталей маленький значок загрузки. [transcript.rs:1532](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1532)
- **ПК:** Локальные детали открываются сразу. Диагностическая подсказка по наведению — у свёрнутых failed/denied. [tool_row.rs:167](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_row.rs#L167)

## T09

**Аргументы инструмента** · Адаптация

- **Android:** Показывает переданные subject и output. Полный набор аргументов нельзя добавлять не проверив разрешения. [transcript.rs:1574](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1574)
- **ПК:** Именованные аргументы, короткие значения в строке и длинные блоками. [tool_row.rs:663](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_row.rs#L663)

## T10

**Изменённые файлы** · Заметно

- **Android:** Есть счётчики +N / −N, раскрытие универсальными текстовыми блоками. [transcript.rs:1548](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1548)
- **ПК:** Специализированное сравнение и доступ к исходному результату. При готовом сравнении успешный вывод не дублируется как текст. [tool_row.rs:557](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_row.rs#L557)

## T11

**Обновление плана** · Отличие

- **Android:** Общий текстовый блок вызова, нет отдельных статусов пунктов. [transcript.rs:1570](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1570)
- **ПК:** Список со значками для статусов задач. При распознанном плане успешный вывод не дублируется, ошибка остаётся видимой. [tool_row.rs:742](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_row.rs#L742)

## T12

**Терминал: write_stdin** · Отличие

- **Android:** Обычный вывод и таймер при выполнении. [transcript.rs:1578](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1578)
- **ПК:** Для распознанного опроса выделяется строка сессии и статуса, отделяется служебный текст. [terminal.rs:10](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_row/terminal.rs#L10)

## T13

**Команда Bash и результат** · Отличие

- **Android:** Подсветка команды у shell и exec_command, без неё у результата. Шрифт 13/19. [transcript.rs:1616](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1616)
- **ПК:** Подсветка также для команды, а не для вывода. Моношрифт темы и стиль text_xs. [tool_row.rs:262](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_row.rs#L262)

## T14

**Ошибка или отказ** · Совпадает

- **Android:** Рамка результата толщиной 1 и непрозрачностью 50%. [transcript.rs:1613](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1613)
- **ПК:** Такая же рамка. Отдельная подсказка для закрытой строки доступна мышью. [tool_row.rs:253](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_row.rs#L253)

## T15

**Свёрнутый длинный вывод** · Адаптация

- **Android:** Порог 12 строк / 2 000 байт, высота дополнительно ограничена 240, затухание 56. [transcript.rs:1650](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1650)
- **ПК:** Те же пороги, градиент 56 при базовом масштабе, нет второго ограничения высоты 240. [tool_row.rs:427](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_row.rs#L427)

## T16

**Раскрытие более 400 строк** · Заметно

- **Android:** После лимита виден текст «Ещё строк: N», перейти к этим строкам нельзя. Для 401 короткой строки в пределах лимита передачи копирование полученного блока включает и строку 401. [tool_preview.rs:149](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/tool_preview.rs#L149)
- **ПК:** Страницы по 400 строк / 40 000 байт, «Назад», «Часть N», «Далее». Проверять на 401 короткой строке, чтобы не задеть лимит передачи. [tool_row.rs:360](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_row.rs#L360)

См. также: [пределы](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/branding/tool_preview.rs#L3) · [управление](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1650).


## T17

**Что копирует инструмент** · Заметно

- **Для телефона на хосте:** Копирует полученный блок. Для отдельно запрошенных деталей хост ограничивает subject и output по 16 КиБ и вызывает trim_end. Конечные пробелы могут пропасть даже без предупреждения об обрезке. [details.rs:143](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/details.rs#L143)
- **ПК:** Копирует исходный текст независимо от видимой страницы. [tool_row.rs:411](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_row.rs#L411)

См. также: [кнопка](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1690).


## T18

**Время команды** · Адаптация

- **Android:** Для exec_command, shell и write_stdin отсчёт зависит от момента наблюдения на телефоне, показ после 3 секунд. [activity.rs:96](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/activity.rs#L96)
- **ПК:** Для running доступно исходное время, для approved — момент наблюдения; порог тоже 3 секунды. [elapsed.rs:19](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/tool_row/elapsed.rs#L19)

## T19

**Время группы** · Адаптация

- **Android:** С первого наблюдения запуска на телефоне. После переподключения показания могут отличаться. [activity.rs:156](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/activity.rs#L156)
- **ПК:** От начала корневого запуска, учтена область подписи при раскрытии. [view.rs:49](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/view.rs#L49)

## T20

**Ожидание ответа** · Отличие

- **Android:** При наличии запроса строка размышления не создаётся, действие вынесено над полем. [session.rs:1787](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/session.rs#L1787)
- **ПК:** При активном запуске предусмотрены «Жду ответа» и «Остановка…». [session.rs:321](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/session.rs#L321)

## T21

**Заголовок субагента** · Отличие

- **Android:** Одна сокращённая полужирная подпись, статус, стрелка 14. [transcript.rs:1514](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1514)
- **ПК:** Раздельные роль и описание, подсказка недоступности, отдельный значок неизвестного состояния. [thread.rs:749](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/thread.rs#L749)

## T22

**Чтение субагента** · Адаптация

- **Android:** Вложенный экран с возвратом назад и повтором, при чтении истории временно останавливает опрос. [child.rs:361](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/child.rs#L361)
- **ПК:** Отдельный документ только для чтения, обновление зависит от видимости и состояния родителя. [readonly.rs:314](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/readonly.rs#L314)

## T23

**Подтверждение действия** · Заметно

- **Android:** Открывает только первый запрос, две кнопки: «Разрешить» и «Отклонить». [panels.rs:193](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/panels.rs#L193)
- **ПК:** Выбор ожидающего запроса, срок разрешения, запоминание, для одинаковых — «Все N». Расширять полномочия удалённого клиента автоматически нельзя. [requests.rs:443](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/requests.rs#L443)

## T24

**Вопрос с вариантами** · Заметно

- **Android:** Свободный ввод при is_other либо без вариантов. Есть «Назад» и «Далее», неполученный ответ пропустить нельзя. [panels.rs:247](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/panels.rs#L247)
- **ПК:** Есть нумерация, текстовое поле, «Пропустить» и «Закрыть без ответа». [question_card.rs:57](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/question_card.rs#L57)

## T25

**Секретные или большие формы** · Адаптация

- **Android:** «Этот запрос можно завершить только на компьютере». Проекция ограничивает размер и состав формы. [panels.rs:195](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/panels.rs#L195)
- **ПК:** Секретный ответ вводится в маскированное поле на хосте. Не переносить секреты ради сходства. [projection.rs:96](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/projection.rs#L96)

[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [M](./text.md) · [W](./widgets.md) · [P](./preferences.md) · [N](./chats.md) · [A](./android.md) · [V](./visuals.md)
