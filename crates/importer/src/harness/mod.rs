//! Headless balance harness: runs scripted profiles + bots across all
//! difficulties without HTTP, prints calibration metrics and asserts economy
//! invariants. Short mode is CI-bounded; `--long` simulates two weeks per
//! difficulty. Results are reported in `docs/BALANCE.md`.

mod agent;
mod boom;
pub mod invariants;
mod stress;

pub use boom::{BoomMetrics, PromoLoopMetrics, run_boom_scenario, run_promo_loop_scenario};
pub use invariants::{
    HARNESS_INVARIANT_SAMPLE_LIMIT, HarnessDeepMetrics, HarnessInvariantCheckStatus,
    HarnessInvariantMetrics, assert_harness_invariants, check_harness_invariants,
    check_harness_invariants_full,
};

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Instant;

use anyhow::{Context, bail};
use domain::catalog::Catalog;
use domain::content::{CONTENT_FILES, ContentBundle};
use domain::enums::Difficulty;
use serde::Serialize;

/// Default seed used for every harness scenario.
pub const HARNESS_SEED: u64 = 730;
/// Short CI run length in game days.
pub const SHORT_DAYS: u32 = 1;
/// `--long` run length in game days (two full weeks).
pub const LONG_DAYS: u32 = 14;

/// Harness CLI options.
#[derive(Debug, Clone)]
pub struct HarnessOptions {
    /// Repository `data/` directory.
    pub data_dir: std::path::PathBuf,
    /// Run the long two-week scenario instead of the short CI scenario.
    pub long: bool,
    /// Optional explicit day override.
    pub days: Option<u32>,
    /// Emit machine-readable JSON instead of the human metric table.
    pub json: bool,
    /// Population override for scale/soak runs (none = committed config).
    pub population: HarnessPopulation,
}

/// Harness population override for scale/soak runs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum HarnessPopulation {
    /// Use the committed config unchanged (legacy bots until release switch).
    #[default]
    Committed,
    /// Force the canonical 1,000-agent default population.
    Default1k,
    /// Force the 2,000-agent stress population (`stress_multiplier_bps`).
    Stress2k,
}

