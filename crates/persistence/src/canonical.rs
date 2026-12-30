//! World canonical JSON encoding.
//!
//! Persisted top-level [`World`] fields are encoded through an explicit field
//! descriptor table (mirroring serde field names, `skip_serializing_if`
//! predicates and snapshot filters), deterministically in parallel, and
//! concatenated in sorted key order. The generic sorted-key serializer,
//! scratch pool, escaping helpers and FNV-1a fingerprinting live in the pure
//! `snapshot-codec` crate; this module owns only the World field table/filters
//! and `World`-specific byte assembly until the World bridge moves to the
//! engine in B4-3.
//!
//! The resulting bytes and fingerprint are identical to sequential encoding
//! and to the legacy `Value` path.

use engine::world::World;
use serde::ser::Serialize;

pub use snapshot_codec::{CanonicalError, CanonicalJson, canonical_json};
use snapshot_codec::{
    Fnv1a, ScratchPool, encode_serializable_with_skip, escaped_json_str_len, push_escaped_str,
};

type Result<T> = std::result::Result<T, CanonicalError>;

/// Top-level snapshot filtering flags matching [`World::to_snapshot_value`].
#[derive(Clone, Copy)]
struct WorldEncodingFilters {
    realism: bool,
    market_events: bool,
    narratives: bool,
}

/// One persisted top-level [`World`] snapshot field.
///
/// The table mirrors `World`'s serde field names, `skip_serializing_if`
/// predicates, and optional snapshot filters. A coverage test guards the table
/// against [`World::persisted_snapshot_field_names`].
#[derive(Clone, Copy)]
struct WorldField {
    key: &'static str,
    include: fn(&World, WorldEncodingFilters) -> bool,
    encode: fn(&World, &mut Vec<u8>, &ScratchPool, WorldEncodingFilters) -> Result<()>,
}

fn include_always(_world: &World, _filters: WorldEncodingFilters) -> bool {
    true
}

fn include_snapshot_meta(world: &World, _filters: WorldEncodingFilters) -> bool {
    world.snapshot_meta.is_some()
}

fn include_speed_epoch(world: &World, _filters: WorldEncodingFilters) -> bool {
    world.speed_epoch != 0
}

fn include_operator_paused(world: &World, _filters: WorldEncodingFilters) -> bool {
    world.operator_paused
}

fn include_deadlines(world: &World, _filters: WorldEncodingFilters) -> bool {
    !world.deadlines.is_empty()
}

fn include_market_maker(world: &World, _filters: WorldEncodingFilters) -> bool {
    !world.market_maker.is_default()
}

fn include_liquidity(world: &World, _filters: WorldEncodingFilters) -> bool {
    !world.liquidity.is_default()
}

fn include_applied_pricebook(world: &World, _filters: WorldEncodingFilters) -> bool {
    world.applied_pricebook.is_some()
}

fn include_supply_ledger(world: &World, _filters: WorldEncodingFilters) -> bool {
    !world.supply_ledger.is_empty()
}

fn include_fundamentals(world: &World, _filters: WorldEncodingFilters) -> bool {
    !world.fundamentals.is_empty()
}

fn include_forecasts(world: &World, _filters: WorldEncodingFilters) -> bool {
    !world.forecasts.is_empty()
}

fn include_instruments(world: &World, _filters: WorldEncodingFilters) -> bool {
    !world.instruments.is_empty()
}

fn include_realism(world: &World, filters: WorldEncodingFilters) -> bool {
    filters.realism && !world.realism.is_empty()
}

fn include_market_events(world: &World, filters: WorldEncodingFilters) -> bool {
    filters.market_events && !world.market_events.is_empty()
}

fn include_armory_offer_cache(world: &World, _filters: WorldEncodingFilters) -> bool {
    !world.armory_offer_cache.is_empty()
}

fn include_economy(world: &World, _filters: WorldEncodingFilters) -> bool {
    !world.economy.is_default()
}

fn include_auto_buy(world: &World, _filters: WorldEncodingFilters) -> bool {
    !world.auto_buy.is_empty()
}

fn include_rfq(world: &World, _filters: WorldEncodingFilters) -> bool {
    !world.rfq.is_empty()
}

fn include_games(world: &World, _filters: WorldEncodingFilters) -> bool {
    !world.games.is_empty()
}

fn encode_serializable_field<T: ?Sized + Serialize>(
    value: &T,
    skip_leagues_narratives: bool,
    out: &mut Vec<u8>,
    pool: &ScratchPool,
) -> Result<()> {
    let pending_skip: &'static [&'static str] = if skip_leagues_narratives {
        &["narratives"]
    } else {
        &[]
    };
    encode_serializable_with_skip(value, pending_skip, out, pool)
}

fn encode_leagues_field(
    world: &World,
    out: &mut Vec<u8>,
    pool: &ScratchPool,
    filters: WorldEncodingFilters,
) -> Result<()> {
    encode_serializable_field(&world.leagues, !filters.narratives, out, pool)
}

