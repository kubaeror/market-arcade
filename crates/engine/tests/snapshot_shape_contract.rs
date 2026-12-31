//! Freezes the top-level JSON snapshot shape before the B4 `World`
//! composition refactor. Any intentional top-level key change must update
//! the frozen sorted list below in the same change.

mod common;

use std::collections::BTreeMap;

use domain::content::config::GameConfig;
use domain::enums::Difficulty;
use engine::world::{World, initialize_new_world};
use serde_json::Value;

const T0: i64 = 1_700_006_400_000;
const SEED: u64 = 730;
const TICKS: u64 = 12;

/// Sorted top-level keys of the representative snapshot below.
const EXPECTED_TOP_LEVEL_KEYS: &[&str] = &[
    "active_session",
    "active_trade_lock_multiplier_bps",
    "armory_offer_cache",
    "bots",
    "catalog_schema_version",
    "catalog_version",
    "catchup_progress",
    "codes",
    "contacts",
    "content_version",
    "created_at_ms",
    "credit",
    "deadlines",
    "economy",
    "exchange",
    "fundamentals",
    "idempotency",
    "inventory",
    "last_catchup",
    "last_clock_real_ms",
    "last_watchlist_tick",
    "leagues",
    "ledger",
    "liquidity",
    "lots",
    "market",
    "mib",
    "next_ledger_id",
    "next_profile_serial",
    "next_session_serial",
    "office",
    "offline_reports",
    "otc",
    "predictions",
    "profiles",
    "progression",
    "quiet",
    "revision",
    "rng",
    "rules",
    "schema_version",
    "seed",
    "session_ended_at_ms",
    "snapshot_meta",
    "speed",
    "supply_ledger",
    "tape",
    "ticks_processed",
    "trade_journal",
    "trade_lock_notified",
    "vault",
    "venue_accounts",
    "wanted",
    "world_events",
    "world_time_ms",
];

fn small_bands() -> BTreeMap<String, u32> {
    [
        "market_maker",
        "flipper",
        "sniper",
        "collector_fund",
        "whale",
        "casual_cohort",
        "unboxer_alchemist",
        "analyst",
    ]
    .into_iter()
    .map(|archetype| (archetype.to_string(), 2_u32))
    .collect()
}

fn configure(config: &mut GameConfig) {
    config.simulation.population.enabled = true;
    config.simulation.population.include_founders = false;
    config.simulation.population.bands = small_bands();
    config.simulation.population.stress_multiplier_bps = 10_000;
    config.simulation.population.max_active = 64;
    config.simulation.population.max_archived = 64;
    config.simulation.scheduler.agent_actions_per_tick = 64;
    config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
    config
        .simulation
        .scheduler
        .max_actions_per_archetype_per_tick = 64;
    config.simulation.scheduler.max_actions_per_venue_per_tick = 64;
    config.simulation.scheduler.fairness_window_ticks = 20;
}

fn representative_world() -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    configure(&mut content.config);
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, SEED, T0)
        .expect("curated world initializes");
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    world.speed = 1000;
    world
        .create_profile("Snapshot Shape", Difficulty::Standard, None, T0)
        .expect("profile created");
    world.advance_ticks(TICKS);
    world
}

fn top_level_keys(value: &Value) -> Vec<&str> {
    let object = value.as_object().expect("snapshot is a JSON object");
    let mut keys: Vec<&str> = object.keys().map(String::as_str).collect();
    keys.sort_unstable();
    keys
}

#[test]
fn snapshot_top_level_shape_and_roundtrip_contract_hold() {
    let world = representative_world();
    let value = world.to_snapshot_value().expect("snapshot serializes");
    let keys = top_level_keys(&value);
    assert_eq!(
        keys, EXPECTED_TOP_LEVEL_KEYS,
        "top-level snapshot keys changed; update the frozen sorted contract list deliberately. actual sorted keys: {keys:?}"
    );

    let decoded = World::from_snapshot_value(value.clone()).expect("snapshot decodes");
    let roundtrip_value = decoded
        .to_snapshot_value()
        .expect("roundtrip snapshot serializes");
    assert_eq!(
        top_level_keys(&roundtrip_value),
        keys,
        "roundtrip changed top-level snapshot keys"
    );
    assert_eq!(
        roundtrip_value, value,
        "roundtrip changed the canonical snapshot value (fingerprint/content drift)"
    );
}

/// Persisted top-level fields omitted on a default/empty world. Pinned so
/// adding a new conditional field on only one serialization path (full
/// snapshot serde filters vs delta skip predicates vs persistence
/// descriptors) fails these drift tests immediately.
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

