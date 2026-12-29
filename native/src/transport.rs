//! Each client owns one authenticated iroh connection. Every call/watch owns
//! a new bidirectional stream. A blocked worker never holds a global lock.
use crate::{Result, dns};
use iroh::{
    Endpoint, EndpointAddr, EndpointId, SecretKey,
    endpoint::{Connection, RecvStream},
};
use std::{
    sync::{LazyLock, Mutex, OnceLock},
    time::Duration,
};
use tokio::{runtime::Runtime, time::timeout};
use tokio_util::sync::CancellationToken;

pub const ALPN: &[u8] = b"proteus/remote/1";
const HEADER_LIMIT: usize = 64 * 1024;
pub const READ_BUFFER_BYTES: usize = 64 * 1024;
// Compact JSON control frame, or a JSON header + LF + 4 raw files.
pub const MAX_REQUEST: usize = HEADER_LIMIT + 1 + 20 * 1024 * 1024;

pub fn runtime() -> Result<&'static Runtime> {
    static RUNTIME: LazyLock<std::io::Result<Runtime>> = LazyLock::new(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
    });
    RUNTIME.as_ref().map_err(|_| "runtime unavailable".into())
}

// Deadlines bound the wait even when the caller never explicitly cancels.
fn wait<T>(
    stop: &CancellationToken,
    seconds: u64,
    operation: impl Future<Output = Result<T>>,
) -> Result<T> {
    runtime()?.block_on(async {
        tokio::select! {
            biased;
            _ = stop.cancelled() => Err("cancelled".into()),
            result = timeout(Duration::from_secs(seconds), operation) => result?,
        }
    })
}

#[derive(Default)]
pub struct Client {
    stop: CancellationToken,
    endpoint: OnceLock<Endpoint>,
    link: OnceLock<Connection>,
}

impl Client {
    pub fn connect(&self, key: SecretKey, peer: EndpointId, relay: &str, port: u16) -> Result<()> {
        let link = wait(&self.stop, 25, async {
            let mut address = EndpointAddr::new(peer);
            let builder = if port == 0 {
                if !relay.is_empty() {
                    address = address.with_relay_url(relay.parse()?);
                }
                dns::internet()
            } else {
                #[cfg(all(feature = "loopback-test", not(target_os = "android")))]
                {
                    address = address.with_ip_addr(([127, 0, 0, 1], port).into());
                    Endpoint::builder(iroh::endpoint::presets::Minimal)
                        .relay_mode(iroh::RelayMode::Disabled)
                        .bind_addr("127.0.0.1:0")?
                }
                #[cfg(not(all(feature = "loopback-test", not(target_os = "android"))))]
                return Err("loopback is test-only".into());
            };
            let endpoint = builder.secret_key(key).bind().await?;
            // Keep the endpoint available to shutdown even if the handshake
            // times out or navigation cancels connect().
            self.endpoint
                .set(endpoint.clone())
                .map_err(|_| "already bound")?;
            let connection = endpoint.connect(address, ALPN).await?;
            if connection.remote_id() != peer || connection.alpn() != ALPN {
                return Err("unexpected peer or ALPN".into());
            }
            Ok(connection)
        })?;
        self.link.set(link).map_err(|_| "already connected".into())
    }

    fn connection(&self) -> Result<&Connection> {
        let conn = self.link.get().ok_or("not connected")?;
        if self.stop.is_cancelled() || conn.close_reason().is_some() {
            return Err("closed".into());
        }
        Ok(conn)
    }

    /// Observe the existing QUIC connection even when no chat stream is open.
    /// Explicit cancellation retires the observer along with the client.
    pub fn on_disconnect(&self, notify: impl FnOnce() + Send + 'static) -> Result<()> {
        let connection = self.connection()?.clone();
        let stop = self.stop.clone();
        runtime()?.spawn(async move {
            tokio::select! {
                biased;
                _ = stop.cancelled() => {},
                _ = connection.closed() => notify(),
            }
        });
        Ok(())
    }

    pub fn route(&self) -> Result<i32> {
        let paths = self.connection()?.paths();
        Ok(match paths.iter().find(|path| path.is_selected()) {
            None => 0,
            Some(path) if path.is_relay() => 2,
            Some(_) => 1,
        })
    }

    pub fn stream(&self) -> Result<Stream> {
        Ok(Stream {
            stop: self.stop.child_token(),
            connection: self.connection()?.clone(),
            reader: Mutex::new(None),
        })
    }

    pub fn cancel(&self) {
        self.stop.cancel();
    }

    pub fn shutdown(&self) -> Result<()> {
        self.cancel();
        if let Some(connection) = self.link.get() {
            connection.close(0u32.into(), b"");
        }
        if let Some(endpoint) = self.endpoint.get() {
            runtime()?.block_on(async {
                let _ = timeout(Duration::from_secs(2), endpoint.close()).await;
            });
        }
        Ok(())
    }
}

pub struct Stream {
    stop: CancellationToken,
    connection: Connection,
    reader: Mutex<Option<RecvStream>>,
}

impl Stream {
    pub fn send(&self, data: &[u8]) -> Result<()> {
        self.send_with_payload(data, &[])
    }

    /// Send one request as two consecutive byte slices on the same stream.
    /// The caller owns any framing between the header and payload.
    pub fn send_with_payload(&self, header: &[u8], payload: &[u8]) -> Result<()> {
        let mut reader = self.reader.try_lock().map_err(|_| "stream in use")?;
        let size = header.len().saturating_add(payload.len());
        if reader.is_some() || header.is_empty() || size > MAX_REQUEST {
            return Err("invalid request".into());
        }
        let deadline = if size > HEADER_LIMIT { 120 } else { 15 };
        *reader = Some(wait(&self.stop, deadline, async {
            let (mut send, recv) = self.connection.open_bi().await?;
            send.write_all(header).await?;
            if !payload.is_empty() {
                send.write_all(payload).await?;
            }
            send.finish()?;
            Ok(recv)
        })?);
        Ok(())
    }

    pub fn read(&self) -> Result<Vec<u8>> {
        self.read_using(async |recv| {
            let mut data = vec![0; READ_BUFFER_BYTES];
            let count = recv.read(&mut data).await?.unwrap_or(0);
            data.truncate(count);
            Ok(data)
        })
    }

    /// Read into reusable caller storage. A zero count is the end of stream.
    pub fn read_into(&self, data: &mut [u8]) -> Result<usize> {
        if data.is_empty() {
            return Err("empty receive buffer".into());
        }
        let len = data.len().min(READ_BUFFER_BYTES);
        self.read_using(async |recv| Ok(recv.read(&mut data[..len]).await?.unwrap_or(0)))
    }

    fn read_using<T>(&self, read: impl AsyncFnOnce(&mut RecvStream) -> Result<T>) -> Result<T> {
        let mut reader = self.reader.try_lock().map_err(|_| "stream in use")?;
        let recv = reader.as_mut().ok_or("not open")?;
        wait(&self.stop, 35, read(recv))
    }

    pub fn cancel(&self) {
        self.stop.cancel();
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let Ok(Some(recv)) = self.reader.get_mut() {
            // Send STOP_SENDING even for an otherwise idle watch. The
            // connection and any other in-flight requests remain available.
            let _ = recv.stop(0u32.into());
        }
    }
}
