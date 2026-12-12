//! Private loopback peer for the JVM test. Never included in the APK.
use crate::{
    Result,
    jni_bridge::{boundary, secret},
    transport::{ALPN, MAX_REQUEST, runtime},
};
use iroh::{
    Endpoint, EndpointId, RelayMode,
    endpoint::{Builder, Connection, SendStream, presets},
};
use jni::{
    JNIEnv,
    objects::{JByteArray, JObject, JString},
    sys::jstring,
};
use std::{sync::Mutex, time::Duration};
use tokio::{task::JoinHandle, time::timeout};

pub fn loopback() -> Result<Builder> {
    Ok(Endpoint::builder(presets::Minimal)
        .relay_mode(RelayMode::Disabled)
        .bind_addr("127.0.0.1:0")?)
}

async fn request(conn: &Connection, expected: &str) -> Result<SendStream> {
    let (send, mut recv) = conn.accept_bi().await?;
    let bytes = recv.read_to_end(MAX_REQUEST).await?;
    let object: serde_json::Value = serde_json::from_slice(&bytes)?;
    if object["op"] != expected {
        return Err("unexpected RPC".into());
    }
    Ok(send)
}

async fn serve(server: &Endpoint, phone: EndpointId) -> Result<()> {
    let conn = server.accept().await.ok_or("no connection")?.await?;
    if conn.alpn() != ALPN || conn.remote_id() != phone {
        return Err("unexpected client or ALPN".into());
    }
    let mut rpc = request(&conn, "list").await?;
    rpc.write_all(b"{\"type\":\"chats\",\"chats\":[]}\n")
        .await?;
    rpc.finish()?;

    let mut watch = request(&conn, "watch").await?;
    let idle = concat!(
        r#"{"type":"state","chat":"t","title":"","run_id":null,"messages":[],"requests":[],"truncated":false}"#,
        "\n"
    );
    watch.write_all(b"{\"type\":\"ping\"}\n").await?;
    watch.write_all(idle.as_bytes()).await?;
    let mut rpc = request(&conn, "cancel").await?;
    rpc.write_all(b"{\"type\":\"ok\"}\n").await?;
    rpc.finish()?;
    watch
        .write_all(idle.replace("null", "\"r\"").as_bytes())
        .await?;
    if watch.stopped().await? != Some(0u32.into()) {
        return Err("watch was not stopped by peer".into());
    }
    Ok(())
}

static SERVER: Mutex<Option<JoinHandle<Result<()>>>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_remote_Loopback_start(
    env: JNIEnv,
    _this: JObject,
    seed: JByteArray,
    protocol: JString,
) -> jstring {
    boundary(env, |env| {
        let phone = secret(env, &seed)?.public();
        let protocol: String = env.get_string(&protocol)?.into();
        let rt = runtime()?;
        let server = rt.block_on(async {
            Ok::<_, crate::Error>(
                loopback()?
                    .alpns(vec![protocol.into_bytes()])
                    .bind()
                    .await?,
            )
        })?;
        let port = server
            .addr()
            .ip_addrs()
            .find(|addr| addr.ip().is_loopback())
            .ok_or("missing loopback")?
            .port();
        let result = env.new_string(format!("{}:{port}", server.id()))?;
        let mut slot = SERVER.lock().map_err(|_| "server unavailable")?;
        if slot.is_some() {
            return Err("already started".into());
        }
        *slot = Some(rt.spawn(async move {
            let result = timeout(Duration::from_secs(12), serve(&server, phone)).await;
            server.close().await;
            result?
        }));
        Ok(result.into_raw())
    })
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_dev_proteus_remote_Loopback_finish(env: JNIEnv, _this: JObject) {
    boundary(env, |_| {
        let task = SERVER
            .lock()
            .map_err(|_| "server unavailable")?
            .take()
            .ok_or("not started")?;
        runtime()?.block_on(task)?
    })
}
