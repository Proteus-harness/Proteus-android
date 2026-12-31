[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [M](./text.md) · [T](./tools.md) · [W](./widgets.md) · [P](./preferences.md) · [N](./chats.md) · [V](./visuals.md)

# A. Запуск, привязка и уведомления Android

**Сценарий для сверки.** Сопоставлять оба конца операции: экран телефона и экран «Телефон» на ПК. Проверять приглашение, отзыв, потерю сети и возвращение. Не переносить на телефон доступ к секретам в целях визуального сходства.

Версия 0.2.26. Источники приведены в каждом пункте. Замеры показаны отдельно. Оценка «Заметно» означает приоритет для проверки, не обязательно ошибку.

## A01

**Первое открытие** · Адаптация

- **Android:** «Подключить компьютер», «Вставить код», «QR из файла», «Сканировать QR» и «Пример чата». [mod.rs:619](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L619)
- **ПК:** Компьютер выдаёт и отменяет приглашение, показывает QR, время жизни и копирование кода. Это две стороны одного действия. [phone.rs:213](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/phone.rs#L213)

## A02

**Пример чата** · Адаптация

- **Android:** Набор демонстрационных данных. Поле пассивно, кнопка «+» видна, но не открывает выбор файла. Нельзя принимать этот экран за тест отправки. [composer.rs:772](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L772)
- **ПК:** В обычном подключённом чате реальный редактор и выбор вложений. [composer.rs:176](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L176)

## A03

**Не в сети** · Адаптация

- **Android:** У привязанного телефона в активном окне после Failure::Link повтор с задержками от 2 до 32 секунд. При повторе «Переподключение…». [link.rs:278](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/link.rs#L278)
- **ПК:** У хоста свои статусы прямого канала, ретранслятора и отключённого устройства. [phone.rs:292](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/phone.rs#L292)

## A04

**Ошибки и ожидание** · Адаптация

- **Android:** Отдельно показаны истёкший код, отказ, устаревшие данные, размер сообщения и недоступность ПК. [remote.rs:62](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/remote.rs#L62)
- **ПК:** Состояние удалённого доступа, приглашений и устройств. Сбой хранилища на сервере виден подробнее, чем на телефоне. [phone.rs:141](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/phone.rs#L141)

## A05

**Раздел «Подключение»** · Адаптация

- **Android:** Доступен после привязки, управляет только телефоном. [nav.rs:25](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/nav.rs#L25)
- **ПК:** «Телефон» — удалённый доступ, выдача кодов и список устройств. [phone.rs:151](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/phone.rs#L151)

## A06

**Связь в фоне** · Адаптация

- **Android:** По умолчанию выключена, требуется уведомление Android. Включение не меняет права профиля. [settings.rs:724](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L724)
- **ПК:** Включение доступа даёт возможность подключения к хосту, но не управляет службой Android. [phone.rs:158](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/phone.rs#L158)

## A07

**Шторка и кнопки** · Адаптация

- **Android:** Тихий канал со стадией работы, временем, счётчиками, «Стоп» и «Отключить фон». [DesktopService.java:215](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/DesktopService.java#L215)
- **ПК:** Фоновое уведомление о состоянии чата с переходом в окно, не постоянно действующая служба. [notifications.rs:16](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/notifications.rs#L16)

## A08

**Тексты состояния в шторке** · Адаптация

- **Android:** «Думаю», «Выполняю инструменты», «Пишу ответ», запросы и отмена. Счётчики показываются при наличии. [DesktopSession.java:86](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/DesktopSession.java#L86)
- **ПК:** Событийное уведомление с именем сессии и кратким описанием события. [notifications.rs:27](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/notifications.rs#L27)

## A09

**Отвязка** · Адаптация

- **Android:** При живом соединении можно отозвать доступ. Можно удалить только местную привязку. Предупреждение об удалении ключа и черновиков. [panels.rs:476](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/panels.rs#L476)
- **ПК:** Отзыв конкретного телефона либо всех привязок данного проекта и профиля. [phone.rs:258](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/phone.rs#L258)

## A10

**Ошибка сохранения привязки на хосте** · Отличие

- **Android:** Ответ persistence сводится к общему «Desktop отклонил запрос». [remote.rs:39](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/remote.rs#L39)
- **ПК:** Хост может сообщить о проблеме с папкой phones. Мобильная ошибка не подсказывает, что именно проверять. [phone.rs:142](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/settings/phone.rs#L142)

[Все разделы](./README.md) · [C](./composer.md) · [S](./scroll.md) · [M](./text.md) · [T](./tools.md) · [W](./widgets.md) · [P](./preferences.md) · [N](./chats.md) · [V](./visuals.md)
