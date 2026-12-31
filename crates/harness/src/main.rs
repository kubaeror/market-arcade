//! CLI for the VAULT730 headless balance/invariant harness.

use std::path::PathBuf;

use clap::Parser;

/// CLI entry point for the VAULT730 headless balance harness.
#[derive(Debug, Parser)]
#[command(
    name = "vault730-harness",
    version,
    about = "VAULT730 headless balance/invariant harness (scripted profiles + bots, metrics, invariants)",
    arg_required_else_help = true
)]
struct HarnessArgs {
    /// Data directory containing catalog.json and content/
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,
    /// Run the long two-week scenario instead of the short CI one-day scenario
    #[arg(long)]
    long: bool,
    /// Explicit simulated game-day override
    #[arg(long)]
    days: Option<u32>,
    /// Emit machine-readable JSON report instead of the human metric table
    #[arg(long)]
    json: bool,
    /// Population override for scale runs: committed (default), 1k or 2k
    #[arg(long, default_value = "committed")]
    population: String,
}

fn main() {
    let args = HarnessArgs::parse();
    if let Err(err) = run_harness_command(&args) {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run_harness_command(args: &HarnessArgs) -> anyhow::Result<()> {
    let population = match args.population.as_str() {
        "committed" => harness::HarnessPopulation::Committed,
        "1k" => harness::HarnessPopulation::Default1k,
        "2k" => harness::HarnessPopulation::Stress2k,
        other => anyhow::bail!("unsupported --population `{other}` (expected committed, 1k or 2k)"),
    };
    harness::run_harness(&harness::HarnessOptions {
        data_dir: args.data_dir.clone(),
        long: args.long,
        days: args.days,
        json: args.json,
        population,
    })?;
    Ok(())
}
