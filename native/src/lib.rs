//! Private Android/JVM JNI transport. Protocol framing and UI live in Kotlin.
mod dns;
#[cfg(all(feature = "jvm-fixture", not(target_os = "android")))]
mod fixture;
mod jni_bridge;
mod transport;

type Error = Box<dyn std::error::Error + Send + Sync>;
type Result<T> = std::result::Result<T, Error>;
