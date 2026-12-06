use anyhow::Result;
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use clap::Parser;
use phantom_node::{start_node, RelayConfig};
use phantom_proto::KeyPair;
use std::net::SocketAddr;
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(
    name = "phantom-node",
    about = "Phantom Network community optimization relay node"
)]
struct Args {
    #[arg(long, default_value = "0.0.0.0:41820")]
    bind: SocketAddr,
    #[arg(long, default_value_t = 1024)]
    max_sessions: u16,
    #[arg(long)]
    key_file: Option<PathBuf>,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    let args = Args::parse();
    let keypair = if let Some(path) = &args.key_file {
        if path.exists() {
            let b64 = std::fs::read_to_string(path)?.trim().to_string();
            let raw = B64.decode(b64)?;
            let mut arr = [0u8; 32];
            arr.copy_from_slice(&raw[..32]);
            KeyPair::from_secret_bytes(arr)
        } else {
            let kp = KeyPair::generate();
            std::fs::write(path, B64.encode(kp.secret.to_bytes()))?;
            kp
        }
    } else {
        KeyPair::generate()
    };

    let running = start_node(RelayConfig {
        bind_addr: args.bind,
        max_sessions: args.max_sessions,
        keypair,
    })
    .await?;

    println!(
        "Phantom Node active on {} | public_key={}",
        running.local_addr, running.public_key_b64
    );

    tokio::signal::ctrl_c().await?;
    running.shutdown();
    Ok(())
}
