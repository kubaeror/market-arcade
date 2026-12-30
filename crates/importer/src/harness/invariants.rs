//! Shared engine invariant registry hooks for balance-harness scenarios.
//!
//! Task T37 introduced the engine registry (`engine::invariants`) as the single
//! source of truth for cross-venue conservation, escrow/lock, book,
//! anti-arbitrage and credit checks. The importer harness consumes the same
//! registry here, reports per-scenario check/sample metrics, and exposes the
//! bounded helpers for T58 soak/CI reuse.

use std::collections::BTreeMap;

use engine::economy::money_supply;
use engine::invariants::{INVARIANT_REGISTRY, InvariantReport, InvariantScope, check_world};
use engine::inventory::UniqueInstanceStatus;
use engine::ledger::MAX_LEDGER_ENTRIES;
use engine::world::World;
use serde::{Deserialize, Serialize};

/// Default bounded SKU sample used by short harness scenarios.
pub const HARNESS_INVARIANT_SAMPLE_LIMIT: usize = 96;
/// Harness wealth concentration bound: Gini coefficient in bps.
pub const HARNESS_MAX_WEALTH_GINI_BPS: i64 = 9_500;
/// Harness wealth concentration bound: largest participant share in bps.
pub const HARNESS_MAX_TOP1_SHARE_BPS: i64 = 8_000;
/// Harness wealth concentration bound: top 10% participant share in bps.
pub const HARNESS_MAX_TOP10_SHARE_BPS: i64 = 9_500;
/// Harness supply-growth (inflation) bound in bps over a simulation run.
pub const HARNESS_MAX_INFLATION_BPS: i64 = 1_000;

/// Deep harness-level checks (cash, supply ledger, reload, deadlines, archives,
/// wealth distribution and snapshot codec bounds) for one scenario world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HarnessDeepMetrics {
    /// Context label.
    pub scenario: String,
    /// Money supply residual (`total - external net inflow`).
    pub cash_conservation_residual_cents: i64,
    /// Total tracked money supply.
    pub supply_total_cents: i64,
    /// Tracked external net inflow.
    pub external_net_inflow_cents: i64,
    /// Cumulative house fees.
    pub house_fees_cents: i64,
    /// Supply-ledger live units checked.
    pub ledger_live_units: u64,
    /// Supply-ledger cumulative minted units.
    pub ledger_minted_units: u64,
    /// Supply-ledger cumulative burned units.
    pub ledger_burned_units: u64,
    /// Live unique-instance registry rows checked.
    pub ledger_live_unique_instances: u64,
    /// Snapshot codec compressed envelope bytes.
    pub snapshot_compressed_bytes: usize,
    /// Canonical uncompressed JSON snapshot bytes.
    pub snapshot_uncompressed_bytes: u64,
    /// Whether reload roundtrip and repeated encoding are byte-identical.
    pub snapshot_roundtrip_equal: bool,
    /// Deadline pipeline ticks recorded.
    pub deadline_ticks: u64,
    /// Deadline pipeline stage runs recorded.
    pub deadline_stage_runs: u64,
    /// Deadline duplicate/out-of-order stage skips.
    pub deadline_late_skips: u64,
    /// Deadline skipped tick boundaries.
    pub deadline_missed_stage_ticks: u64,
    /// Retained public tape entries.
    pub tape_entries: usize,
    /// Retained profile ledger entries.
    pub ledger_entries: usize,
    /// Archived former-agent tombstones.
    pub archived_agents: usize,
    /// Frozen retired/bankrupt agent archive markers.
    pub frozen_agents: usize,
    /// Wealth-distribution participants.
    pub wealth_participants: usize,
    /// Gini coefficient in bps over non-negative net worth.
    pub wealth_gini_bps: i64,
    /// Largest participant share of positive total wealth in bps.
    pub wealth_top_1_share_bps: i64,
    /// Top 10% participant share of positive total wealth in bps.
    pub wealth_top_10_share_bps: i64,
    /// Total participant net worth in cents.
    pub wealth_total_net_worth_cents: i64,
}