fn curated_optional_world() -> World {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    initialize_new_world(&catalog, &content, &content.config, SEED, T0)
        .expect("curated world initializes")
}

fn reset_optional_fields(world: &mut World) {
    world.snapshot_meta = None;
    world.speed_epoch = 0;
    world.operator_paused = false;
    world
        .deadlines
        .replace(engine::sim::DeadlineState::default());
    world
        .market_maker
        .replace(engine::market::MarketMakerVenueState::default());
    world
        .liquidity
        .replace(engine::market::LiquidityState::default());
    world.applied_pricebook.replace(None);
    world
        .supply_ledger
        .replace(engine::inventory::SupplyLedger::default());
    world
        .fundamentals
        .replace(engine::valuation::FundamentalFlowState::default());
    world
        .forecasts
        .replace(engine::sim::forecast::ForecastState::default());
    world
        .instruments
        .replace(engine::instruments::InstrumentsState::default());
    world
        .realism
        .replace(engine::realism::RealismState::default());
    world
        .market_events
        .replace(engine::market_events::MarketEventsState::default());
    world
        .economy
        .replace(engine::economy::EconomyState::default());
    world
        .auto_buy
        .replace(engine::auto_buy::AutoBuyState::default());
    world.rfq.replace(engine::market::rfq::RfqState::default());
    world.games.replace(engine::games::GamesState::default());
    world
        .armory_offer_cache
        .replace(engine::progression::armory::offers::ArmoryOfferMembership::default());
    world.leagues.narratives = engine::world_events::NarrativesState::default();
}

fn defaulted_optional_world() -> World {
    let mut world = curated_optional_world();
    world.rules.simulation.realism.enabled = true;
    world.rules.simulation.market_events.enabled = true;
    world.rules.simulation.narratives_enabled = true;
    reset_optional_fields(&mut world);
    world
}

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
    world.leagues.narratives.last_refresh_ms = 1;
}

