use crate::error::WorldError;
use crate::inventory::ItemInstance;
use crate::market::state::{Order, OrderKind, OrderSide};
use crate::market::views::TradeView;

use super::model::{AutoBuyFillRequest, AutoBuyRule, AutoBuyTrigger};

pub(super) struct AutoBuyChoice {
    pub(super) order_id: String,
    pub(super) qty: u64,
}

impl crate::world::World {
    #[allow(clippy::too_many_lines)]
    pub(super) fn select_auto_buy_candidate(
        &self,
        profile_id: &str,
        rule: &AutoBuyRule,
    ) -> Option<AutoBuyChoice> {
        let candidate_skus: Vec<String> = if let Some(sku) = &rule.sku {
            vec![sku.clone()]
        } else if let Some(base) = &rule.base_id {
            self.catalog.skus_for_base(base).to_vec()
        } else {
            return None;
        };
        let remaining_budget = rule.remaining_budget_cents();
        let remaining_rule_qty = rule.remaining_qty();
        if remaining_budget <= 0 || remaining_rule_qty == 0 {
            return None;
        }
        let available_cash = self.owner_available_cash(profile_id).max(0);
        // Merge candidate asks across every target SKU (base selector) and
        // evaluate in global price-time priority, not per-SKU order.
        let mut candidates: Vec<(i64, u64, String, String)> = Vec::new();
        for sku in &candidate_skus {
            if !self.is_sku_tradable(sku) {
                continue;
            }
            let Some(levels) = self.market.book_index.side_levels(sku, OrderSide::Sell) else {
                continue;
            };
            for order_id in levels
                .values()
                .flat_map(|level| level.orders.iter())
                .map(|queued| &queued.order_id)
            {
                let Some(order) = self.market.orders.get(order_id) else {
                    continue;
                };
                if order.sku != *sku
                    || order.side != OrderSide::Sell
                    || order.kind != OrderKind::Limit
                    || !order.status.is_open()
                    || order.remaining_qty == 0
                    || order.owner_id == profile_id
                    || order.owner_id.trim().is_empty()
                {
                    continue;
                }
                let Some(price) = order.price_cents else {
                    continue;
                };
                if price > 0 {
                    candidates.push((price, order.seq, order.id.clone(), sku.clone()));
                }
            }
        }
        candidates.sort();
        for (price, _, order_id, sku) in candidates {
            let Some(order) = self.market.orders.get(&order_id) else {
                continue;
            };
            if order.sku != sku
                || order.side != OrderSide::Sell
                || order.kind != OrderKind::Limit
                || !order.status.is_open()
                || order.remaining_qty == 0
                || order.owner_id == profile_id
                || order.owner_id.trim().is_empty()
            {
                continue;
            }
            let Some(current_price) = order.price_cents else {
                continue;
            };
            if current_price != price
                || current_price <= 0
                || current_price > rule.max_unit_price_cents
            {
                continue;
            }
            let Some(meta) = self.catalog.sku(&sku) else {
                continue;
            };
            if !self.is_sku_tradable(&sku) {
                continue;
            }
            if let Some(min_discount_bps) = rule.min_discount_bps {
                let Ok(reference) = self.market_reference_price(&sku) else {
                    continue;
                };
                if reference <= 0 {
                    continue;
                }
                let discount_bps = crate::valuation::mul_div_sat(
                    reference.saturating_sub(price),
                    10_000,
                    reference,
                );
                if discount_bps < min_discount_bps {
                    continue;
                }
            }
            if !self.auto_buy_order_matches(&sku, meta, order, rule) {
                continue;
            }
            if remaining_budget < price || available_cash < price {
                continue;
            }
            let stackable =
                meta.stackable || self.market.seed(&sku).is_some_and(|seed| seed.stackable);
            let qty = if stackable {
                let escrow_units = order.escrow.units();
                let budget_qty = u64::try_from(remaining_budget / price).unwrap_or(u64::MAX);
                let cash_qty = u64::try_from(available_cash / price).unwrap_or(u64::MAX);
                rule.max_qty_per_fill
                    .min(remaining_rule_qty)
                    .min(order.remaining_qty)
                    .min(escrow_units)
                    .min(budget_qty)
                    .min(cash_qty)
            } else {
                if order.escrow.instance_ids.is_empty() {
                    continue;
                }
                1
            };
            if qty == 0 {
                continue;
            }
            return Some(AutoBuyChoice {
                order_id: order.id.clone(),
                qty,
            });
        }
        None
    }

