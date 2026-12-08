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

    let state = AppState::new(
        db,
        ApiConfig {
            media_dir: config.media_dir(),
            secure_cookies: config.secure_cookies,
            search_dir: config.search_dir(),
            analytics_dir: config.analytics_dir(),
            trust_proxy: config.trust_proxy,
            rate_limits: althing_api::RateLimits::default(),
            allow_private_links: false,
        },
    )
    .context("failed to start: search index, analytics snapshot or HTTP client")?;
    let maintenance = spawn_maintenance(state.clone(), shutdown_rx.clone());
    let dispatcher = tokio::spawn(althing_api::dispatcher::run(
        state.clone(),
        shutdown_rx.clone(),
    ));
    let indexer = tokio::spawn(althing_api::discovery::run_indexer(
        state.clone(),
        shutdown_rx.clone(),
    ));
    let analytics = tokio::spawn(althing_api::discovery::run_analytics(
        state.clone(),
        shutdown_rx.clone(),
    ));
    let links = tokio::spawn(althing_api::links::run(state.clone(), shutdown_rx));
    let app = althing_api::app(state, config.web_dir.as_deref());

    let listener = tokio::net::TcpListener::bind(config.bind_addr)
        .await
        .with_context(|| format!("failed to bind {}", config.bind_addr))?;
    tracing::info!("Althing is listening on http://{}", config.bind_addr);

    // The peer address feeds per-address rate limits.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .context("HTTP server error")?;

    // Stop background jobs, then let the writer finish its queue. Every
    // `Writer` handle is gone at this point, so the writer actor stops.
    tracing::info!("HTTP server stopped; stopping background jobs");
    drop(shutdown_tx);
    for (name, task) in [
        ("maintenance", maintenance),
        ("outbox dispatcher", dispatcher),
        ("search indexer", indexer),
        ("analytics", analytics),
        ("link previews", links),
    ] {
        if let Err(error) = task.await {
            tracing::error!(%error, "{name} task failed");
        }
    }
    writer_task.shutdown(Duration::from_secs(10)).await;
    tracing::info!("shutdown complete");
    Ok(())
}

/// Runs housekeeping once an hour (see [`althing_api::run_maintenance`])
/// and story expiry once a minute.
fn spawn_maintenance(state: AppState, mut shutdown: watch::Receiver<()>) -> JoinHandle<()> {
    tokio::spawn(async move {
        let mut hourly = tokio::time::interval(Duration::from_secs(60 * 60));
        let mut minutely = tokio::time::interval(Duration::from_secs(60));
        loop {
            tokio::select! {
                _ = hourly.tick() => althing_api::run_maintenance(&state).await,
                _ = minutely.tick() => althing_api::expire_stories(&state, althing_domain::time::now_ms()).await,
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
