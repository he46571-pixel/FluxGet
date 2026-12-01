mod mcp;

use fluxget_core::{start_bridge_server, DownloadEngine};
use std::path::PathBuf;
use tracing_subscriber::EnvFilter;

pub const DEFAULT_BRIDGE_PORT: u16 = 17890;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let port: u16 = std::env::var("FLUXGET_PORT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_BRIDGE_PORT);

    if std::env::args().any(|a| a == "--mcp") {
        // Stdout is strictly reserved for JSON-RPC 2.0 frames in MCP stdio mode.
        tracing_subscriber::fmt()
            .with_writer(std::io::stderr)
            .with_env_filter(
                EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
            )
            .init();
        return mcp::run_stdio_mcp_server(port).await;
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let custom_dir = std::env::var("FLUXGET_DATA_DIR").ok().map(PathBuf::from);
    let engine = DownloadEngine::new(custom_dir, port)?;
    let bound_addr = start_bridge_server(engine.clone(), port).await?;

    tracing::info!(
        "FluxGet Core Engine Daemon listening on http://{} (WS: ws://{}/ws/telemetry)",
        bound_addr,
        bound_addr
    );

    tokio::signal::ctrl_c().await?;
    tracing::info!("Shutting down FluxGet daemon cleanly and flushing SQLite WAL...");
    engine.shutdown();
    Ok(())
}
