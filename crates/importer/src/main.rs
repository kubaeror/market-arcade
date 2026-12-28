//! CLI for the VAULT730 catalog importer and validator.
//!
//! Network access is confined to `import-catalog` during development. Runtime
//! servers read `data/catalog.json` and `data/images/` only.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

use importer::fetch::DEFAULT_SOURCE_BASE_URL;
use importer::games::GamesValidationSummary;
use importer::import::{ImportOptions, run_import};
use importer::pricebook::{PriceBookImportOptions, import_pricebook};
use importer::validate::{
    PriceBookValidationSummary, validate_data_dir, validate_pricebook_dir, validate_pricebook_file,
};

/// CLI entry point for VAULT730 data tooling.
#[derive(Debug, Parser)]
#[command(
    name = "vault730-importer",
    version,
    about = "VAULT730 catalog and content importer (ByMykel/CSGO-API source data, cached images, heuristic seed prices, content data pack)",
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
    /// Run the offline deterministic catalog audit and drift report
    AuditCatalog(AuditCatalogArgs),
    /// Generate the deterministic content data pack into data/content/
    GenContent(GenContentArgs),
    /// Validate data/catalog.json and data/content/*.json against all content invariants
    ValidateContent(ValidateContentArgs),
    /// Import the offline Skinport `PriceBook` snapshot into data/pricebook.json
    ImportPricebook(ImportPricebookArgs),
    /// Validate data/pricebook.json against all `PriceBook` invariants
    ValidatePricebook(ValidatePricebookArgs),
    /// Generate data/games.json and docs/GAMES.md from the committed blueprint
    GenGames(GenGamesArgs),
    /// Validate data/games.json against catalog, pricebook, content and economic rules
    ValidateGames(ValidateGamesArgs),
    /// Run the headless balance harness (scripted profiles + bots, metrics)
    Harness(HarnessArgs),
    /// Run config-gated offline deterministic scenarios and optional telemetry export
    Scenario(ScenarioArgs),
}

#[derive(Debug, Args)]
struct ImportCatalogArgs {
    /// Data directory receiving catalog.json and images/
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,
    /// Documentation directory receiving CATALOG.md (defaults to `docs`, or `<data-dir>/docs` in `--full` mode)
    #[arg(long)]
    docs_dir: Option<PathBuf>,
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
    /// Emit every source row (full catalog) instead of the curated selection
    #[arg(long)]
    full: bool,
}

#[derive(Debug, Args)]
struct ValidateArgs {
    /// Data directory containing catalog.json and images/
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,
}

#[derive(Debug, Args)]
struct AuditCatalogArgs {
    /// Data directory containing catalog.json
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,
    /// Emit the deterministic audit report as pretty JSON
    #[arg(long)]
    json: bool,
}

