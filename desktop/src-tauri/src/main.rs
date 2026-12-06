#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use phantom_engine::PhantomEngine;
use phantom_proto::{IpcCommand, IpcResponse};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::State;
use tracing_subscriber::EnvFilter;

struct AppEngine(Arc<PhantomEngine>);

#[tauri::command]
async fn engine_cmd(state: State<'_, AppEngine>, command: IpcCommand) -> Result<IpcResponse, String> {
    Ok(state.0.handle_ipc(command).await)
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env().add_directive("info".parse().unwrap()))
        .init();

    let db_path = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("PhantomNetwork")
        .join("phantom.db");

    let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
    let engine = rt
        .block_on(PhantomEngine::new(Some(db_path.as_path()), None))
        .expect("failed to initialize PhantomEngine");

    let engine_bg = engine.clone();
    std::thread::spawn(move || {
        rt.block_on(async move {
            engine_bg.start_background_loops();
            std::future::pending::<()>().await;
        });
    });

    tauri::Builder::default()
        .manage(AppEngine(engine))
        .invoke_handler(tauri::generate_handler![engine_cmd])
        .run(tauri::generate_context!())
        .expect("error while running Phantom Network");
}
