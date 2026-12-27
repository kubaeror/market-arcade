//! Read-only boom views, projected-time evaluation and SKU scope helpers.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::super::state::{BOOM_GROWTH_PHASE_BPS, BoomRecord, BoomRuntime};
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

/// Upcoming scheduled boom wave card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoomUpcomingView {
    /// Scheduled start time (game ms).
    pub scheduled_at_ms: i64,
    /// Countdown in ms at evaluation time.
    pub countdown_ms: i64,
    /// Title.
    pub title: String,
    /// Description.
    pub description: String,
}

/// One real market mover row for the boom hub.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoomMoverView {
    /// SKU id.
    pub sku: String,
    /// Display name.
    pub name: String,
    /// Category id.
    pub category: String,
    /// Rarity id.
    pub rarity: String,
    /// Catalog image filename.
    pub image: String,
    /// Representative unit price in cents (last trade else FVM).
    pub price_cents: i64,
    /// Last trade price in cents.
    pub last_price_cents: Option<i64>,
    /// Fair Value Mark in cents.
    pub fvm_cents: i64,
    /// Simulated Steam reference in cents.
    pub reference_price_cents: i64,
    /// 24h change in bps.
    pub change_24h_bps: Option<i64>,
    /// 7d change in bps.
    pub change_7d_bps: Option<i64>,
    /// 24h volume in units.
    pub volume_24h_qty: u64,
    /// Recent candle close sparkline.
    pub sparkline: Vec<i64>,
    /// Whether the SKU is currently scoped by an active boom.
    pub in_active_boom: bool,
}

/// Public boom hub payload for `GET /api/booms` and `/sticker-boom`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoomsOverview {
    /// Active booms at evaluation time.
    pub active: Vec<BoomView>,
    /// Upcoming scheduled boom wave (when the scheduler has a due time).
    pub upcoming: Vec<BoomUpcomingView>,
    /// Next scheduled boom due time when still in the future.
    pub next_boom_due_ms: Option<i64>,
    /// Past finalized booms (newest first).
    pub history: Vec<BoomRecord>,
    /// Top positive movers among active boom scopes and stickers.
    pub gainers: Vec<BoomMoverView>,
    /// Top positive movers restricted to sticker SKUs.
    pub sticker_gainers: Vec<BoomMoverView>,
    /// Evaluation time (game ms).
    pub world_time_ms: i64,
}

impl World {
    /// Builds the public boom hub overview without mutating world state.
    #[allow(clippy::too_many_lines)]
    #[must_use]
    pub fn booms_overview_at(&self, now_ms: i64, limit: usize) -> BoomsOverview {
        let limit = limit.clamp(1, 20);
        let active = self.active_boom_views_at(now_ms);
        let next_due = self
            .world_events
            .next_boom_due_ms
            .filter(|due| *due > now_ms);
        let upcoming = next_due
            .map(|due| BoomUpcomingView {
                scheduled_at_ms: due,
                countdown_ms: due.saturating_sub(now_ms),
                title: "Next boom wave".to_string(),
                description:
                    "The deterministic boom scheduler opens the next wave automatically when the countdown ends."
                        .to_string(),
            })
            .into_iter()
            .collect();
        let mut history = self.world_events.boom_history.clone();
        history.reverse();
        let mut candidates: Vec<(&str, bool, bool, i64)> = Vec::new();
        for (sku_id, meta) in &self.catalog.skus {
            let is_sticker = meta.category == "stickers";
            let in_active_boom = active.iter().any(|boom| {
                if boom.targets.iter().any(|target| target == sku_id) {
                    return true;
                }
                let collection_scoped =
                    boom.target_mode == "collection" || !boom.collections.is_empty();
                if collection_scoped {
                    let in_collection = meta
                        .collection
                        .as_ref()
                        .is_some_and(|collection| boom.collections.contains(collection));
                    if !in_collection {
                        return false;
                    }
                    if !boom.categories.is_empty()
                        && !boom
                            .categories
                            .iter()
                            .any(|category| category == &meta.category)
                    {
                        return false;
                    }
                    return true;
                }
                if boom.categories.is_empty() && boom.collections.is_empty() {
                    return false;
                }
                if !boom.categories.is_empty()
                    && !boom
                        .categories
                        .iter()
                        .any(|category| category == &meta.category)
                {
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
            });
            if !is_sticker && !in_active_boom {
                continue;
            }
            let Ok(Some(change)) = self.change_24h_bps_for_sku(sku_id) else {
                continue;
            };
            if change <= 0 {
                continue;
            }
            candidates.push((sku_id.as_str(), is_sticker, in_active_boom, change));
        }
        candidates.sort_by(|a, b| b.3.cmp(&a.3).then_with(|| a.0.cmp(b.0)));
        let build_row =
            |sku_id: &str, in_active_boom: bool, change: i64| -> Option<BoomMoverView> {
                let meta = self.catalog.sku(sku_id)?;
                let quote = self.quote(sku_id, None).ok()?;
                Some(BoomMoverView {
                    sku: sku_id.to_string(),
                    name: if meta.display_name.is_empty() {
                        self.catalog
                            .base(&meta.base_id)
                            .map_or_else(|| meta.base_id.clone(), |base| base.name.clone())
                    } else {
                        meta.display_name.clone()
                    },
                    category: meta.category.clone(),
                    rarity: meta.rarity.clone(),
                    image: meta.image.clone(),
                    price_cents: quote.last_price_cents.unwrap_or(quote.fvm_cents),
                    last_price_cents: quote.last_price_cents,
                    fvm_cents: quote.fvm_cents,
                    reference_price_cents: quote.reference_price_cents,
                    change_24h_bps: Some(change),
                    change_7d_bps: quote.change_7d_bps,
                    volume_24h_qty: quote.volume_24h_qty,
                    sparkline: quote.sparkline,
                    in_active_boom,
                })
            };
        let rows: Vec<BoomMoverView> = candidates
            .iter()
            .take(limit)
            .filter_map(|(sku, _, in_boom, change)| build_row(sku, *in_boom, *change))
            .collect();
        let sticker_gainers: Vec<BoomMoverView> = candidates
            .iter()
            .filter(|candidate| candidate.1)
            .take(limit)
            .filter_map(|(sku, _, in_boom, change)| build_row(sku, *in_boom, *change))
            .collect();
        BoomsOverview {
            active,
            upcoming,
            next_boom_due_ms: next_due,
            history,
            gainers: rows,
            sticker_gainers,
            world_time_ms: now_ms,
        }
    }
}
