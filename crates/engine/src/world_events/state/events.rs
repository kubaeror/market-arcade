//! Persistent state for world events, macro policies, newsroom, Gazette,
//! wires, rumors, triggers, obituaries and firm reports.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::super::content::EventsContent;
use super::booms::{BoomRecord, BoomRuntime};
use super::news::{
    BotTrigger, FirmReportRecord, GazetteIssue, NewsArticle, NewsCursors, ObituaryRecord,
    PendingWireEvent, WireEntry,
};
use super::signals::SignalBoardState;

/// Maximum stored event instances (active + recent history).
pub const MAX_WORLD_EVENTS: usize = 400;
/// Maximum stored newsroom articles.
pub const MAX_NEWS_ARTICLES: usize = 1_200;
/// Maximum stored wire feed entries.
pub const MAX_WIRE_ENTRIES: usize = 1_200;
/// Maximum stored rumors.
pub const MAX_RUMORS: usize = 200;
/// Maximum archived Gazette issues (oldest dropped).
pub const MAX_GAZETTE_ISSUES: usize = 104;
/// Maximum pending bot trigger records.
pub const MAX_BOT_TRIGGERS: usize = 200;
/// Maximum stored rival actions per profile/global list.
pub const MAX_RIVALRY_ACTIONS: usize = 1_200;
/// Maximum stored rival inbox messages.
pub const MAX_RIVAL_MESSAGES: usize = 500;
/// Maximum stored rival challenges.
pub const MAX_RIVAL_CHALLENGES: usize = 500;
/// Maximum stored obituary records.
pub const MAX_OBITUARIES: usize = 200;
/// Maximum stored weekly firm reports.
pub const MAX_FIRM_REPORTS: usize = 400;
/// Maximum stored pending captured wire events.
pub const MAX_PENDING_WIRE_EVENTS: usize = 300;
/// Maximum retained daily market recap cards.
pub const MAX_DAILY_RECAPS: usize = 14;

/// One daily market recap card generated at day boundary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DailyRecap {
    /// Game day index covered by this recap.
    #[serde(default)]
    pub day_index: u64,
    /// Game time when the recap was generated.
    #[serde(default)]
    pub world_time_ms: i64,
    /// Market regime label at the boundary.
    #[serde(default)]
    pub regime: String,
    /// V730 index value in micros.
    #[serde(default)]
    pub index_value_micros: i64,
    /// 24h index change in bps.
    #[serde(default)]
    pub change_24h_bps: i64,
    /// 24h public tape volume in cents.
    #[serde(default)]
    pub volume_gross_cents: i64,
    /// Active event names at the boundary.
    #[serde(default)]
    pub active_events: Vec<String>,
    /// Active boom kinds at the boundary.
    #[serde(default)]
    pub active_boom_kinds: Vec<String>,
    /// Top absolute mover SKU, when any.
    #[serde(default)]
    pub top_mover_sku: Option<String>,
    /// Top absolute mover display name, when any.
    #[serde(default)]
    pub top_mover_name: Option<String>,
    /// Top mover 24h change in bps.
    #[serde(default)]
    pub top_mover_change_bps: i64,
    /// One-line recap headline.
    #[serde(default)]
    pub headline: String,
}

