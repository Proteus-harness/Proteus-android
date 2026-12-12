//! JNI values stay on the calling thread. Handles are opaque IDs, never
//! pointers. A cancellation racing shutdown can safely use a stale ID.
use crate::Result;
use crate::transport::{Client, MAX_REQUEST, Stream};
use iroh::SecretKey;
use jni::{
    JNIEnv,
    objects::{JByteArray, JObject, JString},
    sys::{jbyteArray, jint, jlong},
};
use std::{
    collections::HashMap,
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{
        Arc, LazyLock, Mutex, MutexGuard,
        atomic::{AtomicI64, Ordering},
    },
};
use zeroize::Zeroizing;

struct Handles<T>(Mutex<HashMap<jlong, Arc<T>>>);

impl<T> Handles<T> {
    fn new() -> Self {
        Self(Mutex::default())
    }

    fn lock(&self) -> MutexGuard<'_, HashMap<jlong, Arc<T>>> {
        self.0.lock().unwrap_or_else(|err| err.into_inner())
    }

    fn insert(&self, value: T) -> jlong {
        static NEXT: AtomicI64 = AtomicI64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        self.lock().insert(id, Arc::new(value));
        id
    }

    fn get(&self, id: jlong) -> Result<Arc<T>> {
        self.lock()
            .get(&id)
            .cloned()
            .ok_or_else(|| "closed handle".into())
    }

    fn remove(&self, id: jlong) -> Option<Arc<T>> {
        self.lock().remove(&id)
    }
}

static CLIENTS: LazyLock<Handles<Client>> = LazyLock::new(Handles::new);
static STREAMS: LazyLock<Handles<Stream>> = LazyLock::new(Handles::new);

// Do not expose network errors, endpoint identities or request data to Java
// exception reports. Preserve any exception already raised by the VM.
pub fn boundary<T: Default>(mut env: JNIEnv, f: impl FnOnce(&mut JNIEnv) -> Result<T>) -> T {
    if let Ok(Ok(value)) = catch_unwind(AssertUnwindSafe(|| f(&mut env))) {
        return value;
    }
    if matches!(env.exception_check(), Ok(false)) {
        let _ = env.throw_new("java/io/IOException", "Proteus transport unavailable");
    }
    T::default()
}

pub fn secret(env: &JNIEnv, seed: &JByteArray) -> Result<SecretKey> {
    if env.get_array_length(seed)? != 32 {
        return Err("invalid key length".into());
    }
    let data = Zeroizing::new(env.convert_byte_array(seed)?);
    Ok(SecretKey::from_bytes(data.as_slice().try_into()?))
}

#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_remote_NativeIroh_install(
    env: JNIEnv,
    _this: JObject,
    application: JObject,
) {
    use jni::objects::GlobalRef;
    use std::sync::OnceLock;
    static CONTEXT: OnceLock<GlobalRef> = OnceLock::new();
    boundary(env, |env| {
        let vm = env.get_java_vm()?.get_java_vm_pointer();
        let app = env.new_global_ref(application)?;
        CONTEXT.get_or_init(|| {
            // SAFETY: the Android VM and the one global Application ref live
            // until process exit. Never pass the local JNI frame's reference.
            unsafe {
                iroh::dns::install_android_jni_context(vm.cast(), app.as_obj().as_raw().cast());
            }
            app
        });
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_remote_NativeIroh_create(
    env: JNIEnv,
    _this: JObject,
) -> jlong {
    boundary(env, |_| Ok(CLIENTS.insert(Client::default())))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_remote_NativeIroh_connect(
    env: JNIEnv,
    _this: JObject,
    id: jlong,
    seed: JByteArray,
    peer: JString,
    relay: JString,
    port: jint,
) {
    boundary(env, |env| {
        let key = secret(env, &seed)?;
        let peer: String = env.get_string(&peer)?.into();
        let relay: String = env.get_string(&relay)?.into();
        CLIENTS
            .get(id)?
            .connect(key, peer.parse()?, &relay, port.try_into()?)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_remote_NativeIroh_abort(
    env: JNIEnv,
    _this: JObject,
    id: jlong,
) {
    boundary(env, |_| {
        if let Ok(client) = CLIENTS.get(id) {
            client.cancel();
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_remote_NativeIroh_shutdown(
    env: JNIEnv,
    _this: JObject,
    id: jlong,
) {
    boundary(env, |_| {
        if let Some(client) = CLIENTS.remove(id) {
            client.shutdown()?;
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_remote_NativeIroh_route(
    env: JNIEnv,
    _this: JObject,
    id: jlong,
) -> jint {
    boundary(env, |_| CLIENTS.get(id)?.route())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_remote_NativeIroh_stream(
    env: JNIEnv,
    _this: JObject,
    id: jlong,
) -> jlong {
    boundary(env, |_| Ok(STREAMS.insert(CLIENTS.get(id)?.stream()?)))
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_remote_NativeIroh_send(
    env: JNIEnv,
    _this: JObject,
    id: jlong,
    data: JByteArray,
) {
    boundary(env, |env| {
        if env.get_array_length(&data)? as usize > MAX_REQUEST {
            return Err("request too large".into());
        }
        let data = Zeroizing::new(env.convert_byte_array(&data)?);
        STREAMS.get(id)?.send(&data)
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_remote_NativeIroh_read(
    env: JNIEnv,
    _this: JObject,
    id: jlong,
) -> jbyteArray {
    boundary(env, |env| {
        let data = STREAMS.get(id)?.read()?;
        Ok(env.byte_array_from_slice(&data)?.into_raw())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_remote_NativeIroh_cancel(
    env: JNIEnv,
    _this: JObject,
    id: jlong,
) {
    boundary(env, |_| {
        if let Ok(stream) = STREAMS.get(id) {
            stream.cancel();
        }
        Ok(())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_remote_NativeIroh_release(
    env: JNIEnv,
    _this: JObject,
    id: jlong,
) {
    boundary(env, |_| {
        if let Some(stream) = STREAMS.remove(id) {
            stream.cancel();
        }
        Ok(())
    })
}
