//! CLI for the VAULT730 catalog importer and validator.
//!
//! Network access is confined to `import-catalog` during development. Runtime
//! servers read `data/catalog.json` and `data/images/` only.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use importer::fetch::DEFAULT_SOURCE_BASE_URL;
use importer::import::{ImportOptions, run_import};
use importer::validate::validate_data_dir;

/// CLI entry point for VAULT730 data tooling.
#[derive(Debug, Parser)]
#[command(
    name = "vault730-importer",
    version,
    about = "VAULT730 catalog importer and validator (ByMykel/CSGO-API source data, cached images, heuristic seed prices)",
    arg_required_else_help = true
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Download source datasets, build data/catalog.json, cache images and write docs/CATALOG.md
    ImportCatalog(ImportCatalogArgs),
    /// Validate data/catalog.json and data/images against all catalog invariants
    Validate(ValidateArgs),
}

#[derive(Debug, Args)]
struct ImportCatalogArgs {
    /// Data directory receiving catalog.json and images/
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,
    /// Documentation directory receiving CATALOG.md
    #[arg(long, default_value = "docs")]
    docs_dir: PathBuf,
    /// Read the seven source JSON files from this local directory (no network)
    #[arg(long)]
    source_dir: Option<PathBuf>,
    /// English ByMykel/CSGO-API dataset base URL
    #[arg(long, default_value = DEFAULT_SOURCE_BASE_URL)]
    source_base_url: String,
    /// Transient cache directory for downloaded source files (default: <data-dir>/.cache)
    #[arg(long)]
    cache_dir: Option<PathBuf>,
    /// Re-download source files and images even if cached
    #[arg(long)]
    refresh: bool,
    /// Do not use the network (uses cached source / existing images)
    #[arg(long)]
    offline: bool,
    /// RFC 3339 timestamp to embed (defaults to current UTC time)
    #[arg(long)]
    generated_at: Option<String>,
}

#[derive(Debug, Args)]
struct ValidateArgs {
    /// Data directory containing catalog.json and images/
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,
}

fn main() {
    let cli = Cli::parse();
    if let Err(err) = run(cli) {
        eprintln!("error: {err:#}");
        std::process::exit(1);
    }
}

fn run(cli: Cli) -> anyhow::Result<()> {
    match cli.command {
        Command::ImportCatalog(args) => {
            let cache_dir = args
                .cache_dir
                .unwrap_or_else(|| args.data_dir.join(".cache"));
            let options = ImportOptions {
                data_dir: args.data_dir,
                docs_dir: args.docs_dir,
                source_dir: args.source_dir,
                source_base_url: args.source_base_url,
                cache_dir,
                refresh: args.refresh,
                offline: args.offline,
                generated_at: args.generated_at,
            };
            let summary = run_import(&options)?;
            println!(
                "imported catalog: {} base items, {} SKUs, {} containers ({} keyless, {} key-required cases)",
                summary.validation.base_items,
                summary.validation.skus,
                summary.validation.containers,
                summary.validation.keyless_containers,
                summary.validation.key_required_cases
            );
            println!(
                "images: {} downloaded, {} existing, {} failed, {} using placeholder",
                summary.images.downloaded,
                summary.images.existing,
                summary.images.failed,
                summary.images.placeholder_used
            );
            println!("generated_at: {}", summary.generated_at);
            Ok(())
        }
        Command::Validate(args) => {
            let summary = validate_data_dir(&args.data_dir)?;
            println!(
                "catalog valid: {} base items, {} SKUs, {} containers, {} image files referenced",
                summary.base_items, summary.skus, summary.containers, summary.images_referenced
            );
            println!(
                "containers: {} keyless, {} key-required cases",
                summary.keyless_containers, summary.key_required_cases
            );
            println!("categories:");
            for (category, count) in &summary.category_counts {
                println!("  {category}: {count}");
            }
            println!("sku kinds:");
            for (kind, count) in &summary.sku_kinds {
                println!("  {kind}: {count}");
            }
            println!("container kinds:");
            for (kind, count) in &summary.container_kinds {
                println!("  {kind}: {count}");
            }
            Ok(())
        }
    }
}
