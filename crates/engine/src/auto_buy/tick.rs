use domain::format_usd_cents;

use super::matching::auto_buy_trigger_from_trade;
use super::model::{AutoBuyFillRequest, MAX_AUTO_BUY_TRIGGERS_PER_RULE};

impl crate::world::World {
    /// Deterministic auto-buy hook run once per tick boundary (called after
    /// the Market Maker requote inside `on_market_tick`). Idempotent per tick
    /// index and safe across catch-up/restart/hydration.
    #[allow(clippy::too_many_lines)]
    pub fn on_auto_buy_tick(&mut self, tick_end_ms: i64) {
        if !self.auto_buy.has_rules() {
            return;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self
            .auto_buy
            .last_tick_index
            .is_some_and(|last| tick_index <= last)
        {
            return;
        }
        self.auto_buy.last_tick_index = Some(tick_index);
        let profile_ids: Vec<String> = self.auto_buy.profiles.keys().cloned().collect();
        let mut changed = false;
        for profile_id in profile_ids {
            if self
                .profile(&profile_id)
                .is_none_or(|profile| profile.retired)
            {
                continue;
            }
            let rule_ids: Vec<String> = self
                .auto_buy
                .profiles
                .get(&profile_id)
                .map(|rules| rules.keys().cloned().collect())
                .unwrap_or_default();
            for rule_id in rule_ids {
                let Some(rule) = self
                    .auto_buy
                    .profiles
                    .get(&profile_id)
                    .and_then(|rules| rules.get(&rule_id))
                    .cloned()
                else {
                    continue;
                };
                if !rule.enabled {
                    continue;
                }
                if rule.is_exhausted_or_expired(tick_end_ms) {
                    if let Some(stored) = self
                        .auto_buy
                        .profiles
                        .get_mut(&profile_id)
                        .and_then(|rules| rules.get_mut(&rule_id))
                    {
                        stored.enabled = false;
                        stored.updated_at_ms = tick_end_ms;
                        changed = true;
                    }
                    continue;
                }
                if let Some(last) = rule.last_trigger_at_ms
                    && (last == tick_end_ms
                        || last.saturating_add(rule.cooldown_ms.max(0)) > tick_end_ms)
                {
                    continue;
                }
                let Some(choice) = self.select_auto_buy_candidate(&profile_id, &rule) else {
                    continue;
                };
                let request = AutoBuyFillRequest {
                    buyer_id: profile_id.clone(),
                    maker_order_id: choice.order_id.clone(),
                    qty: choice.qty,
                    max_price_cents: rule.max_unit_price_cents,
                    now_ms: tick_end_ms,
                };
                let Ok(trade) = self.execute_auto_buy_fill(&request) else {
                    continue;
                };
                let display_name = self.player_item_name(&trade.sku);
                let world_time_ms = self.world_time_ms;
                let notice = {
                    let Some(stored) = self
                        .auto_buy
                        .profiles
                        .get_mut(&profile_id)
                        .and_then(|rules| rules.get_mut(&rule_id))
                    else {
                        continue;
                    };
                    stored.spent_cents = stored.spent_cents.saturating_add(trade.gross_cents);
                    stored.filled_qty = stored.filled_qty.saturating_add(trade.qty);
                    stored.last_trigger_at_ms = Some(tick_end_ms);
                    stored.trigger_count = stored.trigger_count.saturating_add(1);
                    stored.updated_at_ms = tick_end_ms;
                    stored.triggers.push(auto_buy_trigger_from_trade(
                        &trade,
                        tick_end_ms,
                        tick_index,
                    ));
                    if stored.triggers.len() > MAX_AUTO_BUY_TRIGGERS_PER_RULE {
                        let excess = stored.triggers.len() - MAX_AUTO_BUY_TRIGGERS_PER_RULE;
                        stored.triggers.drain(0..excess);
                    }
                    let auto_disabled = stored.is_exhausted_or_expired(tick_end_ms);
                    if auto_disabled {
                        stored.enabled = false;
                    }
                    let remaining_budget = stored.remaining_budget_cents();
                    let remaining_qty = stored.remaining_qty();
                    let label = stored.label.clone();
                    let disabled_note = if auto_disabled {
                        if stored
                            .expires_at_ms
                            .is_some_and(|expiry| tick_end_ms >= expiry)
                        {
                            " Rule paused: expiry reached."
                        } else if stored.filled_qty >= stored.total_qty {
                            " Rule paused: quantity limit reached."
                        } else {
                            " Rule paused: budget exhausted."
                        }
                    } else {
                        ""
                    };
                    let message = format!(
                        "Auto-buy \"{label}\" bought {} x {} at {} ({} gross). Remaining budget {}, remaining quantity {}.{}",
                        trade.qty,
                        display_name,
                        format_usd_cents(trade.unit_price_cents),
                        format_usd_cents(trade.gross_cents),
                        format_usd_cents(remaining_budget),
                        remaining_qty,
                        disabled_note
                    );
                    let journal = format!(
                        "Sniper rule \"{label}\" bought {} x {} at {} (order {}).",
                        trade.qty,
                        display_name,
                        format_usd_cents(trade.unit_price_cents),
                        trade.order_id.as_deref().unwrap_or("-")
                    );
                    (format!("Auto-buy filled: {display_name}"), message, journal)
                };
                if let Some(profile) = self.profile_mut(&profile_id) {
                    let (title, message, journal) = notice;
                    profile.push_notification(
                        tick_end_ms,
                        world_time_ms,
                        "auto_buy_fill",
                        &title,
                        &message,
                    );
                    profile.push_journal(tick_end_ms, world_time_ms, "auto_buy_fill", &journal);
                }
                changed = true;
            }
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
    }
}
