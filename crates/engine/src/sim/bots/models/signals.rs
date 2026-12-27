//! Bounded public/private signal helpers and per-tick signal board.

use std::collections::BTreeMap;

use domain::content::config::SimulationAgentModelsConfig;
use serde::{Deserialize, Serialize};

use crate::mib::MibSignal;

/// Hard cap on the number of SKUs retained by the transient public signal
/// board per tick.
pub const MAX_SIGNAL_BOARD_ENTRIES: usize = 64;
/// Maximum collected MIB tail scanned when building the signal board.
pub const SIGNAL_BOARD_SCAN_LIMIT: usize = 128;

/// Deterministic bounded private noise in bps for `(seed, firm, sku, tick)`.
#[must_use]
pub fn agent_model_private_noise_bps(
    seed: u64,
    firm_id: &str,
    sku: &str,
    tick: u64,
    config: &SimulationAgentModelsConfig,
) -> i64 {
    let max_dev = i64::try_from(config.max_belief_deviation_bps)
        .unwrap_or(2_500)
        .clamp(0, 10_000);
    let bound = max_dev.min(250);
    if bound <= 0 {
        return 0;
    }
    let mix = domain::rng::splitmix64(
        seed ^ fnv1a(firm_id.as_bytes())
            ^ fnv1a(sku.as_bytes()).rotate_left(19)
            ^ tick.wrapping_mul(0x9E37_79B9_7F4A_7C15),
    );
    let span = u64::try_from(bound.saturating_mul(2).saturating_add(1)).unwrap_or(u64::MAX);
    i64::try_from(mix % span).unwrap_or(0) - bound
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

/// Bounded aggregate public signal board keyed by SKU (transient per tick).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AgentPublicSignalBoard {
    /// SKU → signed signal delta in bps (bounded ±2 000).
    #[serde(default)]
    pub sku_signal_bps: BTreeMap<String, i64>,
    /// SKU → attention score in bps (bounded ±10 000).
    #[serde(default)]
    pub sku_attention_bps: BTreeMap<String, i64>,
    /// Whether the board is populated.
    #[serde(default)]
    pub populated: bool,
}

impl AgentPublicSignalBoard {
    /// Builds a bounded board from the collected public MIB tail only (never
    /// reads uncollected pending signals or future data).
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn from_collected_signals(signals: &[MibSignal], max_entries: usize) -> Self {
        let cap = max_entries.clamp(1, MAX_SIGNAL_BOARD_ENTRIES);
        let mut sku_signal_bps: BTreeMap<String, i64> = BTreeMap::new();
        let mut sku_attention_bps: BTreeMap<String, i64> = BTreeMap::new();
        for signal in signals.iter().rev().take(SIGNAL_BOARD_SCAN_LIMIT) {
            match signal {
                MibSignal::AttentionSignal {
                    sku: Some(sku),
                    score_bps,
                    reason,
                    ..
                } => {
                    // Analyst consensus signals are consumed per-SKU from the
                    // stored consensus map to avoid double counting here.
                    if reason == "analyst_consensus" {
                        continue;
                    }
                    if !sku.is_empty() {
                        *sku_attention_bps.entry(sku.clone()).or_insert(0) = sku_attention_bps
                            .get(sku)
                            .copied()
                            .unwrap_or(0)
                            .saturating_add((*score_bps).clamp(-10_000, 10_000));
                        *sku_signal_bps.entry(sku.clone()).or_insert(0) = sku_signal_bps
                            .get(sku)
                            .copied()
                            .unwrap_or(0)
                            .saturating_add((*score_bps).clamp(-5_000, 5_000) / 5);
                    }
                }
                MibSignal::RumorSignal {
                    sku: Some(sku),
                    credibility_bps,
                    direction,
                    ..
                } if !sku.is_empty() => {
                    let delta = (*direction)
                        .signum()
                        .saturating_mul((*credibility_bps).clamp(0, 10_000) / 4);
                    *sku_signal_bps.entry(sku.clone()).or_insert(0) = sku_signal_bps
                        .get(sku)
                        .copied()
                        .unwrap_or(0)
                        .saturating_add(delta);
                }
                MibSignal::DemandSignal {
                    sku: Some(sku),
                    strength_bps,
                    ..
                } if !sku.is_empty() => {
                    *sku_signal_bps.entry(sku.clone()).or_insert(0) = sku_signal_bps
                        .get(sku)
                        .copied()
                        .unwrap_or(0)
                        .saturating_add((*strength_bps).clamp(-2_000, 2_000) / 4);
                }
                MibSignal::SupplyChange { sku, delta_qty, .. } if !sku.is_empty() => {
                    // New supply is mildly negative for price; burns positive.
                    let delta = ((*delta_qty).saturating_mul(8)).clamp(-400, 400);
                    *sku_signal_bps.entry(sku.clone()).or_insert(0) = sku_signal_bps
                        .get(sku)
                        .copied()
                        .unwrap_or(0)
                        .saturating_sub(delta);
                }
                MibSignal::ExternalFlow {
                    sku: Some(sku),
                    delta_bps,
                    ..
                } if !sku.is_empty() => {
                    *sku_signal_bps.entry(sku.clone()).or_insert(0) = sku_signal_bps
                        .get(sku)
                        .copied()
                        .unwrap_or(0)
                        .saturating_add((*delta_bps).clamp(-2_000, 2_000));
                }
                _ => {}
            }
            if sku_signal_bps.len() >= cap && sku_attention_bps.len() >= cap {
                break;
            }
        }
        // Deterministic bounded truncation: keep the SKUs with the largest
        // absolute signal, tie-broken by SKU id.
        if sku_signal_bps.len() > cap || sku_attention_bps.len() > cap {
            let mut keys: Vec<(i64, String)> = sku_signal_bps
                .iter()
                .map(|(sku, value)| (value.abs(), sku.clone()))
                .collect();
            keys.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            let keep: std::collections::BTreeSet<String> =
                keys.into_iter().take(cap).map(|(_, sku)| sku).collect();
            sku_signal_bps.retain(|sku, _| keep.contains(sku));
            sku_attention_bps.retain(|sku, _| keep.contains(sku));
        }
        for value in sku_signal_bps.values_mut() {
            *value = (*value).clamp(-2_000, 2_000);
        }
        for value in sku_attention_bps.values_mut() {
            *value = (*value).clamp(-10_000, 10_000);
        }
        let populated = !sku_signal_bps.is_empty() || !sku_attention_bps.is_empty();
        Self {
            sku_signal_bps,
            sku_attention_bps,
            populated,
        }
    }

    /// Signed signal delta for one SKU, zero when absent.
    #[must_use]
    pub fn signal_for_sku(&self, sku: &str) -> i64 {
        self.sku_signal_bps.get(sku).copied().unwrap_or(0)
    }

    /// Attention score for one SKU, zero when absent.
    #[must_use]
    pub fn attention_for_sku(&self, sku: &str) -> i64 {
        self.sku_attention_bps.get(sku).copied().unwrap_or(0)
    }
}
