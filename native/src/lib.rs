//! Authenticated transport for the Rust phone client.
mod dns;
mod transport;

pub use iroh::{EndpointId, SecretKey};
pub use transport::{Client, MAX_REQUEST, Stream};

type Error = Box<dyn std::error::Error + Send + Sync>;
type Result<T> = std::result::Result<T, Error>;
