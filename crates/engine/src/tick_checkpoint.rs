//! Periodic tick checkpoint window for order-atomicity rollback.
//!
//! Capturing a full copy-on-write world backup on every tick forces every
//! mutated top-level partition to deep-copy and drop once per tick. Instead,
//! the engine keeps one shared snapshot for a bounded window of ticks. While
//! the snapshot is retained, later ticks mutate their already-unique working
//! partitions in place; only the first tick in the window pays partition COW
//! copies and only one snapshot drop occurs at the window boundary.
//!
//! If an in-place tick order (or wanted fulfillment) aborts, the window
//! snapshot is restored, prior ticks in the window are replayed without
//! observers, and the failed tick is retried in safe mode on top of the exact
//! tick-start state. External mutations between ticks are handled safely:
//! copy-on-write slot identity changes invalidate the window and start a fresh
//! checkpoint, while scalar header changes are captured per tick entry so the
//! replay reproduces the exact failed-tick start state.

use std::fmt;
use std::sync::Arc;

use domain::rng::RngState;

use crate::cow::CowSlotIdentity;
use crate::sim::catchup::CatchupProgress;
use crate::world::{ActiveSession, CatchupRecord, SnapshotMetadata, World};

/// Number of completed ticks a snapshot window is kept before refreshing.
pub(crate) const TICK_CHECKPOINT_WINDOW_TICKS: usize = 1024;

/// Shared frozen world snapshot at the start of the active checkpoint window.
#[derive(Clone, Default)]
pub(crate) struct TickCheckpointSnapshot {
    world: Option<Arc<World>>,
}

impl TickCheckpointSnapshot {
    fn new(world: World) -> Self {
        Self {
            world: Some(Arc::new(world)),
        }
    }

    pub(crate) fn is_some(&self) -> bool {
        self.world.is_some()
    }

    pub(crate) fn arc(&self) -> Option<Arc<World>> {
        self.world.clone()
    }

    pub(crate) fn clear(&mut self) {
        self.world = None;
    }
}

impl fmt::Debug for TickCheckpointSnapshot {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("TickCheckpointSnapshot")
    }
}

impl PartialEq for TickCheckpointSnapshot {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for TickCheckpointSnapshot {}

/// Header/scalar state captured for one tick entry in the checkpoint window.
#[derive(Clone)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct TickScalarState {
    schema_version: u32,
    revision: u64,
    seed: u64,
    rng: RngState,
    created_at_ms: i64,
    world_time_ms: i64,
    last_clock_real_ms: i64,
    catalog_version: String,
    catalog_schema_version: u32,
    content_version: String,
    snapshot_meta: Option<SnapshotMetadata>,
    next_profile_serial: u64,
    next_session_serial: u64,
    active_session: Option<ActiveSession>,
    speed: u64,
    speed_epoch: u64,
    operator_paused: bool,
    session_ended_at_ms: Option<i64>,
    last_catchup: Option<CatchupRecord>,
    next_ledger_id: u64,
    ticks_processed: u64,
    active_trade_lock_multiplier_bps: Option<u64>,
    catchup_progress: Option<CatchupProgress>,
    last_watchlist_tick: Option<u64>,
    online_batch_pending: bool,
    suppress_progression_mib: bool,
    seed_only: bool,
    tick_in_progress: bool,
    market_maker_requoting: bool,
    tick_safe_mode: bool,
    order_mutation_started: bool,
}

