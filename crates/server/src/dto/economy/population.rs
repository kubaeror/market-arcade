//! Operator economy population DTOs.

use std::collections::BTreeMap;

use serde::Serialize;

/// Profile counts for the operator population section.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyProfileCounts {
    /// Non-retired profiles.
    pub active: usize,
    /// Soft-deleted/retired profiles.
    pub retired: usize,
    /// Total profiles (active + retired).
    pub total: usize,
}

/// Autonomous-agent population counts by status/archetype and lifecycle totals.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyAgentPopulation {
    /// Active agents across all archetypes.
    pub active: usize,
    /// Unique archived former/bankrupt/retired identities retained.
    pub archived: usize,
    /// Known agent identities (active + archived).
    pub known: usize,
    /// Counts keyed by canonical status (`active`, `former`, `bankrupt`, `retired`).
    pub by_status: BTreeMap<String, u64>,
    /// Active counts keyed by canonical archetype (all archetype keys present).
    pub by_archetype: BTreeMap<String, usize>,
    /// Cumulative lifecycle births since world creation.
    pub births_total: u64,
    /// Cumulative lifecycle deaths/retirements/bankruptcies.
    pub deaths_total: u64,
    /// Cumulative bankruptcies.
    pub bankruptcies_total: u64,
    /// Deferred replenishment slots waiting for their delay.
    pub pending_replenishes: usize,
}

/// Population metrics block.
#[derive(Debug, Clone, Serialize)]
pub struct EconomyPopulationMetrics {
    /// Player profile counts.
    pub profiles: EconomyProfileCounts,
    /// Autonomous-agent counts.
    pub agents: EconomyAgentPopulation,
}