#[derive(Debug, Args)]
struct GenContentArgs {
    /// Data directory containing catalog.json (used to cross-check references)
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,
    /// Content directory receiving the seven JSON files (default: <data-dir>/content)
    #[arg(long)]
    content_dir: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct ValidateContentArgs {
    /// Data directory containing catalog.json, images/ and content/
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,
}

#[derive(Debug, Args)]
struct ImportPricebookArgs {
    /// Data directory used for default output and the `.cache/skinport` cache
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,
    /// Output path (defaults to <data-dir>/pricebook.json)
    #[arg(long)]
    output: Option<PathBuf>,
    /// Read `items.json` and `sales_history.json` from this local directory (no network)
    #[arg(long)]
    source_dir: Option<PathBuf>,
    /// Re-download both endpoints even when a fresh cache entry exists
    #[arg(long)]
    refresh: bool,
    /// Currency to request (only USD is supported)
    #[arg(long, default_value = "USD")]
    currency: String,
    /// Explicit RFC 3339 UTC fetch timestamp for reproducible output (defaults to now)
    #[arg(long)]
    fetched_at: Option<String>,
}

#[derive(Debug, Args)]
struct ValidatePricebookArgs {
    /// Data directory containing pricebook.json (unless --input is given)
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,
    /// Explicit pricebook JSON path
    #[arg(long)]
    input: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct GenGamesArgs {
    /// Data directory containing catalog.json, pricebook.json and content/, receiving games.json
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,
    /// Explicit blueprint JSON path (defaults to the embedded pinned blueprint)
    #[arg(long)]
    blueprint: Option<PathBuf>,
    /// Documentation directory receiving GAMES.md (default: docs)
    #[arg(long)]
    docs_dir: Option<PathBuf>,
}

#[derive(Debug, Args)]
struct ValidateGamesArgs {
    /// Data directory containing catalog.json, pricebook.json, content/ and games.json
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,
    /// Explicit games JSON path (defaults to <data-dir>/games.json)
    #[arg(long)]
    input: Option<PathBuf>,
}

#[derive(Debug, Args)]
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

#[derive(Debug, Args)]
struct ScenarioArgs {
    /// Data directory containing catalog.json and content/
    #[arg(long, default_value = "data")]
    data_dir: PathBuf,
    /// Strict scenario batch JSON file ({"scenarios":[...]})
    #[arg(long)]
    input: PathBuf,
    /// Emit capped/redacted aggregate telemetry export instead of metrics only
    #[arg(long)]
    telemetry: bool,
    /// Pretty-print JSON output
    #[arg(long)]
    pretty: bool,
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
        Command::ImportCatalog(args) => run_import_command(args),
        Command::Validate(args) => run_validate_command(&args),
        Command::AuditCatalog(args) => run_audit_catalog_command(&args),
        Command::GenContent(args) => run_gen_content_command(&args),
        Command::ValidateContent(args) => run_validate_content_command(&args),
        Command::ImportPricebook(args) => run_import_pricebook_command(&args),
        Command::ValidatePricebook(args) => run_validate_pricebook_command(&args),
        Command::GenGames(args) => run_gen_games_command(&args),
        Command::ValidateGames(args) => run_validate_games_command(&args),
        Command::Harness(args) => run_harness_command(&args),
        Command::Scenario(args) => run_scenario_command(&args),
    }
}

fn run_scenario_command(args: &ScenarioArgs) -> anyhow::Result<()> {
    let output = importer::scenario::run_scenario_cli(&importer::scenario::ScenarioCliOptions {
        data_dir: args.data_dir.clone(),
        input: args.input.clone(),
        telemetry: args.telemetry,
        pretty: args.pretty,
    })?;
    println!("{output}");
    Ok(())
}

fn print_pricebook_summary(label: &str, summary: &PriceBookValidationSummary) {
    println!(
        "{label}: {} entries ({} live, {} suggested-only, {} unavailable, {} illiquid), history: {} entries, fetched_at: {}, snapshot_sha256: {}",
        summary.total_entries,
        summary.live_listing,
        summary.suggested_only,
        summary.unavailable,
        summary.illiquid_entries,
        summary.with_history,
        summary.fetched_at,
        summary.snapshot_sha256
    );
}

fn run_import_pricebook_command(args: &ImportPricebookArgs) -> anyhow::Result<()> {
    let output = args
        .output
        .clone()
        .unwrap_or_else(|| args.data_dir.join("pricebook.json"));
    let summary = import_pricebook(&PriceBookImportOptions {
        data_dir: args.data_dir.clone(),
        output: output.clone(),
        source_dir: args.source_dir.clone(),
        refresh: args.refresh,
        currency: args.currency.clone(),
        fetched_at: args.fetched_at.clone(),
    })?;
    print_pricebook_summary("pricebook imported", &summary.validation);
    println!("output: {}", summary.output.display());
    Ok(())
}

fn run_validate_pricebook_command(args: &ValidatePricebookArgs) -> anyhow::Result<()> {
    let summary = match &args.input {
        Some(path) => validate_pricebook_file(path)?,
        None => validate_pricebook_dir(&args.data_dir)?,
    };
    print_pricebook_summary("pricebook valid", &summary);
    Ok(())
}

fn print_games_summary(label: &str, summary: &GamesValidationSummary) {
    println!(
        "{label}: {} cases ({} percentage-based), {} seasons, {} game titles, {} pass tiers, {} missions, {} achievements, {} distinct SKUs",
        summary.cases,
        summary.percentage_bases,
        summary.seasons,
        summary.game_titles,
        summary.pass_tiers,
        summary.missions,
        summary.achievements,
        summary.distinct_skus
    );
    println!(
        "price range: {}..={} cents; RTP range: {}..={} bps",
        summary.min_price_cents, summary.max_price_cents, summary.min_rtp_bps, summary.max_rtp_bps
    );
    println!("families: {}", format_games_counts(&summary.families));
    println!("rarities: {}", format_games_counts(&summary.rarities));
    println!("pool types: {}", format_games_counts(&summary.pool_types));
}

fn format_games_counts(counts: &std::collections::BTreeMap<String, usize>) -> String {
    counts
        .iter()
        .map(|(key, count)| format!("{key}: {count}"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn run_gen_games_command(args: &GenGamesArgs) -> anyhow::Result<()> {
    let docs_dir = args
        .docs_dir
        .clone()
        .unwrap_or_else(|| PathBuf::from("docs"));
    let summary =
        importer::games::write_games_outputs(&args.data_dir, &docs_dir, args.blueprint.as_deref())?;
    print_games_summary("games generated", &summary);
    println!("output: {}", args.data_dir.join("games.json").display());
    println!("docs: {}", docs_dir.join("GAMES.md").display());
    Ok(())
}

fn run_validate_games_command(args: &ValidateGamesArgs) -> anyhow::Result<()> {
    let summary = match &args.input {
        Some(path) => importer::games::validate_games_file(&args.data_dir, path)?,
        None => importer::games::validate_games_dir(&args.data_dir)?,
    };
    print_games_summary("games valid", &summary);
    Ok(())
}

fn run_harness_command(args: &HarnessArgs) -> anyhow::Result<()> {
    let population = match args.population.as_str() {
        "committed" => importer::harness::HarnessPopulation::Committed,
        "1k" => importer::harness::HarnessPopulation::Default1k,
        "2k" => importer::harness::HarnessPopulation::Stress2k,
        other => anyhow::bail!("unsupported --population `{other}` (expected committed, 1k or 2k)"),
    };
    importer::harness::run_harness(&importer::harness::HarnessOptions {
        data_dir: args.data_dir.clone(),
        long: args.long,
        days: args.days,
        json: args.json,
        population,
    })?;
    Ok(())
}

fn run_import_command(args: ImportCatalogArgs) -> anyhow::Result<()> {
    let cache_dir = args
        .cache_dir
        .unwrap_or_else(|| args.data_dir.join(".cache"));
    let docs_dir = args.docs_dir.unwrap_or_else(|| {
        if args.full {
            args.data_dir.join("docs")
        } else {
            PathBuf::from("docs")
        }
    });
    let options = ImportOptions {
        data_dir: args.data_dir,
        docs_dir,
        source_dir: args.source_dir,
        source_base_url: args.source_base_url,
        cache_dir,
        refresh: args.refresh,
        offline: args.offline,
        generated_at: args.generated_at,
        full: args.full,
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

fn run_validate_command(args: &ValidateArgs) -> anyhow::Result<()> {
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
    let pricebook_path = args.data_dir.join("pricebook.json");
    if pricebook_path.is_file() {
        let summary = validate_pricebook_file(&pricebook_path)?;
        print_pricebook_summary("pricebook valid", &summary);
    }
    Ok(())
}

fn print_catalog_audit(report: &importer::audit::CatalogAudit) {
    let state = if report.is_clean() {
        "clean".to_owned()
    } else {
        format!("{} issue(s)", report.issues.len())
    };
    println!("catalog audit: {state}");
    println!(
        "base items: {} (tradable {}, non-tradable {})",
        report.summary.base_items,
        report.summary.tradable_base_items,
        report.summary.non_tradable_base_items
    );
    println!(
        "skus: {}; categories: {}",
        report.summary.skus, report.summary.categories
    );
    println!(
        "containers: {} total ({} openable, {} missing odds, {} key-required, {} keyless)",
        report.containers.total,
        report.containers.openable,
        report.containers.missing_odds,
        report.containers.key_required,
        report.containers.keyless
    );
    println!(
        "missing summary: {} name(s), {} image(s), {} odds",
        report.summary.missing_names, report.summary.missing_images, report.summary.missing_odds
    );
    println!("excluded ids: {}", report.excluded_ids.len());
    let kinds = report
        .containers
        .by_kind
        .iter()
        .map(|(kind, count)| format!("{kind}: {count}"))
        .collect::<Vec<_>>()
        .join(", ");
    println!("container kinds: {kinds}");
    println!("categories:");
    for (id, category) in &report.categories {
        println!(
            "  {id} ({}) base={} tradable={} non-tradable={} skus={} containers={}",
            category.name,
            category.base_items,
            category.tradable_base_items,
            category.non_tradable_base_items,
            category.skus,
            category.containers
        );
    }
    println!("non-tradable categories:");
    for (category, entry) in &report.non_tradable.categories {
        println!(
            "  {category}: base={} non-tradable={} skus={} policy={}",
            entry.base_items,
            entry.non_tradable_base_items,
            entry.skus,
            entry.policy.as_deref().unwrap_or("UNDOCUMENTED")
        );
    }
    println!("issues: {}", report.issues.len());
    for issue in &report.issues {
        println!("  {issue}");
    }
}

fn run_audit_catalog_command(args: &AuditCatalogArgs) -> anyhow::Result<()> {
    let report = importer::audit::audit_data_dir(&args.data_dir)?;
    if args.json {
        println!("{}", report.to_json_pretty()?);
    } else {
        print_catalog_audit(&report);
    }
    if !report.is_clean() {
        anyhow::bail!("catalog audit found {} issue(s)", report.issues.len());
    }
    Ok(())
}

fn run_gen_content_command(args: &GenContentArgs) -> anyhow::Result<()> {
    let content_dir = args
        .content_dir
        .clone()
        .unwrap_or_else(|| args.data_dir.join("content"));
    importer::content::generate::generate_content(&args.data_dir, &content_dir)?;
    println!(
        "content generated: {} files written to {}",
        importer::content::generate::CONTENT_FILES.len(),
        content_dir.display()
    );
    Ok(())
}

fn run_validate_content_command(args: &ValidateContentArgs) -> anyhow::Result<()> {
    let summary = importer::content::validate::validate_content_dir(&args.data_dir)?;
    let counts = &summary.quests;
    println!(
        "content valid: {} quest definitions (campaign {}, contact {}, weekly {}, daily {}, job {}, armory {}, legacy {})",
        counts.total,
        counts.campaign,
        counts.contact,
        counts.weekly,
        counts.daily,
        counts.job,
        counts.armory,
        counts.legacy
    );
    println!(
        "campaign quests with branching choices: {} (minimum {})",
        summary.campaign_quests_with_choices,
        importer::content::validate::MIN_CAMPAIGN_CHOICES
    );
    println!(
        "contacts: {} ({} perks), paths: {}",
        summary.contacts, summary.perks, summary.paths
    );
    println!(
        "events: {} world, {} flash, {} macro, {} promo campaigns, {} boom/bust templates; news: {} channels, {} wire + {} headline templates, {} rumors, {} titles, {} prediction templates, {} rival challenges",
        summary.world_events,
        summary.flash_events,
        summary.macro_events,
        summary.promo_campaigns,
        summary.boom_events,
        summary.news_channels,
        summary.wire_templates,
        summary.headline_templates,
        summary.rumors,
        summary.titles,
        summary.prediction_templates,
        summary.rival_challenges
    );
    println!(
        "office: {} themes, {} items (slots 12 display / 4 wall / 4 desk-floor)",
        summary.office_themes, summary.office_items
    );
    let firm_total: usize = summary.firms.values().sum();
    println!(
        "firms: {firm_total} named ({} analysts, {} league divisions, {} authors, {} external flows)",
        summary.analysts,
        summary.league_divisions,
        summary.newsroom_authors,
        summary.external_flows
    );
    println!("firms by archetype:");
    for (archetype, count) in &summary.firms {
        println!("  {archetype}: {count}");
    }
    Ok(())
}