impl TickScalarState {
    #[allow(clippy::too_many_lines)]
    fn capture(world: &World) -> Self {
        Self {
            schema_version: world.schema_version,
            revision: world.revision,
            seed: world.seed,
            rng: world.rng,
            created_at_ms: world.created_at_ms,
            world_time_ms: world.world_time_ms,
            last_clock_real_ms: world.last_clock_real_ms,
            catalog_version: world.catalog_version.clone(),
            catalog_schema_version: world.catalog_schema_version,
            content_version: world.content_version.clone(),
            snapshot_meta: world.snapshot_meta.clone(),
            next_profile_serial: world.next_profile_serial,
            next_session_serial: world.next_session_serial,
            active_session: world.active_session.clone(),
            speed: world.speed,
            speed_epoch: world.speed_epoch,
            operator_paused: world.operator_paused,
            session_ended_at_ms: world.session_ended_at_ms,
            last_catchup: world.last_catchup,
            next_ledger_id: world.next_ledger_id,
            ticks_processed: world.ticks_processed,
            active_trade_lock_multiplier_bps: world.active_trade_lock_multiplier_bps,
            catchup_progress: world.catchup_progress.clone(),
            last_watchlist_tick: world.last_watchlist_tick,
            online_batch_pending: world.online_batch_pending,
            suppress_progression_mib: world.suppress_progression_mib,
            seed_only: world.seed_only,
            tick_in_progress: world.tick_in_progress,
            market_maker_requoting: world.market_maker_requoting,
            tick_safe_mode: world.tick_safe_mode,
            order_mutation_started: world.order_mutation_started,
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(crate) fn restore(&self, world: &mut World) {
        world.schema_version = self.schema_version;
        world.revision = self.revision;
        world.seed = self.seed;
        world.rng = self.rng;
        world.created_at_ms = self.created_at_ms;
        world.world_time_ms = self.world_time_ms;
        world.last_clock_real_ms = self.last_clock_real_ms;
        world.catalog_version.clone_from(&self.catalog_version);
        world.catalog_schema_version = self.catalog_schema_version;
        world.content_version.clone_from(&self.content_version);
        world.snapshot_meta.clone_from(&self.snapshot_meta);
        world.next_profile_serial = self.next_profile_serial;
        world.next_session_serial = self.next_session_serial;
        world.active_session.clone_from(&self.active_session);
        world.speed = self.speed;
        world.speed_epoch = self.speed_epoch;
        world.operator_paused = self.operator_paused;
        world.session_ended_at_ms = self.session_ended_at_ms;
        world.last_catchup.clone_from(&self.last_catchup);
        world.next_ledger_id = self.next_ledger_id;
        world.ticks_processed = self.ticks_processed;
        world.active_trade_lock_multiplier_bps = self.active_trade_lock_multiplier_bps;
        world.catchup_progress.clone_from(&self.catchup_progress);
        world.last_watchlist_tick = self.last_watchlist_tick;
        world.online_batch_pending = self.online_batch_pending;
        world.suppress_progression_mib = self.suppress_progression_mib;
        world.seed_only = self.seed_only;
        world.tick_in_progress = self.tick_in_progress;
        world.market_maker_requoting = self.market_maker_requoting;
        world.tick_safe_mode = self.tick_safe_mode;
        world.order_mutation_started = self.order_mutation_started;
    }
}

/// Completed tick entry recorded inside the active checkpoint window.
#[derive(Clone)]
pub(crate) struct TickCheckpointRecord {
    pub(crate) tick_index: u64,
    pub(crate) entry: TickScalarState,
}

/// Copy-on-write slot identities expected immediately after the last
/// completed tick. Any mismatch at the next tick entry means external state
/// was mutated between ticks, so the window snapshot must be refreshed.
#[derive(Clone)]
struct TickSlotFingerprint {
    slots: Vec<CowSlotIdentity>,
    catalog_ptr: usize,
    games_catalog_ptr: usize,
}

macro_rules! collect_tick_slot_identities {
    ($world:expr; $($field:ident),* $(,)?) => {
        vec![$( $world.$field.identity() ),*]
    };
}

impl TickSlotFingerprint {
    fn capture(world: &World) -> Self {
        Self {
            slots: collect_tick_slot_identities!(world;
                rules,
                profiles,
                deadlines,
                ledger,
                codes,
                contacts,
                bots,
                agent_identities,
                agent_actor_index,
                agent_alias_index,
                market,
                market_maker,
                liquidity,
                applied_pricebook,
                vault,
                tape,
                inventory,
                supply_ledger,
                fundamentals,
                forecasts,
                instruments,
                realism,
                market_events,
                armory_offer_cache,
                mib,
                exchange,
                otc,
                wanted,
                quiet,
                lots,
                venue_accounts,
                economy,
                progression,
                world_events,
                leagues,
                predictions,
                credit,
                office,
                trade_journal,
                auto_buy,
                rfq,
                idempotency,
                offline_reports,
                trade_lock_notified,
                games,
            ),
            catalog_ptr: Arc::as_ptr(&world.catalog).cast::<()>() as usize,
            games_catalog_ptr: Arc::as_ptr(&world.games_catalog).cast::<()>() as usize,
        }
    }

    fn matches(&self, world: &World) -> bool {
        if self.catalog_ptr != Arc::as_ptr(&world.catalog).cast::<()>() as usize
            || self.games_catalog_ptr != Arc::as_ptr(&world.games_catalog).cast::<()>() as usize
        {
            return false;
        }
        let identities = collect_tick_slot_identities!(world;
            rules,
            profiles,
            deadlines,
            ledger,
            codes,
            contacts,
            bots,
            agent_identities,
            agent_actor_index,
            agent_alias_index,
            market,
            market_maker,
            liquidity,
            applied_pricebook,
            vault,
            tape,
            inventory,
            supply_ledger,
            fundamentals,
            forecasts,
            instruments,
            realism,
            market_events,
            armory_offer_cache,
            mib,
            exchange,
            otc,
            wanted,
            quiet,
            lots,
            venue_accounts,
            economy,
            progression,
            world_events,
            leagues,
            predictions,
            credit,
            office,
            trade_journal,
            auto_buy,
            rfq,
            idempotency,
            offline_reports,
            trade_lock_notified,
            games,
        );
        identities.len() == self.slots.len()
            && identities
                .iter()
                .zip(&self.slots)
                .all(|(actual, expected)| actual == expected)
    }
}

/// Mutable metadata for the active checkpoint window.
#[derive(Clone, Default)]
pub(crate) struct TickCheckpointMeta {
    pub(crate) records: Vec<TickCheckpointRecord>,
    expected: Option<TickSlotFingerprint>,
}

impl TickCheckpointMeta {
    pub(crate) fn expected_matches(&self, world: &World) -> bool {
        self.expected
            .as_ref()
            .is_some_and(|fingerprint| fingerprint.matches(world))
    }

    fn set_expected_fingerprint(&mut self, expected: TickSlotFingerprint) {
        self.expected = Some(expected);
    }

    pub(crate) fn clear_expected(&mut self) {
        self.expected = None;
    }
}

impl fmt::Debug for TickCheckpointMeta {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("TickCheckpointMeta")
            .field("records", &self.records.len())
            .finish_non_exhaustive()
    }
}

impl PartialEq for TickCheckpointMeta {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for TickCheckpointMeta {}

/// Captured entry scalar state plus whether this tick participates in a valid
/// checkpoint window.
pub(crate) struct TickCheckpointEntry {
    pub(crate) scalars: TickScalarState,
}

impl World {
    /// Prepares the checkpoint window for a tick about to run. Returns the
    /// exact scalar entry state; when no active snapshot exists (or external
    /// copy-on-write state changed since the previous tick), a fresh snapshot
    /// is taken from the current world.
    pub(crate) fn begin_tick_checkpoint(&mut self) -> TickCheckpointEntry {
        let scalars = TickScalarState::capture(self);
        if !self.tick_checkpoint_snapshot.is_some()
            || !self.tick_checkpoint_meta.expected_matches(self)
        {
            self.tick_checkpoint_snapshot.clear();
            self.tick_checkpoint_meta = TickCheckpointMeta::default();
            let snapshot = self.clone();
            self.tick_checkpoint_snapshot = TickCheckpointSnapshot::new(snapshot);
            self.tick_checkpoint_meta = TickCheckpointMeta::default();
        }
        TickCheckpointEntry { scalars }
    }

