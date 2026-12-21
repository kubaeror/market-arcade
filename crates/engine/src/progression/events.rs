//! Typed progression events emitted by game systems and consumed by active
//! quest objectives, lifetime stats, contact unlocks and achievements.
//!
//! Existing systems emit signals at settlement points; Task 9/10/11 systems
//! can call the public `record_*` helpers for events (articles, witnessed
//! world events, predictions, credit repayments, league joins). Events never
//! mutate money or items by themselves; they only advance progression.

use domain::enums::ObjectiveKind;
use serde::{Deserialize, Serialize};

use super::achievements;
use super::contacts;
use super::quests;
use crate::world::World;

/// One progression event with typed metadata used by quest filters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct ProgressEvent {
    /// Objective-style event kind.
    pub kind: ObjectiveKind,
    /// Units counted (trades, opens, items moved, credits, …).
    pub quantity: u64,
    /// Gross value in cents (volume, trade notional, exchange volume).
    pub value_cents: i64,
    /// Realized P&L contribution in cents (signed).
    pub realized_cents: i64,
    /// SKU involved, when applicable.
    pub sku: Option<String>,
    /// Catalog category resolved from the SKU.
    pub category: Option<String>,
    /// Catalog rarity resolved from the SKU.
    pub rarity: Option<String>,
    /// Base item id resolved from the SKU.
    pub base_id: Option<String>,
    /// Wear code resolved from the SKU/instance.
    pub wear: Option<String>,
    /// Edition resolved from the SKU/instance.
    pub edition: Option<String>,
    /// Venue key (`market`, `vault_retail`, `vault_buyback`, `exchange`,
    /// `wanted`, `otc`, `quiet`, `bundle`, `auction`, `liquidation`).
    pub venue: Option<String>,
    /// Contact id or `trade_desk`.
    pub contact: Option<String>,
    /// Promo purchase flag.
    pub promo: bool,
    /// Mechanic/source label (`market`, `vault`, `quiet`, `container`,
    /// `armory`, `liquidation`, `trade_up`, `craft`, `wanted`, `lot`, …).
    /// For `realized_profit` events this is the primary sold-item provenance
    /// source, never the venue label.
    pub source: Option<String>,
    /// All sold-item provenance sources when a realized-profit event covers
    /// several items with different origins.
    #[serde(default)]
    pub sources: Vec<String>,
    /// World event kind for `witness_event` objectives.
    pub event_kind: Option<String>,
    /// Snapshot of active world event kinds at the time the event was
    /// recorded (used by non-witness `event_kinds` filters).
    #[serde(default)]
    pub active_event_kinds: Vec<String>,
    /// Container kind for `open_containers` filters.
    pub container_kind: Option<String>,
    /// Article channel for `read_article` filters.
    pub article_channel: Option<String>,
    /// Completed quest category for `complete_quests` filters.
    pub quest_category: Option<String>,
    /// Applied sticker count after the action.
    pub sticker_count: u8,
    /// Item float in micro-units.
    pub float_micro: Option<i64>,
    /// Whether a Quiet trade leaked.
    pub leaked: bool,
    /// Whether an article was a rumor article.
    pub rumor_article: bool,
    /// Whether a container was a capsule (for capsule open contact unlock).
    pub capsule: bool,
    /// Whether a trade-up output was a knife or gloves.
    pub knife_or_glove: bool,
    /// Whether a sticker craft completed a four-of-a-kind.
    pub four_of_kind: bool,
    /// Optional real UTC timestamp (falls back to world time).
    pub at_ms: Option<i64>,
}

impl ProgressEvent {
    /// Creates a minimal event of `kind` with `quantity`.
    #[must_use]
    pub fn new(kind: ObjectiveKind, quantity: u64) -> Self {
        Self {
            kind,
            quantity,
            value_cents: 0,
            realized_cents: 0,
            sku: None,
            category: None,
            rarity: None,
            base_id: None,
            wear: None,
            edition: None,
            venue: None,
            contact: None,
            promo: false,
            source: None,
            sources: Vec::new(),
            event_kind: None,
            active_event_kinds: Vec::new(),
            container_kind: None,
            article_channel: None,
            quest_category: None,
            sticker_count: 0,
            float_micro: None,
            leaked: false,
            rumor_article: false,
            capsule: false,
            knife_or_glove: false,
            four_of_kind: false,
            at_ms: None,
        }
    }

    /// Sets the involved SKU and derives catalog metadata.
    #[must_use]
    pub fn with_sku(mut self, sku: &str) -> Self {
        self.sku = Some(sku.to_string());
        self
    }

