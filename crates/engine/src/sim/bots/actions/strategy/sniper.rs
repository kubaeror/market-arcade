#![allow(clippy::wildcard_imports)]

use super::roles::BOT_CANDIDATE_LIMIT;
use super::*;

impl World {
    /// Sniper attribute-aware unique buy scan: inspects a bounded candidate
    /// set, compares the real resting ask's escrow instance against its
    /// attribute-adjusted fair value and cash-out cap, and takes underpriced
    /// asks within budget and position caps.
    pub(crate) fn bot_sniper_variant_buy(
        &mut self,
        firm: &BotFirm,
        hot: &[String],
        tick: u64,
        now_ms: i64,
        max_buys: usize,
    ) -> usize {
        let candidates = self.bot_candidate_skus(firm, hot, tick, &[], true, BOT_CANDIDATE_LIMIT);
        let mut bought = 0usize;
        if max_buys == 0 {
            return 0;
        }
        for sku in candidates {
            if bought >= max_buys {
                break;
            }
            let Some(meta) = self.catalog.sku(&sku).cloned() else {
                continue;
            };
            if meta.stackable {
                continue;
            }
            let position_cap = if firm.capital_tier >= 3 { 3u64 } else { 2u64 };
            if self.bot_owned_units_indexed(&firm.actor_id, &sku) >= position_cap {
                continue;
            }
            let Some((ask, instance)) = self.bot_best_ask_instance(&sku, &firm.actor_id) else {
                continue;
            };
            let value = self.bot_variant_value(firm, &instance);
            if value.max_buy <= 0
                || ask > value.max_buy
                || ask >= value.fair
                || ask >= value.cashout
            {
                continue;
            }
            let fee = self.seller_fee_cents(&firm.actor_id, value.target);
            if value.target.saturating_sub(fee) <= ask {
                continue;
            }
            let cash = self.venue_balance(&firm.actor_id, Wallet::Market);
            if cash < ask {
                continue;
            }
            if self.bot_market_take(&firm.id, "buy", &sku, 1, ask, now_ms) {
                bought += 1;
            }
        }
        bought
    }

    /// Sniper relisting: real locked inventory is respected; once unlocked,
    /// unique items list at attribute-aware targets whose price covers the
    /// seller fee floor over cost basis. Stackables use FVM with a margin.
    pub(crate) fn bot_sniper_relist(&mut self, firm: &BotFirm, now_ms: i64) -> usize {
        let open_sells = self.bot_open_order_skus(&firm.actor_id, OrderSide::Sell);
        let mut listed = 0usize;
        let instances = self.bot_owned_unlocked_instances_bounded(&firm.actor_id, 8);
        for instance in instances {
            if listed >= 2 || !self.is_sku_tradable(&instance.sku) {
                continue;
            }
            if open_sells.contains(&instance.sku) {
                continue;
            }
            let value = self.bot_variant_value(firm, &instance);
            let fee_floor = self.bot_fee_floor_cents(&firm.actor_id, instance.cost_basis_cents);
            let target = self.bot_fee_aware_target(
                &firm.actor_id,
                value.target.max(fee_floor),
                instance.cost_basis_cents,
            );
            if target <= instance.cost_basis_cents {
                continue;
            }
            let request = OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: instance.sku.clone(),
                price_cents: Some(target),
                qty: 1,
                instance_ids: Some(vec![instance.id.clone()]),
                ..OrderRequest::default()
            };
            if self.bot_place_resting(&firm.id, &request, now_ms) {
                listed += 1;
            }
        }
        if listed < 2 {
            let stacks = self.bot_owned_unlocked_stacks_bounded(&firm.actor_id, 6);
            for stack in stacks {
                if listed >= 2 || !self.is_sku_tradable(&stack.sku) {
                    continue;
                }
                if open_sells.contains(&stack.sku) {
                    continue;
                }
                let fvm = self.sku_fvm_cents(&stack.sku).max(1);
                let qty = stack.qty.clamp(1, 2);
                let prorated_basis =
                    Self::bot_prorated_basis_cents(stack.cost_basis_total_cents, qty, stack.qty);
                let fee_floor = self.bot_fee_floor_cents(&firm.actor_id, prorated_basis);
                let desired_target = self
                    .bot_model_quote(firm, &stack.sku, stack.qty, 6, now_ms, 0)
                    .map_or_else(|| mul_div_sat(fvm, 10_350, 10_000), |model| model.ask_cents)
                    .max(fee_floor);
                let target =
                    self.bot_fee_aware_target(&firm.actor_id, desired_target, prorated_basis);
                if target <= fvm && prorated_basis > 0 && target <= prorated_basis {
                    continue;
                }
                let request = OrderRequest {
                    kind: "limit".to_string(),
                    side: "sell".to_string(),
                    sku: stack.sku.clone(),
                    price_cents: Some(target),
                    qty: i64::try_from(qty).unwrap_or(1),
                    ..OrderRequest::default()
                };
                if self.bot_place_resting(&firm.id, &request, now_ms) {
                    listed += 1;
                }
            }
        }
        listed
    }
}