    /// Records a successfully completed tick in the checkpoint window and
    /// refreshes/clears the snapshot at the window boundary.
    pub(crate) fn finish_tick_checkpoint(&mut self, tick_index: u64, entry: TickCheckpointEntry) {
        if !self.tick_checkpoint_snapshot.is_some() {
            return;
        }
        self.tick_checkpoint_meta
            .records
            .push(TickCheckpointRecord {
                tick_index,
                entry: entry.scalars,
            });
        let expected = TickSlotFingerprint::capture(self);
        self.tick_checkpoint_meta.set_expected_fingerprint(expected);
        if self.tick_checkpoint_meta.records.len() >= TICK_CHECKPOINT_WINDOW_TICKS {
            self.tick_checkpoint_snapshot.clear();
            self.tick_checkpoint_meta = TickCheckpointMeta::default();
        }
    }

    /// Takes the active snapshot and metadata for an atomicity rollback. The
    /// checkpoint fields on `self` are left empty for the restored world.
    pub(crate) fn take_tick_checkpoint_for_rollback(
        &mut self,
    ) -> Option<(Arc<World>, TickCheckpointMeta)> {
        let snapshot = self.tick_checkpoint_snapshot.arc()?;
        self.tick_checkpoint_snapshot.clear();
        let meta = std::mem::take(&mut self.tick_checkpoint_meta);
        Some((snapshot, meta))
    }

    /// Reinstalls the checkpoint window after a successful safe-mode retry and
    /// records the recovered tick as completed.
    pub(crate) fn finish_tick_checkpoint_after_rollback(
        &mut self,
        snapshot: Arc<World>,
        mut meta: TickCheckpointMeta,
        tick_index: u64,
        entry: TickCheckpointEntry,
    ) {
        meta.records.push(TickCheckpointRecord {
            tick_index,
            entry: entry.scalars,
        });
        let expected = TickSlotFingerprint::capture(self);
        meta.set_expected_fingerprint(expected);
        if meta.records.len() >= TICK_CHECKPOINT_WINDOW_TICKS {
            self.tick_checkpoint_snapshot.clear();
            self.tick_checkpoint_meta.clear_expected();
            self.tick_checkpoint_meta = TickCheckpointMeta::default();
        } else {
            self.tick_checkpoint_snapshot = TickCheckpointSnapshot {
                world: Some(snapshot),
            };
            self.tick_checkpoint_meta = meta;
        }
    }

    /// Clears any active checkpoint window (used after a non-atomicity panic
    /// where the world may be partially mutated).
    pub(crate) fn clear_tick_checkpoint(&mut self) {
        self.tick_checkpoint_snapshot.clear();
        self.tick_checkpoint_meta = TickCheckpointMeta::default();
    }
}
