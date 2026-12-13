# Компоненты интерфейса

Код Android из [OpenCode Mobile](https://github.com/anomalyco/opencode-mobile/tree/bdcbb71c76036f1cc018ff04bfc40f5f39e08881/android)
адаптирован для Proteus. Copyright (c) 2026 Anomaly.
[Лицензия MIT](app/src/main/assets/licenses/OpenCode-Mobile-MIT.txt) входит в APK.

| Часть Proteus | Исходные компоненты Android |
|---|---|
| Подключение | `app/AppView.kt`, ConnectionView и PairingActionButton |
| Боковая панель | `feature/drawer`, HomeView, HomeViewDrawer, DrawerStyle, DrawerSearchPill, DrawerButton, DrawerListModel, DrawerListCellParts, DrawerListSessionCell, DrawerListSupportCells, ProjectIcon, SessionDrawerController, SessionDrawerContainer, ServerFlowTitle |
| Сессии и ввод | SessionDirectory, SessionViewHeader, ComposerViews, SessionViewComposer, OnePickerChip, OnePickerListView, OnePickerTunables |
| Переписка | TranscriptTunables, TranscriptUserBubble, ToolRows |
| Оформление | AppTheme, BrandPalette, ThemePaletteGenerated, OpenCodeColors, OpenCodeSurfaces, OpenCodeShapes, OpenCodeTypography |
| Настройки | SettingsView, SettingsRows, AppearanceSettingsView, SessionsSettingsView |

[Inter](app/src/main/assets/licenses/Inter-OFL.txt) и
[OpenMono](app/src/main/assets/licenses/OpenMono-OFL.txt) распространяются по SIL Open Font License.
