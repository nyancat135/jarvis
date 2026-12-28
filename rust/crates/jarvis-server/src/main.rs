//! J.A.R.V.I.S. headless server (Rust edition).
//!
//! Serves the embedded HUD, REST API and WebSockets on `HOST:PORT` (default
//! 127.0.0.1:8787). Data lives in `JARVIS_DATA_DIR` or the platform data folder
//! (`~/.local/share/jarvis` on Linux, `%APPDATA%\jarvis` on Windows).

use jarvis_core::server::{resolve_bind_addr, AppServices};
use jarvis_core::{Config, Ctx};

#[tokio::main]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("[jarvis] {error:#}");
        std::process::exit(1);
    }
}

async fn run() -> anyhow::Result<()> {
    let config = Config::from_env();
    let addr = resolve_bind_addr(&config)?;
    let ctx = Ctx::new(config)?;
    let services = AppServices::new(ctx);
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();

    tokio::spawn(async move {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{signal, SignalKind};
            let mut terminate = match signal(SignalKind::terminate()) {
                Ok(stream) => stream,
                Err(_) => {
                    let _ = tokio::signal::ctrl_c().await;
                    let _ = shutdown_tx.send(());
                    return;
                }
            };
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
        }
        #[cfg(not(unix))]
        {
            let _ = tokio::signal::ctrl_c().await;
        }
        let _ = shutdown_tx.send(());
    });

    services.run(addr, shutdown_rx).await
}
