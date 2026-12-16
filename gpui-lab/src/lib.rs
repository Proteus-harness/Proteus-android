#[cfg(any(test, target_os = "android"))]
mod draft;
#[cfg(any(test, target_os = "android"))]
mod session;
#[cfg(target_os = "android")]
mod ui;

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: android_activity::AndroidApp) {
    use gpui::{AppContext, Application};
    use gpui_mobile::android::jni;
    android_logger::init_once(
        android_logger::Config::default()
            .with_tag("ProteusLab")
            .with_max_level(log::LevelFilter::Info),
    );
    jni::install_panic_hook();
    jni::init_platform(&app);
    let platform = jni::shared_platform().expect("Android platform initialized");
    Application::with_platform(platform.into_rc()).run(|cx| {
        cx.open_window(gpui::WindowOptions::default(), |window, cx| {
            cx.new(|cx| ui::Chat::new(window, cx))
        })
        .expect("chat window");
    });
}

// Runs on Android's UI thread. Only hand off the physical inset and wake the
// native event loop. Device scaling belongs to the GPUI window on that thread.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_LabActivity_imeHeight(
    _: *mut std::ffi::c_void,
    _: *mut std::ffi::c_void,
    pixels: i32,
) {
    gpui_mobile::set_keyboard_height(pixels.max(0) as f32);
}
