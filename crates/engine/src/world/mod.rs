//! The single persistent game world: profiles, sessions, virtual clock,
//! ledger, codes, contact catalogue and placeholder subsystem state.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use domain::content::AgentIdentityConfig;
use domain::enums::ContactId;
use domain::rng::RngState;

use crate::catalog_index::CatalogIndex;
use crate::codes::Code;
use crate::contacts::ContactDefinition;
use crate::cow::CowSlot;
use crate::error::WorldError;
use crate::exchange::{ExchangeState, OtcState};
use crate::games::{GamesCatalog, GamesState};
use crate::inventory::{InventoryState, SupplyLedger};
use crate::ledger::LedgerEntry;
use crate::lots::LotsState;
use crate::market::MarketState;
use crate::market::book_index::OrderSource;
use crate::market::state::Order;
use crate::mib::MibState;
use crate::profile::Profile;
use crate::quiet::QuietState;
use crate::subsystems::{
    BotsState, CreditState, LeaguesState, OfficeState, PredictionsState, ProgressionState,
    VaultState, WorldEventsState,
};
use crate::tape::TapeState;
use crate::venues::VenueAccountsState;
use crate::wanted::WantedState;

mod cleanup;
mod codes;
mod daily;
mod delta;
mod hydration;
mod init;
mod portfolio;
mod profiles;
mod public_profile;
mod retire;
mod session;
pub mod snapshot;
mod tradability;

pub use cleanup::NonTradableCleanup;
pub use delta::{WorldDelta, WorldMarker, WorldRawSnapshot};
pub use init::*;
pub use public_profile::{PublicPrintView, PublicProfileView, PublicTitleView};
pub use retire::{DEFAULT_PURGE_LIMIT, DEFAULT_RETIRED_PROFILE_RETENTION_MS, MAX_PURGE_LIMIT};
pub use snapshot::{
    OLDEST_SUPPORTED_SCHEMA_VERSION, SNAPSHOT_MIGRATIONS, SnapshotDrift, SnapshotMetadata,
    SnapshotMigrationStep, WORLD_SCHEMA_VERSION, migrate_snapshot, snapshot_metadata_for,
    validate_runtime_data,
};

/// Default maximum number of non-retired profiles.
pub const DEFAULT_MAX_PROFILES: usize = 12;

