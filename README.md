# Proteus для Android

Клиент [Proteus Desktop](https://github.com/Proteus-harness/Proteus-desktop) на Rust и GPUI.
Для телефона скачайте **`Proteus-arm64-v8a.apk`** из
[GitHub Releases](https://github.com/Proteus-harness/Proteus-android/releases).
Для эмуляторов и устройств x86_64 есть отдельная сборка. Требуются Android 10+ и Vulkan 1.1.

## Подключение и обновление

В Desktop откройте **Настройки → Телефон**, включите доступ и создайте приглашение.
В Proteus на телефоне вставьте одноразовый код или откройте QR. Приложение хранит привязку
на устройстве с помощью Android Keystore. Для работы оставьте Desktop запущенным.

- Уже установлен **Proteus** (`dev.proteus.gpuilab`)? Установите обновление, не удаляя приложение.
- Пользовались прежним **Proteus** (`dev.proteus.remote`)? Новый клиент устанавливается рядом.
  Привязка отдельная: оставьте прежнее приложение до первого успешного подключения нового клиента.
  История чатов останется на компьютере. [Прежняя версия 0.2.6](https://github.com/Proteus-harness/Proteus-android/releases/tag/v0.2.6).

Чтобы открыть **Чаты**, проведите вправо от середины левого края или нажмите
кнопку слева от заголовка. Поиск — сверху, новая сессия и настройки — внизу.

После привязки можно включить **Настройки → Подключение → Связь в фоне**.
Разрешите уведомления Android. Тихое уведомление возвращает в открытое окно,
а в шторке видны этап работы, время с начала наблюдения и доступные счётчики.
На Android 16+ во время работы также возможен таймер в строке состояния
(Live Updates). Его показом управляет Android.
**Стоп** прерывает показанный ход. **Отключить фон** выключает режим без
отвязки компьютера и не останавливает работу.

## Разработка

- [Изменения 0.2.27 и оставшиеся различия](docs/parity/0.2.27.md).
- [Сравнение Android 0.2.26 и Desktop](docs/parity/0.2.26/README.md): интерфейс, поведение, тексты и ссылки на обе реализации.
- [Клиент, проверка и сборка с Forge](gpui-lab/README.md). В `native/` находится библиотека транспорта iroh.
- [Примитивы интерфейса](vendor/proteus-ui/) импортируются из соседнего `Proteus-ui/kit` командой
  `python3 ../Proteus-ui/sync.py --write`. Без `--write` она проверяет оба клиента.
  Для обычной сборки соседние репозитории не требуются.
- `python3 scripts/sync_desktop.py` проверяет снимок палитры, значка, общих функций интерфейса и протокола по `branding/desktop.json`.
- Для проверки связи запустите в Desktop тест `tests::android_interop` из пакета `proteus-remote`
  с `--ignored --exact` и абсолютным `PROTEUS_TEST_PAIRING_FILE` в пустом приватном каталоге.
  В `gpui-lab/` задайте тот же путь и `PROTEUS_TEST_DIRECT_ADDR` из соседнего файла `.addr`, затем
  выполните `../scripts/forge test --locked --lib remote::tests::desktop_interop -- --ignored --exact`.
  Тест использует локальную синтетическую сессию.

## Выпуск

В GitHub Actions собираются обе архитектуры. Публикация включается для тегов
`gpui-lab-v<versionName>` переменной `LAB_SIGN_RELEASE=true` и секретами
`LAB_KEYSTORE_BASE64`, `LAB_KEY_ALIAS`, `LAB_STORE_PASSWORD`, `LAB_KEY_PASSWORD`.
Для обновления нужны прежняя подпись приложения и увеличенный `versionCode`.
Проверка с Android Build Tools в `PATH`: `python3 scripts/check_update.py new.apk previous.apk`.

Код приложения распространяется на условиях [GPL-3.0-or-later](LICENSE-GPL).
[Сторонние компоненты и лицензии](THIRD_PARTY.md).