    /// Sets the venue key.
    #[must_use]
    pub fn with_venue(mut self, venue: &str) -> Self {
        self.venue = Some(venue.to_string());
        self
    }

    /// Sets the source label.
    #[must_use]
    pub fn with_source(mut self, source: &str) -> Self {
        self.source = Some(source.to_string());
        self
    }

    /// Sets the contact id/desk key.
    #[must_use]
    pub fn with_contact(mut self, contact: &str) -> Self {
        self.contact = Some(contact.to_string());
        self
    }

    /// Sets the gross value in cents.
    #[must_use]
    pub fn with_value(mut self, value_cents: i64) -> Self {
        self.value_cents = value_cents;
        self
    }

    /// Sets the realized P&L contribution.
    #[must_use]
    pub fn with_realized(mut self, realized_cents: i64) -> Self {
        self.realized_cents = realized_cents;
        self
    }

    /// Sets the real UTC timestamp used for notifications/journals.
    #[must_use]
    pub fn at(mut self, at_ms: i64) -> Self {
        self.at_ms = Some(at_ms);
        self
    }
}

impl World {
    /// Sets the current active world/flash/macro event kinds (Task 9 event
    /// director hook). Replaces the previous set; `&[]` clears all. Kinds are
    /// trimmed/deduplicated and sorted deterministically.
    pub fn set_active_event_kinds(&mut self, kinds: &[String]) {
        let mut next: Vec<String> = kinds
            .iter()
            .map(|kind| kind.trim().to_string())
            .filter(|kind| !kind.is_empty())
            .collect();
        next.sort();
        next.dedup();
        if self.progression.active_event_kinds != next {
            self.progression.active_event_kinds = next;
            self.revision = self.revision.saturating_add(1);
        }
    }

    /// Merges event kinds during world hydration/seeding without bumping the
    /// persisted world revision (existing kinds are preserved).
    pub(crate) fn merge_active_event_kinds_seeded(&mut self, kinds: &[String]) {
        let mut next: Vec<String> = self
            .progression
            .active_event_kinds
            .iter()
            .cloned()
            .chain(kinds.iter().map(|kind| kind.trim().to_string()))
            .filter(|kind| !kind.is_empty())
            .collect();
        next.sort();
        next.dedup();
        self.progression.active_event_kinds = next;
    }

    /// Activates one event kind while preserving other active kinds.
    pub fn activate_event_kind(&mut self, kind: &str) {
        let trimmed = kind.trim();
        if trimmed.is_empty() {
            return;
        }
        if !self
            .progression
            .active_event_kinds
            .iter()
            .any(|active| active == trimmed)
        {
            self.progression
                .active_event_kinds
                .push(trimmed.to_string());
            self.progression.active_event_kinds.sort();
            self.revision = self.revision.saturating_add(1);
        }
    }

    /// Deactivates one event kind.
    pub fn deactivate_event_kind(&mut self, kind: &str) {
        let trimmed = kind.trim();
        let before = self.progression.active_event_kinds.len();
        self.progression
            .active_event_kinds
            .retain(|active| active != trimmed);
        if self.progression.active_event_kinds.len() != before {
            self.revision = self.revision.saturating_add(1);
        }
    }

    /// Clears all active event kinds.
    pub fn clear_active_event_kinds(&mut self) {
        if !self.progression.active_event_kinds.is_empty() {
            self.progression.active_event_kinds.clear();
            self.revision = self.revision.saturating_add(1);
        }
    }

    /// Current active event kinds snapshot.
    #[must_use]
    pub fn active_event_kinds(&self) -> Vec<String> {
        self.progression.active_event_kinds.clone()
    }

    fn enrich_event(&self, event: &mut ProgressEvent) {
        if event.active_event_kinds.is_empty() {
            event
                .active_event_kinds
                .clone_from(&self.progression.active_event_kinds);
        }
        if let Some(sku) = event.sku.clone()
            && let Some(meta) = self.catalog.sku(&sku)
        {
            event.category.get_or_insert_with(|| meta.category.clone());
            event.rarity.get_or_insert_with(|| meta.rarity.clone());
            event.base_id.get_or_insert_with(|| meta.base_id.clone());
            if event.wear.is_none() {
                event.wear.clone_from(&meta.wear);
            }
            if event.edition.is_none() {
                event.edition.clone_from(&meta.edition);
            }
        }
    }

