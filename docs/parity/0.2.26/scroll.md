[Все разделы](./README.md) · [C](./composer.md) · [M](./text.md) · [T](./tools.md) · [W](./widgets.md) · [P](./preferences.md) · [N](./chats.md) · [A](./android.md) · [V](./visuals.md)

# S. Переписка, статусы и прокрутка

**Сценарий для сверки.** В длинной переписке запомнить строку и её смещение, открыть другой чат и вернуться. Повторить с переключателем автопрокрутки без новых сообщений. Отдельно проверить остаток движения на медленной подгрузке — это другой сценарий.

Версия 0.2.26. Источники приведены в каждом пункте. Замеры показаны отдельно. Оценка «Заметно» означает приоритет для проверки, не обязательно ошибку.

**Переход в конец, воспроизведённый на APK:** [P08 · Автопрокрутка](./preferences.md#p08). Не путать с S15.

## S01

**Боковые поля** · Совпадает

- **Android:** Один chat_column для вводимого текста и истории. При базовом размере rem до порога 480 поля 12, от порога 24. [transcript.rs:1154](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1154)
- **ПК:** Та же функция. Разное окно может включить другую ветку. [thread.rs:466](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/thread.rs#L466)

## S02

**Широкий экран** · Отличие

- **Android:** Поле и ответы растягиваются в оставшейся ширине, без эквивалента chat_width. [composer.rs:793](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L793)
- **ПК:** Ограничение настраивается, по умолчанию 820. Проверять планшет и альбомный режим. [composer.rs:53](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/composer.rs#L53)

## S03

**Вертикальный ритм** · Отличие

- **Android:** Общая таблица: начало 24, пользователь 16 сверху, ответ 8, после пользователя 16. В конце добавляется 8. [transcript.rs:1142](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1142)
- **ПК:** Дополнительно у самого списка есть верхнее и нижнее поля EDGE по 8. Равная таблица ещё не даёт одинаковый край экрана. [scroller.rs:1703](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller.rs#L1703)

См. также: [окно Android](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1047) · [EDGE](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller.rs#L54).


## S04

**Форма своего сообщения** · Совпадает

- **Android:** До 85% ширины колонки, поля 12×8, выравнивание вправо, зазор до подписи 2. [transcript.rs:1218](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1218)
- **ПК:** Тот же user_surface. Шрифт и цвет текста выбирает клиент. [thread.rs:676](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/thread.rs#L676)

## S05

**Цвет своего сообщения** · Отличие

- **Android:** Фон field, текст ink, то есть общий foreground. [transcript.rs:1219](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1219)
- **ПК:** Фон secondary, но текст secondary_foreground. Роли различны, отличия цвета не гарантированы в каждой теме. [thread.rs:678](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/thread.rs#L678)

## S06

**Время и копирование под текстом** · Отличие

- **Android:** Если есть данные или что копировать, строка видна постоянно. В крупном режиме ещё и выше. [transcript.rs:1295](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1295)
- **ПК:** По умолчанию строка резервирует высоту, но видна при наведении. Поэтому на телефоне визуально больше подписей при том же зазоре. [turn_footer.rs:15](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/turn_footer.rs#L15)

## S07

**Отметка «Вне контекста»** · Отличие

- **Android:** Для ответа: приглушение и архив справа, смещение −13. Значок без отдельной текстовой подсказки. [transcript.rs:1252](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1252)
- **ПК:** Соответствующий маркер справа −15 и подсказка «Вне контекста». На узкой колонке проверить обрезку у края. [thread.rs:704](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/thread.rs#L704)

## S08

**Системное сообщение** · Совпадает

- **Android:** Общая system_note, нажатие копирует, при выделении не перехватывает клик. [transcript.rs:1236](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1236)
- **ПК:** Та же поверхность и действие. Мышь дополнительно меняет курсор и цвет. [thread.rs:722](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/thread.rs#L722)

## S09

**Подтверждение действия** · Совпадает

- **Android:** Один временный слой в чате; общий таймер notice_duration, не добавляет строку при прокрутке. [feedback.rs:45](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/feedback.rs#L45)
- **ПК:** Тот же таймер и chat_toast, не часть списка сообщений. [notice.rs:81](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/notice.rs#L81)

## S10

**Содержимое уведомления** · Отличие

- **Android:** Текст, крестик, ширина колонки. На панели может оказаться в потоке над её телом. [feedback.rs:65](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/feedback.rs#L65)
- **ПК:** Есть «Копировать полный текст уведомления» рядом с закрытием, ограничение ширины чата. [notice.rs:254](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/notice.rs#L254)

## S11

**Постоянная ошибка и связь** · Адаптация

- **Android:** Подключение, выбор сессии и повтор. Отдельные сообщения о связи с ПК, правах, занятом сервере. [feedback.rs:127](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/feedback.rs#L127)
- **ПК:** Состояние локального агента, причины подключения и перезапуск при наличии прав. Надписи не должны быть идентичны. [status.rs:60](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/notice/status.rs#L60)

## S12

**Якорь чтения** · Совпадает

- **Android:** При вставке истории ищет прежнее сообщение и смещение. Если при добавлении сверху якорь не найден, переход в начало. [transcript.rs:1006](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1006)
- **ПК:** Якорь и восстановление при изменении измеренных строк. Совпадает принцип, реализации разные. [history.rs:884](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/history.rs#L884)

## S13

**Разворот жеста** · Совпадает

- **Android:** До кадра складывает смещения со знаком, после кадра разворот сбрасывает оставшееся движение. [scroll.rs:14](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/scroll.rs#L14)
- **ПК:** WheelScroll также различает накопление и разворот уже начавшегося движения. [wheel.rs:45](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller/wheel.rs#L45)

## S14

**Скорость длинного движения** · Отличие

- **Android:** Запас разметки 220, шаг ограничен ±220 за кадр, обычные смещения проходят без ускорения. [scroll.rs:26](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/scroll.rs#L26)
- **ПК:** Запас 400; лимит шага WheelScroll от половины запаса до полного в зависимости от очереди, места и границы. Не переносить численные параметры колеса на свайп вслепую. [wheel.rs:70](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller/wheel.rs#L70)

## S15

**Пока грузится верх страницы** · Заметно

- **Android:** В начале уже загруженного списка условие stop очищает остаток Pan. Проверка не различает начало всей истории и начало загруженной части. Новые события от системы всё ещё возможны. [transcript.rs:1088](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1088)
- **ПК:** При has_more ПК сохраняет неиспользованное движение до следующей порции. Это возможная причина остановки инерции, не доказательство нового прыжка. [wheel.rs:130](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller/wheel.rs#L130)

## S16

**Автодогрузка** · Отличие

- **Android:** При движении вверх — до индекса 8 и 220–660 запаса, без него до индекса 3 и 220. Лимит пассивной серии 3. [scroll.rs:40](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/scroll.rs#L40)
- **ПК:** Подгрузка при движении адаптивная. До 4 порций — другой бюджет: стартовое заполнение, если содержимое ещё не заполнило экран. [scroller.rs:626](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller.rs#L626)

См. также: [серия Android](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/history.rs#L119) · [стартовое заполнение](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller.rs#L55).


## S17

**Неполная история** · Отличие

- **Android:** «Загрузить начало сообщения», «Загрузить предыдущие сообщения», «Повторить загрузку» или предложение обновить. Часть может быть только на ПК. [transcript.rs:1163](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1163)
- **ПК:** Управление историей в обе стороны, переход к сохранённым участкам и точке истории. Это не одна и та же пагинация. [scroller.rs:751](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller.rs#L751)

## S18

**Градиенты краёв** · Адаптация

- **Android:** Вычисляет наличие текста за краем из фактических границ видимых элементов, без места под скроллбар. [fades.rs:8](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/fades.rs#L8)
- **ПК:** В расчёт также входит состояние нижней части чата, есть отдельный скроллбар. [footer.rs:37](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller/footer.rs#L37)

## S19

**Кнопка «К последним сообщениям»** · Адаптация

- **Android:** Круг 32, стрелка, волна или неподвижные точки при перекрытии и выходе. Касание возвращает вниз. [animation.rs:24](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/animation.rs#L24)
- **ПК:** Тоже 32, при наведении на волну появляется стрелка. [jump.rs:20](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller/jump.rs#L20)

## S20

**Плавный возврат вниз** · Отличие

- **Android:** Для анимации нужны измеренный участок до 64 строк, расстояние до двух экранов и отсутствие раскрытия. Иначе сразу к концу. [transcript.rs:721](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L721)
- **ПК:** Предел плавного прыжка тоже два экрана, но решение принимает отдельный ChatScroller. [scroller.rs:1063](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller.rs#L1063)

## S21

**Ползунок и переходы по ходам** · Только ПК

- **Android:** Свайп, заголовок и кнопка вниз, нет боковой шкалы с метками. [transcript.rs:1067](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1067)
- **ПК:** Скроллбар, шкала ходов, всплывающее превью, закладки на метках. [timeline.rs:577](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/timeline.rs#L577)

## S22

**Возврат в другой открытый чат** · Заметно

- **Android:** При выборе другой сессии заново создаёт список с переходом в конец. Не путать с переподключением того же чата. [link.rs:440](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/link.rs#L440)
- **ПК:** При скрытии вкладки сохраняет видимое место, сбрасывая движение. Это возврат к открытой вкладке, не перезапуск приложения. [scroller.rs:610](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller.rs#L610)

См. также: [сброс Android](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L855) · [скрытие вкладки](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/pump.rs#L65).


## S23

**Отправка во время чтения** · Отличие

- **Android:** Вопрос о переходе вниз решается после подтверждения. Более новый жест, выделение или ручная догрузка могут отменить переход. [link.rs:1008](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/link.rs#L1008)
- **ПК:** Показывает отправленное сообщение ещё до сетевой операции. [actions.rs:301](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/actions.rs#L301)

## S24

**Уменьшенные анимации и прыжок вниз** · Отличие

- **Android:** Плавный возврат требует полного движения. Время пролёта и кривая выбираются на телефоне. [transcript.rs:721](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L721)
- **ПК:** Зависит от plays, допускает также уменьшенные анимации. Иная кривая приближения к цели. [scroller.rs:1310](https://github.com/Proteus-harness/Proteus-desktop/blob/d8be13bd603ce4307ec108d38172403882690790/src/ui/chat/scroller.rs#L1310)

[Все разделы](./README.md) · [C](./composer.md) · [M](./text.md) · [T](./tools.md) · [W](./widgets.md) · [P](./preferences.md) · [N](./chats.md) · [A](./android.md) · [V](./visuals.md)
