[К отчёту](./README.md)

# Охват и код

Это карта исходников, не измерение покрытия тестами. В сравнении у каждого пункта есть минимум две ссылки на конкретные строки. Здесь — обратный указатель по всем 26 файлам `gpui-lab/src/ui`. Смежные реализации в `src`, `branding`, `native` и Java учтены отдельно. Эталон — Desktop Core, а не отдельная форма Codex.

| Файл Android | Функции | Стиль | События и цели | Сборка элементов | Именованные вызовы | Примеры сравнений |
|---|---:|---:|---:|---:|---:|---|
| [activity.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/activity.rs#L1) | 13 | 25 | 0 | 2 | 3 | [T18](./tools.md#t18), [T19](./tools.md#t19), [T20](./tools.md#t20), [V16](./visuals.md#v16) |
| [child.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/child.rs#L1) | 12 | 12 | 6 | 6 | 1 | [T21](./tools.md#t21), [T22](./tools.md#t22) |
| [components.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/components.rs#L1) | 19 | 57 | 14 | 19 | 3 | [C03](./composer.md#c03), [C04](./composer.md#c04), [V04](./visuals.md#v04) |
| [composer.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/composer.rs#L1) | 44 | 121 | 42 | 27 | 10 | [C01](./composer.md#c01), [C07](./composer.md#c07), [C12](./composer.md#c12), [C17](./composer.md#c17), [C28](./composer.md#c28) |
| [fades.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/fades.rs#L1) | 3 | 6 | 0 | 2 | 0 | [S18](./scroll.md#s18) |
| [feedback.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/feedback.rs#L1) | 10 | 15 | 10 | 9 | 0 | [S09](./scroll.md#s09), [S10](./scroll.md#s10), [S11](./scroll.md#s11), [C23](./composer.md#c23) |
| [indicator_tick.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/indicator_tick.rs#L1) | 12 | 0 | 2 | 0 | 0 | [V17](./visuals.md#v17) |
| [link.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/link.rs#L1) | 35 | 0 | 2 | 0 | 0 | [A03](./android.md#a03), [S22](./scroll.md#s22), [C17](./composer.md#c17), [S23](./scroll.md#s23) |
| [mod.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/mod.rs#L1) | 22 | 77 | 47 | 31 | 4 | [N01](./chats.md#n01), [N02](./chats.md#n02), [A01](./android.md#a01), [A02](./android.md#a02) |
| [motion.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/motion.rs#L1) | 21 | 28 | 0 | 7 | 1 | [V15](./visuals.md#v15), [V16](./visuals.md#v16), [S19](./scroll.md#s19) |
| [panels.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/panels.rs#L1) | 13 | 82 | 37 | 49 | 2 | [C15](./composer.md#c15), [N07](./chats.md#n07), [T23](./tools.md#t23), [T24](./tools.md#t24) |
| [providers.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/providers.rs#L1) | 5 | 0 | 0 | 0 | 2 | [W12](./widgets.md#w12), [V20](./visuals.md#v20) |
| [session_list.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/session_list.rs#L1) | 5 | 39 | 18 | 15 | 1 | [N11](./chats.md#n11), [N12](./chats.md#n12), [N14](./chats.md#n14), [N15](./chats.md#n15), [N16](./chats.md#n16) |
| [settings.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings.rs#L1) | 42 | 241 | 84 | 57 | 16 | [P04](./preferences.md#p04), [P06](./preferences.md#p06), [P08](./preferences.md#p08), [P14](./preferences.md#p14), [P17](./preferences.md#p17) |
| [settings/choices.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/choices.rs#L1) | 6 | 0 | 0 | 0 | 0 | [P19](./preferences.md#p19), [W21](./widgets.md#w21), [W26](./widgets.md#w26), [W28](./widgets.md#w28) |
| [settings/nav.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/nav.rs#L1) | 14 | 0 | 0 | 0 | 0 | [P01](./preferences.md#p01), [P02](./preferences.md#p02), [P03](./preferences.md#p03), [A05](./android.md#a05) |
| [settings/providers.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/providers.rs#L1) | 10 | 47 | 27 | 23 | 5 | [P23](./preferences.md#p23), [P24](./preferences.md#p24), [P26](./preferences.md#p26), [P27](./preferences.md#p27) |
| [settings/providers/drag.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/providers/drag.rs#L1) | 9 | 52 | 3 | 8 | 0 | [P28](./preferences.md#p28) |
| [settings/themes.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/themes.rs#L1) | 3 | 28 | 14 | 8 | 1 | [P16](./preferences.md#p16), [V03](./visuals.md#v03) |
| [settings/widgets.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/settings/widgets.rs#L1) | 3 | 32 | 16 | 12 | 6 | [W03](./widgets.md#w03), [W06](./widgets.md#w06), [W34](./widgets.md#w34) |
| [transcript.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/transcript.rs#L1) | 52 | 231 | 41 | 82 | 10 | [S03](./scroll.md#s03), [S06](./scroll.md#s06), [S15](./scroll.md#s15), [M03](./text.md#m03), [M17](./text.md#m17), [T16](./tools.md#t16) |
| [widgets.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets.rs#L1) | 13 | 55 | 7 | 13 | 3 | [W08](./widgets.md#w08), [W27](./widgets.md#w27), [W30](./widgets.md#w30), [V12](./visuals.md#v12) |
| [widgets/arrange.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/arrange.rs#L1) | 11 | 37 | 12 | 4 | 0 | [W04](./widgets.md#w04), [W33](./widgets.md#w33) |
| [widgets/metric.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/metric.rs#L1) | 6 | 38 | 3 | 9 | 0 | [W22](./widgets.md#w22), [W23](./widgets.md#w23) |
| [widgets/model.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/model.rs#L1) | 19 | 72 | 22 | 33 | 13 | [W09](./widgets.md#w09), [W13](./widgets.md#w13), [W14](./widgets.md#w14), [W15](./widgets.md#w15) |
| [widgets/quota.rs](https://github.com/Proteus-harness/Proteus-android/blob/d62868be99f7be5d395549c96ee7f9185aade350/gpui-lab/src/ui/widgets/quota.rs#L1) | 2 | 30 | 0 | 12 | 0 | [W24](./widgets.md#w24), [W25](./widgets.md#w25) |
| **Всего** | 404 | 1325 | 407 | 428 | 81 | |

- «Функции» — объявления Rust вне явно выделенных тестов, включая вспомогательные. «Стиль» — эвристика по именам методов размеров, отступов, шрифтов, фона и др. «События и цели» включают `id`, `role`, фокус, `aria_*`, соглашения `on_*`, `listener`. Это не количество обработанных касаний. «Сборка» — вызовы наподобие `row`, `button`, `icon`, `list`. «Именованные» — пути с `shared`, `surfaces`, `controls`, `picker`, включая демонстрационные. Они **не** означают доказанное повторное использование.
- В 103 файлах Android (97 Rust, 6 Java) выделено 1 402 определения функций, методов и конструкторов. Для UI, Java и общей папки GPUI найдено 2 704 интересующих вызова: 1 710 оформления, 430 событий и целей, 482 сборки элементов, 82 именованных. Выборка не раскрывает макросы, зависимости, сгенерированный код и динамическое дерево. При разборе нескольких файлов синтаксис, который не понимала версия грамматики, замаскирован только в памяти с сохранением номеров строк.
- Подтверждение идентичности кода — побайтное совпадение снимков `vendor/proteus-ui` в двух клиентах с `Proteus-ui/kit` по правилам `sync.py` и проверка `scripts/sync_desktop.py` для ресурсов, протокола и общих фрагментов. Это не подтверждает совпадение параметров в месте вызова или поведения клиента. См. V01–V20.

## Файлы релиза

- `Proteus-arm64-v8a.apk` · 10 093 169 байт · SHA-256 `bdd92bcde99adec4ab812c66c8139714c8361d99ed7d0ab4a98cb0029b8fe853`
- `Proteus-x86_64.apk` · 10 789 486 байт · SHA-256 `97ea8256c0a4c7db558029c0a7b890b6e699da13dadaf51c066653dae483a446`

Проверены SHA-256 релиза и CRC распакованных записей. У обоих APK один пакет `dev.proteus.gpuilab`, versionCode 28, минимальный API 29, целевой API 36, Vulkan 1.1. Сравнение всех записей, размеры после распаковки в байтах:

| Что | ARM64 | x86_64 | Сравнение SHA-256 |
|---|---:|---:|---|
| `AndroidManifest.xml` | 4048 | 4048 | одинаковые |
| `res/drawable-nodpi-v4/ic_proteus.png` | 899 | 899 | одинаковые |
| `resources.arsc` | 768 | 768 | одинаковые |
| `classes.dex` | 520944 | 520944 | одинаковые |
| `lib/<ABI>/libproteus_lab.so` | 23682176 | 27075936 | разные |
| `assets/licenses/NOTICES.txt` | 1135765 | 1138429 | разные |
| `META-INF/LAB.SF` | 722 | 719 | разные |
| `META-INF/LAB.RSA` | 1140 | 1140 | разные |
| `META-INF/MANIFEST.MF` | 595 | 592 | разные |

Одинаковы манифест приложения, DEX, таблица ресурсов и значок. Нативные библиотеки имеют разный машинный код по архитектуре. Записи подписи не обязаны совпадать побайтно. Наличие SVG и названий тем в `.so` проверено отдельно; значения 21 × (35 + 7) ролей сверены **в файлах палитр**, а не извлечены из памяти процесса.

## Что не проверено вживую

ARM64 на физическом телефоне, разные IME и версии Android, все темы в каждом состоянии, все провайдеры и реальные учётные записи, сбои записи на диск, все комбинации доступности, подключаемые расширения и их частные сценарии. Проверены конкретные версии исходников, а не все возможные комбинации исполнения. Встроенный пример на Android не отправляет сообщения. Для сценариев с файлами, сетью и секретами приведён разбор реализации, не результаты отправки пользовательских данных.