/// Agent-simulation metrics for one difficulty.
#[derive(Debug, Clone, Serialize)]
pub struct AgentMetrics {
    /// Difficulty key.
    pub difficulty: String,
    /// Scenario seed.
    pub seed: u64,
    /// Simulated game days.
    pub days: u32,
    /// Ticks processed.
    pub ticks: u64,
    /// Wall-clock duration of the simulation.
    pub sim_ms: u128,
    /// Projected 7-day offline catch-up time based on throughput.
    pub catchup_7d_estimated_ms: u128,
    /// Tick count to first positive realized profit for the scripted profile.
    pub time_to_first_profit_ticks: Option<u64>,
    /// Lifetime realized P&L.
    pub realized_profit_cents: i64,
    /// Net worth at end.
    pub net_worth_cents: i64,
    /// Quiet deals recorded in the private ledger.
    pub quiet_deals: usize,
    /// Leaked Quiet deals.
    pub quiet_leaks: usize,
    /// Quiet notional (received value).
    pub quiet_volume_cents: i64,
    /// Quiet notional share of quiet + public tape volume in bps.
    pub quiet_share_bps: i64,
    /// Armory passes bought (all actors).
    pub armory_passes_bought: u64,
    /// Armory offers redeemed (all actors).
    pub armory_redemptions: u64,
    /// Average FVM change of the current rotation's offer SKUs.
    pub armory_theme_fvm_change_bps: i64,
    /// Lots created by scripted/other actors.
    pub lots_created: usize,
    /// Lots settled.
    pub lots_settled: usize,
    /// Lot clearing rate in bps.
    pub lot_clearing_bps: i64,
    /// Prediction market notional traded.
    pub prediction_volume_cents: i64,
    /// Prediction markets resolved during the run.
    pub prediction_resolved: u64,
    /// Prediction tape entries retained.
    pub prediction_trades: usize,
    /// Peak credit utilization in bps.
    pub credit_utilization_peak_bps: i64,
    /// End credit utilization in bps.
    pub credit_utilization_end_bps: i64,
    /// Peak outstanding credit principal/interest in cents.
    pub credit_outstanding_peak_cents: i64,
    /// Liquidations recorded.
    pub credit_liquidations: u64,
    /// Open loans at end.
    pub credit_open_loans: usize,
    /// Whether the scripted profile fully repaid its loan during the run.
    pub credit_repaid: bool,
    /// Explicit external inflow injected as the harness collateral fixture.
    pub injected_external_inflow_cents: i64,
    /// Active bots at end.
    pub bot_active: usize,
    /// Cumulative bot bankruptcies.
    pub bot_bankruptcies: u64,
    /// Cumulative bot actions.
    pub bot_actions: u64,
    /// Share of sampled hot SKUs with two-sided quotes in bps.
    pub bot_coverage_bps: i64,
    /// Number of transitions into Vault `FULL`.
    pub vault_full_episodes: u64,
    /// Samples of non-OPEN SKU intake states.
    pub vault_non_open_samples: u64,
    /// League table row count in the profile division.
    pub league_rows: usize,
    /// Score range across league rows in cents.
    pub league_score_range_cents: i64,
    /// Scripted profile league score in cents.
    pub league_profile_score_cents: i64,
    /// Final regime label.
    pub regime: String,
    /// Active event counts at end.
    pub active_events: usize,
    /// Newsroom article count.
    pub news_articles: usize,
    /// Gazette issue count.
    pub gazette_issues: usize,
    /// Active hero campaigns at end.
    pub campaigns_active: usize,
    /// Campaign records retained (active + upcoming + history).
    pub campaigns_total: usize,
    /// Peak active promo records observed during the run.
    pub promos_active_peak: u64,
    /// Active promo records at end.
    pub promos_active_end: usize,
    /// Booms scheduled/triggered during the run.
    pub booms_seen: u64,
    /// Active boom kinds at end.
    pub active_boom_kinds: Vec<String>,
    /// Serialized world snapshot size in bytes.
    pub snapshot_bytes: usize,
    /// Deterministic compressed snapshot envelope bytes (T46 codec).
    pub snapshot_compressed_bytes: usize,
    /// Canonical uncompressed snapshot JSON bytes (T46 codec header).
    pub snapshot_uncompressed_bytes: u64,
    /// Whether snapshot reload roundtrip and repeated encoding are equal.
    pub snapshot_roundtrip_equal: bool,
    /// Active population counts by archetype band.
    pub population_bands: BTreeMap<String, usize>,
    /// Retained public tape fills by venue key.
    pub venue_fills: BTreeMap<String, u64>,
    /// Retained public tape gross volume cents by venue key.
    pub venue_volume_cents: BTreeMap<String, i64>,
    /// Total retained public tape fills (plus settled Quiet deals).
    pub tape_fills_total: u64,
    /// Supply growth over the simulation run in bps (inflation bound).
    pub inflation_supply_growth_bps: i64,
    /// Harness deep invariant metrics for the final world.
    pub deep: HarnessDeepMetrics,
    /// Shared engine invariant registry metrics for the final world.
    pub invariants: HarnessInvariantMetrics,
}

/// Stress-scenario metrics (corner plus Vault flood cycle).
#[derive(Debug, Clone, Serialize)]
pub struct StressMetrics {
    /// Difficulty key.
    pub difficulty: String,
    /// SKU accumulated in the corner scenario.
    pub corner_sku: Option<String>,
    /// FVM impact in bps of the accumulation buys.
    pub corner_entry_impact_bps: i64,
    /// FVM impact in bps of the exit sells.
    pub corner_exit_impact_bps: i64,
    /// SKU flooded into VAULT730.
    pub flood_sku: Option<String>,
    /// Units accepted by buybacks.
    pub flood_units_sold: u64,
    /// Whether `FULL` was reached.
    pub flood_full_reached: bool,
    /// Distinct intake states observed in order.
    pub flood_states_seen: Vec<String>,
    /// Final intake state.
    pub flood_final_state: String,
    /// Shared engine invariant registry metrics across both stress worlds.
    pub invariants: HarnessInvariantMetrics,
}

