mod config;
mod telemetry;

use std::time::Duration;

use althing_api::{ApiConfig, AppState};
use althing_storage::{Db, DbConfig};
use anyhow::Context;
use tokio::{sync::watch, task::JoinHandle};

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
    if !config.secure_cookies {
        tracing::warn!(
            "session cookies are not marked Secure (fine for local HTTP development only)"
        );
    }

    // Background jobs watch this channel and stop when the sender is dropped.
    let (shutdown_tx, shutdown_rx) = watch::channel(());
    let cleanup = spawn_session_cleanup(db.clone(), shutdown_rx);

    let state = AppState::new(
        db,
        ApiConfig {
            media_dir: config.media_dir(),
            secure_cookies: config.secure_cookies,
        },
    );
    let app = althing_api::app(state, config.web_dir.as_deref());

    let listener = tokio::net::TcpListener::bind(config.bind_addr)
        .await
        .with_context(|| format!("failed to bind {}", config.bind_addr))?;
    tracing::info!("Althing is listening on http://{}", config.bind_addr);

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("HTTP server error")?;

    // Stop background jobs, then let the writer finish its queue. Every
    // `Writer` handle is gone at this point, so the writer actor stops.
    tracing::info!("HTTP server stopped; stopping background jobs");
    drop(shutdown_tx);
    if let Err(error) = cleanup.await {
        tracing::error!(%error, "session cleanup task failed");
    }
    writer_task.shutdown(Duration::from_secs(10)).await;
    tracing::info!("shutdown complete");
    Ok(())
}

/// Deletes expired sessions once an hour.
fn spawn_session_cleanup(db: Db, mut shutdown: watch::Receiver<()>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(60 * 60));
        loop {
            tokio::select! {
                _ = interval.tick() => match db.sessions().delete_expired().await {
                    Ok(0) => {}
                    Ok(count) => tracing::info!(count, "deleted expired sessions"),
                    Err(error) => tracing::warn!(%error, "session cleanup failed"),
                },
                _ = shutdown.changed() => break,
            }
        }
    })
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
