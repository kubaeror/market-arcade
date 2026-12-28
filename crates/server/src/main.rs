//! VAULT730 API server binary.
//!
//! Subcommands: `serve` (default, also when no subcommand is given),
//! `migrate` and `reset`. Admin helpers are documented in `README.md` and
//! `docs/API.md`.

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::Context;
use clap::{Parser, Subcommand};
use tracing::{info, warn};

use server::admin::{
    ResetOptions, TraceOptions, ensure_data_dir, migrate_database, reset_database, run_trace_cli,
};
use server::app::build_router;
use server::bootstrap::{ServerConfig, bootstrap};
use server::clock::spawn_background_tasks;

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
    /// Replay an offline event/command log file and print a debug trace.
    Trace(TraceArgs),
}

#[derive(Debug, Parser)]
struct TraceArgs {
    /// Serialized `ReplayLog` JSON file.
    #[arg(long)]
    log: PathBuf,
    /// Data directory containing catalog.json (resolves catalog display names).
    #[arg(long)]
    data_dir: Option<PathBuf>,
    /// Exact revision to reconstruct.
    #[arg(long)]
    revision: Option<u64>,
    /// Tick to reconstruct (last retained entry at or before the tick).
    #[arg(long)]
    tick: Option<u64>,
    /// Emit JSON instead of human-readable text.
    #[arg(long)]
    json: bool,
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

fn env_data_dir() -> PathBuf {
    std::env::var("DATA_DIR")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map_or_else(|| PathBuf::from("data"), PathBuf::from)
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

async fn run_serve() -> anyhow::Result<()> {
    let serve_env = server::config::from_process_env().context("invalid server configuration")?;
    for warning in &serve_env.warnings {
        warn!(warning = %warning, "configuration warning");
    }
    if serve_env.test_helpers {
        warn!("TEST_HELPERS=1: /api/test/* helper routes are enabled (never use in production)");
    }
    if serve_env.allow_memory_store {
        warn!("ALLOW_MEMORY_STORE=1: in-memory world store allowed for local development/E2E");
    }
    let addr: SocketAddr = (std::net::Ipv4Addr::UNSPECIFIED, serve_env.port).into();
    let config = ServerConfig {
        data_dir: serve_env.data_dir,
        database_url: serve_env.database_url,
        operator_key: serve_env.operator_key,
        session_secret: serve_env.session_secret,
        world_seed: serve_env.world_seed,
        version: env!("CARGO_PKG_VERSION"),
        test_helpers: serve_env.test_helpers,
        startup_catchup_max_ticks: serve_env.startup_catchup_max_ticks,
        allow_memory_store: serve_env.allow_memory_store,
        database_connect_attempts: None,
        tick_persist_interval_ms: serve_env.tick_persist_interval_ms,
        hardening: serve_env.hardening,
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

    let serve_result = server::app::serve_with_connect_info(listener, app, shutdown_signal())
        .await
        .context("http server failed");

    match state.finalize_shutdown(tasks).await {
        Ok(_) => info!("final world snapshot saved and writer lock released"),
        Err(err) => warn!(?err, "final snapshot save failed"),
    }
    serve_result
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let cli = Cli::parse();
    match cli.command.unwrap_or(Command::Serve) {
        Command::Serve => {
            server::trace::init_tracing();
            run_serve().await
        }
        Command::Migrate(args) => run_migrate(args).await,
        Command::Reset(args) => run_reset(args).await,
        Command::Trace(args) => {
            let output = run_trace_cli(&TraceOptions {
                log_path: args.log,
                data_dir: args.data_dir,
                revision: args.revision,
                tick: args.tick,
                json: args.json,
            })?;
            print!("{output}");
            if !output.ends_with('\n') {
                println!();
            }
            Ok(())
        }
    }
}