/// Full harness report.
#[derive(Debug, Clone, Serialize)]
pub struct HarnessReport {
    /// Long mode flag.
    pub long: bool,
    /// Seed used.
    pub seed: u64,
    /// Game days simulated per difficulty.
    pub days: u32,
    /// Per-difficulty agent metrics.
    pub agents: Vec<AgentMetrics>,
    /// Per-difficulty stress metrics.
    pub stress: Vec<StressMetrics>,
    /// Deterministic Sticker Boom lifecycle metrics (seed `HARNESS_SEED`).
    pub boom: BoomMetrics,
    /// Deterministic promo→market/buyback round-trip metrics.
    pub promo_loop: PromoLoopMetrics,
    /// Explicit merged per-check invariant pass/failure matrix.
    pub invariant_matrix: BTreeMap<String, HarnessInvariantCheckStatus>,
    /// Total wall-clock duration.
    pub total_ms: u128,
}

impl HarnessReport {
    /// Prints a compact human-readable metric table.
    #[allow(clippy::too_many_lines)]
    pub fn print(&self) {
        println!(
            "VAULT730 balance harness — {} mode, seed {}, {} game day(s)",
            if self.long { "LONG" } else { "SHORT" },
            self.seed,
            self.days
        );
        for m in &self.agents {
            println!("[agent {}]", m.difficulty);
            println!(
                "  ticks={} sim_ms={} catchup_7d_est_ms={} snapshot_bytes={}",
                m.ticks, m.sim_ms, m.catchup_7d_estimated_ms, m.snapshot_bytes
            );
            println!(
                "  first_profit_ticks={:?} realized_profit_cents={} net_worth_cents={}",
                m.time_to_first_profit_ticks, m.realized_profit_cents, m.net_worth_cents
            );
            println!(
                "  quiet_deals={} quiet_leaks={} quiet_volume_cents={} quiet_share_bps={}",
                m.quiet_deals, m.quiet_leaks, m.quiet_volume_cents, m.quiet_share_bps
            );
            println!(
                "  armory_passes={} armory_redemptions={} armory_theme_fvm_change_bps={}",
                m.armory_passes_bought, m.armory_redemptions, m.armory_theme_fvm_change_bps
            );
            println!(
                "  lots_created={} lots_settled={} lot_clearing_bps={}",
                m.lots_created, m.lots_settled, m.lot_clearing_bps
            );
            println!(
                "  predictions_volume_cents={} trades={} resolved={}",
                m.prediction_volume_cents, m.prediction_trades, m.prediction_resolved
            );
            println!(
                "  credit_util_peak_bps={} credit_util_end_bps={} outstanding_peak_cents={} liquidations={} open_loans={} repaid={} injected_external_cents={}",
                m.credit_utilization_peak_bps,
                m.credit_utilization_end_bps,
                m.credit_outstanding_peak_cents,
                m.credit_liquidations,
                m.credit_open_loans,
                m.credit_repaid,
                m.injected_external_inflow_cents
            );
            println!(
                "  bots_active={} bankruptcies={} actions={} coverage_bps={}",
                m.bot_active, m.bot_bankruptcies, m.bot_actions, m.bot_coverage_bps
            );
            println!(
                "  vault_full_episodes={} vault_non_open_samples={}",
                m.vault_full_episodes, m.vault_non_open_samples
            );
            println!(
                "  league_rows={} league_score_range_cents={} profile_score_cents={}",
                m.league_rows, m.league_score_range_cents, m.league_profile_score_cents
            );
            println!(
                "  regime={} active_events={} news_articles={} gazette_issues={}",
                m.regime, m.active_events, m.news_articles, m.gazette_issues
            );
            println!(
                "  campaigns_active={} campaigns_total={} promos_active_peak={} promos_active_end={} booms_seen={} active_boom_kinds={}",
                m.campaigns_active,
                m.campaigns_total,
                m.promos_active_peak,
                m.promos_active_end,
                m.booms_seen,
                m.active_boom_kinds.join(",")
            );
            println!(
                "  invariants_runs={} checks={}/{} scope_skus={} samples={}",
                m.invariants.runs,
                m.invariants.checks_passed,
                m.invariants.checks_run,
                m.invariants.scope_skus,
                m.invariants.total_samples
            );
            println!(
                "  snapshot_compressed_bytes={} snapshot_uncompressed_bytes={} roundtrip_equal={} population_bands={:?} fills={}",
                m.snapshot_compressed_bytes,
                m.snapshot_uncompressed_bytes,
                m.snapshot_roundtrip_equal,
                m.population_bands,
                m.tape_fills_total
            );
            println!(
                "  wealth_participants={} gini_bps={} top1_share_bps={} top10_share_bps={} supply_growth_bps={}",
                m.deep.wealth_participants,
                m.deep.wealth_gini_bps,
                m.deep.wealth_top_1_share_bps,
                m.deep.wealth_top_10_share_bps,
                m.inflation_supply_growth_bps
            );
        }
        for s in &self.stress {
            println!("[stress {}]", s.difficulty);
            println!(
                "  corner_sku={:?} entry_impact_bps={} exit_impact_bps={}",
                s.corner_sku, s.corner_entry_impact_bps, s.corner_exit_impact_bps
            );
            println!(
                "  flood_sku={:?} units_sold={} full_reached={} states={} final={}",
                s.flood_sku,
                s.flood_units_sold,
                s.flood_full_reached,
                s.flood_states_seen.join("->"),
                s.flood_final_state
            );
            println!(
                "  invariants_runs={} checks={}/{} scope_skus={} samples={}",
                s.invariants.runs,
                s.invariants.checks_passed,
                s.invariants.checks_run,
                s.invariants.scope_skus,
                s.invariants.total_samples
            );
        }
        let b = &self.boom;
        println!("[boom {}]", b.kind);
        println!(
            "  targets={} pre_ref={} peak_ref={} end_ref={} peak_rise_bps={} end_move_bps={}",
            b.targets,
            b.pre_reference_cents,
            b.peak_reference_cents,
            b.end_reference_cents,
            b.peak_reference_rise_bps,
            b.end_reference_move_bps
        );
        println!(
            "  pre_fvm={} peak_fvm={} end_fvm={} peak_fvm_rise_bps={}",
            b.pre_fvm_cents, b.peak_fvm_cents, b.end_fvm_cents, b.peak_fvm_rise_bps
        );
        println!(
            "  category_popularity={}->{}->{} demand={}->{}->{}",
            b.pre_category_popularity_bps,
            b.peak_category_popularity_bps,
            b.end_category_popularity_bps,
            b.pre_demand_bps,
            b.peak_demand_bps,
            b.end_demand_bps
        );
        println!(
            "  tape_prints={} bot_actions={} supply_injected={} promo_campaign={} promo_max_discount_bps={}",
            b.tape_prints_during_boom,
            b.bot_actions_during_boom,
            b.supply_injected_qty,
            b.promo_campaign_active,
            b.promo_discount_max_bps
        );
        let p = &self.promo_loop;
        println!("[promo_loop {}]", p.sku);
        println!(
            "  promo={} discount_bps={} sale={} active_market={} expired_market={} buyback={} active_best_net={} expired_best_net={} best_net={} active_after_lock={} expired_in_probe={}",
            p.promo_id,
            p.discount_bps,
            p.sale_cents,
            p.active_market_proceeds_cents,
            p.expired_market_proceeds_cents,
            p.buyback_proceeds_cents,
            p.active_best_net_cents,
            p.expired_best_net_cents,
            p.best_net_cents,
            p.promo_active_after_lock,
            p.promo_expired_in_cooling_probe
        );
        println!(
            "  overhang_cap={} active_bid={} active_ask={} active_spread_bps={} bot_orders_above_promo={} bot_wanted_above_promo={} bot_quotes_above_cooling={}",
            p.overhang_cap_cents,
            p.active_bid_cents,
            p.active_ask_cents,
            p.active_spread_bps,
            p.bot_orders_above_promo,
            p.bot_wanted_above_promo,
            p.bot_quotes_above_cooling
        );
        println!(
            "  invariants_runs={} checks={}/{} scope_skus={} samples={}",
            p.invariants.runs,
            p.invariants.checks_passed,
            p.invariants.checks_run,
            p.invariants.scope_skus,
            p.invariants.total_samples
        );
        println!(
            "  boom_invariants_runs={} checks={}/{} scope_skus={} samples={}",
            b.invariants.runs,
            b.invariants.checks_passed,
            b.invariants.checks_run,
            b.invariants.scope_skus,
            b.invariants.total_samples
        );
        println!("total_ms={}", self.total_ms);
    }
}