/// World events subsystem state (stored in `World::world_events`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct WorldEventsState {
    #[serde(default)]
    pub content: EventsContent,
    #[serde(default)]
    pub initialized: bool,
    #[serde(default)]
    pub epoch_week_index: u64,
    #[serde(default = "one")]
    pub next_event_serial: u64,
    #[serde(default)]
    pub events: Vec<WorldEvent>,
    #[serde(default)]
    pub cooldowns: BTreeMap<String, i64>,
    #[serde(default)]
    pub last_director_slot: Option<i64>,
    #[serde(default)]
    pub last_world_period: BTreeMap<String, i64>,
    #[serde(default)]
    pub last_tick_index: Option<u64>,
    #[serde(default)]
    pub last_day_index: Option<u64>,
    #[serde(default)]
    pub last_week_index: Option<u64>,
    #[serde(default)]
    pub macro_state: MacroState,
    #[serde(default)]
    pub rumors: Vec<RumorRecord>,
    #[serde(default = "one")]
    pub next_rumor_serial: u64,
    #[serde(default)]
    pub articles: Vec<NewsArticle>,
    #[serde(default = "one")]
    pub next_article_serial: u64,
    #[serde(default)]
    pub wires: Vec<WireEntry>,
    #[serde(default = "one")]
    pub next_wire_serial: u64,
    #[serde(default)]
    pub gazette_issues: Vec<GazetteIssue>,
    #[serde(default)]
    pub discontinued_containers: BTreeSet<String>,
    #[serde(default)]
    pub pending_bot_triggers: Vec<BotTrigger>,
    #[serde(default = "one")]
    pub next_trigger_serial: u64,
    #[serde(default)]
    pub obituaries: Vec<ObituaryRecord>,
    #[serde(default = "one")]
    pub next_obituary_serial: u64,
    #[serde(default)]
    pub firm_reports: Vec<FirmReportRecord>,
    #[serde(default = "one")]
    pub next_report_serial: u64,
    #[serde(default)]
    pub cursors: NewsCursors,
    #[serde(default)]
    pub pending_wire_events: Vec<PendingWireEvent>,
    #[serde(default = "one")]
    pub next_pending_wire_serial: u64,
    /// Active category/collection booms (Batch P deterministic scheduler).
    #[serde(default)]
    pub active_booms: Vec<BoomRuntime>,
    /// Bounded boom history (most recent last).
    #[serde(default)]
    pub boom_history: Vec<BoomRecord>,
    /// Next boom serial.
    #[serde(default = "one")]
    pub next_boom_serial: u64,
    /// Last scheduled boom start time.
    #[serde(default)]
    pub last_boom_started_ms: Option<i64>,
    /// Next scheduled boom due time.
    #[serde(default)]
    pub next_boom_due_ms: Option<i64>,
    /// Per-template boom cooldowns.
    #[serde(default)]
    pub boom_cooldowns: BTreeMap<String, i64>,
    /// Whether first-boom bootstrap has been evaluated.
    #[serde(default)]
    pub boom_bootstrapped: bool,
    /// Last game day for which the guaranteed daily director beat ran.
    #[serde(default)]
    pub last_daily_beat_day: Option<u64>,
    /// Bounded daily market recap cards (most recent last).
    #[serde(default)]
    pub daily_recaps: Vec<DailyRecap>,
    /// World event ids already announced via event-start notifications.
    #[serde(default)]
    pub event_start_notified: BTreeSet<String>,
    /// Boom ids already announced via boom-start notifications.
    #[serde(default)]
    pub boom_start_notified: BTreeSet<String>,
    /// Campaign ids already announced via promo-start notifications.
    #[serde(default)]
    pub campaign_start_notified: BTreeSet<String>,
    /// Signal diffusion board (T53): bounded public signal retention and
    /// per-agent pending deliveries.
    #[serde(default)]
    pub signals: SignalBoardState,
    /// Event ids whose real channels were already applied (double-application
    /// guard for event supply/demand hooks).
    #[serde(default)]
    pub applied_event_ids: BTreeSet<String>,
}

const fn one() -> u64 {
    1
}

impl WorldEventsState {
    #[must_use]
    pub fn active_events(&self, now_ms: i64) -> Vec<&WorldEvent> {
        self.events
            .iter()
            .filter(|event| event.is_active(now_ms))
            .collect()
    }

    #[must_use]
    pub fn active_event(&self, id: &str) -> Option<&WorldEvent> {
        self.events.iter().find(|event| event.id == id)
    }

    /// Drops start-notification idempotency ids no longer present in retained
    /// event/boom history so the sets stay bounded on long worlds.
    pub fn prune_start_notified(&mut self) {
        let events = &self.events;
        self.event_start_notified
            .retain(|id| events.iter().any(|event| &event.id == id));
        let active_booms = &self.active_booms;
        let boom_history = &self.boom_history;
        self.boom_start_notified.retain(|id| {
            active_booms.iter().any(|boom| &boom.id == id)
                || boom_history.iter().any(|boom| &boom.id == id)
        });
    }

    /// Prunes the event double-application guard to retained event history.
    pub fn prune_applied_event_ids(&mut self) {
        let events = &self.events;
        self.applied_event_ids
            .retain(|id| events.iter().any(|event| &event.id == id));
    }

    #[must_use]
    pub fn has_active_kind(&self, kind: &str, now_ms: i64) -> bool {
        self.events
            .iter()
            .any(|event| event.kind == kind && event.is_active(now_ms))
    }

    #[must_use]
    pub fn has_active_flag(&self, flag: &str, now_ms: i64) -> bool {
        self.events.iter().any(|event| {
            event.is_active(now_ms)
                && (event.kind == flag || event.effects.flags.iter().any(|value| value == flag))
        })
    }
}

/// One active or historical flash/macro/world event instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldEvent {
    pub id: String,
    pub template_id: String,
    pub kind: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    /// `world`, `flash` or `macro`.
    pub tier: String,
    /// `schedule`, `director` or `manual`.
    pub source: String,
    pub start_at_ms: i64,
    pub end_at_ms: i64,
    pub announced_at_ms: i64,
    #[serde(default)]
    pub params: Value,
    #[serde(default)]
    pub targets: Vec<String>,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub headline: String,
    #[serde(default)]
    pub effects: EventEffects,
    #[serde(default)]
    pub news_id: Option<String>,
    #[serde(default)]
    pub finalized: bool,
    /// Linked active boom runtime id when this event is a boom/bust.
    #[serde(default)]
    pub boom_id: Option<String>,
}

