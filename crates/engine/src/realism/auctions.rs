use domain::enums::Wallet;

use crate::economy::transfers::public_actor_label;
use crate::valuation::mul_div_sat;
use crate::world::World;

use super::signed_bps;
use super::types::{AuctionBidPlan, AuctionStrategyEvent, MAX_AUCTION_EVENTS};

impl World {
    /// Deterministic shaded/sniping bid plan for one auction/liquidation lot.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn plan_auction_bid(
        &self,
        actor_id: &str,
        lot_id: &str,
        now_ms: i64,
    ) -> Option<AuctionBidPlan> {
        if !self.realism_enabled() || !self.rules.simulation.realism.auction_strategy_enabled {
            return None;
        }
        let lot = self.lots.lots.get(lot_id)?;
        if !lot.is_live() || matches!(lot.kind, crate::lots::LotKind::BundleBuyNow) {
            return None;
        }
        let end_at = lot.end_at_ms;
        if now_ms >= end_at {
            return None;
        }
        if lot.owner_id == actor_id || lot.owner_profile_id.as_deref() == Some(actor_id) {
            return None;
        }
        let profile_ok = self.profile(actor_id).is_some();
        let bot = self.bot_firm_for_actor(actor_id);
        if !profile_ok && bot.is_none() && !self.venue_accounts.accounts.contains_key(actor_id) {
            return None;
        }
        if !self.venue_account_exists(actor_id, Wallet::Vault) {
            return None;
        }
        let archetype = bot.map_or("profile".to_string(), |bot| bot.archetype.clone());
        let min_bid = self.lot_min_next_bid(lot).max(1);
        let fvm: i64 = lot
            .items
            .iter()
            .map(|item| {
                let unit = self.venue_unit_fvm_cents(&item.sku, item.instance_id.as_deref());
                if item.kind == "instance" {
                    unit
                } else {
                    unit.saturating_mul(i64::try_from(item.qty).unwrap_or(i64::MAX))
                }
            })
            .fold(0i64, i64::saturating_add)
            .max(min_bid);
        let max_mult = match archetype.as_str() {
            "sniper" => 10_000,
            "flipper" => 9_200,
            "whale" => 9_800,
            "collector_fund" => 10_500,
            _ => 9_500,
        };
        let mut reservation = mul_div_sat(fvm, max_mult, 10_000).max(min_bid);
        if self.profile(actor_id).is_none() && self.lot_has_promo_guard(lot) {
            reservation = reservation.min(self.bot_lot_max_buy_price(lot, 9_500).max(min_bid));
        }
        let balance = self.venue_balance(actor_id, Wallet::Vault).max(0);
        reservation = reservation.min(balance);
        if reservation < min_bid {
            return None;
        }
        let anti_snipe_ms =
            i64::try_from(self.rules.lot_house.anti_snipe_window_ms).unwrap_or(300_000);
        let remaining_ms = end_at.saturating_sub(now_ms);
        let snipe_window = remaining_ms <= anti_snipe_ms;
        let cfg = self.rules.simulation.realism.clone();
        let shade_cap = i64::try_from(cfg.auction_snipe_shade_bps.min(1_000)).unwrap_or(250);
        let aggressive = matches!(archetype.as_str(), "sniper" | "whale");
        let deterministic_shade = if snipe_window && aggressive {
            0
        } else {
            let raw = signed_bps(
                self.seed,
                "auction_shade",
                &format!("{lot_id}:{actor_id}:{}", now_ms / 1000),
                shade_cap / 2,
            )
            .unsigned_abs();
            i64::try_from(raw.min(shade_cap.unsigned_abs())).unwrap_or(0)
        };
        let shade_cents = mul_div_sat(reservation, deterministic_shade, 10_000);
        let planned = reservation.saturating_sub(shade_cents).max(min_bid);
        let actual_shade = if reservation > 0 {
            mul_div_sat(reservation.saturating_sub(planned), 10_000, reservation)
                .clamp(0, shade_cap)
        } else {
            0
        };
        let strategy = if snipe_window { "snipe" } else { "shade" }.to_string();
        Some(AuctionBidPlan {
            lot_id: lot.id.clone(),
            actor_id: actor_id.to_string(),
            strategy,
            min_bid_cents: min_bid,
            bid_cents: planned,
            shade_bps: actual_shade,
            snipe_window,
        })
    }

    /// Runs one bounded, deterministic auction sniping/bid-shading tick across
    /// active agents with live lots. Returns the number of bids placed.
    #[allow(clippy::too_many_lines)]
    pub fn run_auction_strategy_tick(&mut self, now_ms: i64) -> usize {
        if !self.realism_enabled() || !self.rules.simulation.realism.auction_strategy_enabled {
            return 0;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        if self.realism.auction.last_tick == Some(tick) {
            return 0;
        }
        self.realism.auction.last_tick = Some(tick);
        let cfg = self.rules.simulation.realism.clone();
        let max_events = usize::try_from(cfg.max_auction_events)
            .unwrap_or(MAX_AUCTION_EVENTS)
            .min(MAX_AUCTION_EVENTS);
        if max_events == 0 {
            return 0;
        }
        // `lots.lots` is a BTreeMap keyed by lot id, so iteration is already
        // ordered by id; only the first 8 live non-buy-now lots are needed.
        let live_lots: Vec<(String, i64)> = self
            .lots
            .lots
            .values()
            .filter(|lot| lot.is_live() && !matches!(lot.kind, crate::lots::LotKind::BundleBuyNow))
            .take(8)
            .map(|lot| (lot.id.clone(), lot.end_at_ms))
            .collect();
        if live_lots.is_empty() {
            return 0;
        }
        let is_bidder = |bot: &crate::sim::bots::BotFirm| {
            bot.is_active()
                && matches!(
                    bot.archetype.as_str(),
                    "sniper" | "flipper" | "whale" | "collector_fund"
                )
        };
        let mut bidder_count = 0usize;
        let mut sniper_position = None;
        for bot in self.bots.bots.values().filter(|bot| is_bidder(bot)) {
            if sniper_position.is_none() && bot.archetype == "sniper" {
                sniper_position = Some(bidder_count);
            }
            bidder_count += 1;
        }
        if bidder_count == 0 {
            return 0;
        }
        let mut lot_bidders: Vec<Option<usize>> = Vec::with_capacity(live_lots.len());
        let mut needed_bidders: std::collections::BTreeMap<usize, (String, String)> =
            std::collections::BTreeMap::new();
        for (index, (_, end_at_ms)) in live_lots.iter().enumerate() {
            if now_ms >= *end_at_ms {
                lot_bidders.push(None);
                continue;
            }
            // Prefer snipers close to the end, otherwise rotate archetypes.
            let bidder_index = if *end_at_ms - now_ms <= 600_000 {
                sniper_position.unwrap_or(index % bidder_count)
            } else {
                (index
                    + usize::try_from(tick % u64::try_from(bidder_count).unwrap_or(1)).unwrap_or(0))
                    % bidder_count
            };
            needed_bidders.insert(bidder_index, (String::new(), String::new()));
            lot_bidders.push(Some(bidder_index));
        }
        if let Some(max_needed) = needed_bidders.keys().next_back().copied() {
            for (position, bot) in self
                .bots
                .bots
                .values()
                .filter(|bot| is_bidder(bot))
                .enumerate()
            {
                if position > max_needed {
                    break;
                }
                if let Some(slot) = needed_bidders.get_mut(&position) {
                    slot.0.clone_from(&bot.actor_id);
                    slot.1.clone_from(&bot.archetype);
                }
            }
        }
        let mut placed = 0usize;
        for (index, (lot_id, end_at_ms)) in live_lots.iter().enumerate() {
            if self.realism.auction.events.len() >= max_events && placed >= max_events {
                break;
            }
            let Some(bidder_index) = lot_bidders[index] else {
                continue;
            };
            // Use the current tick time (never a synthetic time near lot end),
            // so sniping decisions, event timestamps and ledger entries are
            // based on actual world time and never future-dated.
            let remaining_now = now_ms;
            let _ = end_at_ms;
            let Some((actor_id, archetype)) = needed_bidders.get(&bidder_index) else {
                continue;
            };
            let Some(plan) = self.plan_auction_bid(actor_id, lot_id, remaining_now) else {
                continue;
            };
            if self
                .place_lot_bid(actor_id, lot_id, plan.bid_cents, remaining_now)
                .is_ok()
            {
                let event_id = self.realism.auction.next_event_id.max(1);
                self.realism.auction.next_event_id = event_id.saturating_add(1);
                let actor_label = public_actor_label(self, actor_id);
                self.realism.auction.events.push(AuctionStrategyEvent {
                    id: event_id,
                    lot_id: lot_id.clone(),
                    actor_label,
                    archetype: archetype.clone(),
                    strategy: plan.strategy.clone(),
                    bid_cents: plan.bid_cents,
                    min_bid_cents: plan.min_bid_cents,
                    shade_bps: plan.shade_bps,
                    snipe_window: plan.snipe_window,
                    at_ms: remaining_now,
                });
                if self.realism.auction.events.len() > max_events {
                    let overflow = self.realism.auction.events.len() - max_events;
                    self.realism.auction.events.drain(0..overflow);
                }
                self.realism.auction.total_bids = self.realism.auction.total_bids.saturating_add(1);
                placed += 1;
                self.revision = self.revision.saturating_add(1);
            }
        }
        placed
    }

    /// Public auction strategy view.
    #[must_use]
    pub fn auction_strategy_view(&self) -> (Vec<AuctionStrategyEvent>, bool) {
        if !self.realism_enabled() || !self.rules.simulation.realism.auction_strategy_enabled {
            return (Vec::new(), false);
        }
        (self.realism.auction.events.clone(), true)
    }
}
