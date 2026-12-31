use std::collections::BTreeMap;

use crate::market::indicative::compute_quote_anchor;
use crate::world::World;

use super::math::{quote_ladder_signature_plan, quote_tick};
use super::planning::DeskPlanInputs;
use super::routing::eligible_desks;
use super::state::{LiquidityRequoteReport, MandateQuoteState};

/// Precomputed per-SKU requote context reused across the mandates that share
/// one SKU.
struct RequoteSkuPlan {
    desks: Vec<usize>,
    anchor: Option<(i64, i64)>,
    retail_ask: Option<i64>,
    promo_cap: crate::vault::promos::PromoBuyCap,
    tradable: bool,
    stackable: Option<bool>,
    base_units: u64,
    fundamental_pressure: i64,
}

impl World {
    /// Sparse deterministic requote pass over existing mandates only.
    ///
    /// Unchanged mandates preserve their generation/revision/quote ids (no
    /// cancel-all flicker); changing/risky/expired mandates bump the whole
    /// mandate generation/revision once (all its level ids are invalidated).
    /// Never scans the catalog or order book.
    #[allow(clippy::too_many_lines)]
    pub fn requote_liquidity(&mut self, tick_end_ms: i64) -> LiquidityRequoteReport {
        self.requote_liquidity_filtered(tick_end_ms, None)
    }

    /// Targeted liquidity requote for the given SKUs only.
    pub(crate) fn requote_liquidity_for_skus(
        &mut self,
        tick_end_ms: i64,
        skus: &std::collections::BTreeSet<String>,
    ) -> LiquidityRequoteReport {
        if skus.is_empty() {
            return LiquidityRequoteReport::default();
        }
        self.requote_liquidity_filtered(tick_end_ms, Some(skus))
    }

    fn build_requote_sku_plan(
        &self,
        sku: &str,
        promo_index: &crate::vault::promos::ActivePromoDiscountIndex,
    ) -> RequoteSkuPlan {
        let desks = eligible_desks(self, sku);
        let anchor_full = compute_quote_anchor(self, sku).ok().flatten();
        let anchor = anchor_full
            .as_ref()
            .map(|anchor| (anchor.mid_cents, anchor.spread_bps));
        let meta = self.catalog.sku(sku);
        let tradable = meta.is_some_and(|meta| self.catalog.sku_meta_is_tradable(meta));
        let stackable = meta.map(|meta| meta.stackable);
        let discount = promo_index.discount_bps(sku);
        let retail_ask = meta.and_then(|meta| {
            crate::vault::pricing::effective_retail_ask_cents_with_meta(self, sku, meta, discount)
        });
        let promo_cap = if tradable {
            crate::vault::promos::PromoBuyCap::for_eligible_sku_with_active_discount(
                self,
                sku,
                self.world_time_ms,
                discount,
            )
        } else {
            crate::vault::promos::PromoBuyCap::for_sku_with_active_discount(
                self,
                sku,
                self.world_time_ms,
                discount,
            )
        };
        let base_units = if stackable == Some(true) {
            anchor_full
                .as_ref()
                .map_or(1, |anchor| match anchor.liquidity_tier.as_str() {
                    "high" => 16_u64,
                    "medium" => 8_u64,
                    _ => 4_u64,
                })
        } else {
            1_u64
        };
        let fundamental_pressure = self.fundamental_pressure_bps(sku).clamp(-1_000, 1_000);
        RequoteSkuPlan {
            desks,
            anchor,
            retail_ask,
            promo_cap,
            tradable,
            stackable,
            base_units,
            fundamental_pressure,
        }
    }

