//! The Activity and its Surface can be destroyed without terminating the
//! process. Only gpui-mobile's render thread owns the App and its dispatcher.
use crate::{platform::Platform, ui};
use gpui::AppContext;
use gpui_mobile::android::{host, jni as mobile};
use jni::{
    EnvUnowned,
    errors::ThrowRuntimeExAndDefault,
    objects::{JClass, JObject, Reference},
};
use std::sync::atomic::{AtomicBool, Ordering};

static ACTIVITY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub(crate) fn activity_id() -> u64 {
    ACTIVITY.load(Ordering::Acquire)
}

static SYSTEM_MOTION: AtomicBool = AtomicBool::new(true);
// The watch reader runs even when GPUI isn't dispatching window updates.
static RESUMED: AtomicBool = AtomicBool::new(false);

pub fn is_resumed() -> bool {
    RESUMED.load(Ordering::Acquire)
}

pub fn system_motion() -> bool {
    SYSTEM_MOTION.load(Ordering::Acquire)
}

/// Called by Chat on the GPUI thread, at launch and on committed changes.
pub(crate) fn set_ui_scale_percent(percent: u8) {
    let percent = (percent.clamp(85, 130) + 2) / 5 * 5;
    host::set_ui_scale_percent(percent);
}

static CAN_GO_BACK: AtomicBool = AtomicBool::new(false);

pub fn set_back_enabled(enabled: bool) {
    CAN_GO_BACK.store(enabled, Ordering::Release);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_LabActivity_attach<'local>(
    mut raw: EnvUnowned<'local>,
    activity: JObject<'local>,
    context: JObject<'local>,
) {
    raw.with_env(|env| -> jni::errors::Result<()> {
        android_logger::init_once(
            android_logger::Config::default()
                .with_tag("ProteusLab")
                .with_max_level(log::LevelFilter::Info),
        );
        mobile::install_panic_hook();
        mobile::set_host_activity(env, &activity)
            .map_err(|_| jni::errors::Error::NullPtr("Android host activity"))?;
        ACTIVITY.fetch_add(1, Ordering::Release);
        let os = Platform::attach(env, &activity, &context)?;
        // All Activity instances share this renderer, not a font or glyph cache.
        let _ = gpui_wgpu::ANDROID_COLR_V1.set(crate::colr_v1::for_params);
        host::start_with_assets(crate::icons::Icons, move |cx| {
            cx.open_window(gpui::WindowOptions::default(), move |window, cx| {
                let chat = cx.new(|cx| ui::Chat::new(os, window, cx));
                // open_window draws synchronously, before the resize callback
                // can look up this window. Include the saved scale in that draw.
                if host::apply_ui_scale() {
                    window.bounds_changed(cx);
                }
                chat
            })
            .expect("chat window");
        });
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_LabActivity_surface<'local>(
    raw: EnvUnowned<'local>,
    _: JClass<'local>,
    surface: JObject<'local>,
    density: f32,
) {
    if surface.is_null() {
        host::surface_destroyed();
        return;
    }
    // SAFETY: the Java callback supplies a live android.view.Surface on this
    // JNI frame. from_surface takes its own reference before we enqueue it.
    let window = unsafe {
        ndk::native_window::NativeWindow::from_surface(raw.as_raw().cast(), surface.as_raw().cast())
    };
    if let Some(window) = window {
        host::surface_created(window, density);
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_LabActivity_active(
    _: EnvUnowned,
    _: JClass,
    resumed: bool,
    animations: bool,
) {
    RESUMED.store(resumed, Ordering::Release);
    SYSTEM_MOTION.store(animations, Ordering::Release);
    if resumed {
        host::resumed()
    } else {
        host::paused()
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_LabActivity_touch(
    _: EnvUnowned,
    _: JClass,
    action: i32,
    id: i32,
    x: f32,
    y: f32,
) -> bool {
    host::motion_event(action as u32, 0, &[host::Pointer { id, x, y }])
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_LabActivity_hardwareKey(
    _: EnvUnowned,
    _: JClass,
    code: i32,
    action: i32,
    modifiers: i32,
) {
    host::key(code, action, modifiers);
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_LabActivity_back(_: EnvUnowned, _: JClass) -> bool {
    if !CAN_GO_BACK.load(Ordering::Acquire) {
        return false;
    }
    for action in [0, 1] {
        host::key(4, action, 0); // Android Back maps to GPUI Escape.
    }
    true
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_LabActivity_imeHeight(
    _: EnvUnowned,
    _: JClass,
    pixels: i32,
) {
    gpui_mobile::set_keyboard_height(pixels.max(0) as f32);
}

// Render thread -> Android looper. The proxy owns a real Editable; never
// synchronously call GPUI from an InputConnection query on the UI thread.
pub(crate) fn sync_editor(token: u64, draft: &crate::draft::Draft, picker: bool) -> bool {
    use jni::{jni_sig, jni_str, objects::JValue};
    let selected = draft.utf16(draft.selection.clone());
    let (mut anchor, mut head) = (selected.start as i32, selected.end as i32);
    if draft.reversed {
        std::mem::swap(&mut anchor, &mut head);
    }
    let (start, end) = draft.marked.clone().map_or((-1, -1), |r| {
        let r = draft.utf16(r);
        (r.start as i32, r.end as i32)
    });
    let result = mobile::with_env(|env| {
        let activity = mobile::activity(env)?;
        let text = env.new_string(draft.text.as_str()).map_err(|e| e.to_string())?;
        env.call_method(
            &activity,
            jni_str!("gpuiSyncEditor"),
            jni_sig!("(JLjava/lang/String;IIIIZ)V"),
            &[
                JValue::Long(token as i64), JValue::Object(&text),
                JValue::Int(anchor), JValue::Int(head), JValue::Int(start), JValue::Int(end), JValue::Bool(picker),
            ],
        ).map_err(|e| e.to_string())?;
        Ok(())
    });
    if let Err(error) = result {
        log::warn!("Could not sync Android editor: {error}");
        return false;
    }
    true
}
