use super::super::AgentStatus;
use crate::valuation::mul_div_sat;
use crate::world::World;

impl World {
    /// Retires one active agent: settles/releases every open obligation,
    /// freezes trading and archives a compact tombstone. Returns `false` for
    /// unknown/already-inactive firms.
    pub fn retire_agent(&mut self, firm_id: &str, now_ms: i64) -> bool {
        self.retire_agent_with_index_rebuild(firm_id, now_ms, true)
    }

    pub(super) fn retire_agent_with_index_rebuild(
        &mut self,
        firm_id: &str,
        now_ms: i64,
        rebuild_alias_indexes: bool,
    ) -> bool {
        let firm_id = firm_id.trim();
        let Some(bot) = self.bots.bots.get(firm_id).cloned() else {
            return false;
        };
        if !bot.is_active() || self.market_maker_retirement_breaks_coverage(&bot) {
            return false;
        }
        self.settle_agent_obligations(firm_id, &bot.actor_id, now_ms);
        self.archive_former_bot(firm_id, AgentStatus::Retired, now_ms, rebuild_alias_indexes)
    }

    /// Bankrupts one active agent: settles/releases obligations, runs bounded
    /// liquidation hooks, records the public obituary and archives a compact
    /// `bankrupt` tombstone. Returns `false` for unknown/inactive firms.
    #[allow(clippy::too_many_lines)]
    pub fn bankrupt_agent(&mut self, firm_id: &str, now_ms: i64) -> bool {
        let firm_id = firm_id.trim();
        let Some(bot) = self.bots.bots.get(firm_id).cloned() else {
            return false;
        };
        if !bot.is_active() || self.market_maker_retirement_breaks_coverage(&bot) {
            return false;
        }
        self.settle_agent_obligations(firm_id, &bot.actor_id, now_ms);
        // Bounded forced-sale hooks (same deterministic limits as legacy
        // bankruptcy path; leftovers remain frozen in the archived account).
        let stacks: Vec<(String, u64)> = self
            .owned_stacks(&bot.actor_id)
            .into_iter()
            .filter(|stack| {
                !stack.is_locked_for(self.world_time_ms, domain::enums::TradePlatform::NonMarket)
                    && !stack.is_collateral()
                    && self.is_sku_tradable(&stack.sku)
            })
            .map(|stack| (stack.sku.clone(), stack.qty))
            .collect();
        for (sku, qty) in stacks.into_iter().take(6) {
            let _ = self.bot_sell_vault_sku(firm_id, &sku, qty.min(5), now_ms);
        }
        let unique_ids: Vec<String> = self
            .owned_instances(&bot.actor_id)
            .into_iter()
            .filter(|instance| {
                !instance.is_escrowed()
                    && !instance
                        .is_locked_for(self.world_time_ms, domain::enums::TradePlatform::NonMarket)
                    && self.is_sku_tradable(&instance.sku)
            })
            .map(|instance| instance.id.clone())
            .take(4)
            .collect();
        let mut lots_pending = 0u64;
        if !unique_ids.is_empty() {
            let fvm_sum: i64 = unique_ids
                .iter()
                .filter_map(|id| self.inventory.instances.get(id))
                .map(|instance| {
                    crate::vault::pricing::instance_cashout_value_cents(self, instance).max(1)
                })
                .fold(0, i64::saturating_add);
            let start = mul_div_sat(fvm_sum, 5_000, 10_000).max(1);
            let buy_now = mul_div_sat(fvm_sum, 8_000, 10_000).max(start);
            let duration = i64::try_from(
                self.rules
                    .lot_house
                    .auction_durations_ms
                    .first()
                    .copied()
                    .unwrap_or(21_600_000),
            )
            .unwrap_or(21_600_000)
            .max(60_000);
            let request = crate::lots::CreateLiquidationRequest {
                title: format!("{} liquidation", bot.name),
                description: "Failed firm inventory sold by the House Liquidation Desk."
                    .to_string(),
                instances: unique_ids,
                start_price_cents: start,
                reserve_price_cents: None,
                buy_now_cents: Some(buy_now),
                duration_ms: duration,
                source: "liquidation:firm".to_string(),
                stacks: Vec::new(),
            };
            if self
                .create_liquidation_lot(&bot.actor_id, &request, now_ms)
                .is_ok()
            {
                lots_pending = 1;
            }
        }
        self.record_firm_bankruptcy(&bot.id, lots_pending, now_ms);
        self.bots.total_bankruptcies = self.bots.total_bankruptcies.saturating_add(1);
        self.archive_former_bot(firm_id, AgentStatus::Bankrupt, now_ms, true)
    }
}
