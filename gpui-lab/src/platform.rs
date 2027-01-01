//! JNI calls are limited to Android-owned capabilities; no raw pointers are
//! carried between threads. Picker returns are tied to the initiating visit.
use crate::remote::{Attachment, Attachments, Failure, MAX_UPLOAD_BYTES, Result, Upload};
use jni::{
    Env, EnvUnowned, JavaVM,
    errors::ThrowRuntimeExAndDefault,
    jni_sig, jni_str,
    objects::{JByteArray, JClass, JObject, JString, JValue, Reference},
    refs::Global,
};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, Weak, atomic::AtomicBool};
use zeroize::Zeroizing;

pub struct Platform {
    vm: JavaVM,
    activity: Mutex<Global<JObject<'static>>>,
    application: Global<JObject<'static>>,
}

pub enum Pick {
    Files(Vec<Attachment>),
    Code(Zeroizing<String>),
    Cancel,
    Error(Failure),
}
pub const PICK_FILE: i32 = 51;
pub const PICK_IMAGES: i32 = 54;
const FILE_CHUNK: usize = 32 * 1024;

struct Pending {
    token: i64,
    kind: i32,
    tx: async_channel::Sender<Pick>,
    bytes: Vec<u8>,
    deferred_size_hint: usize,
    images: Attachments,
}
impl Pending {
    fn matches(&self, kind: i32, token: i64) -> bool {
        self.token == token && self.kind == kind
    }

    fn append_file(&mut self, bytes: &[i8], size_hint: usize) -> bool {
        let needed = self.bytes.len() + bytes.len();
        if needed > MAX_UPLOAD_BYTES {
            return false;
        }
        let capacity = self.bytes.capacity();
        if needed > capacity {
            let hinted = size_hint.min(MAX_UPLOAD_BYTES);
            let defer_hint = capacity == 0 && needed < FILE_CHUNK && hinted > FILE_CHUNK;
            let target = if capacity == 0 {
                if defer_hint { FILE_CHUNK } else { hinted.max(FILE_CHUNK) }
            } else {
                capacity.saturating_mul(2).min(MAX_UPLOAD_BYTES).max(self.deferred_size_hint)
            }
            .max(needed);
            if self.bytes.try_reserve_exact(target - self.bytes.len()).is_err() {
                return false;
            }
            // Java reports the provider's hint on the first chunk only.
            self.deferred_size_hint = if defer_hint { hinted } else { 0 };
        }
        self.bytes.extend(bytes.iter().map(|&byte| byte as u8));
        true
    }
}
// Small attachments and short provider reads do not need to touch a
// 32 KiB native stack buffer. Keep the two allocations in separate
// frames so a short read does not reserve or zero the large one.
fn with_picker_scratch<T>(length: usize, consume: impl FnOnce(&mut [i8]) -> T) -> T {
    const SMALL_CHUNK: usize = 4 * 1024;
    if length <= SMALL_CHUNK {
        with_fixed_picker_scratch::<SMALL_CHUNK, T>(length, consume)
    } else {
        with_fixed_picker_scratch::<FILE_CHUNK, T>(length, consume)
    }
}

#[inline(never)]
fn with_fixed_picker_scratch<const N: usize, T>(
    length: usize, consume: impl FnOnce(&mut [i8]) -> T,
) -> T {
    let mut scratch = [0i8; N];
    consume(&mut scratch[..length])
}

// Java owns the opt-in (including the notification action). Only the latest
// value matters when GPUI resumes; this receiver belongs to the root chat.
static NIGHT: LazyLock<(async_channel::Sender<bool>, async_channel::Receiver<bool>)> =
    LazyLock::new(|| async_channel::bounded(1));

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_LabActivity_nightChanged(
    _: EnvUnowned, _: JClass, dark: bool,
) {
    let _ = NIGHT.0.force_send(dark);
}

pub fn night_changes() -> async_channel::Receiver<bool> { NIGHT.1.clone() }