/// Per-check invariant status merged across harness scenario runs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HarnessInvariantCheckStatus {
    /// Stable registry category label.
    pub category: String,
    /// Whether every recorded run of this check passed.
    pub passed: bool,
    /// Number of registry runs covering this check.
    pub runs: u64,
    /// Total samples inspected by this check across runs.
    pub samples: u64,
    /// Number of runs where this check failed.
    pub failures: u64,
}

/// Accumulated invariant-check metrics for one or more harness scenarios.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HarnessInvariantMetrics {
    /// Number of registry runs recorded.
    pub runs: u64,
    /// Registered checks executed across all runs.
    pub checks_run: usize,
    /// Checks that passed across all runs.
    pub checks_passed: usize,
    /// Registered invariant count in the shared engine registry.
    pub registry_size: usize,
    /// SKU count in the most recent scope.
    pub scope_skus: usize,
    /// Total samples inspected across all runs.
    pub total_samples: u64,
    /// Per-invariant sample counts keyed by stable registry id.
    pub check_samples: BTreeMap<String, u64>,
    /// Explicit per-check pass/failure matrix keyed by stable registry id.
    pub checks: BTreeMap<String, HarnessInvariantCheckStatus>,
}

impl HarnessInvariantMetrics {
    /// Records one registry report into the accumulated metrics.
    pub fn record(&mut self, report: &InvariantReport) {
        self.runs = self.runs.saturating_add(1);
        self.checks_run = self.checks_run.saturating_add(report.checks_run);
        self.checks_passed = self.checks_passed.saturating_add(report.checks_passed);
        self.registry_size = INVARIANT_REGISTRY.len();
        self.scope_skus = report.scope_skus;
        self.total_samples = self.total_samples.saturating_add(report.total_samples);
        for check in &report.checks {
            let entry = self.check_samples.entry(check.id.clone()).or_insert(0);
            *entry = entry.saturating_add(check.samples);
            let status = self.checks.entry(check.id.clone()).or_insert_with(|| {
                HarnessInvariantCheckStatus {
                    category: check.category.clone(),
                    passed: check.passed,
                    runs: 0,
                    samples: 0,
                    failures: 0,
                }
            });
            status.category.clone_from(&check.category);
            status.passed = status.passed && check.passed;
            status.runs = status.runs.saturating_add(1);
            status.samples = status.samples.saturating_add(check.samples);
            if !check.passed {
                status.failures = status.failures.saturating_add(1);
            }
        }
    }

    /// Merges another metrics accumulator into this one.
    pub fn merge(&mut self, other: &Self) {
        self.runs = self.runs.saturating_add(other.runs);
        self.checks_run = self.checks_run.saturating_add(other.checks_run);
        self.checks_passed = self.checks_passed.saturating_add(other.checks_passed);
        self.registry_size = self.registry_size.max(other.registry_size);
        self.scope_skus = self.scope_skus.max(other.scope_skus);
        self.total_samples = self.total_samples.saturating_add(other.total_samples);
        for (id, samples) in &other.check_samples {
            let entry = self.check_samples.entry(id.clone()).or_insert(0);
            *entry = entry.saturating_add(*samples);
        }
        for (id, incoming) in &other.checks {
            if let Some(entry) = self.checks.get_mut(id) {
                if entry.category.is_empty() {
                    entry.category.clone_from(&incoming.category);
                }
                entry.passed = entry.passed && incoming.passed;
                entry.runs = entry.runs.saturating_add(incoming.runs);
                entry.samples = entry.samples.saturating_add(incoming.samples);
                entry.failures = entry.failures.saturating_add(incoming.failures);
            } else {
                self.checks.insert(id.clone(), incoming.clone());
            }
        }
    }

    /// Whether every recorded check passed.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.checks_run == self.checks_passed
    }
}

