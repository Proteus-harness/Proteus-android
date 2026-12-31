[Все разделы](./README.md) · [S](./scroll.md) · [M](./text.md) · [T](./tools.md) · [W](./widgets.md) · [P](./preferences.md) · [N](./chats.md) · [A](./android.md) · [V](./visuals.md)

# C. Поле ввода, вложения и очередь

**Сценарий для сверки.** Чат Core, не пример. Ввести 1, 5, 10 и 13 строк, затем тот же черновик во время ответа. Сравнить высоту, каретку и число действий. В тестовом проекте выбрать два разных изображения. Убедиться, что стало вложением, что записано на диск и какие данные получает модель.

Версия 0.2.26. Источники приведены в каждом пункте. Замеры показаны отдельно. Оценка «Заметно» означает приоритет для проверки, не обязательно ошибку.

## C01

**Поле в одну строку** · Совпадает

- **Android:** Высота 86 при размере шрифта 16, без вложения. Текст: поля 10 и 8, строка 20. [composer.rs:100](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L100)
- **ПК:** 86 в проверенном кадре. Общие input_body, writing_surface, composer_frame. [composer.rs:50](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L50)

## C02

**Центры «+» и ↑** · Совпадает

- **Android:** 22,89–23,11 от нижнего и соответствующего бокового края на 320 и 400 dp. [composer.rs:666](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L666)
- **ПК:** 23 в тестовом окне. Сдвигать все кнопки не надо. [composer.rs:145](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L145)

![Увеличенные края поля ввода](./controls.png)

## C03

**Квадрат действия** · Совпадает