fn delta_apply_and_compare(
    world: &mut World,
    mutate: impl FnOnce(&mut World),
) -> engine::world::WorldDelta {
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
fn optional_persisted_field_inventory_is_pinned() {
    let world = defaulted_optional_world();
    let value = world.to_snapshot_value().expect("default snapshot");
    let mut omitted: Vec<&str> = World::persisted_snapshot_field_names()
        .into_iter()
        .filter(|key| value.get(*key).is_none())
        .collect();
    omitted.sort_unstable();
    assert_eq!(
        omitted, EXPECTED_OPTIONAL_FIELDS,
        "conditional persisted field inventory drifted; update EXPECTED_OPTIONAL_FIELDS and parity cases"
    );

    let mut populated = world.clone();
    populate_optional_fields(&mut populated);
    let populated_value = populated.to_snapshot_value().expect("populated snapshot");
    for key in EXPECTED_OPTIONAL_FIELDS {
        assert!(
            populated_value.get(*key).is_some(),
            "populated optional field `{key}` missing from full snapshot"
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn snapshot_delta_parity_for_every_optional_persisted_field() {
    type Mutation = fn(&mut World);
    let cases: &[(&str, Mutation, Mutation)] = &[
        (
            "snapshot_meta",
            |world| world.snapshot_meta = Some(engine::world::SnapshotMetadata::default()),
            |world| world.snapshot_meta = None,
        ),
        (
            "speed_epoch",
            |world| world.speed_epoch = 1,
            |world| world.speed_epoch = 0,
        ),
        (
            "operator_paused",
            |world| world.operator_paused = true,
            |world| world.operator_paused = false,
        ),
        (
            "deadlines",
            |world| world.deadlines.make_mut().ticks = 1,
            |world| {
                world
                    .deadlines
                    .replace(engine::sim::DeadlineState::default());
            },
        ),
        (
            "market_maker",
            |world| world.market_maker.make_mut().seeded = true,
            |world| {
                world
                    .market_maker
                    .replace(engine::market::MarketMakerVenueState::default());
            },
        ),
        (
            "liquidity",
            |world| world.liquidity.make_mut().enabled = true,
            |world| {
                world
                    .liquidity
                    .replace(engine::market::LiquidityState::default());
            },
        ),
        (
            "applied_pricebook",
            |world| {
                world
                    .applied_pricebook
                    .replace(Some(sample_applied_pricebook()));
            },
            |world| world.applied_pricebook.replace(None),
        ),
        (
            "supply_ledger",
            |world| {
                world.supply_ledger.make_mut().skus.insert(
                    "optional-sku".to_string(),
                    engine::inventory::SkuSupply::default(),
                );
            },
            |world| {
                world
                    .supply_ledger
                    .replace(engine::inventory::SupplyLedger::default());
            },
        ),
        (
            "fundamentals",
            |world| world.fundamentals.make_mut().supply_shocks_recorded = 1,
            |world| {
                world
                    .fundamentals
                    .replace(engine::valuation::FundamentalFlowState::default());
            },
        ),
        (
            "forecasts",
            |world| world.forecasts.make_mut().total_issued = 1,
            |world| {
                world
                    .forecasts
                    .replace(engine::sim::forecast::ForecastState::default());
            },
        ),
        (
            "instruments",
            |world| world.instruments.make_mut().settled_count = 1,
            |world| {
                world
                    .instruments
                    .replace(engine::instruments::InstrumentsState::default());
            },
        ),
        (
            "realism",
            |world| world.realism.make_mut().sponsorships.next_contract_serial = 1,
            |world| {
                world
                    .realism
                    .replace(engine::realism::RealismState::default());
            },
        ),
        (
            "market_events",
            |world| world.market_events.make_mut().next_serial = 1,
            |world| {
                world
                    .market_events
                    .replace(engine::market_events::MarketEventsState::default());
            },
        ),
        (
            "economy",
            |world| world.economy.make_mut().external_issuance_cents = 1,
            |world| {
                world
                    .economy
                    .replace(engine::economy::EconomyState::default());
            },
        ),
        (
            "auto_buy",
            |world| {
                world
                    .auto_buy
                    .make_mut()
                    .profiles
                    .entry("profile".to_string())
                    .or_default()
                    .insert("rule".to_string(), sample_auto_buy_rule());
            },
            |world| {
                world
                    .auto_buy
                    .replace(engine::auto_buy::AutoBuyState::default());
            },
        ),
        (
            "rfq",
            |world| {
                let now_ms = world.world_time_ms;
                world
                    .rfq
                    .make_mut()
                    .requests
                    .insert("rfq_000001".to_string(), sample_rfq_request(now_ms));
            },
            |world| {
                world.rfq.replace(engine::market::rfq::RfqState::default());
            },
        ),
        (
            "games",
            |world| world.games.make_mut().next_serial = 2,
            |world| {
                world.games.replace(engine::games::GamesState::default());
            },
        ),
        (
            "armory_offer_cache",
            |world| {
                world
                    .armory_offer_cache
                    .make_mut()
                    .cost_credits_by_sku
                    .insert("offer-sku".to_string(), 5);
            },
            |world| {
                world
                    .armory_offer_cache
                    .replace(engine::progression::armory::offers::ArmoryOfferMembership::default());
            },
        ),
    ];
    let mut table_keys: Vec<&str> = cases.iter().map(|(key, _, _)| *key).collect();
    table_keys.sort_unstable();
    assert_eq!(
        table_keys, EXPECTED_OPTIONAL_FIELDS,
        "optional field parity table drifted from pinned inventory"
    );

    let defaulted = defaulted_optional_world();
    for (key, set, clear) in cases {
        let mut world = defaulted.clone();
        let delta = delta_apply_and_compare(&mut world, *set);
        assert!(
            delta.sets.contains_key(*key),
            "setting optional field `{key}` must produce a delta set: {delta:?}"
        );
        assert!(
            !delta.removes.iter().any(|name| name == key),
            "setting optional field `{key}` must not emit a remove: {delta:?}"
        );
        let full = world.to_snapshot_value().expect("populated snapshot");
        assert!(
            full.get(*key).is_some(),
            "set optional field `{key}` missing from full snapshot"
        );

        let delta = delta_apply_and_compare(&mut world, *clear);
        assert!(
            delta.removes.iter().any(|name| name == key),
            "clearing optional field `{key}` must emit a delta remove: {delta:?}"
        );
        assert!(
            !delta.sets.contains_key(*key),
            "clearing optional field `{key}` must not emit a delta set: {delta:?}"
        );
        let full = world.to_snapshot_value().expect("cleared snapshot");
        assert!(
            full.get(*key).is_none(),
            "cleared optional field `{key}` still present in full snapshot"
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn snapshot_delta_filter_toggle_parity_covers_all_combinations() {
    let defaulted = defaulted_optional_world();
    for realism_enabled in [false, true] {
        for market_events_enabled in [false, true] {
            for narratives_enabled in [false, true] {
                let combo = format!(
                    "realism={realism_enabled} market_events={market_events_enabled} narratives={narratives_enabled}"
                );
                let mut world = defaulted.clone();
                world.rules.simulation.realism.enabled = realism_enabled;
                world.rules.simulation.market_events.enabled = market_events_enabled;
                world.rules.simulation.narratives_enabled = narratives_enabled;
                world.realism.make_mut().sponsorships.next_contract_serial = 1;
                world.market_events.make_mut().next_serial = 1;
                world.leagues.narratives.initialized = true;
                world.leagues.narratives.last_refresh_ms = 1;

                let full = world.to_snapshot_value().expect("initial full snapshot");
                assert_eq!(
                    full.get("realism").is_some(),
                    realism_enabled,
                    "realism full presence mismatch {combo}"
                );
                assert_eq!(
                    full.get("market_events").is_some(),
                    market_events_enabled,
                    "market_events full presence mismatch {combo}"
                );
                let leagues_has_narratives = full
                    .get("leagues")
                    .and_then(Value::as_object)
                    .is_some_and(|leagues| leagues.contains_key("narratives"));
                assert_eq!(
                    leagues_has_narratives, narratives_enabled,
                    "leagues.narratives full presence mismatch {combo}"
                );

                let delta = delta_apply_and_compare(&mut world, |world| {
                    world.realism.make_mut().sponsorships.next_contract_serial = 2;
                    world.market_events.make_mut().next_serial = 2;
                    world.leagues.narratives.last_refresh_ms = 2;
                });
                if realism_enabled {
                    assert!(
                        delta.sets.contains_key("realism"),
                        "enabled realism must set realism {combo}: {delta:?}"
                    );
                } else {
                    assert!(
                        delta.removes.iter().any(|name| name == "realism"),
                        "disabled realism must remove realism {combo}: {delta:?}"
                    );
                    assert!(!delta.sets.contains_key("realism"));
                }
                if market_events_enabled {
                    assert!(
                        delta.sets.contains_key("market_events"),
                        "enabled market_events must set market_events {combo}: {delta:?}"
                    );
                } else {
                    assert!(
                        delta.removes.iter().any(|name| name == "market_events"),
                        "disabled market_events must remove market_events {combo}: {delta:?}"
                    );
                    assert!(!delta.sets.contains_key("market_events"));
                }
                assert!(delta.sets.contains_key("leagues"));
                let delta_leagues_has_narratives = delta
                    .sets
                    .get("leagues")
                    .and_then(Value::as_object)
                    .is_some_and(|leagues| leagues.contains_key("narratives"));
                assert_eq!(
                    delta_leagues_has_narratives, narratives_enabled,
                    "leagues.narratives delta presence mismatch {combo}: {delta:?}"
                );

                for flag in 0..3 {
                    match flag {
                        0 => {
                            let new_value = !world.rules.simulation.realism.enabled;
                            let delta = delta_apply_and_compare(&mut world, |world| {
                                world.rules.simulation.realism.enabled = new_value;
                            });
                            if new_value {
                                assert!(
                                    delta.sets.contains_key("realism"),
                                    "enabling realism must set realism: {delta:?}"
                                );
                            } else {
                                assert!(
                                    delta.removes.iter().any(|name| name == "realism"),
                                    "disabling realism must remove realism: {delta:?}"
                                );
                                assert!(!delta.sets.contains_key("realism"));
                            }
                        }
                        1 => {
                            let new_value = !world.rules.simulation.market_events.enabled;
                            let delta = delta_apply_and_compare(&mut world, |world| {
                                world.rules.simulation.market_events.enabled = new_value;
                            });
                            if new_value {
                                assert!(
                                    delta.sets.contains_key("market_events"),
                                    "enabling market_events must set market_events: {delta:?}"
                                );
                            } else {
                                assert!(
                                    delta.removes.iter().any(|name| name == "market_events"),
                                    "disabling market_events must remove market_events: {delta:?}"
                                );
                                assert!(!delta.sets.contains_key("market_events"));
                            }
                        }
                        _ => {
                            let new_value = !world.rules.simulation.narratives_enabled;
                            let delta = delta_apply_and_compare(&mut world, |world| {
                                world.rules.simulation.narratives_enabled = new_value;
                            });
                            assert!(delta.sets.contains_key("leagues"));
                            let has_narratives = delta
                                .sets
                                .get("leagues")
                                .and_then(Value::as_object)
                                .is_some_and(|leagues| leagues.contains_key("narratives"));
                            assert_eq!(
                                has_narratives, new_value,
                                "narratives toggle delta presence mismatch: {delta:?}"
                            );
                        }
                    }
                }
            }
        }
    }
}
