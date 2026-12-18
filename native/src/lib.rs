//! Shared authenticated transport. JNI is only needed by the Compose client.
mod dns;
#[cfg(all(feature = "jvm-fixture", not(target_os = "android")))]
mod fixture;
#[cfg(feature = "jni-bridge")]
mod jni_bridge;
mod transport;

pub use iroh::{EndpointId, SecretKey};
pub use transport::{Client, MAX_REQUEST, Stream};

type Error = Box<dyn std::error::Error + Send + Sync>;
type Result<T> = std::result::Result<T, Error>;