- **Android:** Видимый квадрат 24, глиф 14, шаг 28 в обычном режиме. При крупных строках шаг 44, но квадрат по-прежнему 24. [composer.rs:679](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L679)
- **ПК:** Та же квадратная кнопка и action_slot. Это зазор между поверхностями, не между штрихами иконок. [icon_button.rs:8](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/kit/icon_button.rs#L8)

## C04

**Зона попадания** · Адаптация

- **Android:** 30×36, отнесена от соседнего виджета. В крупном режиме 44×44. [layout.rs:149](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/layout.rs#L149)
- **ПК:** Мышь попадает в саму кнопку. Слот не расширяется до 44. [composer.rs:146](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L146)

## C05

**Перенос ряда кнопок** · Совпадает

- **Android:** Группы слева и справа используют input_controls. При двух полосах допускается перенос между ними. [composer.rs:730](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L730)
- **ПК:** Тот же конструктор; при одной полосе сужается именно она, а не кнопки. [composer.rs:145](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L145)

## C06

**Подсказка пустого поля** · Совпадает

- **Android:** «Сообщение для Proteus», непрозрачность 65%. [composer.rs:479](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L479)
- **ПК:** То же для Proteus. У Codex отдельное поле. [mod.rs:481](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mod.rs#L481)

## C07

**Длинный черновик** · Заметно

- **Android:** Предел видимой области текста 90. При строке 20 это 4½ строки; ниже начинается внутренняя прокрутка. Тот же предел у поля, видимого за меню. [composer.rs:491](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L491)
- **ПК:** Textarea растёт от 1 до 12 строк. Для сравнения ввести 5 и 10 строк, увеличить шрифт. [mod.rs:481](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mod.rs#L481)

См. также: [предел 90](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L106) · [пассивное поле](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L783).


## C08

**Шрифт поля** · Отличие

- **Android:** Встроенный StyledText с размером чата, высота строки max(20, 1,25 × размер). [composer.rs:416](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L416)
- **ПК:** Настоящий Textarea, отдельное семейство для пользовательского текста. Переносы не обязаны совпадать. [composer.rs:176](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L176)

## C09

**Каретка и выделение в поле** · Отличие

- **Android:** Рисует каретку шириной 1,6 и выделение цветом ссылки с прозрачностью 42%. Тап сбрасывает выделение и ставит каретку. [composer.rs:420](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L420)
- **ПК:** Позицию, каретку и выделение обслуживает компонент редактора. Поведение мыши отдельно от IME. [composer.rs:161](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L161)

## C10

**Экранная клавиатура** · Адаптация

- **Android:** За основу берётся больший из двух отступов: клавиатура или безопасная зона. При скрытии поле следует за ней. [mod.rs:674](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L674)
- **ПК:** Отступ composer_frame от края рабочей области. Телефонной клавиатуры нет. [composer.rs:50](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L50)

## C11

**Enter и перевод строки** · Отличие

- **Android:** В IME обычный Enter вставляет перевод строки; отдельный обработчик GPUI Enter без Shift пытается отправить. Поиск модели обрабатывается отдельно. [ImeInput.java:344](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/ImeInput.java#L344)
- **ПК:** Выбор отправки Enter или Ctrl+Enter, режим сообщается прямо в подсказке. Проверять IME и внешнюю клавиатуру отдельно. [composer.rs:229](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L229)

## C12

**Кнопки во время ответа** · Заметно

- **Android:** Если есть run_id и черновик уже можно отправить, одновременно показаны ■ и ↑ «В очередь». Дополнительный слот меняет доступную ширину для виджетов. [composer.rs:700](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L700)
- **ПК:** Справа единственный слот: ■ вместо ↑, пока идёт ответ. В Core сообщение в очередь всё равно можно отправить клавиатурой, пока не начата остановка. [composer.rs:149](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L149)

См. также: [очередь на ПК](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/session.rs#L133).


## C13

**Готовность к отправке** · Адаптация

- **Android:** Кроме текста или файла проверяет связь, ожидающие вопросы, неподтверждённую отправку, выбор файла и блокировку модели. [composer.rs:307](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L307)
- **ПК:** Проверяет can_submit, пустоту поля, вложения и их загрузку. Мобильные проверки удалённого состояния нужны. [composer.rs:207](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L207)

## C14

**Остановка** · Адаптация

- **Android:** Тап привязан к ID показанного запуска. Не должен остановить следующий ход. [composer.rs:702](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L702)
- **ПК:** ■, есть подсказка Esc или Ctrl+C / ⌘C. [composer.rs:100](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L100)

## C15

**Тап «+»** · Отличие

- **Android:** Сначала панель «Добавить»: «Файл до 5 МБ» и «Вставить из буфера». [panels.rs:469](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/panels.rs#L469)
- **ПК:** Сразу выбор изображений. Подсказка «Прикрепить изображения». Это дополнительный шаг, а не другой отступ. [composer.rs:79](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L79)

## C16

**Ожидание вложения** · Отличие

- **Android:** Знак «+» остаётся. Отправка заблокирована с начала выбора. [composer.rs:687](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L687)
- **ПК:** Открытие системного диалога само по себе не меняет «+». Блокировка и индикатор «Загружаю изображения» появляются при чтении выбранных файлов. [composer.rs:84](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L84)

## C17

**Второе вложение** · Заметно

- **Android:** Один слот. Успешный выбор второго файла заменяет первый; отмена оставляет первый. [link.rs:95](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/link.rs#L95)
- **ПК:** До четырёх изображений суммарно до 5 МиБ, возможны повторы. [attachment_io.rs:86](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/attachment_io.rs#L86)

См. также: [предел и добавление на ПК](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/attachments.rs#L207).


## C18

**Превью вложения** · Отличие

- **Android:** Значок, сокращённое имя и постоянно видимый крестик. Даже фото показывается как файл. [composer.rs:754](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L754)
- **ПК:** Миниатюры изображений, крестик при наведении. [attachments.rs:437](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/attachments.rs#L437)

## C19

**Файл, не являющийся изображением** · Адаптация

- **Android:** Можно передать один документ. Текстовый буфер вставляется отдельно. [panels.rs:470](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/panels.rs#L470)
- **ПК:** Действие «+» работает с изображениями. Для мобильных документов на ПК предусмотрена отдельная обработка в проекте. [files.rs:93](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/files.rs#L93)

## C20

**Буфер обмена** · Адаптация

- **Android:** «Вставить из буфера» ищет текст и объясняет, когда его нет. [panels.rs:426](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/panels.rs#L426)
- **ПК:** Вставка отдельно перехватывает изображение без непустого текста и путей. Есть перенос файлов на чат. [attachments.rs:287](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/attachments.rs#L287)

## C21

**Размер запроса** · Отличие

- **Android:** 32 000 байт текста, один файл до 5 МиБ включительно, заголовок JSON до 65 536 байт после экранирования. Файл проверяется уже при импорте. «Меньше 5 МБ» в ошибке против «до 5 МБ» в меню. [remote.rs:371](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/remote.rs#L371)
- **ПК:** 32 000 байт — ограничение именно удалённого протокола, не настройка Textarea на ПК. Размер нельзя объяснять числом букв. [protocol.rs:171](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/crates/remote/src/protocol.rs#L171)

См. также: [импорт](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/Platform.java#L163) · [JSON](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/remote.rs#L531).


## C22

**Панель сохранённых черновиков** · Отличие

- **Android:** Высота списка ограничена 96, подпись «Черновик», обрезка строки, касание возвращает в поле. [composer.rs:738](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L738)
- **ПК:** До 160 при 100%, разные подписи для черновика и неподтверждённого сообщения, отдельные кнопки копирования и возврата. [composer.rs:123](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L123)

## C23

**Нет подтверждения** · Отличие

- **Android:** Отдельная плашка «Нет подтверждения. Сверьте переписку перед повтором.» и закрытие «Проверено, закрыть». [feedback.rs:114](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/feedback.rs#L114)
- **ПК:** «Доставка не подтверждена» в самой строке черновика с возвратом в поле. [composer.rs:131](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L131)

## C24

**Превью очереди** · Совпадает

- **Android:** Сокращает текст при 8 строках или 1024 байтах. [transcript.rs:2017](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L2017)
- **ПК:** Те же пороги для peek_block. Это не предел длины отправляемого сообщения. [composer.rs:380](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L380)

## C25

**Команды под очередью** · Отличие

- **Android:** Кнопки от 28 и подпись 13/20. У черновика есть ↑, у очереди — редактирование и удаление. [transcript.rs:1312](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1312)
- **ПК:** Строка 20, подпись text_xs, маленькие кнопки; при невозможности править показывает число картинок. [composer.rs:304](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L304)

## C26

**Редактирование очереди** · Адаптация

- **Для телефона на хосте:** Только при разрешении сервера: без изображений, текст не обрезан, в пределах протокола. [projection.rs:33](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/projection.rs#L33)
- **ПК:** Редактирование доступно и с изображениями, если есть все локальные копии. [composer.rs:304](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L304)

## C27

**Запрос над полем** · Отличие

- **Android:** Полноширинный ряд после полос виджетов, одна кнопка для первого запроса. Нажатие открывает панель. [composer.rs:660](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L660)
- **ПК:** Выбор активности и раскрытая часть встроены в док, важен порядок поступления. Не путать высоту запроса с отступом виджетов. [activity_dock.rs:163](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/activity_dock.rs#L163)

## C28

**Фото как вход для модели** · Заметно

- **Android:** Любому вложению, включая фото, передаётся kind: file. Хост сохраняет документ в локальном проекте и дописывает путь. Нет гарантии, что модель увидит картинку. [remote.rs:557](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/remote.rs#L557)
- **ПК:** В обычном поле ПК изображения передаются в request.images. Хост уже различает Image и File, но Android не выбирает Image. [files.rs:105](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/files.rs#L105)

См. также: [сохранение и путь](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/files.rs#L135) · [вложенные изображения ПК](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/actions.rs#L319).


## C29

**Двойной тап по черновику** · Отличие

- **Android:** Повторное касание ставит каретку. Удержание и выделение в тексте ответа — другой обработчик. [composer.rs:498](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L498)
- **ПК:** Двойной клик выделяет слово, тройной — строку. [state.rs:3386](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/input/base/state.rs#L3386)

## C30

**Удаление составных эмодзи** · Заметно

- **Android:** В IME.sendKeyEvent стрелки и удаление работают по кодовым точкам. Аппаратный путь в draft.rs учитывает графемы. Риск частичного удаления у некоторых клавиатур, не проверено на устройстве. [ImeInput.java:323](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/ImeInput.java#L323)
- **ПК:** Редактор ориентируется на графемные границы. Сравнить удаление семейного эмодзи и буквы с отдельным ударением. [state.rs:5230](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/vendor/gpui-base/src/input/base/state.rs#L5230)

См. также: [аппаратный путь](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/draft.rs#L630).


## C31

**Пробелы по краям при отправке** · Отличие

- **Android:** Проверка пустоты по trim, но в запрос записывает исходный текст. [remote.rs:572](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/remote.rs#L572)
- **ПК:** В запрос передаёт обрезанный текст, оригинал хранит отдельно на случай ошибки. Особенно заметно на первой строке кода. [actions.rs:269](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/actions.rs#L269)

## C32

**Сбой подтверждения правки очереди** · Адаптация

- **Android:** Предусмотрен отдельный восстановительный черновик. [link.rs:1026](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/link.rs#L1026)
- **ПК:** Уведомление об ошибке без такого же механизма восстановления. [actions.rs:637](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/actions.rs#L637)

[Все разделы](./README.md) · [S](./scroll.md) · [M](./text.md) · [T](./tools.md) · [W](./widgets.md) · [P](./preferences.md) · [N](./chats.md) · [A](./android.md) · [V](./visuals.md)