/// Runs the shared registry with an explicit scope.
///
/// # Errors
///
/// Returns a compact deterministic failure summary when any check fails.
pub fn check_harness_invariants_with_scope(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantReport, String> {
    let report = check_world(world, scope);
    if report.passed() {
        return Ok(report);
    }
    let failures: Vec<String> = report
        .checks
        .iter()
        .filter(|check| !check.passed)
        .map(|check| {
            format!(
                "{}: {}",
                check.id,
                check.failure.as_deref().unwrap_or("invariant failed")
            )
        })
        .collect();
    Err(format!(
        "engine invariants failed ({}): {}",
        failures.len(),
        failures.join("; ")
    ))
}

/// Runs the shared registry with a bounded sampled scope.
///
/// # Errors
///
/// Returns a compact deterministic failure summary when any check fails.
pub fn check_harness_invariants(
    world: &World,
    sample_limit: usize,
) -> Result<InvariantReport, String> {
    let scope = InvariantScope::sampled(world, sample_limit);
    check_harness_invariants_with_scope(world, &scope)
}

/// Runs the shared registry over every tradable catalog SKU. Intended for
/// focused/nightly T58 sweeps rather than per-tick short harness runs.
///
/// # Errors
///
/// Returns a compact deterministic failure summary when any check fails.
pub fn check_harness_invariants_full(world: &World) -> Result<InvariantReport, String> {
    let scope = InvariantScope::all_tradable(world);
    check_harness_invariants_with_scope(world, &scope)
}

/// Asserts the shared registry for a harness scenario and returns its metrics.
///
/// # Errors
///
/// Returns a context-prefixed failure summary when any check fails.
pub fn assert_harness_invariants(
    world: &World,
    context: &str,
    sample_limit: usize,
) -> Result<HarnessInvariantMetrics, String> {
    let report =
        check_harness_invariants(world, sample_limit).map_err(|err| format!("{context}: {err}"))?;
    let mut metrics = HarnessInvariantMetrics::default();
    metrics.record(&report);
    Ok(metrics)
}

/// Runs deep harness checks and returns machine-readable scenario metrics.
///
/// # Errors
///
/// Returns a context-prefixed deterministic failure when cash conservation,
/// supply-ledger partition, reload equality, deadlines, archive bounds, wealth
/// bounds or snapshot size bounds fail.
#[allow(clippy::too_many_lines)]
pub fn check_deep_invariants(world: &World, context: &str) -> Result<HarnessDeepMetrics, String> {
    check_deep_invariants_inner(world, context, true)
}

/// Deep checks for synthetic projected-time probes whose scenario jumps the
/// clock without simulating skipped tick boundaries (e.g. the promo expiry
/// cooling probe): all accounting/ledger/snapshot/archive/wealth checks still
/// run; deadline stage runs and late skips are verified but the expected
/// skipped-gap `missed_stage_ticks` counter is not asserted to be zero.
///
/// # Errors
///
/// Returns the same deterministic failure format as [`check_deep_invariants`].
pub fn check_deep_invariants_allowing_clock_gap(
    world: &World,
    context: &str,
) -> Result<HarnessDeepMetrics, String> {
    check_deep_invariants_inner(world, context, false)
}

#[allow(clippy::too_many_lines, clippy::similar_names)]
fn check_deep_invariants_inner(
    world: &World,
    context: &str,
    require_contiguous_deadlines: bool,
) -> Result<HarnessDeepMetrics, String> {
    let fail = |message: String| Err(format!("{context}: {message}"));
    let supply = money_supply(world);
    if supply.conservation_residual_cents != 0 {
        return fail(format!(
            "cash_conservation residual {} (total {} vs external net inflow {})",
            supply.conservation_residual_cents,
            supply.total_cents,
            supply.external_net_inflow_cents
        ));
    }
    if supply.total_cents != supply.external_net_inflow_cents {
        return fail(format!(
            "cash_conservation total {} != external net inflow {}",
            supply.total_cents, supply.external_net_inflow_cents
        ));
    }
    if supply
        .by_wallet
        .market_cents
        .saturating_add(supply.by_wallet.vault_cents)
        != supply.total_cents
    {
        return fail(format!(
            "cash_conservation wallet split {} + {} != total {}",
            supply.by_wallet.market_cents, supply.by_wallet.vault_cents, supply.total_cents
        ));
    }
    if supply.house_fees_cents < 0
        || supply.external_issuance_cents < 0
        || supply.external_remittance_cents < 0
        || supply.external_net_inflow_cents
            != supply
                .external_issuance_cents
                .saturating_sub(supply.external_remittance_cents)
    {
        return fail("cash_conservation external/fee counters are invalid".to_string());
    }
    world
        .supply_ledger
        .validate()
        .map_err(|err| format!("{context}: supply_ledger_partition: {err}"))?;
    world
        .validate_supply_ledger()
        .map_err(|err| format!("{context}: supply_ledger_storage: {err}"))?;
    let live_unique_records = world
        .supply_ledger
        .unique_instances
        .values()
        .filter(|record| record.status == UniqueInstanceStatus::Live)
        .count();
    if live_unique_records != world.inventory.instances.len() {
        return fail(format!(
            "supply_ledger_unique_phantom: registry live unique records {live_unique_records} != storage instances {}",
            world.inventory.instances.len()
        ));
    }
    for (id, record) in &world.supply_ledger.unique_instances {
        if record.status == UniqueInstanceStatus::Live {
            let Some(instance) = world.inventory.instances.get(id) else {
                return fail(format!(
                    "supply_ledger_unique_phantom: live registry id `{id}` has no storage instance"
                ));
            };
            if instance.sku != record.sku {
                return fail(format!(
                    "supply_ledger_unique_mismatch: instance `{id}` sku {} != registry {}",
                    instance.sku, record.sku
                ));
            }
        }
    }
    for (id, instance) in &world.inventory.instances {
        if world.inventory.stacks.contains_key(id)
            || !world
                .supply_ledger
                .unique_instances
                .get(id)
                .is_some_and(|record| {
                    record.status == UniqueInstanceStatus::Live && record.sku == instance.sku
                })
        {
            return fail(format!(
                "supply_ledger_unique_missing: storage instance `{id}` lacks live registry record"
            ));
        }
    }
    for (id, stack) in &world.inventory.stacks {
        if world.inventory.instances.contains_key(id) {
            return fail(format!(
                "supply_ledger_id_collision: id `{id}` exists as both instance and stack"
            ));
        }
        if stack.id != *id || stack.qty == 0 {
            return fail(format!("supply_ledger_stack_invalid: stack `{id}`"));
        }
    }

    let snapshot_value = world
        .to_snapshot_value()
        .map_err(|err| format!("{context}: snapshot_serialize: {err}"))?;
    let encoded = engine::snapshot::encode_world_snapshot(world)
        .map_err(|err| format!("{context}: snapshot_encode: {err}"))?;
    let encoded_again = engine::snapshot::encode_world_snapshot(world)
        .map_err(|err| format!("{context}: snapshot_encode_repeat: {err}"))?;
    let meta = engine::snapshot::inspect_snapshot(&encoded)
        .map_err(|err| format!("{context}: snapshot_inspect: {err}"))?;
    let reloaded = engine::snapshot::decode_world_snapshot(&encoded)
        .map_err(|err| format!("{context}: snapshot_decode: {err}"))?;
    let reloaded_value = reloaded
        .to_snapshot_value()
        .map_err(|err| format!("{context}: snapshot_reload_serialize: {err}"))?;
    if encoded != encoded_again {
        return fail("snapshot encode determinism mismatch".to_string());
    }
    if reloaded_value != snapshot_value {
        fn first_diff(
            left: &serde_json::Value,
            right: &serde_json::Value,
            path: &str,
        ) -> Option<String> {
            if left == right {
                return None;
            }
            match (left, right) {
                (serde_json::Value::Object(a), serde_json::Value::Object(b)) => {
                    for key in a.keys().chain(b.keys()) {
                        let child = format!("{path}.{key}");
                        match (a.get(key), b.get(key)) {
                            (Some(x), Some(y)) => {
                                if let Some(diff) = first_diff(x, y, &child) {
                                    return Some(diff);
                                }
                            }
                            (Some(x), None) => {
                                return Some(format!("{child} missing in reload (original {x})"));
                            }
                            (None, Some(y)) => {
                                return Some(format!("{child} missing in original (reload {y})"));
                            }
                            _ => {}
                        }
                    }
                    None
                }
                (serde_json::Value::Array(a), serde_json::Value::Array(b)) => {
                    if a.len() != b.len() {
                        return Some(format!("{path} length {} != {}", a.len(), b.len()));
                    }
                    for (index, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                        if let Some(diff) = first_diff(x, y, &format!("{path}[{index}]")) {
                            return Some(diff);
                        }
                    }
                    None
                }
                _ => Some(format!("{path} original {left} reload {right}")),
            }
        }
        let detail = first_diff(&snapshot_value, &reloaded_value, "$")
            .unwrap_or_else(|| "values differ".to_string());
        return fail(format!("snapshot_roundtrip equality mismatch: {detail}"));
    }
    if encoded.len()
        >= usize::try_from(engine::snapshot::SNAPSHOT_SIZE_TARGET_BYTES).unwrap_or(usize::MAX)
    {
        return fail(format!(
            "snapshot_size compressed {} bytes exceeds <32 MiB target",
            encoded.len()
        ));
    }

    let deadlines = world.deadline_metrics();
    let stage_count = u64::try_from(engine::sim::DeadlineStage::ALL.len()).unwrap_or(0);
    if deadlines.late_skips != 0
        || (require_contiguous_deadlines && deadlines.missed_stage_ticks != 0)
        || deadlines.stage_runs != deadlines.ticks.saturating_mul(stage_count)
    {
        return fail(format!(
            "deadline_pipeline invalid: ticks {} stage_runs {} expected {} late_skips {} missed {}",
            deadlines.ticks,
            deadlines.stage_runs,
            deadlines.ticks.saturating_mul(stage_count),
            deadlines.late_skips,
            deadlines.missed_stage_ticks
        ));
    }

    let tape_limit = usize::try_from(world.rules.market.tape_history_entries).unwrap_or(usize::MAX);
    if world.tape.entries.len() > tape_limit {
        return fail(format!(
            "archive_cap tape {} > configured {}",
            world.tape.entries.len(),
            tape_limit
        ));
    }
    if world.ledger.len() > MAX_LEDGER_ENTRIES {
        return fail(format!(
            "archive_cap ledger {} > {MAX_LEDGER_ENTRIES}",
            world.ledger.len()
        ));
    }
    let max_archived =
        usize::try_from(world.rules.simulation.population.max_archived).unwrap_or(usize::MAX);
    if world.bots.former_agents.len() > max_archived {
        return fail(format!(
            "archive_cap former agents {} > configured {}",
            world.bots.former_agents.len(),
            max_archived
        ));
    }
    let frozen_limit = engine::sim::bots::frozen_agent_cap(max_archived);
    if world.bots.frozen_agents.len() > frozen_limit {
        return fail(format!(
            "archive_cap frozen agents {} > configured {}",
            world.bots.frozen_agents.len(),
            frozen_limit
        ));
    }

    let mut wealths: Vec<i64> = Vec::new();
    for profile in world.profiles.iter().filter(|profile| !profile.retired) {
        if let Some(fin) = world.agent_financials(&profile.id) {
            wealths.push(fin.net_worth_cents.max(0));
        }
    }
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        if let Some(fin) = world.agent_financials(&bot.actor_id) {
            wealths.push(fin.net_worth_cents.max(0));
        }
    }
    wealths.sort_unstable();
    let positive_sum: i128 = wealths.iter().map(|value| i128::from(*value)).sum();
    let wealth_total_net_worth_cents = i64::try_from(positive_sum).unwrap_or(i64::MAX);
    let count = i128::try_from(wealths.len()).unwrap_or(i128::MAX).max(1);
    let gini_numerator: i128 = wealths
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let i = i128::try_from(index).unwrap_or(0);
            (2 * i - count + 1) * i128::from(*value)
        })
        .sum();
    let wealth_gini_bps = if positive_sum > 0 {
        i64::try_from(gini_numerator.saturating_mul(10_000) / (count * positive_sum))
            .unwrap_or(0)
            .clamp(0, 10_000)
    } else {
        0
    };
    let share_bps = |top_count: usize| -> i64 {
        if positive_sum <= 0 || wealths.is_empty() {
            return 0;
        }
        let keep = top_count.clamp(1, wealths.len());
        let top_sum: i128 = wealths
            .iter()
            .rev()
            .take(keep)
            .map(|value| i128::from(*value))
            .sum();
        i64::try_from(top_sum.saturating_mul(10_000) / positive_sum)
            .unwrap_or(0)
            .clamp(0, 10_000)
    };
    let wealth_top_1_share_bps = share_bps(1);
    let wealth_top_10_share_bps = share_bps(wealths.len().div_ceil(10).max(1));
    if wealth_gini_bps > HARNESS_MAX_WEALTH_GINI_BPS
        || wealth_top_1_share_bps > HARNESS_MAX_TOP1_SHARE_BPS
        || wealth_top_10_share_bps > HARNESS_MAX_TOP10_SHARE_BPS
    {
        return fail(format!(
            "wealth_distribution bounds exceeded: gini {wealth_gini_bps}/{HARNESS_MAX_WEALTH_GINI_BPS} top1 {wealth_top_1_share_bps}/{HARNESS_MAX_TOP1_SHARE_BPS} top10 {wealth_top_10_share_bps}/{HARNESS_MAX_TOP10_SHARE_BPS} participants {}",
            wealths.len()
        ));
    }

    Ok(HarnessDeepMetrics {
        scenario: context.to_string(),
        cash_conservation_residual_cents: supply.conservation_residual_cents,
        supply_total_cents: supply.total_cents,
        external_net_inflow_cents: supply.external_net_inflow_cents,
        house_fees_cents: supply.house_fees_cents,
        ledger_live_units: world.supply_ledger.total_live_units(),
        ledger_minted_units: world.supply_ledger.total_minted_units(),
        ledger_burned_units: world.supply_ledger.total_burned_units(),
        ledger_live_unique_instances: u64::try_from(live_unique_records).unwrap_or(u64::MAX),
        snapshot_compressed_bytes: encoded.len(),
        snapshot_uncompressed_bytes: meta.uncompressed_len,
        snapshot_roundtrip_equal: true,
        deadline_ticks: deadlines.ticks,
        deadline_stage_runs: deadlines.stage_runs,
        deadline_late_skips: deadlines.late_skips,
        deadline_missed_stage_ticks: deadlines.missed_stage_ticks,
        tape_entries: world.tape.entries.len(),
        ledger_entries: world.ledger.len(),
        archived_agents: world.bots.former_agents.len(),
        frozen_agents: world.bots.frozen_agents.len(),
        wealth_participants: wealths.len(),
        wealth_gini_bps,
        wealth_top_1_share_bps,
        wealth_top_10_share_bps,
        wealth_total_net_worth_cents,
    })
}

