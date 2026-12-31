[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [M](./text.md) · [T](./tools.md) · [W](./widgets.md) · [N](./chats.md) · [A](./android.md) · [V](./visuals.md)

# P. Настройки, внешний вид и провайдеры

**Сценарий для сверки.** Пройти от настроек до нужного поля и обратно при 320 и 400 dp, с крупными строками и без. Проверить сброс, клавиатуру и перезапуск. Для «Провайдеров» проверить старую версию каталога и отсутствие связи.

Версия 0.2.26. Источники приведены в каждом пункте. Замеры показаны отдельно. Оценка «Заметно» означает приоритет для проверки, не обязательно ошибку.

## P01

**Старт настроек** · Отличие

- **Android:** На узком экране оглавление. На широком от 42 rem — боковая панель и «Выберите раздел». [settings.rs:757](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L757)
- **ПК:** Сразу «Провайдеры» с профилем, иначе «Внешний вид». [context.rs:39](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/context.rs#L39)

## P02

**Поиск по настройкам** · Отличие

- **Android:** Отдельного поля и выдачи нет. Поиск чатов и моделей не ищет по настройкам. [nav.rs:25](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/nav.rs#L25)
- **ПК:** Поиск разделов и описаний, переход к найденной настройке. [nav.rs:90](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/nav.rs#L90)

## P03

**Разделы без пары** · Только ПК

- **Android:** Доступны «Чат», «Внешний вид», «Виджеты», «Провайдеры» и после привязки «Подключение». [nav.rs:43](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/nav.rs#L43)
- **ПК:** Есть также модели и режимы, слоты профиля, инструменты, хуки, модули, каталог, MCP, навыки, пакеты, конфигурации, клавиши и расширения. Зависят от профиля. [nav.rs:32](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/nav.rs#L32)

## P04

**Переключатель и сброс** · Адаптация

- **Android:** Тумблер 36×20, бегунок 16; в обычных настройках нажимается строка. Сброс перед тумблером. [settings.rs:226](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L226)
- **ПК:** Сходная геометрия, у названия есть сброс и справка; отдельная зона переключателя. [widgets.rs:183](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/widgets.rs#L183)

## P05

**Сохранение оформления** · Отличие

- **Android:** Результат вызова os.save отбрасывается. Если вызов завершится ошибкой, экран об этом не сообщит; не тестировалось отказом диска. [mod.rs:332](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L332)
- **ПК:** Состояние ошибки сохранения доступно в интерфейсе. Это не относится к записи списка моделей на ПК. [client.rs:633](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L633)

## P06

**Чат → Размер текста** · Отличие

- **Android:** 12–22 с шагом 1, исходно 16. Меняется размер образца-числа, запись при отпускании. [settings.rs:955](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L955)
- **ПК:** Значения совпадают. Число обычного размера, изменение применяется в движении. [sizes.rs:41](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/sizes.rs#L41)

## P07

**Компактные цепочки** · Совпадает

- **Android:** Включены. Перестраивается отображение инструментов и рассуждений. [settings.rs:295](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L295)
- **ПК:** Тоже включены. На ПК отдельно пояснено, что объединится. [client.rs:529](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L529)

## P08

**Автопрокрутка при чтении истории** · Заметно

- **Android:** Включение сразу ставит FollowMode::Tail. На релизной APK воспроизведён переход с места чтения в конец без нового ответа. [settings.rs:299](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L299)
- **ПК:** Разрешает следование, только если нижний остаток и расстояние до конца не больше 0,5. Не переносит читателя вниз только из-за переключателя. [scroller.rs:367](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller.rs#L367)

![Сравнение при переключении автопрокрутки](./autoscroll.png)

## P09

**Шрифты и ширина диалога** · Отличие

- **Android:** Есть размер текста, но нет независимых семейств для своих сообщений и ответов, ширины и меток. [settings.rs:688](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L688)
- **ПК:** Два выбора гарнитуры. Ширина от 420 до 1600, шаг 10, исходно 820. Метки включены. [client.rs:523](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L523)

## P10

**Режим отправки** · Отличие

- **Android:** Нет раздела «Поле ввода» с выбором сочетания. [settings.rs:693](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L693)
- **ПК:** Варианты Enter и Ctrl + Enter. Различие важно с внешней клавиатурой. [client.rs:517](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L517)

## P11

**Уведомления чата** · Адаптация

- **Android:** Отдельного селектора в «Чате» нет. Фоновая связь и завершение хода обрабатываются отдельно. [completion.rs:10](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/completion.rs#L10)
- **ПК:** «Когда окно в фоне» или «Выключены». [client.rs:553](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L553)

## P12

**Подпись: время, TPS, модель** · Совпадает

- **Android:** Исходно включены, первые три поля в этом порядке. [appearance.rs:118](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/appearance.rs#L118)
- **ПК:** Те же значения и форматирование; доступны пояснения расчёта. [preferences.rs:443](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/preferences.rs#L443)

## P13

**Подпись: Cache hit, вход, выход** · Совпадает

- **Android:** Поля 4–6 исходно выключены. [appearance.rs:121](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/appearance.rs#L121)
- **ПК:** Тот же порядок и исходные флаги. [preferences.rs:446](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/preferences.rs#L446)

## P14

**Порядок подписи** · Адаптация

- **Android:** Удержание строки, место вставки и отдельный сброс порядка. [settings.rs:352](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L352)
- **ПК:** Перенос мышью, также Ctrl+Shift+↑/↓. Область переключателя исключается. [client.rs:570](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L570)

## P15

**Показывать сведения постоянно** · Отличие

- **Android:** Отдельного переключателя нет. Подпись обрезается по ширине. [transcript.rs:1271](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1271)
- **ПК:** Настраивается, исходно выключено. На сенсорном устройстве нужна альтернатива наведению. [client.rs:605](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L605)

## P16

**Тема** · Заметно

- **Android:** Одна палитра, группы тёмных и светлых тем, образцы цветов, текущая отмечена галочкой. [themes.rs:21](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/themes.rs#L21)
- **ПК:** Системная, тёмная или светлая схема, выбор двух палитр и пользовательские темы. Совпадение цветов не означает одинаковое переключение. [client.rs:374](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L374)

## P17

**Масштаб интерфейса** · Заметно

- **Android:** Ползунок 85–130% с шагом 5, исходно 100%. [slider.rs:16](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/slider.rs#L16)
- **ПК:** Селектор 75, 80, 90, 100, 110, 125, 150, 175 и 200%; есть горячие клавиши. [client.rs:44](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L44)

## P18

**Скругление углов** · Отличие

- **Android:** От 0 до 32, шаг 1, исходно 16. Запись при отпускании. [settings.rs:969](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L969)
- **ПК:** Те же значения, применение при движении, справка о радиусе. [sizes.rs:43](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/sizes.rs#L43)

## P19

**Анимации** · Совпадает

- **Android:** Полные, уменьшенные, выключены. Также учитываются системные ограничения. [choices.rs:38](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/choices.rs#L38)
- **ПК:** Те же варианты, исходно полные. [client.rs:27](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L27)

## P20

**Крупные строки** · Адаптация

- **Android:** Настройки 35→44, пункты меню 26→44, сессии 30→44, высота слота 28→44. По умолчанию выключено. [appearance.rs:145](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/appearance.rs#L145)
- **ПК:** Нет отдельного переключателя увеличения областей касания. Не сравнивать со сменой размера шрифта. [client.rs:402](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L402)

## P21

**Шрифт интерфейса и ширина настроек** · Отличие

- **Android:** Нет отдельного размера шрифта интерфейса. Содержимое ограничено 752. [settings.rs:886](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L886)
- **ПК:** Отдельная гарнитура, размер, ширина настроек, счётчики FPS и памяти на поддерживаемых системах. [client.rs:402](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L402)

## P22

**Обрезка и подсказки** · Отличие

- **Android:** У длинных подписей часто truncate, нет выбора визуального эффекта и таймера подсказок. [settings.rs:537](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L537)
- **ПК:** Плавное затемнение или многоточие, задержка и содержимое подсказок. [client.rs:449](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/client.rs#L449)

## P23

**Доступность провайдеров** · Адаптация

- **Android:** Вне примера нужны связь и открытый чат. Индикатор ожидания, «Обновить», ошибки. [providers.rs:70](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/providers.rs#L70)
- **ПК:** Используется профиль окна, при отсутствии подключений доступно добавление. [providers.rs:118](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/providers.rs#L118)

## P24

**Вкладки подключений** · Отличие

- **Android:** Горизонтальная прокрутка, группы доступного каталога. [providers.rs:113](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/providers.rs#L113)
- **ПК:** Есть и отключённые подключения, маркер изменений, контекстное переименование. [tabs.rs:225](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/tabs.rs#L225)

## P25

**Управление провайдером** · Только ПК

- **Android:** Только список моделей и его настройки. Нет формы секретов. [providers.rs:219](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/providers.rs#L219)
- **ПК:** Создание, вход, дополнительные параметры, форма и JSON, отключение и удаление. Эти права автоматически не переносить. [providers.rs:178](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/providers.rs#L178)

## P26

**ID, копирование, видимость** · Отличие

- **Android:** Одна строка, моноширинный ID с обрезкой, кнопка копирования, переключатель. При ожидании записи действия блокируются. [providers.rs:244](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/providers.rs#L244)
- **ПК:** Та же основная компоновка, затухание имени, подсказки и прямое изменение настроек окна. [picker.rs:219](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/providers/picker.rs#L219)

## P27

**Уровни Effort** · Отличие

- **Android:** Мультивыбор без закрытия и счётчик доступных уровней из каталога. [providers.rs:275](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/providers.rs#L275)
- **ПК:** Есть также данные сохранённых и редактируемых пресетов; список уровней не всегда один и тот же. [choices.rs:153](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/models/choices.rs#L153)

## P28

**Перестановка моделей** · Отличие

- **Android:** Подсказка говорит про строку, но долгое нажатие привязано к области ID. Нажатие на другие действия не начинает перенос. [drag.rs:117](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/providers/drag.rs#L117)
- **ПК:** Перетаскивание мышью, есть управление клавиатурой. [picker.rs:272](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/providers/picker.rs#L272)

[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [M](./text.md) · [T](./tools.md) · [W](./widgets.md) · [N](./chats.md) · [A](./android.md) · [V](./visuals.md)
