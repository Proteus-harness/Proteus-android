[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [M](./text.md) · [T](./tools.md) · [W](./widgets.md) · [P](./preferences.md) · [A](./android.md) · [V](./visuals.md)

# N. Окно, список сессий и проекты

**Сценарий для сверки.** Проект с более чем пятью корневыми чатами, одним архивным, одним дочерним и одним ожидающим ответа. Искать по проекту, названию и превью. Сравнить действия строки, группировку и место возврата.

Версия 0.2.26. Источники приведены в каждом пункте. Замеры показаны отдельно. Оценка «Заметно» означает приоритет для проверки, не обязательно ошибку.

## N01

**Верхняя полоса** · Отличие

- **Android:** Высота 38, шаг между элементами 2, фон rail. Сессии слева, справа настройки и при подключении новый чат. Выделение текста заменяет всю шапку. [mod.rs:487](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L487)
- **ПК:** Заголовок окна 34 и отдельные вкладки. У заголовка своя роль цвета title_bar, группы с шагом 4. Сравнивать с одной только полосой вкладок некорректно. [title.rs:22](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chrome/title.rs#L22)

## N02

**Заголовок чата** · Адаптация

- **Android:** Минимальная ширина области 36, сокращение имени, касание ведёт в конец переписки. [mod.rs:551](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L551)
- **ПК:** Слева логотип и профиль, управление вкладками и окном. У кнопки «вниз» собственный обработчик. [top.rs:35](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chrome/top.rs#L35)

## N03

**Настройки и меню приложения** · Адаптация

- **Android:** Шестерёнка справа в шапке. Вместо чатов в демо — возврат из примера. [mod.rs:584](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L584)
- **ПК:** Настройки в боковой полосе и меню логотипа. В меню есть выход. «Задачи» требуют специального режима. [top.rs:123](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chrome/top.rs#L123)

## N04

**Рабочее пространство** · Только ПК

- **Android:** Один активный документ и панели поверх чата, нет системы закрепляемых вкладок, соседних плиток и отдельных окон. [mod.rs:40](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L40)
- **ПК:** Рабочая область с повторным открытием документов, вкладками и разделением на панели. [mod.rs:1](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/tabs/mod.rs#L1)

## N05

**Файлы, Git и терминал** · Только ПК

- **Android:** В интерфейсе чата нет самостоятельных панелей этих расширений. Вложение не заменяет редактор. [mod.rs:40](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L40)
- **ПК:** В Desktop панели и документы расширений, терминальные вкладки. Не часть задачи выравнивания отступов. [rail.rs:82](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chrome/rail.rs#L82)

## N06

**Назад и Escape** · Адаптация

- **Android:** Сначала ближайший уровень: клавиатура, перенос, меню, подстраница, поиск или дочерний документ. Зависит от активного состояния. [mod.rs:800](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L800)
- **ПК:** Escape и контекст клавиатуры окна. Нет слоя экранной клавиатуры. [DESIGN.md:66](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/DESIGN.md#L66)

## N07

**Открытие списка** · Адаптация

- **Android:** Затемнение подложки, нижняя панель шириной до 530. Для сессий высота фиксирована относительно доступной области, сам список виртуальный. [panels.rs:503](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/panels.rs#L503)
- **ПК:** Боковая панель с собственной шириной. Чат остаётся рядом и доступен. [sidebar.rs:14](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/panels/sidebar.rs#L14)

## N08

**Действия над списком** · Отличие

- **Android:** «Сессии», плюс, лупа «Поиск чатов», при ожидании индикатор, затем ×. При поиске строка заменяет кнопки. [mod.rs:440](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L440)
- **ПК:** «Поиск по сессиям», отдельное открытие папки и плюс. Различаются порядок и текст. [header.rs:36](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/panels/header.rs#L36)

## N09

**Подсказка и курсор поиска** · Отличие

- **Android:** «Чат или проект». Выход обнуляет прокрутку списка. Поиск не меняет черновик. [composer.rs:413](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L413)
- **ПК:** «Поиск по сессиям». Клавиатурный курсор и переход к первому совпадению по Enter. [session_list.rs:120](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/panels/session_list.rs#L120)

## N10

**Папки во время поиска** · Совпадает

- **Android:** Свёрнутые найденные папки запоминаются отдельно. Обычный список сохраняет свои раскрытия. [session_catalog.rs:215](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/session_catalog.rs#L215)
- **ПК:** Отдельные наборы для обычного дерева и результатов. [session_list.rs:167](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/panels/session_list.rs#L167)

## N11

**Шаг элементов сессий** · Совпадает

- **Android:** Одна высота проектов и чатов. При 100% 28 + 2, при крупных строках 44. [session_list.rs:75](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/session_list.rs#L75)
- **ПК:** Базовый шаг тоже 28 + 2. [session_list.rs:456](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/panels/session_list.rs#L456)

## N12

**Сама строка сессии** · Отличие

- **Android:** Слева 28, справа 8; выбранная строка получает заливку. Нет наведения. [session_list.rs:145](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/session_list.rs#L145)
- **ПК:** Слева 8 + 20 за уровень до глубины 12, справа 4. Отдельные состояния активного чата, курсора и наведения. [session_row.rs:161](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/panels/session_row.rs#L161)

## N13

**Заголовок проекта** · Отличие

- **Android:** Папка, подпись, у закрытой папки число и индикатор активности. Сворачивание пересобирает строки. [session_list.rs:105](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/session_list.rs#L105)
- **ПК:** Дополнительно булавка, меню, смена порядка проектов и анимированное раскрытие. [sessions.rs:644](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/panels/sessions.rs#L644)

## N14

**Имя сессии** · Совпадает

- **Android:** Получает название от хоста, пустое заменяет «Новая сессия». [session_list.rs:134](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/session_list.rs#L134)
- **ПК:** Ручное имя или заголовок сессии. У корня такой же резервный текст, для дочерних — «Субагент». [session_row.rs:86](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/panels/session_row.rs#L86)

## N15

**Статусы справа** · Отличие

- **Android:** «Черновик» заменяется значком при ширине менее 360 или при ожидающих запросах. Счётчик ограничен «99+». [session_list.rs:152](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/session_list.rs#L152)
- **ПК:** Ожидание обозначено CircleAlert без числа и без одновременной анимации работы; наведение открывает подробности. [session_row.rs:64](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/panels/session_row.rs#L64)

## N16

**Архив без маркировки внутри проектов** · Заметно

- **Android:** Тип Chat не содержит признака архива. Записи сгруппированы по проекту и выглядят обычными. [wire.rs:39](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/branding/wire.rs#L39)
- **ПК:** В мобильную выдачу хост добавляет listing.archived после обычных проектов. В собственном интерфейсе есть сворачиваемый архив и заголовок при поиске. [mobile.rs:277](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile.rs#L277)

См. также: [группировка Android](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/catalog.rs#L565) · [заголовок на ПК](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/panels/sessions.rs#L442).


## N17

**Меню сессии** · Только ПК

- **Android:** Строка открывает чат. Нет отдельных команд закрепления, переименования, помещения в архив и удаления. [session_list.rs:195](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/session_list.rs#L195)
- **ПК:** Булавка и меню, переименование в строке, подтверждение удаления, архив и возврат. [session_menu.rs:133](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/panels/session_menu.rs#L133)

## N18

**Дерево дочерних чатов** · Адаптация

- **Для телефона на хосте:** В основном списке только корневые сессии. К дочерней можно перейти из сообщения. [mobile.rs:219](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile.rs#L219)
- **ПК:** Хост фильтрует дочерние до передачи списка; в своём дереве есть стрелка ветки. [session_row.rs:220](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/panels/session_row.rs#L220)

## N19

**«Новый чат»** · Отличие

- **Android:** Сначала выбор проекта или папки и «Создать чат здесь». Для старого хоста возможна кнопка без выбора. [panels.rs:86](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/panels.rs#L86)
- **ПК:** В обычном потоке новый чат создаётся в текущем проекте. Открытие новой папки — отдельная кнопка. [chats.rs:615](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chats.rs#L615)

## N20

**Просмотр папок** · Адаптация

- **Android:** Переходы по выданным папкам, возврат к «Проектам», обработка обрезанного списка и повтор. Нет произвольного ввода пути. [panels.rs:121](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/panels.rs#L121)
- **ПК:** Телефону выдаётся ограниченная выборка доступных каталогов. На ПК локальный выбор папки. [projects.rs:117](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/mobile/projects.rs#L117)

## N21

**Область поиска** · Отличие

- **Android:** Название чата и проект. [catalog.rs:679](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/catalog.rs#L679)
- **ПК:** Ручное имя или полное превью, а не имя проекта. [sessions.rs:812](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/sessions.rs#L812)

## N22

**Большой проект** · Заметно

- **Android:** В раскрытом проекте доступны все полученные строки. Виртуализация не добавляет кнопку продолжения. [session_catalog.rs:224](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/session_catalog.rs#L224)
- **ПК:** Обычно пять корней, исключение для активного и «Показать больше». [sessions.rs:42](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/panels/sessions.rs#L42)

## N23

**Открытие сессии** · Адаптация

- **Android:** Тап переключает чат и убирает список. [link.rs:428](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/link.rs#L428)
- **ПК:** Один щелчок — предпросмотр; двойной сохраняет вкладку и передаёт фокус в чат. [chats.rs:597](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chats.rs#L597)

[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [M](./text.md) · [T](./tools.md) · [W](./widgets.md) · [P](./preferences.md) · [A](./android.md) · [V](./visuals.md)