    #[allow(clippy::too_many_lines)]
    fn requote_liquidity_filtered(
        &mut self,
        tick_end_ms: i64,
        only_skus: Option<&std::collections::BTreeSet<String>>,
    ) -> LiquidityRequoteReport {
        let mut report = LiquidityRequoteReport::default();
        if !self.liquidity_executable_enabled() {
            return report;
        }
        let _ = tick_end_ms;
        let current_tick = quote_tick(self, self.world_time_ms);
        let ttl = self.rules.simulation.liquidity.quote_ttl_ticks.max(1);
        let keys: Vec<String> = self
            .liquidity
            .mandates
            .iter()
            .filter(|(_, mandate)| only_skus.is_none_or(|skus| skus.contains(&mandate.sku)))
            .map(|(key, _)| key.clone())
            .collect();
        let desks_by_actor: BTreeMap<String, usize> = self
            .liquidity
            .desks
            .iter()
            .enumerate()
            .map(|(index, desk)| (desk.actor_id.clone(), index))
            .collect();
        let desk_plans: Vec<Option<(String, i64)>> = self
            .liquidity
            .desks
            .iter()
            .map(|desk| {
                let firm_id = self.firm_id_for_actor_alias_ref(&desk.actor_id)?;
                if !self
                    .bots
                    .bots
                    .get(firm_id)
                    .is_some_and(crate::sim::bots::BotFirm::is_active)
                {
                    return None;
                }
                let available_cash = self.owner_available_cash(&desk.actor_id).max(0);
                Some((firm_id.to_string(), available_cash))
            })
            .collect();
        let promo_index = self.active_promo_discount_index_at(self.world_time_ms);
        let mut sku_plans: BTreeMap<String, RequoteSkuPlan> = BTreeMap::new();
        for key in keys {
            report.examined = report.examined.saturating_add(1);
            let Some((
                desk_index,
                sku_key,
                reset_lazy,
                expires_tick,
                issued_tick,
                inventory_delta,
                quote_signature,
                lazy_issued_after,
                lazy_baseline,
                mandate_state,
            )) = self.liquidity.mandates.get(&key).map(|mandate| {
                let reset_lazy = mandate.lazy_baseline_units > 0
                    && mandate.lazy_issued_units >= mandate.lazy_baseline_units;
                let lazy_issued_after = if reset_lazy {
                    0
                } else {
                    mandate.lazy_issued_units
                };
                (
                    desks_by_actor.get(mandate.desk_actor.as_str()).copied(),
                    mandate.sku.clone(),
                    reset_lazy,
                    mandate.expires_tick,
                    mandate.issued_tick,
                    mandate.inventory_delta_units,
                    mandate.quote_signature,
                    lazy_issued_after,
                    mandate.lazy_baseline_units,
                    MandateQuoteState::capture(mandate, lazy_issued_after),
                )
            })
            else {
                continue;
            };
            let Some(desk_index) = desk_index else {
                self.liquidity.mandates.remove(&key);
                continue;
            };
            if reset_lazy {
                // Replenish a fully issued lazy ask ladder at the sparse
                // requote boundary so every tradable SKU keeps executable
                // two-sided desk coverage across long simulations; concrete
                // supply-ledger materialization still happens only per fill.
                if let Some(entry) = self.liquidity.mandates.get_mut(&key) {
                    entry.lazy_issued_units = 0;
                }
            }
            if !sku_plans.contains_key(&sku_key) {
                let sku_plan = self.build_requote_sku_plan(&sku_key, &promo_index);
                sku_plans.insert(sku_key.clone(), sku_plan);
            }
            let Some(info) = sku_plans.get(&sku_key) else {
                continue;
            };
            let rank = info
                .desks
                .iter()
                .position(|index| *index == desk_index)
                .unwrap_or(0);
            let Some((anchor_mid_cents, anchor_spread_bps)) = info.anchor else {
                continue;
            };
            if !info.tradable {
                continue;
            }
            let Some(stackable) = info.stackable else {
                continue;
            };
            let Some(desk) = self.liquidity.desks.get(desk_index) else {
                continue;
            };
            let Some((firm_id, available_cash)) =
                desk_plans.get(desk_index).and_then(Option::as_ref)
            else {
                continue;
            };
            let plan = self.build_desk_quote_plan_core(DeskPlanInputs {
                desk,
                sku: &sku_key,
                rank,
                anchor_mid_cents,
                anchor_spread_bps,
                retail_ask: info.retail_ask,
                promo_cap: info.promo_cap,
                current_tick,
                ttl_ticks: ttl,
                stackable,
                base_units: info.base_units,
                fundamental_pressure: info.fundamental_pressure,
                rivalry_tightening: self.npc_rivalry_spread_tightening_bps(firm_id, &sku_key),
                available_cash: *available_cash,
                mandate: Some(mandate_state),
            });
            let signature = quote_ladder_signature_plan(&plan.bids, &plan.asks);
            let expired = current_tick >= expires_tick || expires_tick <= issued_tick;
            let risky = lazy_issued_after > lazy_baseline.max(1)
                || inventory_delta.abs()
                    > i64::try_from(self.rules.simulation.liquidity.max_desk_inventory_units)
                        .unwrap_or(i64::MAX);
            let first_signature = quote_signature == 0;
            let changed = expired || risky || (!first_signature && signature != quote_signature);
            let bid_reserved_cash_cents = plan
                .bids
                .iter()
                .map(|level| {
                    level
                        .price_cents
                        .saturating_mul(i64::try_from(level.qty).unwrap_or(i64::MAX))
                })
                .fold(0_i64, i64::saturating_add);
            let ask_reserved_units = plan
                .asks
                .iter()
                .map(|level| level.qty)
                .fold(0_u64, u64::saturating_add);
            if let Some(entry) = self.liquidity.mandates.get_mut(&key) {
                entry.last_requote_tick = current_tick;
                entry.bid_reserved_cash_cents = bid_reserved_cash_cents;
                entry.ask_reserved_units = ask_reserved_units;
                if changed {
                    entry.generation = entry.generation.saturating_add(1).max(1);
                    entry.revision = entry.revision.saturating_add(1).max(1);
                    entry.issued_tick = current_tick;
                    entry.expires_tick = current_tick.saturating_add(ttl);
                    entry.quote_signature = signature;
                    report.updated = report.updated.saturating_add(1);
                } else {
                    if first_signature {
                        entry.quote_signature = signature;
                    }
                    report.unchanged = report.unchanged.saturating_add(1);
                }
            }
        }
        self.liquidity.last_requote_tick = current_tick;
        if report.updated > 0 {
            self.liquidity.revision = self.liquidity.revision.saturating_add(1);
            self.liquidity.generation = self.liquidity.generation.saturating_add(1);
        }
        report
    }
}
