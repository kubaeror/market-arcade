//! VAULT730 API server binary.
//!
//! Subcommands: `serve` (default, also when no subcommand is given),
//! `migrate` and `reset`. Admin helpers are documented in `README.md` and
//! `docs/API.md`.

use std::path::PathBuf;

use anyhow::Context;
use clap::{Parser, Subcommand};
use tracing::{info, warn};
use tracing_subscriber::EnvFilter;

use server::admin::{ResetOptions, ensure_data_dir, migrate_database, reset_database};
use server::app::build_router;
use server::bootstrap::{ServerConfig, bootstrap};
use server::clock::spawn_background_tasks;

/// Default listen port when `PORT` is unset.
const DEFAULT_PORT: u16 = 8080;

/// VAULT730 API server and operator CLI.
#[derive(Debug, Parser)]
#[command(name = "vault730-server", version, about = "VAULT730 API server")]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Run the HTTP API server (default when no subcommand is given).
    Serve,
    /// Connect to PostgreSQL and apply pending SQL migrations.
    Migrate(MigrateArgs),
    /// Clear the stored world snapshot and initialize a fresh world.
    Reset(ResetArgs),
}

#[derive(Debug, Parser)]
struct MigrateArgs {
    /// PostgreSQL connection URL (defaults to `DATABASE_URL`).
    #[arg(long)]
    database_url: Option<String>,
}

#[derive(Debug, Parser)]
struct ResetArgs {
    /// Data directory containing catalog.json and content/ (defaults to `DATA_DIR` or data).
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// PostgreSQL connection URL (defaults to `DATABASE_URL`).
    #[arg(long)]
    database_url: Option<String>,
    /// Deterministic world seed (random when omitted).
    #[arg(long)]
    seed: Option<u64>,
    /// Optional demo profile name created in the fresh world.
    #[arg(long)]
    demo_profile: Option<String>,
    /// Difficulty for the optional demo profile: casual, standard or hardcore.
    #[arg(long, default_value = "standard")]
    difficulty: String,
    /// Confirmation token; must equal RESET.
    #[arg(long)]
    confirm: String,
}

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

fn env_data_dir() -> PathBuf {
    std::env::var("DATA_DIR")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map_or_else(|| PathBuf::from("data"), PathBuf::from)
}

fn env_test_helpers() -> bool {
    std::env::var("TEST_HELPERS").is_ok_and(|value| value.trim() == "1")
}

fn env_allow_memory_store() -> bool {
    std::env::var("ALLOW_MEMORY_STORE").is_ok_and(|value| value.trim() == "1")
}

/// Parses `TICK_PERSIST_INTERVAL_MS`; unset/empty uses the default cadence and
/// invalid or zero values fail startup rather than silently disabling
/// coalescing.
fn parse_tick_persist_interval_ms(raw: Option<&str>) -> anyhow::Result<Option<u64>> {
    let Some(raw) = raw.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    let parsed = raw
        .parse::<u64>()
        .context("TICK_PERSIST_INTERVAL_MS must be a positive integer (milliseconds)")?;
    if parsed == 0 {
        anyhow::bail!("TICK_PERSIST_INTERVAL_MS must be greater than 0");
    }
    Ok(Some(parsed))
}