macro_rules! world_field {
    ($key:literal, $field:ident, $include:expr) => {
        WorldField {
            key: $key,
            include: $include,
            encode: |world, out, pool, _filters| {
                encode_serializable_field(&world.$field, false, out, pool)
            },
        }
    };
}

static WORLD_FIELDS: &[WorldField] = &[
    world_field!("schema_version", schema_version, include_always),
    world_field!("revision", revision, include_always),
    world_field!("seed", seed, include_always),
    world_field!("rng", rng, include_always),
    world_field!("created_at_ms", created_at_ms, include_always),
    world_field!("world_time_ms", world_time_ms, include_always),
    world_field!("last_clock_real_ms", last_clock_real_ms, include_always),
    world_field!("rules", rules, include_always),
    world_field!("catalog_version", catalog_version, include_always),
    world_field!(
        "catalog_schema_version",
        catalog_schema_version,
        include_always
    ),
    world_field!("content_version", content_version, include_always),
    world_field!("snapshot_meta", snapshot_meta, include_snapshot_meta),
    world_field!("profiles", profiles, include_always),
    world_field!("next_profile_serial", next_profile_serial, include_always),
    world_field!("next_session_serial", next_session_serial, include_always),
    world_field!("active_session", active_session, include_always),
    world_field!("speed", speed, include_always),
    world_field!("speed_epoch", speed_epoch, include_speed_epoch),
    world_field!("operator_paused", operator_paused, include_operator_paused),
    world_field!("deadlines", deadlines, include_deadlines),
    world_field!("session_ended_at_ms", session_ended_at_ms, include_always),
    world_field!("last_catchup", last_catchup, include_always),
    world_field!("ledger", ledger, include_always),
    world_field!("next_ledger_id", next_ledger_id, include_always),
    world_field!("codes", codes, include_always),
    world_field!("contacts", contacts, include_always),
    world_field!("ticks_processed", ticks_processed, include_always),
    world_field!("bots", bots, include_always),
    world_field!("market", market, include_always),
    world_field!("market_maker", market_maker, include_market_maker),
    world_field!("liquidity", liquidity, include_liquidity),
    world_field!(
        "applied_pricebook",
        applied_pricebook,
        include_applied_pricebook
    ),
    world_field!("vault", vault, include_always),
    world_field!("tape", tape, include_always),
    world_field!("inventory", inventory, include_always),
    world_field!("supply_ledger", supply_ledger, include_supply_ledger),
    world_field!("fundamentals", fundamentals, include_fundamentals),
    world_field!("forecasts", forecasts, include_forecasts),
    world_field!("instruments", instruments, include_instruments),
    world_field!("realism", realism, include_realism),
    world_field!("market_events", market_events, include_market_events),
    world_field!(
        "armory_offer_cache",
        armory_offer_cache,
        include_armory_offer_cache
    ),
    world_field!("mib", mib, include_always),
    world_field!(
        "active_trade_lock_multiplier_bps",
        active_trade_lock_multiplier_bps,
        include_always
    ),
    world_field!("exchange", exchange, include_always),
    world_field!("otc", otc, include_always),
    world_field!("wanted", wanted, include_always),
    world_field!("quiet", quiet, include_always),
    world_field!("lots", lots, include_always),
    world_field!("venue_accounts", venue_accounts, include_always),
    world_field!("economy", economy, include_economy),
    world_field!("progression", progression, include_always),
    world_field!("world_events", world_events, include_always),
    WorldField {
        key: "leagues",
        include: include_always,
        encode: encode_leagues_field,
    },
    world_field!("predictions", predictions, include_always),
    world_field!("credit", credit, include_always),
    world_field!("office", office, include_always),
    world_field!("trade_journal", trade_journal, include_always),
    world_field!("auto_buy", auto_buy, include_auto_buy),
    world_field!("rfq", rfq, include_rfq),
    world_field!("idempotency", idempotency, include_always),
    world_field!("offline_reports", offline_reports, include_always),
    world_field!("catchup_progress", catchup_progress, include_always),
    world_field!("last_watchlist_tick", last_watchlist_tick, include_always),
    world_field!("trade_lock_notified", trade_lock_notified, include_always),
    world_field!("games", games, include_games),
];

#[derive(Debug)]
struct EncodedWorldField {
    key: &'static str,
    bytes: Vec<u8>,
}

fn encode_world_fields_with_workers(
    world: &World,
    filters: WorldEncodingFilters,
    workers: usize,
) -> Result<Vec<EncodedWorldField>> {
    encode_fields_with_workers(world, WORLD_FIELDS, filters, workers)
}

