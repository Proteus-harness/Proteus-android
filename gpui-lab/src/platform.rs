//! JNI calls are limited to Android-owned capabilities; no raw pointers are
//! carried between threads. Picker returns are tied to the initiating visit.
use crate::remote::{Failure, Result, Upload};
use jni::{
    Env, EnvUnowned, JavaVM,
    errors::ThrowRuntimeExAndDefault,
    jni_sig, jni_str,
    objects::{JByteArray, JClass, JObject, JString, JValue, Reference},
    refs::Global,
};
use std::sync::{Arc, Mutex, OnceLock};
use zeroize::Zeroizing;

pub struct Platform {
    vm: JavaVM,
    activity: Mutex<Global<JObject<'static>>>,
    application: Global<JObject<'static>>,
}

pub enum Pick {
    File(Upload),
    Code(Zeroizing<String>),
    Cancel,
    Error(Failure),
}
type Pending = (i64, async_channel::Sender<Pick>);
static PICK: Mutex<Option<Pending>> = Mutex::new(None);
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
    pub fn pick(&self, kind: i32) -> Result<async_channel::Receiver<Pick>> {
        let (tx, rx) = async_channel::bounded(1);
        let token = getrandom::u64().map_err(|_| Failure::Storage)? as i64;
        *PICK.lock().unwrap() = Some((token, tx));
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
            let retired = PICK.lock().unwrap().take_if(|(id, _)| *id == token);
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
    let Some((_, tx)) = PICK.lock().unwrap().take_if(|(id, _)| *id == token) else {
        return;
    };
    raw.with_env(|env| -> jni::errors::Result<()> {
        let name = name.try_to_string(env)?;
        let result = if data.is_null() {
            match name.as_str() {
                "" => Pick::Cancel,
                "large" => Pick::Error(Failure::TooLarge),
                _ => Pick::Error(Failure::Rejected),
            }
        } else if let Ok(bytes) = env.convert_byte_array(&data) {
            if kind == 51 {
                Pick::File(Upload { name, bytes })
            } else if let Ok(s) = String::from_utf8(bytes) {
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
