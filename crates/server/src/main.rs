//! VAULT730 API server binary.

use std::path::PathBuf;

use anyhow::Context;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use server::app::build_router;
use server::bootstrap::{ServerConfig, bootstrap};
use server::clock::spawn_background_tasks;

/// Default listen port when `PORT` is unset.
const DEFAULT_PORT: u16 = 8080;

/// Installs the tracing subscriber with `RUST_LOG`/env-filter configuration.
fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .init();
}

/// Waits for SIGINT or SIGTERM so in-flight requests can drain.
async fn shutdown_signal() {
    let ctrl_c = async {
        if let Err(err) = tokio::signal::ctrl_c().await {
            warn!(%err, "failed to install Ctrl+C handler");
        }
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(err) => {
                warn!(%err, "failed to install SIGTERM handler");
                std::future::pending::<()>().await;
            }
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    info!("shutdown signal received, draining connections");
}

fn required_env(name: &str) -> anyhow::Result<String> {
    std::env::var(name)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .with_context(|| format!("{name} must be set and non-empty"))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|raw| raw.parse().ok())
        .unwrap_or(DEFAULT_PORT);
    let addr: std::net::SocketAddr = format!("0.0.0.0:{port}")
        .parse()
        .context("invalid listen address")?;

    let data_dir = std::env::var("DATA_DIR")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map_or_else(|| PathBuf::from("data"), PathBuf::from);
    let world_seed = std::env::var("WORLD_SEED")
        .ok()
        .map(|raw| raw.trim().to_string())
        .filter(|raw| !raw.is_empty())
        .map(|raw| raw.parse::<u64>().context("WORLD_SEED must be a u64"))
        .transpose()?;
    let config = ServerConfig {
        data_dir,
        database_url: std::env::var("DATABASE_URL").ok(),
        operator_key: required_env("OPERATOR_KEY")?,
        session_secret: required_env("SESSION_SECRET")?,
        world_seed,
        version: env!("CARGO_PKG_VERSION"),
    };

    let state = bootstrap(config)
        .await
        .context("failed to bootstrap server")?;
    let tasks = spawn_background_tasks(state.clone());
    let app = build_router(state.clone()).layer(tower_http::trace::TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed to bind {addr}"))?;
    info!(%addr, "VAULT730 api listening");

    let serve_result = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("http server failed");

    for task in tasks {
        task.abort();
    }
    if let Err(err) = state.persist_world().await {
        warn!(?err, "final snapshot save failed");
    } else {
        info!("final world snapshot saved");
    }
    serve_result
}