fn encode_fields_with_workers(
    world: &World,
    table: &[WorldField],
    filters: WorldEncodingFilters,
    workers: usize,
) -> Result<Vec<EncodedWorldField>> {
    let mut fields: Vec<WorldField> = table
        .iter()
        .copied()
        .filter(|field| (field.include)(world, filters))
        .collect();
    fields.sort_by(|left, right| left.key.cmp(right.key));
    if fields.is_empty() {
        return Ok(Vec::new());
    }
    let worker_count = workers.clamp(1, fields.len());
    if worker_count == 1 {
        let pool = ScratchPool::new();
        let mut encoded = Vec::with_capacity(fields.len());
        for field in &fields {
            let mut bytes = Vec::new();
            (field.encode)(world, &mut bytes, &pool, filters)?;
            encoded.push(EncodedWorldField {
                key: field.key,
                bytes,
            });
        }
        return Ok(encoded);
    }
    let results: Vec<std::sync::OnceLock<Result<Vec<u8>>>> = (0..fields.len())
        .map(|_| std::sync::OnceLock::new())
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let join_result: Result<()> = std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for _ in 0..worker_count {
            let fields = &fields;
            let results = &results;
            let next = &next;
            handles.push(scope.spawn(move || {
                let pool = ScratchPool::new();
                loop {
                    let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some(field) = fields.get(index) else {
                        break;
                    };
                    let mut bytes = Vec::new();
                    let outcome = (field.encode)(world, &mut bytes, &pool, filters).map(|()| bytes);
                    let _ = results[index].set(outcome);
                }
            }));
        }
        let mut panicked = false;
        for handle in handles {
            if handle.join().is_err() {
                panicked = true;
            }
        }
        if panicked {
            Err(CanonicalError::new("snapshot canonical worker panicked"))
        } else {
            Ok(())
        }
    });
    join_result?;
    let mut encoded = Vec::with_capacity(fields.len());
    for (field, result) in fields.iter().zip(results) {
        let outcome = result
            .into_inner()
            .ok_or_else(|| CanonicalError::new("snapshot canonical worker returned no result"))?;
        let bytes = outcome?;
        encoded.push(EncodedWorldField {
            key: field.key,
            bytes,
        });
    }
    Ok(encoded)
}

fn default_encode_workers() -> usize {
    std::thread::available_parallelism()
        .map_or(1, std::num::NonZeroUsize::get)
        .clamp(1, 8)
}

fn encode_world_canonical_bytes_with_workers(
    world: &World,
    compute_hash: bool,
    workers: usize,
) -> Result<(Vec<u8>, u64)> {
    let filters = WorldEncodingFilters {
        realism: world.realism_enabled(),
        market_events: world.market_events_enabled(),
        narratives: world.narratives_enabled(),
    };
    let encoded = encode_world_fields_with_workers(world, filters, workers)?;
    let mut capacity = 2usize;
    for (index, field) in encoded.iter().enumerate() {
        if index > 0 {
            capacity = capacity.saturating_add(1);
        }
        capacity = capacity
            .saturating_add(escaped_json_str_len(field.key.as_bytes()))
            .saturating_add(1)
            .saturating_add(field.bytes.len());
    }
    let mut bytes = Vec::with_capacity(capacity);
    let mut hasher = Fnv1a::new();
    bytes.push(b'{');
    if compute_hash {
        hasher.update(b"{");
    }
    for (index, field) in encoded.iter().enumerate() {
        if index > 0 {
            bytes.push(b',');
            if compute_hash {
                hasher.update(b",");
            }
        }
        let key_start = bytes.len();
        push_escaped_str(&mut bytes, field.key);
        bytes.push(b':');
        bytes.extend_from_slice(&field.bytes);
        if compute_hash {
            hasher.update(&bytes[key_start..]);
        }
    }
    bytes.push(b'}');
    let fingerprint = if compute_hash {
        hasher.update(b"}");
        hasher.finish()
    } else {
        0
    };
    Ok((bytes, fingerprint))
}

/// Encodes `world` into canonical snapshot JSON bytes + fingerprint without
/// constructing an intermediate [`serde_json::Value`].
///
/// # Errors
///
/// Returns a canonical serialization error when the world cannot be encoded.
fn encode_world_canonical_bytes(world: &World, compute_hash: bool) -> Result<(Vec<u8>, u64)> {
    encode_world_canonical_bytes_with_workers(world, compute_hash, default_encode_workers())
}

/// Encodes `world` into canonical snapshot JSON bytes without computing the
/// FNV fingerprint (which can run concurrently with compression).
///
/// # Errors
///
/// Returns a canonical serialization error when the world cannot be encoded.
pub fn canonical_world_bytes(world: &World) -> Result<Vec<u8>> {
    encode_world_canonical_bytes(world, false).map(|(bytes, _)| bytes)
}