async fn run_migrate(args: MigrateArgs) -> anyhow::Result<()> {
    let database_url = args
        .database_url
        .or_else(|| std::env::var("DATABASE_URL").ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .context("DATABASE_URL must be set (or pass --database-url)")?;
    migrate_database(&database_url).await?;
    println!("migrations applied");
    Ok(())
}

async fn run_reset(args: ResetArgs) -> anyhow::Result<()> {
    if args.confirm != "RESET" {
        anyhow::bail!("reset requires --confirm RESET");
    }
    let difficulty = domain::Difficulty::parse(&args.difficulty)?;
    let data_dir = args.data_dir.unwrap_or_else(env_data_dir);
    ensure_data_dir(&data_dir)?;
    let database_url = args
        .database_url
        .or_else(|| std::env::var("DATABASE_URL").ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .context(
            "DATABASE_URL must be set (or pass --database-url); CLI reset targets PostgreSQL",
        )?;
    let summary = reset_database(&ResetOptions {
        data_dir,
        database_url,
        seed: args.seed,
        demo_profile: args.demo_profile,
        difficulty,
    })
    .await?;
    println!(
        "world reset: seed {} revision {} world_time_ms {}{}",
        summary.seed,
        summary.revision,
        summary.world_time_ms,
        summary
            .demo_profile_id
            .as_ref()
            .map_or_else(String::new, |id| format!(" demo_profile {id}"))
    );
    Ok(())
}

/// Parses `PORT` with a warning when the value is present but unparseable.
fn parse_port(raw: Option<&str>) -> u16 {
    match raw.map(str::trim) {
        None | Some("") => DEFAULT_PORT,
        Some(value) => value.parse().unwrap_or_else(|_| {
            warn!(
                port = %value,
                default = DEFAULT_PORT,
                "invalid PORT value; falling back to default port"
            );
            DEFAULT_PORT
        }),
    }
}

async fn run_serve() -> anyhow::Result<()> {
    let port = parse_port(std::env::var("PORT").ok().as_deref());
    let addr: std::net::SocketAddr = format!("0.0.0.0:{port}")
        .parse()
        .context("invalid listen address")?;

    let data_dir = env_data_dir();
    let world_seed = std::env::var("WORLD_SEED")
        .ok()
        .map(|raw| raw.trim().to_string())
        .filter(|raw| !raw.is_empty())
        .map(|raw| raw.parse::<u64>().context("WORLD_SEED must be a u64"))
        .transpose()?;
    if env_test_helpers() {
        warn!("TEST_HELPERS=1: /api/test/* helper routes are enabled (never use in production)");
    }
    if env_allow_memory_store() {
        warn!("ALLOW_MEMORY_STORE=1: in-memory world store allowed for local development/E2E");
    }
    let tick_persist_raw = std::env::var("TICK_PERSIST_INTERVAL_MS").ok();
    let tick_persist_interval_ms = parse_tick_persist_interval_ms(tick_persist_raw.as_deref())?;
    let config = ServerConfig {
        data_dir,
        database_url: std::env::var("DATABASE_URL").ok(),
        operator_key: required_env("OPERATOR_KEY")?,
        session_secret: required_env("SESSION_SECRET")?,
        world_seed,
        version: env!("CARGO_PKG_VERSION"),
        test_helpers: env_test_helpers(),
        allow_memory_store: env_allow_memory_store(),
        database_connect_attempts: None,
        tick_persist_interval_ms,
    };

    let state = bootstrap(config)
        .await
        .context("failed to bootstrap server")?;
    let app = build_router(state.clone()).layer(
        tower_http::trace::TraceLayer::new_for_http().make_span_with(server::trace::request_span),
    );

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .with_context(|| format!("failed to bind {addr}"))?;
    // Spawn background workers only after the listener binds successfully so a
    // bind failure returns without leaving a detached persistence worker.
    let tasks = spawn_background_tasks(state.clone());
    info!(%addr, "VAULT730 api listening");

    let serve_result = axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await
        .context("http server failed");

    for task in tasks {
        task.abort();
    }
    // Drain any in-flight coalesced tick save before the final snapshot so
    // bookkeeping is current and no store write overlaps shutdown.
    state.shutdown_persistence().await;
    if let Err(err) = state.persist_world().await {
        warn!(?err, "final snapshot save failed");
    } else {
        info!("final world snapshot saved");
    }
    serve_result
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command.unwrap_or(Command::Serve) {
        Command::Serve => {
            init_tracing();
            run_serve().await
        }
        Command::Migrate(args) => run_migrate(args).await,
        Command::Reset(args) => run_reset(args).await,
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_PORT, parse_port, parse_tick_persist_interval_ms};

    #[test]
    fn tick_persist_interval_env_defaults_trims_and_rejects_invalid() {
        assert_eq!(parse_tick_persist_interval_ms(None).unwrap(), None);
        assert_eq!(parse_tick_persist_interval_ms(Some("  ")).unwrap(), None);
        assert_eq!(
            parse_tick_persist_interval_ms(Some(" 750 ")).unwrap(),
            Some(750)
        );
        for bad in ["0", "-5", "nope", "1.5"] {
            let err = parse_tick_persist_interval_ms(Some(bad)).unwrap_err();
            assert!(
                err.to_string().contains("TICK_PERSIST_INTERVAL_MS"),
                "{bad}: {err}"
            );
        }
    }

    #[test]
    fn port_defaults_and_warns_on_invalid_values() {
        assert_eq!(parse_port(None), DEFAULT_PORT);
        assert_eq!(parse_port(Some("  ")), DEFAULT_PORT);
        assert_eq!(parse_port(Some(" 9090 ")), 9090);
        assert_eq!(parse_port(Some("not-a-port")), DEFAULT_PORT);
        assert_eq!(parse_port(Some("70000")), DEFAULT_PORT);
    }
}
