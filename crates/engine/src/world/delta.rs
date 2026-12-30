//! Top-level partition deltas for incremental transactional persistence (T47).
//!
//! A [`WorldDelta`] carries only the top-level snapshot fields that changed
//! between a commit's base world and its trial world, plus a compact copy of
//! the scalar header fields. It is intentionally a generic JSON object patch
//! keyed by the exact `World` serde field names so the durable journal and
//! replay stay schema-versioned through the same codec/migration path as full
//! snapshots: new top-level `World` fields flow through persistence by being
//! added to [`World::persistence_marker`]'s partition list (wrapped fields) or
//! the raw header snapshot (scalar fields). A unit test guards that the
//! partition list covers every serialized `World` key.
//!
//! The patch application is deterministic: `removes` are applied first, then
//! `sets` are inserted into the snapshot JSON object. Every commit includes
//! the raw header fields (including the bumped `revision`), so applying a
//! delta always advances the snapshot's revision and validates the exact
//! `base_revision -> revision` chain.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cow::CowSlotIdentity;
use crate::error::WorldError;
use crate::world::World;

/// Scalar header fields copied by value for change detection/patches.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldRawSnapshot {
    schema_version: u32,
    revision: u64,
    seed: u64,
    rng: domain::rng::RngState,
    created_at_ms: i64,
    world_time_ms: i64,
    last_clock_real_ms: i64,
    catalog_version: String,
    catalog_schema_version: u32,
    content_version: String,
    snapshot_meta: Option<super::snapshot::SnapshotMetadata>,
    next_profile_serial: u64,
    next_session_serial: u64,
    active_session: Option<super::init::ActiveSession>,
    speed: u64,
    speed_epoch: u64,
    operator_paused: bool,
    session_ended_at_ms: Option<i64>,
    last_catchup: Option<super::init::CatchupRecord>,
    next_ledger_id: u64,
    ticks_processed: u64,
    active_trade_lock_multiplier_bps: Option<u64>,
    catchup_progress: Option<crate::sim::catchup::CatchupProgress>,
    last_watchlist_tick: Option<u64>,
}

/// Cheap marker captured from the live world before cloning a trial.
///
/// `cow_identities` records each persisted copy-on-write slot's unique
/// lineage, mutation generation and backing address; `raw` captures the scalar
/// header values. Comparing a trial against this marker detects both wholesale
/// slot replacement and in-place partition mutation without serializing the
/// whole world.
#[derive(Debug, Clone, PartialEq)]
pub struct WorldMarker {
    cow_identities: Vec<CowSlotIdentity>,
    raw: WorldRawSnapshot,
    realism_enabled: bool,
    market_events_enabled: bool,
    narratives_enabled: bool,
}

/// Deterministic top-level JSON patch between two committed world revisions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct WorldDelta {
    /// Revision the base snapshot must have for this delta to apply.
    pub base_revision: u64,
    /// Revision after applying this delta.
    pub revision: u64,
    /// Top-level fields set to a new JSON value.
    pub sets: BTreeMap<String, Value>,
    /// Top-level fields removed (skipped/default values in canonical JSON).
    pub removes: Vec<String>,
}

fn always_skip<T>(_value: &T) -> bool {
    false
}

fn skip_deadlines(value: &crate::sim::deadlines::DeadlineState) -> bool {
    value.is_empty()
}

fn skip_market_maker(value: &crate::market::MarketMakerVenueState) -> bool {
    value.is_default()
}

fn skip_liquidity(value: &crate::market::LiquidityState) -> bool {
    value.is_default()
}

#[allow(clippy::ref_option)]
fn skip_applied_pricebook(value: &Option<crate::market::AppliedPriceBook>) -> bool {
    value.is_none()
}

fn skip_supply_ledger(value: &crate::inventory::SupplyLedger) -> bool {
    value.is_empty()
}

fn skip_fundamentals(value: &crate::valuation::FundamentalFlowState) -> bool {
    value.is_empty()
}

fn skip_forecasts(value: &crate::sim::forecast::ForecastState) -> bool {
    value.is_empty()
}

fn skip_instruments(value: &crate::instruments::InstrumentsState) -> bool {
    value.is_empty()
}

fn skip_realism(value: &crate::realism::RealismState) -> bool {
    value.is_empty()
}

fn skip_market_events(value: &crate::market_events::MarketEventsState) -> bool {
    value.is_empty()
}

fn skip_armory_offer_cache(value: &crate::progression::armory::ArmoryOfferMembership) -> bool {
    value.is_empty()
}

fn skip_rfq(value: &crate::market::rfq::RfqState) -> bool {
    value.is_empty()
}

fn skip_economy(value: &crate::economy::EconomyState) -> bool {
    value.is_default()
}

fn skip_auto_buy(value: &crate::auto_buy::AutoBuyState) -> bool {
    value.is_empty()
}

fn skip_games(value: &crate::games::GamesState) -> bool {
    value.is_empty()
}

