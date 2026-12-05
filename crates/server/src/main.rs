mod config;
mod telemetry;

use std::time::Duration;

use althing_api::AppState;
use althing_storage::{Db, DbConfig};
use anyhow::Context;

use crate::config::Config;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    dotenvy::dotenv().ok();
    let config = Config::from_env()?;
    telemetry::init(config.log_json);

    let (db, writer_task) = Db::open(&DbConfig {
        path: config.database_path(),
        read_pool_size: config.read_pool_size,
    })
    .await
    .context("failed to open the database")?;

    match &config.web_dir {
        Some(dir) => tracing::info!(dir = %dir.display(), "serving frontend build"),
        None => tracing::warn!(
            "no frontend build found; serving the API only (run `pnpm build` in web/, or use `pnpm dev`)"
        ),
    }

    let app = althing_api::app(AppState::new(db), config.web_dir.as_deref());

    let listener = tokio::net::TcpListener::bind(config.bind_addr)
        .await
        .with_context(|| format!("failed to bind {}", config.bind_addr))?;
    tracing::info!("Althing is listening on http://{}", config.bind_addr);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("HTTP server error")?;

    // The router (and with it every `Writer` handle) has been dropped, so the
    // writer actor drains its queue and stops.
    tracing::info!("HTTP server stopped; finishing queued database writes");
    writer_task.shutdown(Duration::from_secs(10)).await;
    tracing::info!("shutdown complete");
    Ok(())
}

/// Resolves on Ctrl+C or (on Unix) SIGTERM.
async fn shutdown_signal() {
    let ctrl_c = async {
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install the Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install the SIGTERM handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    tracing::info!("shutdown signal received");
}
