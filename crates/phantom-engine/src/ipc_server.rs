use crate::engine::PhantomEngine;
use anyhow::Result;
use phantom_proto::{IpcRequest, IpcResponse};
use std::sync::Arc;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tracing::{debug, info, warn};

pub const DEFAULT_IPC_ADDR: &str = "127.0.0.1:41821";

pub async fn serve_ipc(engine: Arc<PhantomEngine>, bind_addr: &str) -> Result<()> {
    let listener = TcpListener::bind(bind_addr).await?;
    info!("Phantom Engine IPC listening on {}", bind_addr);

    loop {
        let (stream, peer) = listener.accept().await?;
        debug!("IPC client connected: {}", peer);
        let eng = engine.clone();

        tokio::spawn(async move {
            let (reader, mut writer) = stream.into_split();
            let mut lines = BufReader::new(reader).lines();

            while let Ok(Some(line)) = lines.next_line().await {
                if line.trim().is_empty() {
                    continue;
                }
                let resp = match serde_json::from_str::<IpcRequest>(&line) {
                    Ok(req) => {
                        let mut r = eng.handle_ipc(req.command).await;
                        r.id = req.id;
                        r
                    }
                    Err(e) => IpcResponse {
                        id: 0,
                        ok: false,
                        error: Some(format!("invalid IPC request: {}", e)),
                        data: None,
                    },
                };

                let mut out = match serde_json::to_string(&resp) {
                    Ok(s) => s,
                    Err(e) => {
                        warn!("Failed to serialize IPC response: {}", e);
                        continue;
                    }
                };
                out.push('\n');
                if writer.write_all(out.as_bytes()).await.is_err() {
                    break;
                }
            }
        });
    }
}
