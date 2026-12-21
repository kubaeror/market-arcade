//! Read-only boom views, projected-time evaluation and SKU scope helpers.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::super::state::{BOOM_GROWTH_PHASE_BPS, BoomRuntime};
use crate::world::World;

/// Public boom view for `/api/world/status`, `/api/vault/campaigns` and shells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoomView {
    /// Boom id.
    pub id: String,
    /// Template id.
    pub template_id: String,
    /// Boom kind.
    pub kind: String,
    /// Display title.
    pub title: String,
    /// Description.
    pub description: String,
    /// `category` or `collection`.
    pub target_mode: String,
    /// Categories.
    pub categories: Vec<String>,
    /// Collections.
    pub collections: Vec<String>,
    /// Target SKUs.
    pub targets: Vec<String>,
    /// `rise`, `unwind` or `ended` phase.
    pub phase: String,
    /// Start time.
    pub started_at_ms: i64,
    /// End time.
    pub ends_at_ms: i64,
    /// Countdown in ms.
    pub countdown_ms: i64,
    /// Progress in bps.
    pub progress_bps: i64,
    /// Target reference/FVM move in bps.
    pub reference_rise_bps: i64,
    /// Target demand/meta move in bps.
    pub demand_rise_bps: i64,
    /// Cumulative net reference shock actually applied in bps.
    pub reference_applied_bps: i64,
    /// Cumulative meta/demand popularity bumps actually applied in bps.
    pub demand_applied_bps: i64,
    /// Attention score in bps.
    pub attention_bps: i64,
    /// Supply wave units target.
    pub supply_wave_qty: u64,
    /// Supply wave units injected.
    pub supply_injected_qty: u64,
    /// Linked promo campaign id.
    pub promo_campaign_id: Option<String>,
    /// True for bust/correction state.
    pub is_bust: bool,
    /// Whether currently active at the evaluated time.
    pub active: bool,
}

impl World {
    /// Active boom views evaluated at the stored world time.
    #[must_use]
    pub fn active_boom_views(&self) -> Vec<BoomView> {
        self.active_boom_views_at(self.world_time_ms)
    }

    /// Active boom views evaluated at an explicit (possibly projected) time
    /// without mutating world state.
    #[must_use]
    pub fn active_boom_views_at(&self, now_ms: i64) -> Vec<BoomView> {
        let mut views: Vec<BoomView> = self
            .world_events
            .active_booms
            .iter()
            .filter(|boom| boom.is_active_at(now_ms))
            .map(|boom| {
                let progress = boom.progress_bps(now_ms);
                BoomView {
                    id: boom.id.clone(),
                    template_id: boom.template_id.clone(),
                    kind: boom.kind.clone(),
                    title: boom.title.clone(),
                    description: boom.description.clone(),
                    target_mode: boom.target_mode.clone(),
                    categories: boom.categories.clone(),
                    collections: boom.collections.clone(),
                    targets: boom.targets.clone(),
                    phase: boom.phase_at(now_ms).to_string(),
                    started_at_ms: boom.started_at_ms,
                    ends_at_ms: boom.ends_at_ms,
                    countdown_ms: boom.remaining_ms(now_ms),
                    progress_bps: progress,
                    reference_rise_bps: boom.reference_rise_bps,
                    demand_rise_bps: boom.demand_rise_bps,
                    reference_applied_bps: boom.posted_reference_bps,
                    demand_applied_bps: boom.posted_demand_bps,
                    attention_bps: boom.attention_bps,
                    supply_wave_qty: boom.supply_wave_qty,
                    supply_injected_qty: boom.supply_injected_qty,
                    promo_campaign_id: boom.promo_campaign_id.clone(),
                    is_bust: boom.is_bust,
                    active: boom.is_active_at(now_ms),
                }
            })
            .collect();
        views.sort_by(|a, b| a.id.cmp(&b.id));
        views
    }

    /// Active boom kinds at the stored world time.
    #[must_use]
    pub fn active_boom_kinds(&self) -> Vec<String> {
        self.active_boom_kinds_at(self.world_time_ms)
    }

    /// Active boom kinds at an explicit (possibly projected) time.
    #[must_use]
    pub fn active_boom_kinds_at(&self, now_ms: i64) -> Vec<String> {
        let kinds: BTreeSet<String> = self
            .active_boom_views_at(now_ms)
            .into_iter()
            .map(|view| view.kind)
            .collect();
        kinds.into_iter().collect()
    }

