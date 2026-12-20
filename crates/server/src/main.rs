//! VAULT730 API server binary.

use anyhow::Context;
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use server::app::{AppState, build_router};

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
        tokio::signal::ctrl_c()
            .await
            .expect("failed to install Ctrl+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
            .expect("failed to install SIGTERM handler")
            .recv()
            .await;
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        () = ctrl_c => {},
        () = terminate => {},
    }
    info!("shutdown signal received, draining connections");
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();

    let port: u16 = std::env::var("PORT")
        .ok()
        .and_then(|raw| raw.parse().ok())
        .unwrap_or(DEFAULT_PORT);
    let addr: std::net::SocketAddr = format!("0.0.0.0:{port}").parse().expect("valid address");

    let db = match std::env::var("DATABASE_URL") {
        Ok(url) if !url.trim().is_empty() => match persistence::db::connect(&url).await {
            Ok(pool) => {
                info!(database = %url, "connected to PostgreSQL");
                Some(pool)
            }
            Err(err) => {
                warn!(%err, database = %url, "database unavailable at startup; /api/health will report `unavailable`");
                None
            }
        },
        _ => {
            info!("DATABASE_URL not set; starting without a database");
            None
        }
    };

    let state = AppState {
        db,
        version: env!("CARGO_PKG_VERSION"),
    };
    let app = build_router(state).layer(tower_http::trace::TraceLayer::new_for_http());

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed to bind {addr}"))?;
    info!(%addr, "VAULT730 api listening");

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("http server failed")
}