/// The single persistent game world.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct World {
    /// Snapshot schema version.
    pub schema_version: u32,
    /// Monotonic mutation counter (optimistic persistence version).
    pub revision: u64,
    /// Master world seed.
    pub seed: u64,
    /// RNG state derived from the seed.
    pub rng: RngState,
    /// Real UTC world creation timestamp in milliseconds.
    pub created_at_ms: i64,
    /// Virtual world time in milliseconds.
    pub world_time_ms: i64,
    /// Real UTC timestamp corresponding to the last clock update.
    pub last_clock_real_ms: i64,
    /// Runtime rules snapshotted from config.
    pub rules: CowSlot<WorldRules>,
    /// Catalog semantic version at world creation/last reset.
    pub catalog_version: String,
    /// Catalog schema version.
    pub catalog_schema_version: u32,
    /// Content semantic version at world creation/last reset.
    pub content_version: String,
    /// Optional provenance metadata (catalog/content/config versions and
    /// fingerprints). Legacy snapshots omit it and decode as `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snapshot_meta: Option<SnapshotMetadata>,
    /// All profiles, including retired ones (kept for history).
    pub profiles: CowSlot<Vec<Profile>>,
    /// Next profile serial number.
    pub next_profile_serial: u64,
    /// Next session serial number.
    pub next_session_serial: u64,
    /// Single active session, if any.
    pub active_session: Option<ActiveSession>,
    /// Current world speed (1 when no session is active).
    #[serde(default = "speed_one")]
    pub speed: u64,
    /// Monotonic speed-change epoch for deterministic replay keys.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub speed_epoch: u64,
    /// Operator pause control: freezes virtual-time advance (wall-clock ticks,
    /// offline catch-up and idle timeout) while reads stay safe.
    #[serde(default, skip_serializing_if = "is_false")]
    pub operator_paused: bool,
    /// Deterministic deadline pipeline counters/order (T48).
    #[serde(
        default,
        skip_serializing_if = "crate::sim::deadlines::DeadlineState::is_empty"
    )]
    pub deadlines: CowSlot<crate::sim::deadlines::DeadlineState>,
    /// Real UTC timestamp when the last session ended.
    #[serde(default)]
    pub session_ended_at_ms: Option<i64>,
    /// Most recent offline catch-up record.
    #[serde(default)]
    pub last_catchup: Option<CatchupRecord>,
    /// Append-only bounded ledger tail.
    #[serde(default)]
    pub ledger: CowSlot<Vec<LedgerEntry>>,
    /// Next ledger entry id.
    #[serde(default = "serial_one")]
    pub next_ledger_id: u64,
    /// Operator voucher codes keyed by normalized code.
    #[serde(default)]
    pub codes: CowSlot<BTreeMap<String, Code>>,
    /// Contact catalogue derived from `contacts.json`.
    #[serde(default)]
    pub contacts: CowSlot<BTreeMap<ContactId, ContactDefinition>>,
    /// Total ticks processed since world creation.
    #[serde(default)]
    pub ticks_processed: u64,
    /// Bot subsystem placeholder.
    #[serde(default)]
    pub bots: CowSlot<BotsState>,
    /// Transient T03 identity pools hydrated from content for procedural
    /// identity generation (never persisted; rebuilt on load).
    #[serde(skip, default)]
    pub agent_identities: CowSlot<AgentIdentityConfig>,
    /// Transient O(1) actor id → firm id index (never persisted).
    #[serde(skip, default)]
    pub(crate) agent_actor_index: CowSlot<std::collections::HashMap<String, String>>,
    /// Transient O(1) alias/id → firm id index (never persisted).
    #[serde(skip, default)]
    pub(crate) agent_alias_index: CowSlot<std::collections::HashMap<String, String>>,
    /// Transient marker: intermediate bounded online slices were applied and
    /// the batch's single revision bump is still pending (never persisted).
    #[serde(skip, default)]
    pub(crate) online_batch_pending: bool,
    /// Market subsystem placeholder.
    #[serde(default)]
    pub market: CowSlot<MarketState>,
    /// Sparse backed Market Maker venue state (large virtual-stock worlds
    /// only; omitted from snapshots when never seeded).
    #[serde(
        default,
        skip_serializing_if = "crate::market::MarketMakerVenueState::is_default"
    )]
    pub market_maker: CowSlot<crate::market::MarketMakerVenueState>,
    /// Sparse account-backed liquidity desk state (T35; omitted while default).
    #[serde(
        default,
        skip_serializing_if = "crate::market::LiquidityState::is_default"
    )]
    pub liquidity: CowSlot<crate::market::LiquidityState>,
    /// Last applied offline `PriceBook` artifact metadata; `None` when no
    /// pricebook reference has ever been applied (absent files keep the
    /// existing heuristic pricing and snapshot shape unchanged).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applied_pricebook: CowSlot<Option<crate::market::AppliedPriceBook>>,
    /// VAULT730 subsystem placeholder.
    #[serde(default)]
    pub vault: CowSlot<VaultState>,
    /// Global Tape history.
    #[serde(default)]
    pub tape: CowSlot<TapeState>,
    /// Inventory primitives (instances, stacks, ownership, locks).
    #[serde(default)]
    pub inventory: CowSlot<InventoryState>,
    /// Conserved world-wide item supply ledger (sparse per-SKU counters and
    /// global unique-instance registry).
    #[serde(default, skip_serializing_if = "SupplyLedger::is_empty")]
    pub supply_ledger: CowSlot<SupplyLedger>,
    /// Sparse per-SKU supply-chain flow counters feeding T42 fundamental
    /// anchors/pressure (omitted from snapshots while empty).
    #[serde(
        default,
        skip_serializing_if = "crate::valuation::FundamentalFlowState::is_empty"
    )]
    pub fundamentals: CowSlot<crate::valuation::FundamentalFlowState>,
    /// Sparse bounded T44 analyst forecast state (omitted while empty).
    #[serde(
        default,
        skip_serializing_if = "crate::sim::forecast::ForecastState::is_empty"
    )]
    pub forecasts: CowSlot<crate::sim::forecast::ForecastState>,
    /// Config-gated T45 index/event derivative instruments state (omitted while
    /// empty so disabled configs leave snapshots unchanged).
    #[serde(
        default,
        skip_serializing_if = "crate::instruments::InstrumentsState::is_empty"
    )]
    pub instruments: CowSlot<crate::instruments::InstrumentsState>,
    /// Sparse bounded T56 realism state (sponsorships, analyst track records/
    /// rumor cycles, negotiation, auction strategy and prediction depth;
    /// omitted while empty so disabled/legacy snapshots stay unchanged).
    #[serde(
        default,
        skip_serializing_if = "crate::realism::RealismState::is_empty"
    )]
    pub realism: CowSlot<crate::realism::RealismState>,
    /// Sparse bounded T57 event-market state (narrative/regulatory/tournament
    /// market events; omitted while empty so disabled/legacy snapshots stay
    /// unchanged).
    #[serde(
        default,
        skip_serializing_if = "crate::market_events::MarketEventsState::is_empty"
    )]
    pub market_events: CowSlot<crate::market_events::MarketEventsState>,
    /// Sparse membership cache of the current Armory rotation offers.
    /// Persisted with non-empty rotations so offer selection/costs stay fixed
    /// across ticks and snapshot restarts; rebuilt at init, pricebook apply and
    /// rotation rollover, and refreshed on hydration when absent/stale.
    #[serde(
        default,
        skip_serializing_if = "crate::progression::armory::ArmoryOfferMembership::is_empty"
    )]
    pub armory_offer_cache: CowSlot<crate::progression::armory::ArmoryOfferMembership>,
    /// Market Impact Bus buffers and collected signals.
    #[serde(default)]
    pub mib: CowSlot<MibState>,
    /// Macro hook overriding the trade-lock multiplier (bps); `None` uses
    /// the world rules default (10 000 bps = 1.0x).
    #[serde(default)]
    pub active_trade_lock_multiplier_bps: Option<u64>,
    /// Exchange offers and partner state.
    #[serde(default)]
    pub exchange: CowSlot<ExchangeState>,
    /// OTC block trade history.
    #[serde(default)]
    pub otc: CowSlot<OtcState>,
    /// Wanted Board ads and fills.
    #[serde(default)]
    pub wanted: CowSlot<WantedState>,
    /// Quiet Desk state.
    #[serde(default)]
    pub quiet: CowSlot<QuietState>,
    /// Lot House lots.
    #[serde(default)]
    pub lots: CowSlot<LotsState>,
    /// Finite non-profile actor accounts for secondary venues.
    #[serde(default)]
    pub venue_accounts: CowSlot<VenueAccountsState>,
    /// Explicit macro ledger: external-sector funding, minted capital and
    /// conservation counters (omitted when default for legacy snapshots).
    #[serde(
        default,
        skip_serializing_if = "crate::economy::EconomyState::is_default"
    )]
    pub economy: CowSlot<crate::economy::EconomyState>,
    /// Progression placeholder.
    #[serde(default)]
    pub progression: CowSlot<ProgressionState>,
    /// World events placeholder.
    #[serde(default)]
    pub world_events: CowSlot<WorldEventsState>,
    /// Leagues placeholder.
    #[serde(default)]
    pub leagues: CowSlot<LeaguesState>,
    /// Predictions placeholder.
    #[serde(default)]
    pub predictions: CowSlot<PredictionsState>,
    /// Credit placeholder.
    #[serde(default)]
    pub credit: CowSlot<CreditState>,
    /// Office placeholder.
    #[serde(default)]
    pub office: CowSlot<OfficeState>,
    /// Profile-scoped trade journal annotations (tags, notes, thesis).
    #[serde(default)]
    pub trade_journal: CowSlot<crate::trade_journal::TradeJournalState>,
    /// Persistent player Auto-Buy / Sniper rules (omitted from snapshots when
    /// no rules exist so legacy snapshot shape stays unchanged).
    #[serde(
        default,
        skip_serializing_if = "crate::auto_buy::AutoBuyState::is_empty"
    )]
    pub auto_buy: CowSlot<crate::auto_buy::AutoBuyState>,
    /// Config-gated RFQ/dark-pool state (T39; omitted while empty/disabled).
    #[serde(
        default,
        skip_serializing_if = "crate::market::rfq::RfqState::is_empty"
    )]
    pub rfq: CowSlot<crate::market::rfq::RfqState>,
    /// Bounded server idempotency-response cache for retried mutating
    /// commands; persisted so retries survive restarts.
    #[serde(default)]
    pub idempotency: CowSlot<crate::idempotency::IdempotencyState>,
    /// Most recent Offline Report per profile (bounded, Task 11).
    #[serde(default)]
    pub offline_reports: CowSlot<BTreeMap<String, crate::sim::offline::OfflineReport>>,
    /// Chunked offline catch-up progress while catching up (Task 11).
    #[serde(default)]
    pub catchup_progress: Option<crate::sim::catchup::CatchupProgress>,
    /// Last tick index processed by the simulation watchlist alert hook.
    #[serde(default)]
    pub last_watchlist_tick: Option<u64>,
    /// Locked trade instances/stacks already notified as unlocked
    /// (`instance_id:unlock_at_ms:scope` or `stack:stack_id:unlock_at_ms:scope`;
    /// legacy pre-scope keys are also recognized on load).
    #[serde(default)]
    pub trade_lock_notified: CowSlot<std::collections::BTreeSet<String>>,
    /// Compact catalog metadata index derived from the loaded catalog.
    /// Not persisted: deserialized worlds start empty and
    /// [`World::hydrate_loaded_snapshot`] rebuilds it. Wrapped in `Arc` so
    /// snapshot/trial world clones share the immutable catalog metadata
    /// instead of deep-copying thousands of SKU entries.
    #[serde(skip, default)]
    pub catalog: Arc<CatalogIndex>,
    /// Transient validated games runtime catalog (never serialized; rebuilt
    /// by bootstrap after hydration/reset).
    #[serde(skip, default)]
    pub games_catalog: Arc<GamesCatalog>,
    /// Bounded persisted games state; omitted from snapshots while empty so
    /// legacy/empty snapshots remain byte-identical.
    #[serde(default, skip_serializing_if = "GamesState::is_empty")]
    pub games: CowSlot<GamesState>,
    /// Transient guard suppressing public progression signals during private
    /// Quiet Desk settlements (never serialized).
    #[serde(skip, default)]
    pub(crate) suppress_progression_mib: bool,
    /// Transient guard for revision-free legacy hydration seeding: skips bot
    /// order/wanted cancellations and wallet side effects until the first tick
    /// (never serialized).
    #[serde(skip, default)]
    pub(crate) seed_only: bool,
    /// Transient guard set while a tick batch is running so explicit world
    /// mutations such as `PriceBook` application cannot interleave mid-tick
    /// (never serialized).
    #[serde(skip, default)]
    pub(crate) tick_in_progress: bool,
    /// Transient guard preventing recursive backed MM requotes triggered by
    /// order placement (never serialized).
    #[serde(skip, default)]
    pub(crate) market_maker_requoting: bool,
    /// Transient guard set only while replaying a tick after an in-place order
    /// failure; orders then run on trial clones to preserve atomicity.
    #[serde(skip, default)]
    pub(crate) tick_safe_mode: bool,
    /// Transient flag set once the in-place order path has started mutating
    /// world state (used to detect partial mutation before an error).
    #[serde(skip, default)]
    pub(crate) order_mutation_started: bool,
    /// Transient periodic tick snapshot shared across a bounded checkpoint
    /// window for atomicity rollback (never serialized).
    #[serde(skip, default)]
    pub(crate) tick_checkpoint_snapshot: crate::tick_checkpoint::TickCheckpointSnapshot,
    /// Transient metadata for the active tick checkpoint window.
    #[serde(skip, default)]
    pub(crate) tick_checkpoint_meta: crate::tick_checkpoint::TickCheckpointMeta,
    /// Transient cached venue escrow/detached stack scan results for live
    /// agent accounting projections (never serialized).
    #[serde(skip, default)]
    pub(crate) accounting_index_cache: crate::economy::accounts::AccountingIndexCache,
    /// Transient prefix cursors for venue expiry/alert scanners.
    #[serde(skip, default)]
    pub(crate) venue_expiry_cursors: crate::venues::VenueExpiryCursors,
    /// Transient NPC rivalry spread-tightening lookup rebuilt on refresh.
    #[serde(skip, default)]
    pub(crate) npc_rivalry_tightening_index: crate::world_events::state::NpcRivalryTighteningIndex,
    /// Transient Wanted SKU/ad index cache (never serialized).
    #[serde(skip, default)]
    pub(crate) wanted_sku_index_cache: crate::wanted::WantedSkuIndexCache,
    /// Transient pure-read caches (event shocks, derived market states);
    /// never serialized and reset on clone.
    #[serde(skip, default)]
    pub(crate) transient_caches: crate::transient_cache::TransientCaches,
}