/// Expands a callback over every persisted copy-on-write partition.
///
/// Keep this list in sync with `World`'s persisted fields; the unit test in
/// `world::tests` asserts the covered snapshot keys match a fresh world.
macro_rules! with_persisted_cow_partitions {
    ($callback:ident, $($prefix:tt)*) => {
        $callback!($($prefix)*;
            (rules, always_skip),
            (profiles, always_skip),
            (deadlines, skip_deadlines),
            (ledger, always_skip),
            (codes, always_skip),
            (contacts, always_skip),
            (bots, always_skip),
            (market, always_skip),
            (market_maker, skip_market_maker),
            (liquidity, skip_liquidity),
            (applied_pricebook, skip_applied_pricebook),
            (vault, always_skip),
            (tape, always_skip),
            (inventory, always_skip),
            (supply_ledger, skip_supply_ledger),
            (fundamentals, skip_fundamentals),
            (forecasts, skip_forecasts),
            (instruments, skip_instruments),
            (realism, skip_realism),
            (market_events, skip_market_events),
            (armory_offer_cache, skip_armory_offer_cache),
            (mib, always_skip),
            (exchange, always_skip),
            (otc, always_skip),
            (wanted, always_skip),
            (quiet, always_skip),
            (lots, always_skip),
            (venue_accounts, always_skip),
            (economy, skip_economy),
            (rfq, skip_rfq),
            (progression, always_skip),
            (world_events, always_skip),
            (leagues, always_skip),
            (predictions, always_skip),
            (credit, always_skip),
            (office, always_skip),
            (trade_journal, always_skip),
            (auto_buy, skip_auto_buy),
            (idempotency, always_skip),
            (offline_reports, always_skip),
            (trade_lock_notified, always_skip),
            (games, skip_games)
        )
    };
}

macro_rules! collect_cow_identities {
    ($world:ident; $(($field:ident, $skip:path)),* $(,)?) => {
        vec![$( $world.$field.identity() ),*]
    };
}

macro_rules! count_changed_cow {
    ($world:ident, $marker:ident; $(($field:ident, $skip:path)),* $(,)?) => {{
        let identities = [$( $world.$field.identity() ),*];
        let marker_identities = &$marker.cow_identities;
        identities
            .iter()
            .enumerate()
            .filter(|(index, identity)| marker_identities.get(*index) != Some(*identity))
            .count()
    }};
}

macro_rules! collect_cow_names {
    ($_marker:tt; $(($field:ident, $skip:path)),* $(,)?) => {
        vec![$( stringify!($field) ),*]
    };
}

macro_rules! collect_cow_patches {
    ($world:ident, $marker:ident, $sets:ident, $removes:ident; $(($field:ident, $skip:path)),* $(,)?) => {{
        let mut index = 0_usize;
        $(
            {
                let field_name = stringify!($field);
                let filter_changed = match field_name {
                    "realism" => $marker.realism_enabled != $world.realism_enabled(),
                    "market_events" => {
                        $marker.market_events_enabled != $world.market_events_enabled()
                    }
                    "leagues" => $marker.narratives_enabled != $world.narratives_enabled(),
                    _ => false,
                };
                if $marker.cow_identities.get(index) != Some(&$world.$field.identity())
                    || filter_changed
                {
                    let skipped = match field_name {
                        "realism" => !$world.realism_enabled() || $skip(&*$world.$field),
                        "market_events" => {
                            !$world.market_events_enabled() || $skip(&*$world.$field)
                        }
                        _ => $skip(&*$world.$field),
                    };
                    if skipped {
                        $removes.push(field_name.to_string());
                    } else {
                        let mut value = serde_json::to_value(&*$world.$field)
                            .map_err(|err| WorldError::Snapshot(err.to_string()))?;
                        if field_name == "leagues"
                            && !$world.narratives_enabled()
                            && let Some(leagues) = value.as_object_mut()
                        {
                            leagues.remove("narratives");
                        }
                        $sets.insert(field_name.to_string(), value);
                    }
                }
                index += 1;
            }
        )*
        let _ = index;
    }};
}

