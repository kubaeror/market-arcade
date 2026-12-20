//! VAULT730 catalog and content importer.
//!
//! Later tasks add `import-catalog` and `validate` subcommands here (Task 2)
//! plus content validation (Task 3). For now the binary only serves help.

use clap::Parser;

/// CLI entry point for VAULT730 data tooling.
#[derive(Debug, Parser)]
#[command(
    name = "vault730-importer",
    version,
    about = "VAULT730 catalog and content importer (downloads CSGO-API data, builds catalog.json, caches images, validates data/)",
    long_about = None,
    arg_required_else_help = true
)]
struct Cli {}

fn main() {
    // Placeholder binary: clap serves `--help`/`--version`, and
    // `arg_required_else_help` prints help on a bare run. Real subcommands
    // (`import-catalog`, `validate`, …) arrive in Task 2.
    Cli::parse();
}