const fn speed_one() -> u64 {
    1
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_false(value: &bool) -> bool {
    !*value
}

const fn serial_one() -> u64 {
    1
}

impl World {
    /// Whether `speed` is an allowed online preset.
    #[must_use]
    pub fn is_allowed_speed(&self, speed: u64) -> bool {
        self.rules.speed_presets.contains(&speed)
    }

    /// Shared speed semantics bound to the T28a volatility config.
    #[must_use]
    pub fn speed_semantics(&self) -> crate::sim::SpeedSemantics {
        crate::sim::SpeedSemantics::from_config(&self.rules.simulation.volatility)
    }

    /// Active effective speed (offline/catch-up x1, session speed or world speed).
    #[must_use]
    pub fn active_speed(&self) -> u64 {
        self.market_active_speed()
    }

    /// Deterministic replay key binding seed, active speed, speed epoch and
    /// volatility multiplier bound.
    #[must_use]
    pub fn speed_replay_key(&self) -> String {
        self.speed_semantics()
            .replay_key(self.seed, self.active_speed(), self.speed_epoch)
    }

    /// Looks up a profile by id.
    #[must_use]
    pub fn profile(&self, profile_id: &str) -> Option<&Profile> {
        self.profiles
            .iter()
            .find(|profile| profile.id == profile_id)
    }

    /// Looks up a mutable profile by id.
    #[must_use]
    pub fn profile_mut(&mut self, profile_id: &str) -> Option<&mut Profile> {
        self.profiles
            .iter_mut()
            .find(|profile| profile.id == profile_id)
    }

    /// Number of non-retired profiles.
    #[must_use]
    pub fn active_profile_count(&self) -> usize {
        self.profiles
            .iter()
            .filter(|profile| !profile.retired)
            .count()
    }

    /// Profile currently playing, if any.
    #[must_use]
    pub fn active_profile(&self) -> Option<&Profile> {
        let session = self.active_session.as_ref()?;
        self.profile(&session.profile_id)
    }

    /// − debt).
    #[must_use]
    pub fn net_worth_cents(&self, profile_id: &str) -> Option<i64> {
        self.profile(profile_id).map(Profile::net_worth_cents)
    }

    /// Read-only projection of the effective world time at `now_ms`.
    ///
    /// While a session is active (including deferred catch-up), the stored
    /// `world_time_ms` already reflects processed ticks. While idle, elapsed
    /// real time is projected at the offline x1 speed without mutating the
    /// world; the actual catch-up runs on the next session select/restart.
    #[must_use]
    pub fn projected_world_time_ms(&self, now_ms: i64) -> i64 {
        if self.operator_paused || self.active_session.is_some() || self.restart_catchup_pending() {
            return self.world_time_ms;
        }
        let elapsed = now_ms.saturating_sub(self.last_clock_real_ms).max(0);
        let speed = i64::try_from(self.rules.offline_catchup_speed.max(1)).unwrap_or(1);
        self.world_time_ms
            .saturating_add(elapsed.saturating_mul(speed))
    }

    /// Derives a fresh deterministic stream salted with `salt` and advances
    /// the persisted draw counter so repeated stream derivations differ.
    pub(crate) fn next_salted_stream(&mut self, label: &str, salt: u64) -> domain::rng::StreamRng {
        self.rng.draws = self.rng.draws.saturating_add(1);
        domain::rng::StreamRng::derive(self.rng.seed, label, salt)
    }

    /// Serializes the world into a JSON snapshot value.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] when serialization fails.
    pub fn to_snapshot_value(&self) -> Result<Value, WorldError> {
        let mut value =
            serde_json::to_value(self).map_err(|err| WorldError::Snapshot(err.to_string()))?;
        if !self.narratives_enabled()
            && let Some(leagues) = value.get_mut("leagues").and_then(Value::as_object_mut)
        {
            leagues.remove("narratives");
        }
        if !self.realism_enabled()
            && let Some(object) = value.as_object_mut()
        {
            object.remove("realism");
        }
        if !self.market_events_enabled()
            && let Some(object) = value.as_object_mut()
        {
            object.remove("market_events");
        }
        Ok(value)
    }

    /// Decodes a snapshot value, applying the schema migration hook first.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Domain`] with
    /// [`DomainError::UnsupportedSchema`] for future versions, or
    /// [`WorldError::Snapshot`] when the payload is malformed or has no
    /// migration path.
    pub fn from_snapshot_value(value: Value) -> Result<Self, WorldError> {
        let supply_ledger_present = value
            .as_object()
            .is_some_and(|object| object.contains_key("supply_ledger"));
        let migrated = migrate_snapshot(value)?;
        let mut world: Self = serde_json::from_value(migrated)
            .map_err(|err| WorldError::Snapshot(err.to_string()))?;
        world.hydrate_agent_models();
        world.hydrate_agent_realism();
        world.hydrate_narratives();
        world.hydrate_realism();
        world.hydrate_market_events();
        world.rebuild_market_book_index();
        world.validate_invariants()?;
        world.validate_hydrated_money_conservation()?;
        if world.supply_ledger.is_empty() && !supply_ledger_present {
            // Legacy snapshots may omit the sparse ledger entirely; rebuild its
            // baseline from persisted storage so every accepted world is
            // ledger-consistent before final validation or later hydration. An
            // explicitly present empty ledger is not legacy-omitted: validation
            // below fails closed if it disagrees with non-empty storage.
            world.reconcile_supply_ledger_from_world()?;
        }
        world.validate_supply_ledger()?;
        Ok(world)
    }

    /// Classifies one actor's resting-liquidity source without relying on a
    /// hardcoded legacy Market Maker actor id.
    #[must_use]
    pub fn classify_order_source(&self, owner_id: &str) -> OrderSource {
        if self.market_maker.seeded
            && !self.market_maker.actor_id.is_empty()
            && self.market_maker.actor_id == owner_id
        {
            OrderSource::BackedMarketMaker
        } else if self.is_registered_bot_actor(owner_id) {
            OrderSource::Bot
        } else if self.profile(owner_id).is_some() {
            OrderSource::Trader
        } else if self.venue_accounts.accounts.contains_key(owner_id) {
            OrderSource::VenueAccount
        } else {
            OrderSource::Trader
        }
    }

    /// Rebuilds the transient per-SKU book index from raw stored orders and
    /// current owner classifications (hydration/restore helper).
    pub fn rebuild_market_book_index(&mut self) {
        let owners: std::collections::BTreeSet<String> = self
            .market
            .orders
            .values()
            .map(|order| order.owner_id.clone())
            .collect();
        let sources: BTreeMap<String, OrderSource> = owners
            .into_iter()
            .map(|owner| {
                let source = self.classify_order_source(&owner);
                (owner, source)
            })
            .collect();
        self.market.rebuild_book_index_with_sources(sources);
    }

    /// Registers an order owner's current book source without a full rebuild.
    pub(crate) fn note_market_order_source(&mut self, owner_id: &str) {
        let source = self.classify_order_source(owner_id);
        self.market.set_book_owner_source(owner_id, source);
    }

    /// Inserts a finalized order through the index-aware path.
    pub(crate) fn insert_market_order(&mut self, order: Order) {
        self.note_market_order_source(&order.owner_id);
        self.market.insert_stored_order(order);
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_MAX_PROFILES, World};

    #[test]
    fn profile_limit_constant_is_twelve() {
        assert_eq!(DEFAULT_MAX_PROFILES, 12);
        let _ = std::mem::size_of::<World>();
    }
}