    /// Whether `boom` scopes `sku` for FOMO/meta/demand/opening behavior.
    /// Collection booms/booms with explicit collections are strictly limited
    /// to SKUs from those collections (never the whole category list).
    #[must_use]
    pub(crate) fn boom_scopes_sku(&self, boom: &BoomRuntime, sku: &str) -> bool {
        let Some(meta) = self.catalog.sku(sku) else {
            return false;
        };
        let collection_scoped = boom.target_mode == "collection" || !boom.collections.is_empty();
        if collection_scoped {
            let in_collection = meta
                .collection
                .as_ref()
                .is_some_and(|collection| boom.collections.contains(collection));
            if !in_collection {
                return false;
            }
            if !boom.categories.is_empty() && !boom.categories.iter().any(|c| c == &meta.category) {
                return false;
            }
            return true;
        }
        if boom.categories.is_empty() && boom.collections.is_empty() {
            return boom.targets.iter().any(|target| target == sku);
        }
        if !boom.categories.is_empty() && !boom.categories.iter().any(|c| c == &meta.category) {
            return false;
        }
        if !boom.collections.is_empty()
            && !meta
                .collection
                .as_ref()
                .is_some_and(|collection| boom.collections.contains(collection))
        {
            return false;
        }
        true
    }

    /// Finds an active boom affecting `sku` at the stored world time.
    #[must_use]
    pub fn active_boom_for_sku(&self, sku: &str) -> Option<&BoomRuntime> {
        self.active_boom_for_sku_at(sku, self.world_time_ms)
    }

    /// Finds an active boom affecting `sku` at an explicit time.
    #[must_use]
    pub fn active_boom_for_sku_at(&self, sku: &str, now_ms: i64) -> Option<&BoomRuntime> {
        self.world_events
            .active_booms
            .iter()
            .find(|boom| boom.is_active_at(now_ms) && self.boom_scopes_sku(boom, sku))
    }

    /// Bot FOMO/momentum bias in bps for a SKU at the stored world time.
    #[must_use]
    pub fn boom_fomo_bps_for_sku(&self, sku: &str) -> i64 {
        self.boom_fomo_bps_for_sku_at(sku, self.world_time_ms)
    }

    /// Bot FOMO/momentum bias in bps for a SKU at an explicit time.
    #[must_use]
    pub fn boom_fomo_bps_for_sku_at(&self, sku: &str, now_ms: i64) -> i64 {
        let mut best = 0i64;
        for boom in &self.world_events.active_booms {
            if !boom.is_active_at(now_ms) || !self.boom_scopes_sku(boom, sku) {
                continue;
            }
            let progress = boom.progress_bps(now_ms);
            let magn = (boom.attention_bps / 3).clamp(500, 1_800);
            let signed = if progress < BOOM_GROWTH_PHASE_BPS {
                if boom.is_bust { -magn } else { magn }
            } else if boom.is_bust {
                magn / 3
            } else {
                -magn
            };
            if signed.abs() > best.abs() {
                best = signed;
            }
        }
        best
    }

    /// Whether a container SKU is in an active opening/container boom.
    #[must_use]
    pub fn boom_opening_frenzy_for(&self, sku: &str) -> bool {
        self.boom_opening_frenzy_for_at(sku, self.world_time_ms)
    }

    /// Whether a container SKU is in an active opening/container boom at time.
    #[must_use]
    pub fn boom_opening_frenzy_for_at(&self, sku: &str, now_ms: i64) -> bool {
        self.world_events.active_booms.iter().any(|boom| {
            !boom.is_bust
                && boom.is_active_at(now_ms)
                && boom.progress_bps(now_ms) < BOOM_GROWTH_PHASE_BPS
                && self.boom_scopes_sku(boom, sku)
        })
    }

    pub(super) fn boom_targets_reference_avg(&self, targets: &[String]) -> i64 {
        if targets.is_empty() {
            return 0;
        }
        let mut sum = 0i64;
        let mut count = 0i64;
        for sku in targets {
            if let Some(state) = self.market.state_or_seed(sku) {
                sum = sum.saturating_add(state.reference_price_cents.max(1));
                count += 1;
            }
        }
        if count == 0 { 0 } else { sum / count }
    }

    pub(super) fn active_boom_count(&self, now_ms: i64) -> usize {
        self.world_events
            .active_booms
            .iter()
            .filter(|boom| boom.is_active_at(now_ms))
            .count()
    }
}