impl WorldEvent {
    #[must_use]
    pub fn is_active(&self, now_ms: i64) -> bool {
        !self.finalized && now_ms >= self.start_at_ms && now_ms < self.end_at_ms
    }
    #[must_use]
    pub fn status(&self, now_ms: i64) -> &'static str {
        if self.finalized || now_ms >= self.end_at_ms {
            "ended"
        } else if now_ms >= self.start_at_ms {
            "active"
        } else {
            "scheduled"
        }
    }
}

/// Concrete channels applied by an event instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EventEffects {
    #[serde(default)]
    pub attention_bps: i64,
    #[serde(default)]
    pub demand_bps: i64,
    #[serde(default)]
    pub reference_shock_bps: i64,
    #[serde(default)]
    pub external_demand_multiplier_bps: i64,
    #[serde(default = "ten_thousand")]
    pub trade_lock_multiplier_bps: i64,
    #[serde(default)]
    pub market_fee_cut_bps: i64,
    #[serde(default)]
    pub exchange_fee_cut_bps: i64,
    #[serde(default = "ten_thousand")]
    pub leak_chance_multiplier_bps: i64,
    #[serde(default)]
    pub supply_injected_qty: u64,
    #[serde(default)]
    pub liquidity_condition: Option<String>,
    #[serde(default)]
    pub promo_ids: Vec<String>,
    #[serde(default)]
    pub flags: Vec<String>,
    #[serde(default)]
    pub extra_ints: BTreeMap<String, i64>,
}

const fn ten_thousand() -> i64 {
    10_000
}

impl Default for EventEffects {
    fn default() -> Self {
        Self {
            attention_bps: 0,
            demand_bps: 0,
            reference_shock_bps: 0,
            external_demand_multiplier_bps: 0,
            trade_lock_multiplier_bps: 10_000,
            market_fee_cut_bps: 0,
            exchange_fee_cut_bps: 0,
            leak_chance_multiplier_bps: 10_000,
            supply_injected_qty: 0,
            liquidity_condition: None,
            promo_ids: Vec::new(),
            flags: Vec::new(),
            extra_ints: BTreeMap::new(),
        }
    }
}

impl EventEffects {
    /// Effective trade-lock multiplier in bps; `0` from legacy snapshots is
    /// treated as the neutral `10_000` (1.0x).
    #[must_use]
    pub const fn effective_trade_lock_multiplier_bps(&self) -> i64 {
        if self.trade_lock_multiplier_bps > 0 {
            self.trade_lock_multiplier_bps
        } else {
            10_000
        }
    }

    /// Effective Quiet leak-chance multiplier in bps; `0` is neutral `10_000`.
    #[must_use]
    pub const fn effective_leak_chance_multiplier_bps(&self) -> i64 {
        if self.leak_chance_multiplier_bps > 0 {
            self.leak_chance_multiplier_bps
        } else {
            10_000
        }
    }
}

/// Aggregate macro modifiers readable by engine/server and Task 11 bots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacroState {
    #[serde(default = "ten_thousand")]
    pub external_demand_multiplier_bps: i64,
    #[serde(default = "ten_thousand")]
    pub supply_multiplier_bps: i64,
    #[serde(default = "ten_thousand")]
    pub trade_lock_multiplier_bps: i64,
    #[serde(default)]
    pub market_fee_cut_bps: i64,
    #[serde(default)]
    pub exchange_fee_cut_bps: i64,
    #[serde(default = "ten_thousand")]
    pub intake_quota_multiplier_bps: i64,
    #[serde(default = "ten_thousand")]
    pub bot_quote_multiplier_bps: i64,
    #[serde(default)]
    pub sentiment_shift_bps: i64,
    #[serde(default)]
    pub liquidity_condition: String,
    #[serde(default)]
    pub season: String,
    #[serde(default)]
    pub active_macro_ids: Vec<String>,
}

impl Default for MacroState {
    fn default() -> Self {
        Self {
            external_demand_multiplier_bps: 10_000,
            supply_multiplier_bps: 10_000,
            trade_lock_multiplier_bps: 10_000,
            market_fee_cut_bps: 0,
            exchange_fee_cut_bps: 0,
            intake_quota_multiplier_bps: 10_000,
            bot_quote_multiplier_bps: 10_000,
            sentiment_shift_bps: 0,
            liquidity_condition: "normal".to_string(),
            season: "standard".to_string(),
            active_macro_ids: Vec::new(),
        }
    }
}

/// One generated rumor record with credibility and confirm/deny state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RumorRecord {
    pub id: String,
    pub template_id: String,
    pub topic: String,
    pub credibility_tier: String,
    pub credibility_bps: i64,
    pub headline: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub target_sku: Option<String>,
    #[serde(default)]
    pub target_category: Option<String>,
    /// `open`, `confirmed` or `denied`.
    pub status: String,
    pub created_at_ms: i64,
    #[serde(default)]
    pub resolved_at_ms: Option<i64>,
    #[serde(default)]
    pub article_id: Option<String>,
}