/// Loads catalog + content from a data directory (importer-side I/O).
///
/// # Errors
///
/// Returns an error when a data file cannot be read or parsed.
pub fn load_data(data_dir: &Path) -> anyhow::Result<(Catalog, ContentBundle)> {
    let catalog_path = data_dir.join("catalog.json");
    let catalog_text = std::fs::read_to_string(&catalog_path)
        .with_context(|| format!("read {}", catalog_path.display()))?;
    let catalog = domain::catalog::parse_catalog(&catalog_text)
        .map_err(|err| anyhow::anyhow!("parse catalog: {err}"))?;
    let content_dir = data_dir.join("content");
    let mut documents = BTreeMap::new();
    for stem in CONTENT_FILES {
        let path = content_dir.join(format!("{stem}.json"));
        let text =
            std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
        documents.insert(stem.to_string(), text);
    }
    let content = domain::content::parse_content(&documents)
        .map_err(|err| anyhow::anyhow!("parse content: {err}"))?;
    Ok((catalog, content))
}

/// Runs the full harness suite (short or long) and asserts invariants.
///
/// # Errors
///
/// Returns an error when data loading, simulation or an invariant assertion
/// fails.
pub fn run_harness(options: &HarnessOptions) -> anyhow::Result<HarnessReport> {
    let start = Instant::now();
    let (catalog, mut content) = load_data(&options.data_dir)?;
    match options.population {
        HarnessPopulation::Committed => {}
        HarnessPopulation::Default1k => {
            let population = &mut content.config.simulation.population;
            population.enabled = true;
            population.bands = domain::content::config::default_population_bands();
            population.max_active = population.max_active.max(2_000);
        }
        HarnessPopulation::Stress2k => {
            let population = &mut content.config.simulation.population;
            population.enabled = true;
            population.bands = domain::content::config::default_population_bands()
                .into_iter()
                .map(|(archetype, count)| (archetype, count.saturating_mul(2)))
                .collect();
            population.max_active = population.max_active.max(4_000);
            population.max_archived = population.max_archived.max(4_000);
        }
    }
    let days = options
        .days
        .unwrap_or(if options.long { LONG_DAYS } else { SHORT_DAYS });
    if days == 0 || days > 90 {
        bail!("days must be between 1 and 90");
    }
    let mut agents = Vec::new();
    let mut stress = Vec::new();
    for difficulty in Difficulty::ALL {
        let metrics =
            agent::run_agent_simulation(&catalog, &content, difficulty, HARNESS_SEED, days)
                .map_err(|err| {
                    anyhow::anyhow!("agent scenario {} failed: {err}", difficulty.as_str())
                })?;
        agents.push(metrics);
        let stress_metrics =
            stress::run_stress_scenarios(&catalog, &content, difficulty, HARNESS_SEED).map_err(
                |err| anyhow::anyhow!("stress scenario {} failed: {err}", difficulty.as_str()),
            )?;
        stress.push(stress_metrics);
    }
    let boom = boom::run_boom_scenario(&catalog, &content, HARNESS_SEED)
        .map_err(|err| anyhow::anyhow!("boom scenario failed: {err}"))?;
    let promo_loop = boom::run_promo_loop_scenario(&catalog, &content, HARNESS_SEED)
        .map_err(|err| anyhow::anyhow!("promo loop scenario failed: {err}"))?;
    let mut aggregate_invariants = HarnessInvariantMetrics::default();
    for metrics in &agents {
        aggregate_invariants.merge(&metrics.invariants);
    }
    for metrics in &stress {
        aggregate_invariants.merge(&metrics.invariants);
    }
    aggregate_invariants.merge(&boom.invariants);
    aggregate_invariants.merge(&promo_loop.invariants);
    let invariant_matrix = aggregate_invariants.checks;
    let report = HarnessReport {
        long: options.long,
        seed: HARNESS_SEED,
        days,
        agents,
        stress,
        boom,
        promo_loop,
        invariant_matrix,
        total_ms: start.elapsed().as_millis(),
    };
    if options.json {
        let json = serde_json::to_string_pretty(&report)
            .context("serialize machine-readable harness report")?;
        println!("{json}");
    } else {
        report.print();
    }
    Ok(report)
}