static BACKGROUND: LazyLock<(async_channel::Sender<bool>, async_channel::Receiver<bool>)> =
    LazyLock::new(|| async_channel::bounded(1));

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_LabActivity_backgroundChanged(
    _: EnvUnowned, _: JClass, enabled: bool,
) {
    let _ = BACKGROUND.0.force_send(enabled);
}

pub fn background_changes() -> async_channel::Receiver<bool> {
    BACKGROUND.1.clone()
}

// Only the current root reader owns this target. A PendingIntent cannot
// keep the transport alive or supply a chat ID or a run ID of its choice.
pub(crate) struct RunWatch {
    chat: String,
    link: Weak<crate::remote::Link>,
    live: Arc<AtomicBool>,
    progress: Mutex<crate::progress::Progress>,
}

static READER: Mutex<Weak<RunWatch>> = Mutex::new(Weak::new());

impl RunWatch {
    pub fn attach(chat: &str, link: &Arc<crate::remote::Link>, live: &Arc<AtomicBool>) -> Arc<Self> {
        let target = Arc::new(Self {
            chat: chat.into(), link: Arc::downgrade(link), live: live.clone(),
            progress: Mutex::default(),
        });
        *READER.lock().unwrap() = Arc::downgrade(&target);
        target
    }

    pub fn observe(&self, state: &crate::wire::State, os: &Platform, visit: u64) {
        let changed = self.progress.lock().unwrap().observe(state);
        if let Some(reading) = changed {
            os.desktop_progress(visit, reading);
        }
    }
}

// Called on a service worker, never the main looper or the watch reader.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_LabActivity_cancelRun(
    _: EnvUnowned, _: JClass, ticket: i64,
) -> bool {
    use crate::remote::{Query, Reply};
    let Some(reader) = READER.lock().ok().and_then(|weak| weak.upgrade()) else { return false; };
    let Some(link) = reader.link.upgrade() else { return false; };
    let Some(action) = reader.progress.lock().ok().and_then(|mut p| p.claim(ticket)) else { return false; };
    reader.live.load(Ordering::Acquire)
        && matches!(link.query(&reader.chat, &Query::Do(action)), Ok(Reply::Ok))
}

static PICK: Mutex<Option<Pending>> = Mutex::new(None);

fn take_pick(kind: i32, token: i64) -> Option<Pending> {
    PICK.lock().unwrap().take_if(|pending| pending.matches(kind, token))
}

