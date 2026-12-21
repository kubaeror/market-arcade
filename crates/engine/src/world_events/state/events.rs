//! Persistent state for world events, macro policies, newsroom, Gazette,
//! wires, rumors, triggers, obituaries and firm reports.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::super::content::EventsContent;
use super::news::{
    BotTrigger, FirmReportRecord, GazetteIssue, NewsArticle, NewsCursors, ObituaryRecord,
    PendingWireEvent, WireEntry,
};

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

/// Active category/collection boom runtime updated per tick.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoomRuntime {
    /// Boom id (`boom_000001`).
    #[serde(default)]
    pub id: String,
    /// Template id.
    #[serde(default)]
    pub template_id: String,
    /// Boom kind.
    #[serde(default)]
    pub kind: String,
    /// Display title.
    #[serde(default)]
    pub title: String,
    /// Description/copy.
    #[serde(default)]
    pub description: String,
    /// Linked world event instance id.
    #[serde(default)]
    pub event_id: String,
    /// `category` or `collection`.
    #[serde(default)]
    pub target_mode: String,
    /// Target categories.
    #[serde(default)]
    pub categories: Vec<String>,
    /// Target collections.
    #[serde(default)]
    pub collections: Vec<String>,
    /// Concrete affected SKU ids.
    #[serde(default)]
    pub targets: Vec<String>,
    /// Start time (ms).
    #[serde(default)]
    pub started_at_ms: i64,
    /// End time (ms).
    #[serde(default)]
    pub ends_at_ms: i64,
    /// Total signed reference move target in bps.
    #[serde(default)]
    pub reference_rise_bps: i64,
    /// Total signed meta popularity/demand target in bps.
    #[serde(default)]
    pub demand_rise_bps: i64,
    /// Attention score in bps.
    #[serde(default)]
    pub attention_bps: i64,
    /// Average target reference at boom start (cents); booms unwind back to
    /// this level so repeated booms do not inflate references permanently.
    #[serde(default)]
    pub entry_reference_cents: i64,
    /// Cumulative reference bps already applied.
    #[serde(default)]
    pub posted_reference_bps: i64,
    /// Cumulative demand bps already applied.
    #[serde(default)]
    pub posted_demand_bps: i64,
    /// Cumulative attention bps already emitted.
    #[serde(default)]
    pub posted_attention_bps: i64,
    /// Supply wave units target.
    #[serde(default)]
    pub supply_wave_qty: u64,
    /// Supply wave units already injected.
    #[serde(default)]
    pub supply_injected_qty: u64,
    /// Promo campaign id tied to this boom, when any.
    #[serde(default)]
    pub promo_campaign_id: Option<String>,
    /// True for bust/correction templates.
    #[serde(default)]
    pub is_bust: bool,
    /// Current phase (`rise` or `unwind`).
    #[serde(default)]
    pub phase: String,
    /// Last tick index applied (idempotency guard).
    #[serde(default)]
    pub last_update_tick: Option<u64>,
}

impl BoomRuntime {
    /// Remaining time in game ms.
    #[must_use]
    pub fn remaining_ms(&self, now_ms: i64) -> i64 {
        self.ends_at_ms.saturating_sub(now_ms).max(0)
    }
    /// Progress in bps (0..=10 000).
    #[must_use]
    pub fn progress_bps(&self, now_ms: i64) -> i64 {
        let span = self.ends_at_ms.saturating_sub(self.started_at_ms).max(1);
        let elapsed = now_ms.saturating_sub(self.started_at_ms).clamp(0, span);
        crate::valuation::mul_div_sat(elapsed, 10_000, span)
    }
    /// Whether the boom is in its rising phase at `now_ms`.
    #[must_use]
    pub fn is_rising(&self, now_ms: i64) -> bool {
        self.progress_bps(now_ms) < BOOM_GROWTH_PHASE_BPS
    }
}

/// Growth phase share of a boom window in bps (60% rise, 40% unwind).
pub const BOOM_GROWTH_PHASE_BPS: i64 = 6_000;

/// Bounded record of one finished boom.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoomRecord {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub template_id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub started_at_ms: i64,
    #[serde(default)]
    pub ended_at_ms: i64,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub collections: Vec<String>,
    #[serde(default)]
    pub targets: Vec<String>,
    #[serde(default)]
    pub reference_applied_bps: i64,
    #[serde(default)]
    pub demand_applied_bps: i64,
    #[serde(default)]
    pub supply_injected_qty: u64,
    #[serde(default)]
    pub promo_campaign_id: Option<String>,
    #[serde(default)]
    pub is_bust: bool,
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
