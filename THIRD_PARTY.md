# Сторонние компоненты

- Визуальный ориентир — [OpenCode Mobile](https://github.com/anomalyco/opencode-mobile/tree/bdcbb71c76036f1cc018ff04bfc40f5f39e08881/android), Copyright (c) 2026 Anomaly. [MIT](gpui-lab/assets/OpenCode-Mobile-MIT.txt).
- Для системных эмодзи COLRv1 используется [отрисовщик](branding/colr_v1.rs) `gpui-fast-wgpu` 0.1.24 из снимка Desktop. Copyright 2022–2025 Zed Industries, Inc., Copyright 2026 Longbridge. [Apache License 2.0](LICENSE-APACHE). Сами шрифты в APK не включены.
- Значки Lucide из gpui-kit-assets 0.13.0: [лицензия](vendor/proteus-ui/LICENSE-LUCIDE).
- Для чтения QR используется ZXing core 3.5.4, [Apache License 2.0](LICENSE-APACHE).
- [GPUI Mobile](https://github.com/itsbalamurali/gpui-mobile/tree/391d8b5bf9803020cf6eba09c5d0758d21fd17f5) предоставляет Android-платформу, ввод и буфер обмена. Патчи раскладки GPUI, загрузки шрифтов и эмулятора описаны в [инструкции](gpui-lab/README.md).

Полный перечень зависимостей собирает `gpui-lab/notices.py`. Уведомления находятся в `assets/licenses/NOTICES.txt` внутри APK.