    fn auto_buy_order_matches(
        &self,
        sku: &str,
        meta: &crate::catalog_index::SkuMeta,
        order: &Order,
        rule: &AutoBuyRule,
    ) -> bool {
        let unique_only = rule.wear.is_some()
            || rule.edition.is_some()
            || rule.float_min_micro.is_some()
            || rule.float_max_micro.is_some()
            || rule.float_percentile_max_bps.is_some()
            || rule.pattern_tier.is_some()
            || rule.phase.is_some()
            || rule.min_stickers.is_some()
            || rule.max_stickers.is_some()
            || rule.required_sticker_sku.is_some()
            || rule.required_sticker_slot.is_some()
            || rule.certified_only
            || rule.featured_only
            || rule.crafted_only;
        if meta.stackable {
            return !unique_only;
        }
        if unique_only && order.escrow.instance_ids.is_empty() {
            return false;
        }
        let Some(instance_id) = order.escrow.instance_ids.first() else {
            return false;
        };
        let Some(instance) = self.inventory.instances.get(instance_id) else {
            return false;
        };
        if instance.sku != sku {
            return false;
        }
        auto_buy_instance_matches(self, meta, instance, rule)
    }

    /// Executes one auto-buy fill against a specific resting sell order via
    /// the standard Market matching/settlement pipeline.
    pub(super) fn execute_auto_buy_fill(
        &mut self,
        request: &AutoBuyFillRequest,
    ) -> Result<TradeView, WorldError> {
        self.execute_auto_buy_fill_internal(request)
    }
}

#[allow(clippy::too_many_lines)]
fn auto_buy_instance_matches(
    world: &crate::world::World,
    meta: &crate::catalog_index::SkuMeta,
    instance: &ItemInstance,
    rule: &AutoBuyRule,
) -> bool {
    if let Some(wear) = &rule.wear {
        let actual = instance.wear.as_deref().or(meta.wear.as_deref());
        if actual != Some(wear.as_str()) {
            return false;
        }
    }
    if let Some(edition) = &rule.edition {
        let actual = instance.edition.as_deref().or(meta.edition.as_deref());
        if actual != Some(edition.as_str()) {
            return false;
        }
    }
    let float = instance.float_micro;
    if let Some(min) = rule.float_min_micro
        && float < min
    {
        return false;
    }
    if let Some(max) = rule.float_max_micro
        && float > max
    {
        return false;
    }
    if let Some(max_pct) = rule.float_percentile_max_bps {
        let (min_float, max_float) = meta
            .min_float_micro
            .zip(meta.max_float_micro)
            .or_else(|| {
                world
                    .catalog
                    .base(&meta.base_id)
                    .and_then(|base| base.min_float_micro.zip(base.max_float_micro))
            })
            .unwrap_or((0, 1_000_000));
        let span = max_float.saturating_sub(min_float);
        let percentile = if span > 0 {
            let offset = float.saturating_sub(min_float).max(0);
            crate::valuation::mul_div_sat(offset, 10_000, span)
        } else if float <= min_float {
            0
        } else {
            10_001
        };
        if percentile > max_pct {
            return false;
        }
    }
    if let Some(tier) = &rule.pattern_tier
        && instance.pattern_tier.as_deref() != Some(tier.as_str())
    {
        return false;
    }
    if let Some(phase) = &rule.phase
        && !instance
            .pattern_label
            .as_deref()
            .is_some_and(|label| label.eq_ignore_ascii_case(phase))
    {
        return false;
    }
    let legal_stickers = crate::items::stickers::legal_stickers(world, instance);
    let sticker_count = legal_stickers.len();
    if let Some(min) = rule.min_stickers
        && sticker_count < usize::from(min)
    {
        return false;
    }
    if let Some(max) = rule.max_stickers
        && sticker_count > usize::from(max)
    {
        return false;
    }
    if rule.required_sticker_sku.is_some() || rule.required_sticker_slot.is_some() {
        let matches = legal_stickers.iter().any(|sticker| {
            rule.required_sticker_sku
                .as_deref()
                .is_none_or(|required| sticker.sticker_sku == required)
                && rule
                    .required_sticker_slot
                    .is_none_or(|slot| sticker.slot == slot)
        });
        if !matches {
            return false;
        }
    }
    if rule.certified_only && instance.provenance.certificate.is_none() {
        return false;
    }
    if rule.featured_only && !instance.provenance.featured {
        return false;
    }
    if rule.crafted_only
        && !instance
            .provenance
            .entries
            .iter()
            .any(|entry| entry.kind == "crafted")
    {
        return false;
    }
    true
}

pub(super) fn auto_buy_trigger_from_trade(
    trade: &TradeView,
    tick_end_ms: i64,
    tick_index: u64,
) -> AutoBuyTrigger {
    AutoBuyTrigger {
        at_ms: tick_end_ms,
        tick_index,
        sku: trade.sku.clone(),
        qty: trade.qty,
        unit_price_cents: trade.unit_price_cents,
        gross_cents: trade.gross_cents,
        order_id: trade.order_id.clone().unwrap_or_default(),
        maker_order_id: trade.maker_order_id.clone().unwrap_or_default(),
        tape_id: trade.tape_id,
        trade_id: trade.trade_id,
    }
}
