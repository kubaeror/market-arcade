//! World systems: coupled world calendar and event director, macro policies,
//! newsroom/Gazette/wires, rivals, analyst desk and trader leagues.
//!
//! Tick hook ordering contract for Task 11 lives in `sim::advance_ticks`:
//! `on_venues_tick` → `on_vault_tick` → `on_market_tick` →
//! `on_world_events_tick` → `on_progression_tick` (progression always last).
//! `on_world_events_tick` is pure, deterministic and idempotent per tick
//! index; it also drives day/week boundary hooks. Tests and Task 11 may call
//! [`World::on_tick`], [`World::on_day_boundary`] and
//! [`World::on_week_boundary`] directly; each boundary is idempotent.

pub mod analyst;
pub mod booms;
pub mod calendar;
pub mod content;
pub mod director;
pub mod gazette;
pub mod leagues;
pub mod narratives;
pub mod news;
mod notifications;
pub(crate) use notifications::StartNotifyScope;
pub mod rivals;
pub mod signals;
pub mod state;

pub use booms::{BoomMoverView, BoomUpcomingView, BoomView, BoomsOverview};
pub use calendar::{
    CalendarActivityView, CalendarBurstView, DIRECTOR_SLOT_MS, MAX_ACTIVITY_MULTIPLIER_BPS,
    SEASON_ROTATIONS, SeasonMetadataView, SeasonNarrativeView, format_time_ms, regime_for,
    world_week_number,
};
pub use content::{
    BoomEventTemplate, EventsContent, FirmsContent, FlashEventTemplate, MacroEventTemplate,
    MarketEventTemplate, PromoCampaignTemplate, WorldEventTemplate, parse_events_content,
    parse_firms_content,
};
pub use director::MAX_FEE_CUT_BPS;
pub use news::{format_pct_bps, format_usd, sanitize_plain};
pub use state::{
    AnalystState, BOOM_GROWTH_PHASE_BPS, BoomRecord, BoomRuntime, ConsensusSnapshot, DailyRecap,
    DivisionWeekResult, EventEffects, FactionRecord, FactionView, FirmReportInput,
    FirmReportRecord, GazetteIssue, GazetteNpcRivalRow, InterFactionFlowRecord,
    InterFactionFlowView, KnownEventView, LeagueMembership, LeagueRow, LeagueState,
    LeagueWeekRecord, LeaguesState, LegacyHallEntry, LegacyHallEntryView, LegacyHallView,
    MacroState, NarrativeArcRecord, NarrativeArcView, NarrativesState, NarrativesView, NewsArticle,
    NpcChallengeRecord, NpcChallengeView, NpcRivalryDailyGuard, NpcRivalryRecord,
    NpcRivalrySnapshot, NpcRivalryStats, NpcRivalryView, ObituaryRecord, RumorRecord,
    SeasonChampionView, SentimentPoll, SignalBoardOverview, SignalBoardState, SignalDelivery,
    SignalRecord, SignalStream, SignalView, WeekSnapshot, WireEntry, WorldEvent, WorldEventsState,
};

use crate::world::World;

/// Task 11 tick hook entry point (delegates to `World::on_tick`).
pub fn on_tick(world: &mut World, tick_end_ms: i64) {
    world.on_world_events_tick(tick_end_ms);
}

/// Task 11 day boundary entry point (idempotent per game day).
pub fn on_day_boundary(world: &mut World, now_ms: i64) {
    world.on_day_boundary(now_ms);
}

/// Task 11 week boundary entry point (idempotent per game week).
pub fn on_week_boundary(world: &mut World, now_ms: i64) {
    world.on_week_boundary(now_ms);
}
