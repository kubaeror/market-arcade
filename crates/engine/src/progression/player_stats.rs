//! Lifetime per-profile progression counters used by unlock conditions and
//! live objective evaluation.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// quest objective live evaluation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PlayerStats {
    /// Lifetime realized trading P&L in cents.
    #[serde(default)]
    pub realized_profit_cents: i64,
    /// Lifetime vault purchase units/lines count.
    #[serde(default)]
    pub vault_purchase_count: u64,
    /// Lifetime vault buyback count.
    #[serde(default)]
    pub vault_buyback_count: u64,
    /// Lifetime trade-ups completed.
    #[serde(default)]
    pub trade_up_count: u64,
    /// Lifetime wanted fulfillments.
    #[serde(default)]
    pub wanted_fulfill_count: u64,
    /// Lifetime wanted ads posted.
    #[serde(default)]
    pub wanted_post_count: u64,
    /// Lifetime exchange trades.
    #[serde(default)]
    pub exchange_trade_count: u64,
    /// Lifetime exchange gross volume in cents.
    #[serde(default)]
    pub exchange_volume_cents: i64,
    /// Lifetime quiet trades settled.
    #[serde(default)]
    pub quiet_trade_count: u64,
    /// Lifetime quiet trades with leaks.
    #[serde(default)]
    pub quiet_leaked_count: u64,
    /// Lifetime quiet volume in cents.
    #[serde(default)]
    pub quiet_volume_cents: i64,
    /// Lifetime containers opened.
    #[serde(default)]
    pub open_containers_count: u64,
    /// Lifetime capsules opened.
    #[serde(default)]
    pub capsule_open_count: u64,
    /// Lifetime unique trade-up outputs that were knives/gloves.
    #[serde(default)]
    pub covert_trade_up_count: u64,
    /// Whether a four-of-a-kind sticker craft has been completed.
    #[serde(default)]
    pub sticker_craft_4x: bool,
    /// Lifetime stickers applied.
    #[serde(default)]
    pub stickers_applied: u64,
    /// Lifetime Armory Passes bought/activated.
    #[serde(default)]
    pub armory_pass_count: u64,
    /// Lifetime Armory Passes completed.
    #[serde(default)]
    pub armory_pass_completed_count: u64,
    /// Lifetime Armory credits earned (passes + quests).
    #[serde(default)]
    pub armory_credits_earned: u64,
    /// Lifetime Armory credits spent.
    #[serde(default)]
    pub armory_credits_spent: u64,
    /// Lifetime Armory redemptions.
    #[serde(default)]
    pub armory_redeem_count: u64,
    /// Lifetime prediction trades.
    #[serde(default)]
    pub prediction_trade_count: u64,
    /// Lifetime credit repayments.
    #[serde(default)]
    pub credit_repay_count: u64,
    /// Lifetime items moved into lockers.
    #[serde(default)]
    pub place_locker_count: u64,
    /// Lifetime resting orders placed.
    #[serde(default)]
    pub place_orders_count: u64,
    /// Lifetime articles read.
    #[serde(default)]
    pub read_article_count: u64,
    /// Lifetime rumor articles read.
    #[serde(default)]
    pub rumor_articles_read: u64,
    /// Lifetime witnessed events by event kind.
    #[serde(default)]
    pub witnessed_events: BTreeMap<String, u64>,
    /// Lifetime lot purchases.
    #[serde(default)]
    pub lot_buy_count: u64,
    /// Lifetime liquidation lot purchases.
    #[serde(default)]
    pub liquidation_lot_buy_count: u64,
    /// Lifetime auction wins.
    #[serde(default)]
    pub auction_win_count: u64,
    /// Lifetime market public fills (both sides).
    #[serde(default)]
    pub market_trade_count: u64,
    /// Lifetime traded volume in cents.
    #[serde(default)]
    pub trade_volume_cents: i64,
    /// Lifetime quests completed by category.
    #[serde(default)]
    pub completed_quests_by_category: BTreeMap<String, u64>,
    /// Whether the profile has joined a league.
    #[serde(default)]
    pub league_joined: bool,
    /// Highest observed float share in bps across SKUs.
    #[serde(default)]
    pub max_float_share_bps: i64,
}

impl PlayerStats {
    /// Increments the witnessed-event counter for `event_kind`.
    pub fn witness_event(&mut self, event_kind: &str) {
        *self
            .witnessed_events
            .entry(event_kind.to_string())
            .or_insert(0) += 1;
    }

    /// Number of witnessed events matching any kind in `kinds` (or all events
    /// when `kinds` is empty).
    #[must_use]
    pub fn witness_count(&self, kinds: Option<&[String]>) -> u64 {
        let Some(kinds) = kinds else {
            return self.witnessed_events.values().copied().sum();
        };
        kinds
            .iter()
            .map(|kind| self.witnessed_events.get(kind).copied().unwrap_or(0))
            .sum()
    }
}