impl World {
    /// Declares the full set of persisted top-level snapshot keys handled by
    /// the delta journal (copy-on-write partitions plus raw header fields).
    /// Later tasks adding persisted `World` fields must add them to the COW
    /// partition list or raw header map so deltas/checkpoints stay complete.
    #[must_use]
    pub fn persisted_cow_partition_names() -> Vec<&'static str> {
        with_persisted_cow_partitions!(collect_cow_names, ())
    }

    /// Declares the full set of persisted top-level snapshot keys handled by
    /// the delta journal (copy-on-write partitions plus raw header fields).
    /// Later tasks adding persisted `World` fields must add them to the COW
    /// partition list or raw header map so deltas/checkpoints stay complete.
    #[must_use]
    pub fn persisted_snapshot_field_names() -> Vec<&'static str> {
        let mut names = Self::persisted_cow_partition_names();
        names.extend_from_slice(&[
            "schema_version",
            "revision",
            "seed",
            "rng",
            "created_at_ms",
            "world_time_ms",
            "last_clock_real_ms",
            "catalog_version",
            "catalog_schema_version",
            "content_version",
            "snapshot_meta",
            "next_profile_serial",
            "next_session_serial",
            "active_session",
            "speed",
            "speed_epoch",
            "operator_paused",
            "session_ended_at_ms",
            "last_catchup",
            "next_ledger_id",
            "ticks_processed",
            "active_trade_lock_multiplier_bps",
            "catchup_progress",
            "last_watchlist_tick",
        ]);
        names
    }

    fn raw_snapshot(&self) -> WorldRawSnapshot {
        WorldRawSnapshot {
            schema_version: self.schema_version,
            revision: self.revision,
            seed: self.seed,
            rng: self.rng,
            created_at_ms: self.created_at_ms,
            world_time_ms: self.world_time_ms,
            last_clock_real_ms: self.last_clock_real_ms,
            catalog_version: self.catalog_version.clone(),
            catalog_schema_version: self.catalog_schema_version,
            content_version: self.content_version.clone(),
            snapshot_meta: self.snapshot_meta.clone(),
            next_profile_serial: self.next_profile_serial,
            next_session_serial: self.next_session_serial,
            active_session: self.active_session.clone(),
            speed: self.speed,
            speed_epoch: self.speed_epoch,
            operator_paused: self.operator_paused,
            session_ended_at_ms: self.session_ended_at_ms,
            last_catchup: self.last_catchup,
            next_ledger_id: self.next_ledger_id,
            ticks_processed: self.ticks_processed,
            active_trade_lock_multiplier_bps: self.active_trade_lock_multiplier_bps,
            catchup_progress: self.catchup_progress.clone(),
            last_watchlist_tick: self.last_watchlist_tick,
        }
    }

    /// Captures partition identities and scalar header values for later
    /// [`World::delta_since`] detection. Cheap: no serialization or deep copy.
    #[must_use]
    pub fn persistence_marker(&self) -> WorldMarker {
        WorldMarker {
            cow_identities: with_persisted_cow_partitions!(collect_cow_identities, self),
            raw: self.raw_snapshot(),
            realism_enabled: self.realism_enabled(),
            market_events_enabled: self.market_events_enabled(),
            narratives_enabled: self.narratives_enabled(),
        }
    }

    /// Cheap deterministic token covering persisted partition generations and
    /// public scalar header fields; used to key read-projection caches without
    /// serializing the world.
    #[must_use]
    pub fn projection_fingerprint(&self) -> u64 {
        let marker = self.persistence_marker();
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        let mut mix = |value: u64| {
            hash ^= value;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        };
        mix(marker.raw.revision);
        mix(u64::from_ne_bytes(marker.raw.world_time_ms.to_ne_bytes()));
        mix(marker.raw.ticks_processed);
        mix(marker.raw.speed);
        mix(marker.raw.speed_epoch);
        mix(u64::from(marker.raw.operator_paused));
        mix(u64::from(marker.raw.active_session.is_some()));
        if let Some(session) = marker.raw.active_session.as_ref() {
            for byte in session.id.bytes() {
                mix(u64::from(byte));
            }
            mix(session.speed);
        }
        for identity in marker.cow_identities {
            mix(identity.lineage);
            mix(identity.generation);
            mix(u64::try_from(identity.ptr_id).unwrap_or(u64::MAX));
        }
        domain::rng::splitmix64(hash)
    }

    /// Builds the deterministic top-level delta from `marker` to `self`.
    ///
    /// Returns `None` when no persisted field changed. If only volatile state
    /// changed while `revision <= last_saved_revision`, the revision is bumped
    /// with [`World::bump_revision_for_persistence`] (same optimistic revision
    /// contract as full snapshot preparation) and included in the delta.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] if a changed partition cannot be
    /// serialized to JSON.
    pub fn delta_since(
        &mut self,
        marker: &WorldMarker,
        last_saved_revision: u64,
    ) -> Result<Option<WorldDelta>, WorldError> {
        let cow_changed = with_persisted_cow_partitions!(count_changed_cow, self, marker);
        let raw_changed = self.raw_snapshot() != marker.raw;
        let filter_changed = self.realism_enabled() != marker.realism_enabled
            || self.market_events_enabled() != marker.market_events_enabled
            || self.narratives_enabled() != marker.narratives_enabled;
        if cow_changed == 0 && !raw_changed && !filter_changed {
            return Ok(None);
        }
        if self.revision <= last_saved_revision {
            self.bump_revision_for_persistence(last_saved_revision);
        }
        let mut sets = BTreeMap::new();
        let mut removes = Vec::new();
        with_persisted_cow_partitions!(collect_cow_patches, self, marker, sets, removes);
        self.insert_raw_patches(&marker.raw, &mut sets, &mut removes)?;
        if sets.is_empty() && removes.is_empty() {
            return Ok(None);
        }
        Ok(Some(WorldDelta {
            base_revision: marker.raw.revision,
            revision: self.revision,
            sets,
            removes,
        }))
    }

    #[allow(clippy::too_many_lines)]
    fn insert_raw_patches(
        &self,
        previous: &WorldRawSnapshot,
        sets: &mut BTreeMap<String, Value>,
        removes: &mut Vec<String>,
    ) -> Result<(), WorldError> {
        macro_rules! set_if_changed {
            ($name:literal, $old:expr, $new:expr, $value:expr) => {{
                if $old != $new {
                    let value = serde_json::to_value($value)
                        .map_err(|err| WorldError::Snapshot(err.to_string()))?;
                    sets.insert($name.to_string(), value);
                }
            }};
        }
        set_if_changed!(
            "schema_version",
            previous.schema_version,
            self.schema_version,
            &self.schema_version
        );
        set_if_changed!("revision", previous.revision, self.revision, &self.revision);
        set_if_changed!("seed", previous.seed, self.seed, &self.seed);
        set_if_changed!("rng", previous.rng, self.rng, &self.rng);
        set_if_changed!(
            "created_at_ms",
            previous.created_at_ms,
            self.created_at_ms,
            &self.created_at_ms
        );
        set_if_changed!(
            "world_time_ms",
            previous.world_time_ms,
            self.world_time_ms,
            &self.world_time_ms
        );
        set_if_changed!(
            "last_clock_real_ms",
            previous.last_clock_real_ms,
            self.last_clock_real_ms,
            &self.last_clock_real_ms
        );
        set_if_changed!(
            "catalog_version",
            previous.catalog_version,
            self.catalog_version,
            &self.catalog_version
        );
        set_if_changed!(
            "catalog_schema_version",
            previous.catalog_schema_version,
            self.catalog_schema_version,
            &self.catalog_schema_version
        );
        set_if_changed!(
            "content_version",
            previous.content_version,
            self.content_version,
            &self.content_version
        );
        if previous.snapshot_meta != self.snapshot_meta {
            if let Some(meta) = &self.snapshot_meta {
                let value = serde_json::to_value(meta)
                    .map_err(|err| WorldError::Snapshot(err.to_string()))?;
                sets.insert("snapshot_meta".to_string(), value);
            } else {
                removes.push("snapshot_meta".to_string());
            }
        }
        set_if_changed!(
            "next_profile_serial",
            previous.next_profile_serial,
            self.next_profile_serial,
            &self.next_profile_serial
        );
        set_if_changed!(
            "next_session_serial",
            previous.next_session_serial,
            self.next_session_serial,
            &self.next_session_serial
        );
        set_if_changed!(
            "active_session",
            previous.active_session,
            self.active_session,
            &self.active_session
        );
        set_if_changed!("speed", previous.speed, self.speed, &self.speed);
        if previous.speed_epoch != self.speed_epoch {
            if self.speed_epoch == 0 {
                removes.push("speed_epoch".to_string());
            } else {
                let value = serde_json::to_value(self.speed_epoch)
                    .map_err(|err| WorldError::Snapshot(err.to_string()))?;
                sets.insert("speed_epoch".to_string(), value);
            }
        }
        if previous.operator_paused != self.operator_paused {
            if self.operator_paused {
                sets.insert("operator_paused".to_string(), Value::Bool(true));
            } else {
                removes.push("operator_paused".to_string());
            }
        }
        set_if_changed!(
            "session_ended_at_ms",
            previous.session_ended_at_ms,
            self.session_ended_at_ms,
            &self.session_ended_at_ms
        );
        set_if_changed!(
            "last_catchup",
            previous.last_catchup,
            self.last_catchup,
            &self.last_catchup
        );
        set_if_changed!(
            "next_ledger_id",
            previous.next_ledger_id,
            self.next_ledger_id,
            &self.next_ledger_id
        );
        set_if_changed!(
            "ticks_processed",
            previous.ticks_processed,
            self.ticks_processed,
            &self.ticks_processed
        );
        set_if_changed!(
            "active_trade_lock_multiplier_bps",
            previous.active_trade_lock_multiplier_bps,
            self.active_trade_lock_multiplier_bps,
            &self.active_trade_lock_multiplier_bps
        );
        set_if_changed!(
            "catchup_progress",
            previous.catchup_progress,
            self.catchup_progress,
            &self.catchup_progress
        );
        set_if_changed!(
            "last_watchlist_tick",
            previous.last_watchlist_tick,
            self.last_watchlist_tick,
            &self.last_watchlist_tick
        );
        Ok(())
    }

    /// Applies `delta` to a full snapshot JSON value in place, validating the
    /// base/revision chain and resulting `revision` field.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Snapshot`] when the base value is not an object,
    /// has a different revision than `delta.base_revision`, or the resulting
    /// revision does not match `delta.revision`.
    pub fn apply_delta_value(value: &mut Value, delta: &WorldDelta) -> Result<(), WorldError> {
        if delta.revision <= delta.base_revision {
            return Err(WorldError::Snapshot(format!(
                "delta revision {} must be newer than base {}",
                delta.revision, delta.base_revision
            )));
        }
        if delta.removes.iter().any(|name| name == "revision") {
            return Err(WorldError::Snapshot(
                "delta must not remove the revision field".to_string(),
            ));
        }
        let patched_revision = delta
            .sets
            .get("revision")
            .and_then(Value::as_u64)
            .ok_or_else(|| {
                WorldError::Snapshot("delta must set its integer revision field".to_string())
            })?;
        if patched_revision != delta.revision {
            return Err(WorldError::Snapshot(format!(
                "delta revision patch {patched_revision} disagrees with header {}",
                delta.revision
            )));
        }
        let Some(object) = value.as_object_mut() else {
            return Err(WorldError::Snapshot(
                "delta base snapshot is not a JSON object".to_string(),
            ));
        };
        let current_revision = object.get("revision").and_then(Value::as_u64);
        if current_revision != Some(delta.base_revision) {
            return Err(WorldError::Snapshot(format!(
                "delta base revision mismatch: snapshot has {current_revision:?}, delta expects {}",
                delta.base_revision
            )));
        }
        for name in &delta.removes {
            object.remove(name);
        }
        for (name, patch) in &delta.sets {
            object.insert(name.clone(), patch.clone());
        }
        debug_assert_eq!(
            object.get("revision").and_then(Value::as_u64),
            Some(delta.revision)
        );
        Ok(())
    }

    #[cfg(test)]
    fn persisted_raw_field_names() -> Vec<&'static str> {
        vec![
            "schema_version",
            "revision",
            "seed",
            "rng",
            "created_at_ms",
            "world_time_ms",
            "last_clock_real_ms",
            "catalog_version",
            "catalog_schema_version",
            "content_version",
            "snapshot_meta",
            "next_profile_serial",
            "next_session_serial",
            "active_session",
            "speed",
            "speed_epoch",
            "operator_paused",
            "session_ended_at_ms",
            "last_catchup",
            "next_ledger_id",
            "ticks_processed",
            "active_trade_lock_multiplier_bps",
            "catchup_progress",
            "last_watchlist_tick",
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::{World, WorldDelta};
    use crate::market::rfq::RfqRequest;
    use crate::market::state::OrderSide;
    use serde_json::Value;

    fn attr_end(attr: &str) -> usize {
        let bytes = attr.as_bytes();
        let mut depth = 0_usize;
        let mut in_string = false;
        let mut index = 0_usize;
        while index < bytes.len() {
            if in_string {
                if bytes[index] == b'\\' {
                    index += 2;
                    continue;
                }
                if bytes[index] == b'"' {
                    in_string = false;
                }
                index += 1;
                continue;
            }
            match bytes[index] {
                b'"' => in_string = true,
                b'[' => depth += 1,
                b']' => {
                    depth -= 1;
                    if depth == 0 {
                        return index + 1;
                    }
                }
                _ => {}
            }
            index += 1;
        }
        panic!("unterminated attribute: {attr}");
    }

    fn serde_attr_has_skip(attr: &str) -> bool {
        let Some(inner) = attr
            .strip_prefix("#[serde(")
            .and_then(|rest| rest.strip_suffix(")]"))
        else {
            return false;
        };
        for (index, _) in inner.match_indices("skip") {
            let before = inner[..index].chars().next_back();
            let after = inner[index + 4..].chars().next();
            let ident_before = before.is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_');
            let ident_after = after.is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_');
            if !ident_before && !ident_after {
                return true;
            }
        }
        false
    }

    fn parse_world_struct_fields(source: &str) -> (Vec<String>, Vec<String>) {
        let marker = "pub struct World {";
        let body_start = source.find(marker).expect("World struct marker") + marker.len();
        let bytes = source.as_bytes();
        let mut depth = 1_usize;
        let mut body_end = body_start;
        while body_end < bytes.len() && depth > 0 {
            match bytes[body_end] {
                b'{' => depth += 1,
                b'}' => depth -= 1,
                _ => {}
            }
            if depth == 0 {
                break;
            }
            body_end += 1;
        }
        assert_eq!(depth, 0, "World struct closing brace");
        let body = &source[body_start..body_end];
        let mut persisted = Vec::new();
        let mut skipped = Vec::new();
        let mut pending_attrs = Vec::new();
        let mut index = 0_usize;
        while index < body.len() {
            let rest = &body[index..];
            let ch = rest.chars().next().expect("non-empty rest");
            if ch.is_whitespace() {
                index += ch.len_utf8();
                continue;
            }
            if rest.starts_with("//") {
                index += rest.find('\n').map_or(rest.len(), |pos| pos + 1);
                continue;
            }
            if rest.starts_with("#[") {
                let end = attr_end(rest);
                pending_attrs.push(rest[..end].to_string());
                index += end;
                continue;
            }
            let mut segment_end = 0_usize;
            let mut angle = 0_i32;
            let mut paren = 0_i32;
            let mut bracket = 0_i32;
            let segment_bytes = rest.as_bytes();
            while segment_end < segment_bytes.len() {
                match segment_bytes[segment_end] {
                    b'<' => angle += 1,
                    b'>' if angle > 0 => angle -= 1,
                    b'(' => paren += 1,
                    b')' => paren -= 1,
                    b'[' => bracket += 1,
                    b']' => bracket -= 1,
                    b',' if angle == 0 && paren == 0 && bracket == 0 => break,
                    _ => {}
                }
                segment_end += 1;
            }
            let segment = rest[..segment_end].trim();
            if !segment.is_empty() {
                let left = segment.split_once(':').expect("World field colon").0.trim();
                let mut field_name = left;
                if let Some(after_pub) = left.strip_prefix("pub") {
                    let after_pub = after_pub.trim_start();
                    if let Some(rest) = after_pub.strip_prefix('(') {
                        let close = rest.find(')').expect("visibility closing paren");
                        field_name = rest[close + 1..].trim();
                    } else {
                        field_name = after_pub.trim();
                    }
                }
                assert!(!field_name.is_empty(), "empty World field name");
                if pending_attrs.iter().any(|attr| serde_attr_has_skip(attr)) {
                    skipped.push(field_name.to_string());
                } else {
                    persisted.push(field_name.to_string());
                }
            }
            pending_attrs.clear();
            index += segment_end;
            if index < body.len() {
                index += 1;
            }
        }
        (persisted, skipped)
    }

    fn parity_world() -> World {
        let mut world = fresh_curated_world();
        world
            .realism
            .replace(crate::realism::RealismState::default());
        world
            .market_events
            .replace(crate::market_events::MarketEventsState::default());
        world
            .forecasts
            .replace(crate::sim::forecast::ForecastState::default());
        world
            .instruments
            .replace(crate::instruments::InstrumentsState::default());
        world.leagues.narratives = crate::world_events::state::NarrativesState::default();
        world
    }

    fn delta_apply_and_compare(world: &mut World, mutate: impl FnOnce(&mut World)) -> WorldDelta {
        let mut applied = world.to_snapshot_value().expect("base full snapshot");
        let marker = world.persistence_marker();
        let saved_revision = world.revision;
        mutate(world);
        world.revision = world.revision.saturating_add(1);
        let delta = world
            .delta_since(&marker, saved_revision)
            .expect("delta builds")
            .expect("mutation must produce a delta");
        World::apply_delta_value(&mut applied, &delta).expect("delta applies to base snapshot");
        let full = world.to_snapshot_value().expect("new full snapshot");
        assert_eq!(
            applied, full,
            "delta-applied snapshot diverged from full snapshot: delta={delta:?}"
        );
        delta
    }

    #[test]
    fn world_struct_persisted_fields_match_delta_inventory() {
        let source = include_str!("mod.rs");
        let (persisted, skipped) = parse_world_struct_fields(source);
        let declared = World::persisted_snapshot_field_names();
        let declared_set: std::collections::BTreeSet<&str> = declared.iter().copied().collect();
        assert_eq!(
            declared_set.len(),
            declared.len(),
            "persisted_snapshot_field_names contains duplicates"
        );
        let persisted_set: std::collections::BTreeSet<&str> =
            persisted.iter().map(String::as_str).collect();
        assert_eq!(
            persisted_set.len(),
            persisted.len(),
            "World struct contains duplicate field names"
        );
        let missing: Vec<&str> = persisted_set.difference(&declared_set).copied().collect();
        let extra: Vec<&str> = declared_set.difference(&persisted_set).copied().collect();
        assert!(
            missing.is_empty() && extra.is_empty(),
            "World struct persisted fields and delta inventory differ: missing_from_inventory={missing:?}, extra_in_inventory={extra:?}"
        );
        let skipped_set: std::collections::BTreeSet<&str> =
            skipped.iter().map(String::as_str).collect();
        let overlap: Vec<&str> = skipped_set.intersection(&declared_set).copied().collect();
        assert!(
            overlap.is_empty(),
            "serde-skipped World fields must not be declared as persisted: {overlap:?}"
        );
        assert!(
            persisted_set.is_disjoint(&skipped_set),
            "persisted and serde-skipped World fields overlap"
        );
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn snapshot_delta_parity_for_optional_fields_enabled_transitions() {
        let mut world = parity_world();
        world.rules.simulation.realism.enabled = true;
        world.rules.simulation.market_events.enabled = true;
        world.rules.simulation.narratives_enabled = true;
        world.rules.simulation.fundamentals.enabled = true;
        world.rules.simulation.agent_models.enabled = true;
        world.rules.simulation.instruments.enabled = true;

        let delta = delta_apply_and_compare(&mut world, |w| {
            w.realism.sponsorships.next_contract_serial = 1;
        });
        assert!(delta.sets.contains_key("realism"));
        assert!(
            world
                .to_snapshot_value()
                .expect("snapshot")
                .get("realism")
                .is_some()
        );
        let delta = delta_apply_and_compare(&mut world, |w| {
            w.realism.replace(crate::realism::RealismState::default());
        });
        assert!(delta.removes.iter().any(|name| name == "realism"));
        assert!(
            world
                .to_snapshot_value()
                .expect("snapshot")
                .get("realism")
                .is_none()
        );

        let delta = delta_apply_and_compare(&mut world, |w| {
            w.market_events.next_serial = 1;
        });
        assert!(delta.sets.contains_key("market_events"));
        assert!(
            world
                .to_snapshot_value()
                .expect("snapshot")
                .get("market_events")
                .is_some()
        );
        let delta = delta_apply_and_compare(&mut world, |w| {
            w.market_events
                .replace(crate::market_events::MarketEventsState::default());
        });
        assert!(delta.removes.iter().any(|name| name == "market_events"));
        assert!(
            world
                .to_snapshot_value()
                .expect("snapshot")
                .get("market_events")
                .is_none()
        );

        let delta = delta_apply_and_compare(&mut world, |w| {
            w.leagues.narratives.initialized = true;
        });
        assert!(delta.sets.contains_key("leagues"));
        assert!(
            delta
                .sets
                .get("leagues")
                .and_then(Value::as_object)
                .is_some_and(|leagues| leagues.contains_key("narratives"))
        );
        assert!(
            world
                .to_snapshot_value()
                .expect("snapshot")
                .get("leagues")
                .and_then(Value::as_object)
                .is_some_and(|leagues| leagues.contains_key("narratives"))
        );
        let delta = delta_apply_and_compare(&mut world, |w| {
            w.leagues.narratives = crate::world_events::state::NarrativesState::default();
        });
        assert!(delta.sets.contains_key("leagues"));
        assert!(
            !world
                .to_snapshot_value()
                .expect("snapshot")
                .get("leagues")
                .and_then(Value::as_object)
                .is_some_and(|leagues| leagues.contains_key("narratives"))
        );

        let delta = delta_apply_and_compare(&mut world, |w| {
            w.forecasts.total_issued = 1;
        });
        assert!(delta.sets.contains_key("forecasts"));
        assert!(
            world
                .to_snapshot_value()
                .expect("snapshot")
                .get("forecasts")
                .is_some()
        );
        let delta = delta_apply_and_compare(&mut world, |w| {
            w.forecasts
                .replace(crate::sim::forecast::ForecastState::default());
        });
        assert!(delta.removes.iter().any(|name| name == "forecasts"));
        assert!(
            world
                .to_snapshot_value()
                .expect("snapshot")
                .get("forecasts")
                .is_none()
        );

        let delta = delta_apply_and_compare(&mut world, |w| {
            w.instruments.next_serial = 2;
        });
        assert!(delta.sets.contains_key("instruments"));
        assert!(
            world
                .to_snapshot_value()
                .expect("snapshot")
                .get("instruments")
                .is_some()
        );
        let delta = delta_apply_and_compare(&mut world, |w| {
            w.instruments
                .replace(crate::instruments::InstrumentsState::default());
        });
        assert!(delta.removes.iter().any(|name| name == "instruments"));
        assert!(
            world
                .to_snapshot_value()
                .expect("snapshot")
                .get("instruments")
                .is_none()
        );
    }

    #[test]
    fn snapshot_delta_parity_for_forecasts_and_instruments_flag_cases() {
        for forecasts_enabled in [false, true] {
            for instruments_enabled in [false, true] {
                let mut world = parity_world();
                world.rules.simulation.fundamentals.enabled = forecasts_enabled;
                world.rules.simulation.agent_models.enabled = forecasts_enabled;
                world.rules.simulation.instruments.enabled = instruments_enabled;
                world.forecasts.total_issued = 1;
                world.instruments.next_serial = 2;
                let base = world.to_snapshot_value().expect("base snapshot");
                assert!(base.get("forecasts").is_some());
                assert!(base.get("instruments").is_some());

                let delta = delta_apply_and_compare(&mut world, |w| {
                    w.forecasts.total_issued = 2;
                    w.instruments.next_serial = 3;
                });
                assert!(delta.sets.contains_key("forecasts"));
                assert!(delta.sets.contains_key("instruments"));
                let full = world.to_snapshot_value().expect("full snapshot");
                assert_eq!(
                    full.get("forecasts")
                        .and_then(|value| value.get("total_issued"))
                        .and_then(Value::as_u64),
                    Some(2)
                );
                assert_eq!(
                    full.get("instruments")
                        .and_then(|value| value.get("next_serial"))
                        .and_then(Value::as_u64),
                    Some(3)
                );
            }
        }
    }

    #[test]
    fn snapshot_delta_parity_when_disabled_features_have_persisted_state() {
        let mut world = parity_world();
        world.rules.simulation.realism.enabled = false;
        world.rules.simulation.market_events.enabled = false;
        world.rules.simulation.narratives_enabled = false;
        world.realism.sponsorships.next_contract_serial = 1;
        world.market_events.next_serial = 1;
        world.leagues.narratives.initialized = true;
        let base = world.to_snapshot_value().expect("base snapshot");
        assert!(base.get("realism").is_none());
        assert!(base.get("market_events").is_none());
        assert!(
            base.get("leagues")
                .and_then(Value::as_object)
                .is_some_and(|leagues| !leagues.contains_key("narratives"))
        );

        let delta = delta_apply_and_compare(&mut world, |w| {
            w.realism.sponsorships.next_contract_serial = 2;
        });
        assert!(
            delta.removes.iter().any(|name| name == "realism"),
            "disabled realism delta must remove the field: {delta:?}"
        );
        assert!(!delta.sets.contains_key("realism"));
        let delta = delta_apply_and_compare(&mut world, |w| {
            w.market_events.next_serial = 2;
        });
        assert!(
            delta.removes.iter().any(|name| name == "market_events"),
            "disabled market_events delta must remove the field: {delta:?}"
        );
        assert!(!delta.sets.contains_key("market_events"));
        let delta = delta_apply_and_compare(&mut world, |w| {
            w.leagues.narratives.last_refresh_ms = 1;
        });
        assert!(delta.sets.contains_key("leagues"));
        assert!(
            delta
                .sets
                .get("leagues")
                .and_then(Value::as_object)
                .is_some_and(|leagues| !leagues.contains_key("narratives")),
            "disabled narratives must be omitted from leagues delta: {delta:?}"
        );

        let delta = delta_apply_and_compare(&mut world, |w| {
            w.realism.replace(crate::realism::RealismState::default());
        });
        assert!(delta.removes.iter().any(|name| name == "realism"));
        let delta = delta_apply_and_compare(&mut world, |w| {
            w.market_events
                .replace(crate::market_events::MarketEventsState::default());
        });
        assert!(delta.removes.iter().any(|name| name == "market_events"));
        let delta = delta_apply_and_compare(&mut world, |w| {
            w.leagues.narratives = crate::world_events::state::NarrativesState::default();
        });
        assert!(delta.sets.contains_key("leagues"));
    }

    #[test]
    fn operator_paused_delta_sets_and_removes_roundtrip() {
        let value: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/snapshots/v2_current.json"
        ))
        .expect("fixture JSON");
        let mut base = value.clone();
        let mut world = World::from_snapshot_value(value).expect("fixture decodes");
        assert!(!world.operator_paused);
        let marker = world.persistence_marker();
        let saved_revision = world.revision;
        world.operator_paused = true;
        world.revision = world.revision.saturating_add(1);
        let delta = world
            .delta_since(&marker, saved_revision)
            .expect("delta builds")
            .expect("pause changes delta");
        assert_eq!(delta.sets.get("operator_paused"), Some(&Value::Bool(true)));
        World::apply_delta_value(&mut base, &delta).expect("apply pause delta");
        let paused = World::from_snapshot_value(base.clone()).expect("decode paused base");
        assert!(paused.operator_paused);

        let marker = world.persistence_marker();
        let saved_revision = world.revision;
        world.operator_paused = false;
        world.revision = world.revision.saturating_add(1);
        let delta = world
            .delta_since(&marker, saved_revision)
            .expect("delta builds")
            .expect("resume changes delta");
        assert!(
            delta.removes.iter().any(|name| name == "operator_paused"),
            "resume delta must remove skipped operator_paused: {delta:?}"
        );
        assert!(!delta.sets.contains_key("operator_paused"));
        World::apply_delta_value(&mut base, &delta).expect("apply resume delta");
        let resumed = World::from_snapshot_value(base).expect("decode resumed base");
        assert!(!resumed.operator_paused);
    }

    #[test]
    fn rfq_partition_delta_roundtrip_sets_and_removes() {
        let value: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/snapshots/v2_current.json"
        ))
        .expect("fixture JSON");
        let mut base = value;
        let mut world = World::from_snapshot_value(base.clone()).expect("fixture decodes");
        let marker = world.persistence_marker();
        let saved_revision = world.revision;
        world.rfq.requests.insert(
            "rfq_000001".to_string(),
            RfqRequest {
                id: "rfq_000001".to_string(),
                requester_id: "p_test".to_string(),
                sku: "sticker-34_stack".to_string(),
                side: OrderSide::Buy,
                qty: 1,
                price_cents: 1_000,
                client_request_id: None,
                created_at_ms: world.world_time_ms,
                expires_at_ms: world.world_time_ms.saturating_add(60_000),
                status: "open".to_string(),
                accepted_quote_id: None,
                executed_trade_id: None,
            },
        );
        world.revision = world.revision.saturating_add(1);
        let delta = world
            .delta_since(&marker, saved_revision)
            .expect("delta builds")
            .expect("rfq change delta");
        assert!(
            delta.sets.contains_key("rfq"),
            "delta must carry rfq partition"
        );
        World::apply_delta_value(&mut base, &delta).expect("apply rfq delta");
        let decoded = World::from_snapshot_value(base.clone()).expect("decode delta base");
        assert_eq!(decoded.rfq, world.rfq);

        let marker = world.persistence_marker();
        let saved_revision = world.revision;
        world.rfq.requests.clear();
        world.revision = world.revision.saturating_add(1);
        let clear_delta = world
            .delta_since(&marker, saved_revision)
            .expect("delta builds")
            .expect("empty rfq delta");
        assert!(clear_delta.removes.iter().any(|name| name == "rfq"));
        World::apply_delta_value(&mut base, &clear_delta).expect("apply rfq removal");
        let decoded = World::from_snapshot_value(base).expect("decode cleared delta");
        assert!(decoded.rfq.is_empty());
    }

    fn fresh_curated_world() -> World {
        use std::collections::BTreeMap;

        let data_dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
        let catalog_text =
            std::fs::read_to_string(data_dir.join("catalog.json")).expect("curated catalog");
        let catalog = domain::catalog::parse_catalog(&catalog_text).expect("catalog parses");
        let documents = domain::content::CONTENT_FILES
            .into_iter()
            .map(|stem| {
                let path = data_dir.join("content").join(format!("{stem}.json"));
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
                (stem.to_string(), text)
            })
            .collect::<BTreeMap<_, _>>();
        let content = domain::content::parse_content(&documents).expect("content parses");
        crate::world::initialize_new_world(
            &catalog,
            &content,
            &content.config,
            730,
            crate::progression::time::DAY_MS * 7 * 1_000,
        )
        .expect("fresh curated world")
    }

    #[test]
    fn armory_offer_cache_delta_roundtrip_sets_and_removes() {
        let mut world = fresh_curated_world();
        assert!(!world.armory_offer_cache.is_empty());
        let mut base = world.to_snapshot_value().expect("fresh snapshot");
        let marker = world.persistence_marker();
        let saved_revision = world.revision;
        world
            .armory_offer_cache
            .replace(crate::progression::armory::ArmoryOfferMembership::default());
        world.revision = world.revision.saturating_add(1);
        let clear = world
            .delta_since(&marker, saved_revision)
            .expect("clear delta")
            .expect("cache removal delta");
        assert!(
            clear
                .removes
                .iter()
                .any(|name| name == "armory_offer_cache"),
            "cache clear must emit remove: {clear:?}"
        );
        assert!(!clear.sets.contains_key("armory_offer_cache"));
        World::apply_delta_value(&mut base, &clear).expect("apply clear delta");
        let cleared = World::from_snapshot_value(base.clone()).expect("decode cleared");
        assert!(cleared.armory_offer_cache.is_empty());

        let marker = cleared.persistence_marker();
        let saved_revision = cleared.revision;
        world.refresh_armory_offer_cache();
        world.revision = cleared.revision.saturating_add(1);
        let set = world
            .delta_since(&marker, saved_revision)
            .expect("set delta")
            .expect("cache set delta");
        assert!(
            set.sets.contains_key("armory_offer_cache"),
            "cache restore must emit set: {set:?}"
        );
        assert!(!set.removes.iter().any(|name| name == "armory_offer_cache"));
        World::apply_delta_value(&mut base, &set).expect("apply set delta");
        let restored = World::from_snapshot_value(base).expect("decode restored");
        assert_eq!(restored.armory_offer_cache, world.armory_offer_cache);
    }

    #[test]
    fn persisted_field_inventory_covers_fixture_and_skipped_fields() {
        let value: Value = serde_json::from_str(include_str!(
            "../../tests/fixtures/snapshots/v2_current.json"
        ))
        .expect("fixture JSON");
        let declared = World::persisted_snapshot_field_names();
        for key in value.as_object().expect("fixture object").keys() {
            assert!(
                declared.contains(&key.as_str()),
                "fixture key `{key}` missing from persisted field inventory"
            );
        }
        let fresh = fresh_curated_world();
        let fresh_value = fresh.to_snapshot_value().expect("fresh snapshot");
        assert!(
            fresh_value.get("armory_offer_cache").is_some(),
            "fresh world snapshot must include armory_offer_cache"
        );
        for key in fresh_value.as_object().expect("fresh object").keys() {
            assert!(
                declared.contains(&key.as_str()),
                "fresh key `{key}` missing from persisted field inventory"
            );
        }
        for skipped in [
            "deadlines",
            "market_maker",
            "liquidity",
            "applied_pricebook",
            "supply_ledger",
            "fundamentals",
            "forecasts",
            "instruments",
            "realism",
            "market_events",
            "rfq",
            "economy",
            "auto_buy",
            "games",
            "armory_offer_cache",
            "snapshot_meta",
            "speed_epoch",
            "operator_paused",
        ] {
            assert!(
                declared.contains(&skipped),
                "skipped/default field `{skipped}` must stay declared"
            );
        }
        let mut unique = declared.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), declared.len(), "duplicate declared fields");
        let raw = World::persisted_raw_field_names();
        for raw_name in &raw {
            assert!(
                declared.contains(raw_name),
                "raw field `{raw_name}` missing"
            );
        }
    }
}