#[cfg(test)]
mod tests {
    use super::HarnessInvariantMetrics;
    use engine::invariants::{InvariantCheckReport, InvariantReport};

    #[test]
    fn metrics_accumulate_and_merge_registry_reports() {
        let mut first = HarnessInvariantMetrics::default();
        first.record(&InvariantReport {
            scope_skus: 4,
            checks_run: 2,
            checks_passed: 2,
            total_samples: 10,
            checks: vec![InvariantCheckReport {
                id: "money_conservation".to_string(),
                category: "accounting".to_string(),
                passed: true,
                samples: 10,
                failure: None,
            }],
        });
        assert!(first.passed());
        assert_eq!(first.check_samples.get("money_conservation"), Some(&10));
        let status = first
            .checks
            .get("money_conservation")
            .expect("check status recorded");
        assert!(status.passed);
        assert_eq!(status.samples, 10);
        assert_eq!(status.runs, 1);
        let mut merged = HarnessInvariantMetrics::default();
        merged.merge(&first);
        merged.merge(&first);
        assert_eq!(merged.runs, 2);
        assert_eq!(merged.checks_run, 4);
        assert_eq!(merged.total_samples, 20);
        assert_eq!(merged.check_samples.get("money_conservation"), Some(&20));
        assert_eq!(
            merged.checks.get("money_conservation").map(|row| row.runs),
            Some(2)
        );
    }
}
