use anyhow::Result;
use clap::{Parser, Subcommand};
use phantom_engine::{serve_ipc, PhantomEngine, DEFAULT_IPC_ADDR};
use phantom_proto::IpcCommand;
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

#[derive(Parser, Debug)]
#[command(name = "phantom-cli", about = "Phantom Network engine service & CLI")]
struct Cli {
    #[arg(long)]
    db: Option<PathBuf>,
    #[arg(long)]
    games_json: Option<PathBuf>,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Run the background networking engine and IPC server
    Daemon {
        #[arg(long, default_value = DEFAULT_IPC_ADDR)]
        ipc_addr: String,
    },
    /// Run full network diagnostics (traceroute, DNS benchmark, burst test)
    Diag {
        #[arg(default_value = "1.1.1.1")]
        target: String,
    },
    /// List supported and detected games
    Games,
    /// List local network adapters
    Adapters,
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse()?))
        .init();

    let cli = Cli::parse();
    let default_db = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("PhantomNetwork")
        .join("phantom.db");
    let db_path = cli.db.as_deref().or(Some(default_db.as_path()));

    let engine = PhantomEngine::new(db_path, cli.games_json.as_deref()).await?;

    match cli.command {
        Commands::Daemon { ipc_addr } => {
            engine.start_background_loops();
            serve_ipc(engine, &ipc_addr).await?;
        }
        Commands::Diag { target } => {
            let resp = engine.handle_ipc(IpcCommand::RunDiagnostics { target }).await;
            println!("{}", serde_json::to_string_pretty(&resp)?);
        }
        Commands::Games => {
            let resp = engine.handle_ipc(IpcCommand::ScanGames).await;
            println!("{}", serde_json::to_string_pretty(&resp)?);
        }
        Commands::Adapters => {
            let resp = engine.handle_ipc(IpcCommand::GetAdapters).await;
            println!("{}", serde_json::to_string_pretty(&resp)?);
        }
    }
    Ok(())
}
