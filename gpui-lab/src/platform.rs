//! JNI calls are limited to Android-owned capabilities; no raw pointers are
//! carried between threads. Picker returns are tied to the initiating visit.
use crate::remote::{Failure, Result, Upload};
use jni::{
    JNIEnv, JavaVM,
    objects::{GlobalRef, JByteArray, JClass, JObject, JString, JValue},
};
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

pub struct Platform {
    vm: JavaVM,
    activity: GlobalRef,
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
    pub fn init(app: &android_activity::AndroidApp) -> jni::errors::Result<Arc<Self>> {
        // SAFETY: AndroidApp owns the VM and a global activity for this call.
        let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
        let env = vm.attach_current_thread()?;
        let activity =
            env.new_global_ref(unsafe { JObject::from_raw(app.activity_as_ptr().cast()) })?;
        // android-activity initializes ndk-context for Iroh before android_main.
        // Installing the JNI context again would panic on every native launch.
        drop(env);
        Ok(Arc::new(Self { vm, activity }))
    }
    fn access<R>(&self, f: impl FnOnce(&mut JNIEnv) -> jni::errors::Result<R>) -> Result<R> {
        let mut env = self
            .vm
            .attach_current_thread()
            .map_err(|_| Failure::Storage)?;
        let result = env.with_local_frame(16, |env| f(env));
        if result.is_err() {
            let _ = env.exception_clear();
        }
        result.map_err(|_| Failure::Storage)
    }
    pub fn identity(&self, write: Option<&[u8]>) -> Result<Zeroizing<Vec<u8>>> {
        self.access(|env| {
            let arg = match write {
                Some(data) => env.byte_array_from_slice(data)?.into(),
                None => JObject::null(),
            };
            let array = JByteArray::from(
                env.call_method(
                    &self.activity,
                    "identity",
                    "([B)[B",
                    &[JValue::Object(&arg)],
                )?
                .l()?,
            );
            let bytes = Zeroizing::new(env.convert_byte_array(&array)?);
            env.set_byte_array_region(&array, 0, &vec![0; bytes.len()])?;
            Ok(bytes)
        })
    }
    pub fn preferences(&self) -> String {
        self.access(|env| {
            let result = JString::from(
                env.call_method(&self.activity, "preferences", "()Ljava/lang/String;", &[])?
                    .l()?,
            );
            let text: String = env.get_string(&result)?.into();
            Ok(text)
        })
        .unwrap_or_default()
    }
    pub fn save(&self, value: &str) -> Result<()> {
        self.access(|env| {
            let v = env.new_string(value)?;
            env.call_method(
                &self.activity,
                "preferences",
                "(Ljava/lang/String;)V",
                &[JValue::Object(&v)],
            )?;
            Ok(())
        })
    }
    pub fn pick(&self, kind: i32) -> Result<async_channel::Receiver<Pick>> {
        let (tx, rx) = async_channel::bounded(1);
        let token = getrandom::u64().map_err(|_| Failure::Storage)? as i64;
        *PICK.lock().unwrap() = Some((token, tx));
        self.access(|env| {
            env.call_method(
                &self.activity,
                "pick",
                "(IJ)V",
                &[JValue::Int(kind), JValue::Long(token)],
            )?;
            Ok(())
        })?;
        Ok(rx)
    }
}
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_gpuilab_Platform_picked(
    mut env: JNIEnv,
    _: JClass,
    kind: i32,
    token: i64,
    name: JString,
    data: JByteArray,
) {
    let Some((_, tx)) = PICK.lock().unwrap().take_if(|(id, _)| *id == token) else {
        return;
    };
    let Ok(s) = env.get_string(&name) else { return };
    let name: String = s.into();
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
}