    /// Emits a progression event for `profile_id`, advancing lifetime stats,
    /// active quest objectives, live objectives, contact unlocks and
    /// achievements. Does not bump the world revision; mutating callers bump
    /// it as part of their command.
    #[allow(clippy::too_many_lines)]
    pub fn record_progress_event(&mut self, profile_id: &str, mut event: ProgressEvent) {
        if self.profile(profile_id).is_none() {
            return;
        }
        if event.kind != ObjectiveKind::LeagueJoin {
            self.record_profile_action(profile_id, "progress");
        }
        self.enrich_event(&mut event);
        let at_ms = event.at_ms.unwrap_or(self.world_time_ms);
        if let Ok(state) = self.ensure_progression_mut(profile_id) {
            update_stats(state, &mut event);
        }
        let share = contacts::profile_max_float_share_bps(self, profile_id);
        if let Some(state) = self.player_progression_mut(profile_id) {
            state.stats.max_float_share_bps = state.stats.max_float_share_bps.max(share);
        }
        quests::ensure_auto_quests(self, profile_id, at_ms);
        // Queue the event plus synthetic quest-completion events.
        let mut queue = std::collections::VecDeque::new();
        queue.push_back(event);
        let mut guard = 0;
        while let Some(current) = queue.pop_front() {
            guard += 1;
            if guard > 32 {
                break;
            }
            let completions = quests::apply_progress_event(self, profile_id, &current, at_ms);
            for (quest_id, category) in completions {
                let mut synth = ProgressEvent::new(ObjectiveKind::CompleteQuests, 1);
                synth.quest_category = Some(category);
                synth.at_ms = Some(at_ms);
                let _ = quest_id;
                queue.push_back(synth);
            }
        }
        quests::refresh_live_quests(self, profile_id, at_ms);
        contacts::evaluate_contact_unlocks(self, profile_id, at_ms);
        achievements::evaluate_achievements(self, profile_id, at_ms);
    }

    /// Records a newsroom/Gazette article read (Task 9 calls this; also used
    /// by onboarding). `channel` must be a content news channel key.
    pub fn record_article_read(&mut self, profile_id: &str, channel: &str, rumor: bool) {
        let mut event = ProgressEvent::new(ObjectiveKind::ReadArticle, 1);
        event.article_channel = Some(channel.to_string());
        event.rumor_article = rumor;
        self.record_progress_event(profile_id, event);
        self.revision = self.revision.saturating_add(1);
    }

    /// Records that a profile witnessed an active world event of `kind`
    /// (Task 9/11 call this when a scheduled/flash/macro event is active).
    pub fn record_event_witness(&mut self, profile_id: &str, event_kind: &str) {
        let mut event = ProgressEvent::new(ObjectiveKind::WitnessEvent, 1);
        event.event_kind = Some(event_kind.to_string());
        self.record_progress_event(profile_id, event);
        self.revision = self.revision.saturating_add(1);
    }

    /// Records a prediction market trade (Task 10 calls this).
    pub fn record_prediction_trade(&mut self, profile_id: &str, qty: u64) {
        let event = ProgressEvent::new(ObjectiveKind::PredictionTrade, qty.max(1));
        self.record_progress_event(profile_id, event);
        self.revision = self.revision.saturating_add(1);
    }

    /// Records a credit repayment (Task 10 calls this).
    pub fn record_credit_repay(&mut self, profile_id: &str, qty: u64) {
        let event = ProgressEvent::new(ObjectiveKind::CreditRepay, qty.max(1));
        self.record_progress_event(profile_id, event);
        self.revision = self.revision.saturating_add(1);
    }

    /// Records that a profile joined a league (Task 9 calls this).
    pub fn record_league_join(&mut self, profile_id: &str) {
        let event = ProgressEvent::new(ObjectiveKind::LeagueJoin, 1);
        self.record_progress_event(profile_id, event);
        self.revision = self.revision.saturating_add(1);
    }

    /// Returns whether any quest record is open for profile (test helper).
    #[must_use]
    pub fn has_open_quests(&self, profile_id: &str) -> bool {
        self.player_progression(profile_id)
            .is_some_and(|state| state.quests.values().any(|record| record.status.is_open()))
    }
}