/// Encodes `world` into canonical snapshot JSON bytes and fingerprint.
///
/// # Errors
///
/// Returns a canonical serialization error when the world cannot be encoded.
pub fn canonical_world_snapshot(world: &World) -> Result<CanonicalJson> {
    let (bytes, fingerprint) = encode_world_canonical_bytes(world, true)?;
    Ok(CanonicalJson { bytes, fingerprint })
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use domain::catalog::parse_catalog;
    use domain::content::{CONTENT_FILES, parse_content};
    use engine::world::{World, initialize_new_world};

    use super::{
        CanonicalError, ScratchPool, WORLD_FIELDS, WorldEncodingFilters, WorldField,
        canonical_json, canonical_world_snapshot, encode_fields_with_workers,
        encode_world_canonical_bytes_with_workers, include_always,
    };
    use crate::StoredWorld;

    fn fnv1a(bytes: &[u8]) -> u64 {
        let mut hash = 0xCBF2_9CE4_8422_2325_u64;
        for &byte in bytes {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
        }
        hash
    }

    fn parallel_panic_field(
        _world: &World,
        _out: &mut Vec<u8>,
        _pool: &ScratchPool,
        _filters: WorldEncodingFilters,
    ) -> super::Result<()> {
        panic!("intentional snapshot encoder worker panic");
    }

    fn parallel_error_field(
        _world: &World,
        _out: &mut Vec<u8>,
        _pool: &ScratchPool,
        _filters: WorldEncodingFilters,
    ) -> super::Result<()> {
        Err(CanonicalError::new("intentional field error"))
    }

    #[allow(clippy::unnecessary_wraps)]
    fn parallel_ok_field(
        _world: &World,
        out: &mut Vec<u8>,
        _pool: &ScratchPool,
        _filters: WorldEncodingFilters,
    ) -> super::Result<()> {
        out.extend_from_slice(b"null");
        Ok(())
    }

    fn assert_descriptor_keys_match_serialization(world: &World, label: &str) {
        let value = world.to_snapshot_value().expect("snapshot value");
        let filters = WorldEncodingFilters {
            realism: world.realism_enabled(),
            market_events: world.market_events_enabled(),
            narratives: world.narratives_enabled(),
        };
        let mut included: Vec<&str> = WORLD_FIELDS
            .iter()
            .filter(|field| (field.include)(world, filters))
            .map(|field| field.key)
            .collect();
        included.sort_unstable();
        let mut actual: Vec<&str> = value
            .as_object()
            .expect("object")
            .keys()
            .map(String::as_str)
            .collect();
        actual.sort_unstable();
        assert_eq!(included, actual, "descriptor keys mismatch for {label}");
    }

    fn curated_world() -> engine::world::World {
        let data_dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
        let catalog_text =
            std::fs::read_to_string(data_dir.join("catalog.json")).expect("read curated catalog");
        let catalog = parse_catalog(&catalog_text).expect("catalog parses");
        let documents = CONTENT_FILES
            .into_iter()
            .map(|stem| {
                let path = data_dir.join("content").join(format!("{stem}.json"));
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
                (stem.to_string(), text)
            })
            .collect::<BTreeMap<_, _>>();
        let content = parse_content(&documents).expect("content parses");
        initialize_new_world(&catalog, &content, &content.config, 730, 1_000).expect("world")
    }

    /// Persisted top-level fields whose inclusion is conditional on default
    /// emptiness or snapshot filter flags. Pinned so adding a new conditional
    /// field on one serialization path without updating the parity/drift tests
    /// fails immediately.
    const EXPECTED_OPTIONAL_FIELDS: &[&str] = &[
        "applied_pricebook",
        "armory_offer_cache",
        "auto_buy",
        "deadlines",
        "economy",
        "forecasts",
        "fundamentals",
        "games",
        "instruments",
        "liquidity",
        "market_events",
        "market_maker",
        "operator_paused",
        "realism",
        "rfq",
        "snapshot_meta",
        "speed_epoch",
        "supply_ledger",
    ];

    fn sample_applied_pricebook() -> engine::market::AppliedPriceBook {
        serde_json::from_value(serde_json::json!({
            "schema_version": 1,
            "pricebook_version": "1.0.0",
            "sha256": "",
            "fetched_at": "",
            "source": {
                "name": "",
                "base_url": "",
                "items": {"url": "", "sha256": "", "row_count": 0},
                "history": {"url": "", "sha256": "", "row_count": 0},
                "snapshot_sha256": "",
                "attribution": "",
                "caveats": ""
            },
            "coverage": {
                "total_entries": 0,
                "live_listing": 0,
                "suggested_only": 0,
                "unavailable": 0,
                "illiquid_entries": 0,
                "with_history": 0,
                "with_24h_history": 0,
                "with_7d_history": 0,
                "with_30d_history": 0,
                "with_90d_history": 0
            },
            "catalog_skus": 0,
            "mapped_skus": 0,
            "resolved_entries": 0,
            "applied_live": 0,
            "fallback_counts": {
                "missing_market_hash_name": 0,
                "missing_entry": 0,
                "suggested_only": 0,
                "unavailable": 0,
                "invalid_reference": 0
            },
            "supply_tier_format": 0,
            "supply_tier_mapped": 0,
            "supply_tier_counts": [0, 0, 0, 0, 0, 0]
        }))
        .expect("applied pricebook")
    }

    fn sample_auto_buy_rule() -> engine::auto_buy::AutoBuyRule {
        serde_json::from_value(serde_json::json!({
            "id": "rule",
            "label": "",
            "max_unit_price_cents": 1,
            "budget_cents": 1
        }))
        .expect("auto buy rule")
    }

    fn sample_rfq_request(now_ms: i64) -> engine::market::rfq::RfqRequest {
        engine::market::rfq::RfqRequest {
            id: "rfq_000001".to_string(),
            requester_id: "profile".to_string(),
            sku: "sku".to_string(),
            side: engine::market::OrderSide::Buy,
            qty: 1,
            price_cents: 1,
            client_request_id: None,
            created_at_ms: now_ms,
            expires_at_ms: now_ms.saturating_add(60_000),
            status: "open".to_string(),
            accepted_quote_id: None,
            executed_trade_id: None,
        }
    }

    fn reset_optional_fields(world: &mut World) {
        world.snapshot_meta = None;
        world.speed_epoch = 0;
        world.operator_paused = false;
        world.deadlines.replace(Default::default());
        world.market_maker.replace(Default::default());
        world.liquidity.replace(Default::default());
        world.applied_pricebook.replace(None);
        world.supply_ledger.replace(Default::default());
        world.fundamentals.replace(Default::default());
        world.forecasts.replace(Default::default());
        world.instruments.replace(Default::default());
        world.realism.replace(Default::default());
        world.market_events.replace(Default::default());
        world.economy.replace(Default::default());
        world.auto_buy.replace(Default::default());
        world.rfq.replace(Default::default());
        world.games.replace(Default::default());
        world.armory_offer_cache.replace(Default::default());
        world.leagues.narratives = Default::default();
    }

    fn minimal_optional_world() -> World {
        let mut world = curated_world();
        world.rules.simulation.realism.enabled = true;
        world.rules.simulation.market_events.enabled = true;
        world.rules.simulation.narratives_enabled = true;
        reset_optional_fields(&mut world);
        world
    }

    fn populate_optional_fields(world: &mut World) {
        world.snapshot_meta = Some(engine::world::SnapshotMetadata::default());
        world.speed_epoch = 1;
        world.operator_paused = true;
        world.deadlines.make_mut().ticks = 1;
        world.market_maker.make_mut().seeded = true;
        world.liquidity.make_mut().enabled = true;
        world
            .applied_pricebook
            .replace(Some(sample_applied_pricebook()));
        world.supply_ledger.make_mut().skus.insert(
            "optional-sku".to_string(),
            engine::inventory::SkuSupply::default(),
        );
        world.fundamentals.make_mut().supply_shocks_recorded = 1;
        world.forecasts.make_mut().total_issued = 1;
        world.instruments.make_mut().settled_count = 1;
        world.realism.make_mut().sponsorships.next_contract_serial = 1;
        world.market_events.make_mut().next_serial = 1;
        world.economy.make_mut().external_issuance_cents = 1;
        world
            .auto_buy
            .make_mut()
            .profiles
            .entry("profile".to_string())
            .or_default()
            .insert("rule".to_string(), sample_auto_buy_rule());
        let now_ms = world.world_time_ms;
        world
            .rfq
            .make_mut()
            .requests
            .insert("rfq_000001".to_string(), sample_rfq_request(now_ms));
        world.games.make_mut().next_serial = 2;
        world
            .armory_offer_cache
            .make_mut()
            .cost_credits_by_sku
            .insert("offer-sku".to_string(), 5);
        world.leagues.narratives.initialized = true;
    }

    fn included_descriptor_keys(world: &World) -> Vec<&'static str> {
        let filters = WorldEncodingFilters {
            realism: world.realism_enabled(),
            market_events: world.market_events_enabled(),
            narratives: world.narratives_enabled(),
        };
        let mut keys: Vec<&'static str> = WORLD_FIELDS
            .iter()
            .filter(|field| (field.include)(world, filters))
            .map(|field| field.key)
            .collect();
        keys.sort_unstable();
        keys
    }

    fn assert_toggled_field(
        world: &World,
        key: &'static str,
        toggled_fields: &mut Vec<&'static str>,
    ) {
        assert_descriptor_keys_match_serialization(world, key);
        let value = world.to_snapshot_value().expect("toggled snapshot");
        assert!(
            value.get(key).is_some(),
            "toggled field `{key}` missing from snapshot"
        );
        toggled_fields.push(key);
    }

    #[test]
    fn canonical_world_matches_value_encoding_and_stored_snapshot_for_filters() {
        let base = curated_world();
        for realism_enabled in [false, true] {
            for market_events_enabled in [false, true] {
                for narratives_enabled in [false, true] {
                    let mut world = base.clone();
                    // Make conditional fields non-empty so the filters actually
                    // exercise removal/presence in both encoders.
                    world.realism.sponsorships.next_contract_serial = 1;
                    world.market_events.next_serial = 1;
                    world.leagues.narratives.initialized = true;
                    world.rules.simulation.realism.enabled = realism_enabled;
                    world.rules.simulation.market_events.enabled = market_events_enabled;
                    world.rules.simulation.narratives_enabled = narratives_enabled;

                    let canonical = canonical_world_snapshot(&world).expect("canonical");
                    let value = world.to_snapshot_value().expect("snapshot value");
                    let value_bytes = serde_json::to_vec(&value).expect("value bytes");
                    assert_eq!(
                        canonical.bytes, value_bytes,
                        "filter mismatch realism={realism_enabled} market_events={market_events_enabled} narratives={narratives_enabled}"
                    );
                    assert_eq!(canonical.fingerprint, fnv1a(&value_bytes));
                    let filters = WorldEncodingFilters {
                        realism: world.realism_enabled(),
                        market_events: world.market_events_enabled(),
                        narratives: world.narratives_enabled(),
                    };
                    let mut included: Vec<&str> = WORLD_FIELDS
                        .iter()
                        .filter(|field| (field.include)(&world, filters))
                        .map(|field| field.key)
                        .collect();
                    included.sort_unstable();
                    let mut actual_keys: Vec<&str> = value
                        .as_object()
                        .expect("object")
                        .keys()
                        .map(String::as_str)
                        .collect();
                    actual_keys.sort_unstable();
                    assert_eq!(
                        included, actual_keys,
                        "filtered field table mismatch realism={realism_enabled} market_events={market_events_enabled} narratives={narratives_enabled}"
                    );
                    for workers in [1_usize, 2, 4, 8] {
                        let (bytes, fingerprint) =
                            encode_world_canonical_bytes_with_workers(&world, true, workers)
                                .expect("parallel canonical");
                        assert_eq!(bytes, value_bytes);
                        assert_eq!(fingerprint, canonical.fingerprint);
                        let (unhashed, fingerprint) =
                            encode_world_canonical_bytes_with_workers(&world, false, workers)
                                .expect("parallel unhashed");
                        assert_eq!(unhashed, value_bytes);
                        assert_eq!(fingerprint, 0);
                    }
                    let repeated = canonical_world_snapshot(&world).expect("repeated canonical");
                    assert_eq!(repeated.bytes, canonical.bytes);
                    assert_eq!(repeated.fingerprint, canonical.fingerprint);
                    assert_eq!(
                        canonical_json(&value).expect("canonical value"),
                        value_bytes
                    );
                    let fast = StoredWorld::from_world(&world, 1_000).expect("fast stored");
                    let legacy = StoredWorld::from_world_value(value, 1_000).expect("legacy");
                    assert_eq!(fast.state, legacy.state);
                    assert_eq!(fast.fingerprint, legacy.fingerprint);
                    assert_eq!(fast.uncompressed_bytes, legacy.uncompressed_bytes);
                    assert_eq!(fast.stored_bytes(), legacy.stored_bytes());
                }
            }
        }
    }

    #[test]
    fn world_field_table_matches_persisted_snapshot_field_names() {
        let mut declared: Vec<&str> = WORLD_FIELDS.iter().map(|field| field.key).collect();
        let mut unique = declared.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), declared.len(), "duplicate world field keys");
        declared.sort_unstable();
        let mut expected = World::persisted_snapshot_field_names();
        expected.sort_unstable();
        assert_eq!(declared, expected);
    }

    #[test]
    fn parallel_field_workers_propagate_panics_and_errors() {
        let world = curated_world();
        let filters = WorldEncodingFilters {
            realism: world.realism_enabled(),
            market_events: world.market_events_enabled(),
            narratives: world.narratives_enabled(),
        };
        let panic_fields = [
            WorldField {
                key: "a_panic",
                include: include_always,
                encode: parallel_panic_field,
            },
            WorldField {
                key: "b_error",
                include: include_always,
                encode: parallel_error_field,
            },
        ];
        let panic_error = encode_fields_with_workers(&world, &panic_fields, filters, 2)
            .expect_err("worker panic must surface as an error");
        assert!(
            panic_error.to_string().contains("worker panicked"),
            "unexpected panic error: {panic_error}"
        );
        let error_fields = [
            WorldField {
                key: "a_error",
                include: include_always,
                encode: parallel_error_field,
            },
            WorldField {
                key: "b_ok",
                include: include_always,
                encode: parallel_ok_field,
            },
        ];
        let field_error = encode_fields_with_workers(&world, &error_fields, filters, 2)
            .expect_err("field error must propagate through parallel workers");
        assert_eq!(field_error.to_string(), "intentional field error");
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn optional_field_skip_predicates_match_serialization_when_toggled() {
        let world = minimal_optional_world();
        let base_value = world.to_snapshot_value().expect("minimal snapshot");
        let mut omitted: Vec<&str> = WORLD_FIELDS
            .iter()
            .map(|field| field.key)
            .filter(|key| base_value.get(*key).is_none())
            .collect();
        omitted.sort_unstable();
        assert_eq!(
            omitted, EXPECTED_OPTIONAL_FIELDS,
            "optional descriptor inventory drifted; update EXPECTED_OPTIONAL_FIELDS and parity cases"
        );
        let mut toggled_fields: Vec<&'static str> = Vec::new();
        assert_descriptor_keys_match_serialization(&world, "all optional empty");

        let mut toggled = world.clone();
        toggled.snapshot_meta = Some(engine::world::SnapshotMetadata::default());
        assert_toggled_field(&toggled, "snapshot_meta", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.speed_epoch = 1;
        assert_toggled_field(&toggled, "speed_epoch", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.operator_paused = true;
        assert_toggled_field(&toggled, "operator_paused", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.deadlines.make_mut().ticks = 1;
        assert_toggled_field(&toggled, "deadlines", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.market_maker.make_mut().seeded = true;
        assert_toggled_field(&toggled, "market_maker", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.liquidity.make_mut().enabled = true;
        assert_toggled_field(&toggled, "liquidity", &mut toggled_fields);

        let mut toggled = world.clone();
        let pricebook: engine::market::AppliedPriceBook =
            serde_json::from_value(serde_json::json!({
                "schema_version": 1,
                "pricebook_version": "1.0.0",
                "sha256": "",
                "fetched_at": "",
                "source": {
                    "name": "",
                    "base_url": "",
                    "items": {"url": "", "sha256": "", "row_count": 0},
                    "history": {"url": "", "sha256": "", "row_count": 0},
                    "snapshot_sha256": "",
                    "attribution": "",
                    "caveats": ""
                },
                "coverage": {
                    "total_entries": 0,
                    "live_listing": 0,
                    "suggested_only": 0,
                    "unavailable": 0,
                    "illiquid_entries": 0,
                    "with_history": 0,
                    "with_24h_history": 0,
                    "with_7d_history": 0,
                    "with_30d_history": 0,
                    "with_90d_history": 0
                },
                "catalog_skus": 0,
                "mapped_skus": 0,
                "resolved_entries": 0,
                "applied_live": 0,
                "fallback_counts": {
                    "missing_market_hash_name": 0,
                    "missing_entry": 0,
                    "suggested_only": 0,
                    "unavailable": 0,
                    "invalid_reference": 0
                },
                "supply_tier_format": 0,
                "supply_tier_mapped": 0,
                "supply_tier_counts": [0, 0, 0, 0, 0, 0]
            }))
            .expect("applied pricebook");
        toggled.applied_pricebook.replace(Some(pricebook));
        assert_toggled_field(&toggled, "applied_pricebook", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.supply_ledger.make_mut().skus.insert(
            "optional-sku".to_string(),
            engine::inventory::SkuSupply::default(),
        );
        assert_toggled_field(&toggled, "supply_ledger", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.fundamentals.make_mut().supply_shocks_recorded = 1;
        assert_toggled_field(&toggled, "fundamentals", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.forecasts.make_mut().total_issued = 1;
        assert_toggled_field(&toggled, "forecasts", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.instruments.make_mut().settled_count = 1;
        assert_toggled_field(&toggled, "instruments", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.realism.make_mut().sponsorships.next_contract_serial = 1;
        assert_toggled_field(&toggled, "realism", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.market_events.make_mut().next_serial = 1;
        assert_toggled_field(&toggled, "market_events", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.economy.make_mut().external_issuance_cents = 1;
        assert_toggled_field(&toggled, "economy", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled
            .auto_buy
            .make_mut()
            .profiles
            .entry("profile".to_string())
            .or_default()
            .insert(
                "rule".to_string(),
                serde_json::from_value(serde_json::json!({
                    "id": "rule",
                    "label": "",
                    "max_unit_price_cents": 1,
                    "budget_cents": 1
                }))
                .expect("auto buy rule"),
            );
        assert_toggled_field(&toggled, "auto_buy", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.rfq.make_mut().requests.insert(
            "rfq_000001".to_string(),
            engine::market::rfq::RfqRequest {
                id: "rfq_000001".to_string(),
                requester_id: "profile".to_string(),
                sku: "sku".to_string(),
                side: engine::market::OrderSide::Buy,
                qty: 1,
                price_cents: 1,
                client_request_id: None,
                created_at_ms: 0,
                expires_at_ms: 1,
                status: "open".to_string(),
                accepted_quote_id: None,
                executed_trade_id: None,
            },
        );
        assert_toggled_field(&toggled, "rfq", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled.games.make_mut().next_serial = 2;
        assert_toggled_field(&toggled, "games", &mut toggled_fields);

        let mut toggled = world.clone();
        toggled
            .armory_offer_cache
            .make_mut()
            .cost_credits_by_sku
            .insert("offer-sku".to_string(), 5);
        assert_toggled_field(&toggled, "armory_offer_cache", &mut toggled_fields);

        toggled_fields.sort_unstable();
        assert_eq!(
            toggled_fields, EXPECTED_OPTIONAL_FIELDS,
            "optional field toggle coverage drifted; every expected optional field needs a toggle case"
        );
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn descriptor_filters_match_full_and_delta_outputs_across_all_toggles() {
        let template = minimal_optional_world();
        for realism_enabled in [false, true] {
            for market_events_enabled in [false, true] {
                for narratives_enabled in [false, true] {
                    let combo = format!(
                        "realism={realism_enabled} market_events={market_events_enabled} narratives={narratives_enabled}"
                    );
                    let apply_flags = |world: &mut World| {
                        world.rules.simulation.realism.enabled = realism_enabled;
                        world.rules.simulation.market_events.enabled = market_events_enabled;
                        world.rules.simulation.narratives_enabled = narratives_enabled;
                    };

                    // Populated direction: descriptor table, full snapshot and
                    // canonical bytes must agree, and a delta that populates
                    // every optional field from the minimal base must apply to
                    // the exact same full snapshot.
                    let mut minimal = template.clone();
                    apply_flags(&mut minimal);
                    let minimal_value = minimal.to_snapshot_value().expect("minimal snapshot");
                    let minimal_bytes = serde_json::to_vec(&minimal_value).expect("minimal bytes");
                    let minimal_canonical =
                        canonical_world_snapshot(&minimal).expect("minimal canonical");
                    assert_eq!(minimal_canonical.bytes, minimal_bytes, "{combo}");
                    assert_eq!(
                        minimal_canonical.fingerprint,
                        fnv1a(&minimal_bytes),
                        "{combo}"
                    );
                    assert_eq!(
                        included_descriptor_keys(&minimal),
                        sorted_value_keys(&minimal_value),
                        "minimal descriptor mismatch {combo}"
                    );

                    let marker = minimal.persistence_marker();
                    let saved_revision = minimal.revision;
                    let mut grown = minimal.clone();
                    populate_optional_fields(&mut grown);
                    grown.revision = grown.revision.saturating_add(1);
                    let grow_delta = grown
                        .delta_since(&marker, saved_revision)
                        .expect("grow delta builds")
                        .expect("populating optional fields must produce a delta");
                    let mut applied_grow = minimal_value.clone();
                    crate::delta::apply_delta_to_value(&mut applied_grow, &grow_delta)
                        .expect("apply grow delta");
                    let grown_value = grown.to_snapshot_value().expect("grown snapshot");
                    assert_eq!(
                        applied_grow, grown_value,
                        "grow delta application diverged from full snapshot {combo}"
                    );
                    let grown_descriptor = included_descriptor_keys(&grown);
                    assert_eq!(
                        grown_descriptor,
                        sorted_value_keys(&grown_value),
                        "populated descriptor mismatch {combo}"
                    );
                    assert_eq!(
                        grown_descriptor,
                        sorted_value_keys(&applied_grow),
                        "populated descriptor/delta mismatch {combo}"
                    );
                    for key in EXPECTED_OPTIONAL_FIELDS {
                        let included = grown_descriptor.contains(key);
                        assert_eq!(
                            grown_value.get(*key).is_some(),
                            included,
                            "optional field `{key}` full inclusion mismatch {combo}"
                        );
                        assert_eq!(
                            applied_grow.get(*key).is_some(),
                            included,
                            "optional field `{key}` delta inclusion mismatch {combo}"
                        );
                    }

                    // Reset direction: delta removing/clearing every optional
                    // field must apply to the exact full snapshot and still
                    // match the descriptor table inventory.
                    let marker = grown.persistence_marker();
                    let saved_revision = grown.revision;
                    let mut reset = grown.clone();
                    reset_optional_fields(&mut reset);
                    reset.revision = reset.revision.saturating_add(1);
                    let reset_delta = reset
                        .delta_since(&marker, saved_revision)
                        .expect("reset delta builds")
                        .expect("clearing optional fields must produce a delta");
                    let mut applied_reset = grown_value.clone();
                    crate::delta::apply_delta_to_value(&mut applied_reset, &reset_delta)
                        .expect("apply reset delta");
                    let reset_value = reset.to_snapshot_value().expect("reset snapshot");
                    assert_eq!(
                        applied_reset, reset_value,
                        "reset delta application diverged from full snapshot {combo}"
                    );
                    let reset_descriptor = included_descriptor_keys(&reset);
                    assert_eq!(
                        reset_descriptor,
                        sorted_value_keys(&reset_value),
                        "reset descriptor mismatch {combo}"
                    );
                    assert_eq!(
                        reset_descriptor,
                        sorted_value_keys(&applied_reset),
                        "reset descriptor/delta mismatch {combo}"
                    );
                    for key in EXPECTED_OPTIONAL_FIELDS {
                        let included = reset_descriptor.contains(key);
                        assert_eq!(
                            reset_value.get(*key).is_some(),
                            included,
                            "reset optional field `{key}` full inclusion mismatch {combo}"
                        );
                        assert_eq!(
                            applied_reset.get(*key).is_some(),
                            included,
                            "reset optional field `{key}` delta inclusion mismatch {combo}"
                        );
                    }
                }
            }
        }
    }

    fn sorted_value_keys(value: &serde_json::Value) -> Vec<&str> {
        let mut keys: Vec<&str> = value
            .as_object()
            .expect("snapshot object")
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        keys
    }
}