impl Platform {
    pub fn attach(
        env: &mut Env,
        activity: &JObject,
        application: &JObject,
    ) -> jni::errors::Result<Arc<Self>> {
        static PLATFORM: OnceLock<Arc<Platform>> = OnceLock::new();
        let activity = env.new_global_ref(activity)?;
        if let Some(os) = PLATFORM.get() {
            *os.activity.lock().unwrap() = activity;
            return Ok(os.clone());
        }
        let os = Arc::new(Self {
            vm: env.get_java_vm()?,
            application: env.new_global_ref(application)?,
            activity: Mutex::new(activity),
        });
        // SAFETY: only Activity.onCreate on the main looper can initialize
        // this. Iroh's context must outlive every Activity, as does this VM.
        unsafe {
            ndk_context::initialize_android_context(
                os.vm.get_raw().cast(),
                os.application.as_raw().cast(),
            );
        }
        PLATFORM.get_or_init(|| os.clone());
        Ok(os)
    }
    fn access<R>(&self, f: impl FnOnce(&mut Env, &JObject) -> jni::errors::Result<R>) -> Result<R> {
        self.vm
            .attach_current_thread(|env| {
                // Retain a local reference for this call only. Never hold the
                // lifecycle lock across I/O or Android system services.
                let activity = env.new_local_ref(&**self.activity.lock().unwrap())?;
                f(env, &activity)
            })
            .map_err(|_| Failure::Storage)
    }
    pub fn identity(&self, write: Option<&[u8]>) -> Result<Zeroizing<Vec<u8>>> {
        self.access(|env, activity| {
            let arg = match write {
                Some(data) => env.byte_array_from_slice(data)?.into(),
                None => JObject::null(),
            };
            let value = env
                .call_method(
                    activity,
                    jni_str!("identity"),
                    jni_sig!("([B)[B"),
                    &[JValue::Object(&arg)],
                )?
                .l()?;
            let array = env.cast_local::<JByteArray>(value)?;
            let bytes = Zeroizing::new(env.convert_byte_array(&array)?);
            array.set_region(env, 0, &vec![0; bytes.len()])?;
            Ok(bytes)
        })
    }
    pub fn set_background(&self, enable: bool) {
        self.notification_call(if enable {
            jni_str!("enableBackground")
        } else {
            jni_str!("disableBackground")
        });
    }
    pub fn desktop_connected(&self, owner: u64) {
        self.desktop_event(jni_str!("desktopConnected"), owner);
    }
    pub fn desktop_watching(&self, owner: u64) {
        self.desktop_event(jni_str!("desktopWatching"), owner);
    }
    pub fn desktop_progress(&self, owner: u64, reading: crate::progress::Reading) {
        let _ = self.access(|env, activity| {
            let output = reading.output.and_then(|n| i64::try_from(n).ok()).unwrap_or(-1);
            env.call_method(activity, jni_str!("desktopProgress"), jni_sig!("(JJIIIIJ)V"), &[
                JValue::Long(owner as i64), JValue::Long(reading.ticket),
                JValue::Int(reading.phase as i32), JValue::Int(reading.tools),
                JValue::Int(reading.queued), JValue::Int(reading.context.unwrap_or(-1)),
                JValue::Long(output),
            ])?;
            Ok(())
        });
    }
    pub fn desktop_lost(&self, owner: u64) {
        self.desktop_event(jni_str!("desktopLost"), owner);
    }
    fn desktop_event(&self, method: &jni::strings::JNIStr, owner: u64) {
        let _ = self.access(|env, activity| {
            env.call_method(activity, method, jni_sig!("(J)V"), &[JValue::Long(owner as i64)])?;
            Ok(())
        });
    }
    pub fn request_completion_permission(&self) {
        self.notification_call(jni_str!("requestCompletionPermission"));
    }
    pub fn notify_completion(&self) {
        self.notification_call(jni_str!("notifyCompletion"));
    }
    // Notifications are optional: a platform failure must never interrupt a
    // send or disconnect the watch. No chat data crosses this boundary.
    fn notification_call(&self, method: &jni::strings::JNIStr) {
        let _ = self.access(|env, activity| {
            env.call_method(activity, method, jni_sig!("()V"), &[])?;
            Ok(())
        });
    }
    pub fn dark_mode(&self) -> bool {
        self.access(|env, activity| {
            Ok(env.call_method(activity, jni_str!("darkMode"), jni_sig!("()Z"), &[])?.z()?)
        }).unwrap_or(true)
    }
    pub fn drawer_edge(&self, enabled: bool) {
        let _ = self.access(|env, activity| {
            env.call_method(activity, jni_str!("drawerEdge"), jni_sig!("(Z)V"), &[JValue::Bool(enabled)])?;
            Ok(())
        });
    }
    pub fn bar_icons(&self, light_background: bool) {
        let _ = self.access(|env, activity| {
            env.call_method(activity, jni_str!("barIcons"), jni_sig!("(Z)V"),
                &[JValue::Bool(light_background)])?;
            Ok(())
        });
    }
    pub fn open_web_link(&self, raw: &str) {
        let Some(url) = crate::markup::web_url(raw) else { return };
        let _ = self.access(|env, activity| {
            // The GPUI thread is native: resolve the adapter via the app loader.
            let loader = env.call_method(activity, jni_str!("getClassLoader"),
                jni_sig!("()Ljava/lang/ClassLoader;"), &[])?.l()?;
            let name = env.new_string("dev.proteus.gpuilab.Platform")?;
            let class = env.call_method(&loader, jni_str!("loadClass"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/Class;"), &[JValue::Object(&name)])?.l()?;
            let class = env.cast_local::<JClass>(class)?;
            let address = env.new_string(url.as_str())?;
            env.call_static_method(&class, jni_str!("openWebLink"),
                jni_sig!("(Landroid/app/Activity;Ljava/lang/String;)V"),
                &[JValue::Object(activity), JValue::Object(&address)])?;
            Ok(())
        });
    }
    pub fn preferences(&self) -> String {
        self.access(|env, activity| {
            let value = env
                .call_method(
                    activity,
                    jni_str!("preferences"),
                    jni_sig!("()Ljava/lang/String;"),
                    &[],
                )?
                .l()?;
            env.cast_local::<JString>(value)?.try_to_string(env)
        })
        .unwrap_or_default()
    }
    pub fn save(&self, value: &str) -> Result<()> {
        self.access(|env, activity| {
            let v = env.new_string(value)?;
            env.call_method(
                activity,
                jni_str!("preferences"),
                jni_sig!("(Ljava/lang/String;)V"),
                &[JValue::Object(&v)],
            )?;
            Ok(())
        })
    }
    pub fn sidebar_state(&self, key: &str) -> String {
        self.access(|env, activity| {
            let key = env.new_string(key)?;
            let value = env.call_method(activity, jni_str!("sidebarState"),
                jni_sig!("(Ljava/lang/String;)Ljava/lang/String;"), &[JValue::Object(&key)])?.l()?;
            env.cast_local::<JString>(value)?.try_to_string(env)
        }).unwrap_or_default()
    }
    pub fn set_sidebar_state(&self, key: &str, value: &str) {
        let _ = self.access(|env, activity| {
            let key = env.new_string(key)?;
            let value = env.new_string(value)?;
            env.call_method(activity, jni_str!("sidebarState"),
                jni_sig!("(Ljava/lang/String;Ljava/lang/String;)V"),
                &[JValue::Object(&key), JValue::Object(&value)])?;
            Ok(())
        });
    }
    pub fn pick(&self, kind: i32) -> Result<async_channel::Receiver<Pick>> {
        let (tx, rx) = async_channel::bounded(1);
        let token = getrandom::u64().map_err(|_| Failure::Storage)? as i64;
        let previous = PICK.lock().unwrap().replace(Pending {
            token,
            kind,
            tx,
            bytes: Vec::new(),
            deferred_size_hint: 0,
            images: Attachments::default(),
        });
        drop(previous);
        if let Err(error) = self.access(|env, activity| {
            env.call_method(
                activity,
                jni_str!("pick"),
                jni_sig!("(IJ)V"),
                &[JValue::Int(kind), JValue::Long(token)],
            )?;
            Ok(())
        }) {
            // A launch that throws cannot hand ownership to Android.
            // Retire only this request; a newer launch may already own the slot.
            let retired = take_pick(kind, token);
            drop(retired);
            return Err(error);
        }
        Ok(rx)
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_Platform_picked<'a>(
    mut raw: EnvUnowned<'a>,
    _: JClass<'a>,
    kind: i32,
    token: i64,
    name: JString<'a>,
    data: JByteArray<'a>,
) {
    let Some(Pending { tx, bytes, .. }) = take_pick(kind, token) else {
        return;
    };
    drop(bytes);
    raw.with_env(|env| -> jni::errors::Result<()> {
        let name = name.try_to_string(env)?;
        let result = if data.is_null() {
            match name.as_str() {
                "" => Pick::Cancel,
                "large" => Pick::Error(Failure::TooLarge),
                _ => Pick::Error(Failure::Rejected),
            }
        } else if matches!(kind, PICK_FILE | PICK_IMAGES) {
            // Files are committed only after the streamed read reaches EOF.
            Pick::Error(Failure::Rejected)
        } else if let Ok(bytes) = env.convert_byte_array(&data) {
            if let Ok(s) = String::from_utf8(bytes) {
                Pick::Code(Zeroizing::new(s))
            } else {
                Pick::Error(Failure::Pairing)
            }
        } else {
            Pick::Error(Failure::Storage)
        };
        let _ = tx.try_send(result);
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_Platform_fileChunk<'a>(
    mut raw: EnvUnowned<'a>,
    _: JClass<'a>,
    token: i64,
    data: JByteArray<'a>,
    length: i32,
    size_hint: i32,
) -> i32 {
    if !(1..=FILE_CHUNK as i32).contains(&length) {
        return -1;
    }
    raw.with_env(|env| -> jni::errors::Result<i32> {
        // One fixed JNI scratch block. Don't take the picker lock across
        // a call to the JVM; recheck the owner before appending anything.
        with_picker_scratch(length as usize, |bytes| {
            data.get_region(env, 0, bytes)?;
            let mut slot = PICK.lock().unwrap();
            if let Some(retired) =
                slot.take_if(|pick| pick.matches(PICK_FILE, token) && pick.tx.is_closed())
            {
                drop(slot);
                drop(retired);
                return Ok(0);
            }
            let Some(pending) = slot.as_mut().filter(|pick| pick.matches(PICK_FILE, token)) else {
                return Ok(0);
            };
            Ok(if pending.append_file(bytes, size_hint.max(0) as usize) {
                1
            } else {
                -1
            })
        })
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_Platform_filePicked<'a>(
    mut raw: EnvUnowned<'a>,
    _: JClass<'a>,
    token: i64,
    name: JString<'a>,
) {
    let Some(Pending { tx, mut bytes, .. }) = take_pick(PICK_FILE, token) else {
        return;
    };
    raw.with_env(|env| -> jni::errors::Result<()> {
        let name = name.try_to_string(env)?;
        bytes.shrink_to_fit();
        let file = Attachment::document(Arc::new(Upload { name, bytes }));
        let _ = tx.try_send(Pick::Files(vec![file]));
        Ok(())
    })
    .resolve::<ThrowRuntimeExAndDefault>();
}

// Stage the whole selection under its original request token. Cancellation,
// a bad later URI or a superseding visit must not commit a partial selection.
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_Platform_imagePicked<'a>(
    mut raw: EnvUnowned<'a>, _: JClass<'a>, token: i64, name: JString<'a>,
    data: JByteArray<'a>, preview: JByteArray<'a>, last: bool,
) -> bool {
    raw.with_env(|env| -> jni::errors::Result<bool> {
        let part = Attachment {
            upload: Arc::new(Upload { name: name.try_to_string(env)?, bytes: env.convert_byte_array(&data)? }),
            image: true,
            preview: Some(Arc::new(gpui::Image::from_bytes(
                gpui::ImageFormat::Png, env.convert_byte_array(&preview)?,
            ))),
        };
        let mut slot = PICK.lock().unwrap();
        let Some(pending) = slot.as_mut().filter(|p| p.matches(PICK_IMAGES, token)) else {
            return Ok(false);
        };
        let result = match pending.images.append(vec![part]) {
            Err(error) => Pick::Error(error),
            Ok(()) if !last => return Ok(true),
            Ok(()) => Pick::Files(std::mem::take(&mut pending.images.0)),
        };
        let _ = pending.tx.try_send(result);
        slot.take();
        Ok(false)
    })
    .resolve::<ThrowRuntimeExAndDefault>()
}

// Updated on the Android UI thread, consumed by GPUI's single activity.
use std::sync::atomic::{AtomicU64, Ordering};
static BARS: AtomicU64 = AtomicU64::new(0);
pub fn bar_insets() -> [u16; 4] {
    let packed = BARS.load(Ordering::Acquire);
    std::array::from_fn(|i| (packed >> (i * 16)) as u16)
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_LabActivity_systemBars(
    _: *mut std::ffi::c_void,
    _: *mut std::ffi::c_void,
    top: i32,
    right: i32,
    bottom: i32,
    left: i32,
) {
    let mut packed = 0;
    for (i, edge) in [top, right, bottom, left].into_iter().enumerate() {
        packed |= (edge.clamp(0, u16::MAX as i32) as u64) << (i * 16);
    }
    BARS.store(packed, Ordering::Release);
}

#[cfg(test)]
#[test]
fn picker_scratch_exposes_exactly_the_read_slice() {
    for length in [1, 511, 4095, 4096, 4097, FILE_CHUNK] {
        assert_eq!(
            with_picker_scratch(length, |bytes| {
                assert!(bytes.iter().all(|&byte| byte == 0));
                bytes[0] = -1;
                bytes.len()
            }),
            length,
        );
    }
}
