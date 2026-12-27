//! Shared engine invariant registry hooks for balance-harness scenarios.
//!
//! Task T37 introduced the engine registry (`engine::invariants`) as the single
//! source of truth for cross-venue conservation, escrow/lock, book,
//! anti-arbitrage and credit checks. The importer harness consumes the same
//! registry here, reports per-scenario check/sample metrics, and exposes the
//! bounded helpers for T58 soak/CI reuse.

use std::collections::BTreeMap;

use engine::invariants::{INVARIANT_REGISTRY, InvariantReport, InvariantScope, check_world};
use engine::world::World;
use serde::{Deserialize, Serialize};

/// Default bounded SKU sample used by short harness scenarios.
pub const HARNESS_INVARIANT_SAMPLE_LIMIT: usize = 96;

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
        let mut merged = HarnessInvariantMetrics::default();
        merged.merge(&first);
        merged.merge(&first);
        assert_eq!(merged.runs, 2);
        assert_eq!(merged.checks_run, 4);
        assert_eq!(merged.total_samples, 20);
        assert_eq!(merged.check_samples.get("money_conservation"), Some(&20));
    }
}