#[allow(clippy::too_many_lines)]
fn update_stats(state: &mut super::state::PlayerProgression, event: &mut ProgressEvent) {
    use ObjectiveKind::{
        ApplySticker, ArmoryCredits, ArmoryPass, ArmoryRedeem, AuctionWin, CreditRepay,
        ExchangeTrade, LeagueJoin, LotBuy, OpenContainers, PlaceLocker, PlaceOrders,
        PredictionTrade, QuietTrade, ReadArticle, RealizedProfit, TradeCount, TradeUp, TradeVolume,
        VaultBuyback, VaultPurchase, WantedFulfill, WantedPost, WitnessEvent,
    };
    let qty = event.quantity;
    match event.kind {
        TradeCount => {
            if event.venue.as_deref() == Some("market") {
                state.stats.market_trade_count = state.stats.market_trade_count.saturating_add(qty);
            }
        }
        TradeVolume => {
            state.stats.trade_volume_cents = state
                .stats
                .trade_volume_cents
                .saturating_add(event.value_cents.max(0));
        }
        RealizedProfit => {
            state.stats.realized_profit_cents = state
                .stats
                .realized_profit_cents
                .saturating_add(event.realized_cents);
        }
        VaultPurchase => {
            state.stats.vault_purchase_count = state.stats.vault_purchase_count.saturating_add(qty);
        }
        VaultBuyback => {
            state.stats.vault_buyback_count = state.stats.vault_buyback_count.saturating_add(qty);
        }
        TradeUp => {
            state.stats.trade_up_count = state.stats.trade_up_count.saturating_add(qty);
            if event.knife_or_glove {
                state.stats.covert_trade_up_count =
                    state.stats.covert_trade_up_count.saturating_add(qty);
            }
        }
        WantedFulfill => {
            state.stats.wanted_fulfill_count = state.stats.wanted_fulfill_count.saturating_add(qty);
        }
        WantedPost => {
            state.stats.wanted_post_count = state.stats.wanted_post_count.saturating_add(qty);
        }
        ExchangeTrade => {
            state.stats.exchange_trade_count = state.stats.exchange_trade_count.saturating_add(qty);
            state.stats.exchange_volume_cents = state
                .stats
                .exchange_volume_cents
                .saturating_add(event.value_cents.max(0));
        }
        QuietTrade => {
            state.stats.quiet_trade_count = state.stats.quiet_trade_count.saturating_add(qty);
            state.stats.quiet_volume_cents = state
                .stats
                .quiet_volume_cents
                .saturating_add(event.value_cents.max(0));
            if event.leaked {
                state.stats.quiet_leaked_count = state.stats.quiet_leaked_count.saturating_add(qty);
            }
        }
        OpenContainers => {
            state.stats.open_containers_count =
                state.stats.open_containers_count.saturating_add(qty);
            if event.capsule {
                state.stats.capsule_open_count = state.stats.capsule_open_count.saturating_add(qty);
            }
        }
        ApplySticker => {
            state.stats.stickers_applied = state.stats.stickers_applied.saturating_add(qty);
            if event.four_of_kind {
                state.stats.sticker_craft_4x = true;
            }
        }
        ArmoryPass => {
            state.stats.armory_pass_count = state.stats.armory_pass_count.saturating_add(qty);
        }
        ArmoryCredits => {
            state.stats.armory_credits_earned =
                state.stats.armory_credits_earned.saturating_add(qty);
        }
        ArmoryRedeem => {
            state.stats.armory_redeem_count = state.stats.armory_redeem_count.saturating_add(qty);
            state.stats.armory_credits_spent = state
                .stats
                .armory_credits_spent
                .saturating_add(u64::try_from(event.value_cents.max(0)).unwrap_or(0));
        }
        PredictionTrade => {
            state.stats.prediction_trade_count =
                state.stats.prediction_trade_count.saturating_add(qty);
        }
        CreditRepay => {
            state.stats.credit_repay_count = state.stats.credit_repay_count.saturating_add(qty);
        }
        PlaceLocker => {
            state.stats.place_locker_count = state.stats.place_locker_count.saturating_add(qty);
        }
        PlaceOrders => {
            state.stats.place_orders_count = state.stats.place_orders_count.saturating_add(qty);
        }
        ReadArticle => {
            state.stats.read_article_count = state.stats.read_article_count.saturating_add(qty);
            if event.rumor_article || event.article_channel.as_deref() == Some("newsroom_headlines")
            {
                state.stats.rumor_articles_read =
                    state.stats.rumor_articles_read.saturating_add(qty);
            }
        }
        WitnessEvent => {
            if let Some(kind) = event.event_kind.clone() {
                for _ in 0..qty.max(1) {
                    state.stats.witness_event(&kind);
                }
            }
        }
        LotBuy => {
            state.stats.lot_buy_count = state.stats.lot_buy_count.saturating_add(qty);
            if event.source.as_deref() == Some("liquidation") {
                state.stats.liquidation_lot_buy_count =
                    state.stats.liquidation_lot_buy_count.saturating_add(qty);
            }
        }
        AuctionWin => {
            state.stats.auction_win_count = state.stats.auction_win_count.saturating_add(qty);
        }
        LeagueJoin => {
            state.stats.league_joined = true;
        }
        _ => {}
    }
}
