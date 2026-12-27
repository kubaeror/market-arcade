//! End-to-end pure engine tests for Task 4: world creation, profiles,
//! single-session rules, offline catch-up, idle timeout, codes, retirement
//! and snapshot roundtrips.

use std::path::PathBuf;

mod common;

use domain::enums::{ContactId, Difficulty};
use engine::WorldError;
use engine::codes::NewCode;
use engine::profile::Avatar;
use engine::world::{World, initialize_new_world};
use serde_json::json;

const T0: i64 = 1_000_000_000_000;
const TICK_MS: i64 = 300_000;

fn data_dir() -> PathBuf {
    common::curated_data_dir()
}

fn new_world_at(now_ms: i64) -> World {
    let (catalog, content) = common::load_catalog_and_content(&data_dir());
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, now_ms).expect("world")
}

fn new_world() -> World {
    new_world_at(T0)
}

fn create(world: &mut World, name: &str, difficulty: Difficulty, now: i64) -> String {
    world
        .create_profile(name, difficulty, None, now)
        .expect("profile created")
        .id
}

#[test]
fn new_world_has_versions_contacts_placeholders_and_roundtrips() {
    let world = new_world();
    assert_eq!(world.schema_version, engine::world::WORLD_SCHEMA_VERSION);
    assert_eq!(world.revision, 1);
    assert_eq!(world.seed, 730);
    assert_eq!(world.world_time_ms, T0);
    assert!(world.profiles.is_empty());
    assert!(world.active_session.is_none());
    assert_eq!(world.speed, 1);
    assert_eq!(world.contacts.len(), ContactId::ALL.len());
    assert_eq!(world.catalog_version, "1.0.0");
    assert_eq!(world.content_version, "1.0.0");
    assert_eq!(world.ticks_processed, 0);
    assert!(world.codes.is_empty());
    assert!(world.ledger.is_empty());
    assert_eq!(world.rules.tick_ms, TICK_MS);
    assert_eq!(
        world.rules.speed_presets,
        vec![1, 5, 10, 25, 100, 250, 1000]
    );
    assert_eq!(
        world.current_tick(),
        u64::try_from(T0.div_euclid(TICK_MS)).unwrap()
    );
    assert_eq!(world.ticks_between(T0, T0 + TICK_MS * 3), 3);
    assert_eq!(world.ticks_between(T0 + 10, T0), 0);

    let value = world.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value).expect("decode");
    assert!(decoded.catalog.skus.is_empty());
    assert!(decoded.market.seeds.is_empty());
    let (catalog, content) = common::load_catalog_and_content(&data_dir());
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate decoded snapshot");
    assert_eq!(decoded, world);
}

#[test]
fn profiles_get_starting_balances_lockers_contacts_and_unique_names() {
    let mut world = new_world();
    let p = world
        .create_profile("  Mara  ", Difficulty::Casual, None, T0 + 1)
        .expect("created");
    assert_eq!(p.id, "p_0001");
    assert_eq!(p.name, "Mara");
    assert_eq!(p.balances.market_cents, 100_000);
    assert_eq!(p.balances.vault_cents, 100_000);
    assert_eq!(p.net_worth_cents(), 200_000);
    assert_eq!(p.difficulty, Difficulty::Casual);
    assert_eq!(p.lockers.len(), 4);
    assert_eq!(p.contacts.len(), 12);
    assert_eq!(p.avatar.initials, "M");
    assert!(
        p.journal
            .iter()
            .any(|entry| entry.kind == "profile_created")
    );
    assert_eq!(world.ledger.len(), 2);
    assert!(world.ledger.iter().all(
        |entry| entry.kind == engine::LedgerKind::StartingBalance && entry.is_external_inflow()
    ));
    assert_eq!(
        p.contacts
            .get(&ContactId::MaraVoss)
            .map(|state| state.unlocked),
        world
            .contacts
            .get(&ContactId::MaraVoss)
            .map(|definition| definition.starts_unlocked)
    );

    let explicit = world
        .create_profile(
            "Vault Pro",
            Difficulty::Hardcore,
            Some(Avatar {
                initials: "VP".to_string(),
                color: "#AABBCC".to_string(),
            }),
            T0 + 2,
        )
        .expect("created");
    assert_eq!(explicit.balances.market_cents, 10_000);
    assert_eq!(explicit.avatar.initials, "VP");
    assert_eq!(explicit.avatar.color, "#aabbcc");

    assert!(matches!(
        world.create_profile("mara", Difficulty::Standard, None, T0 + 3),
        Err(WorldError::NameTaken(_))
    ));
    assert!(matches!(
        world.create_profile("   ", Difficulty::Standard, None, T0 + 3),
        Err(WorldError::InvalidName(_))
    ));
    assert!(matches!(
        world.create_profile(
            "Bad Avatar",
            Difficulty::Standard,
            Some(Avatar {
                initials: "TOOLONG".to_string(),
                color: "#fff".to_string(),
            }),
            T0 + 3,
        ),
        Err(WorldError::InvalidAvatar(_))
    ));
    assert_eq!(world.active_profile_count(), 2);
}

#[test]
fn profile_limit_is_enforced() {
    let mut world = new_world();
    for index in 0..12 {
        create(
            &mut world,
            &format!("Player {index}"),
            Difficulty::Standard,
            T0,
        );
    }
    assert!(matches!(
        world.create_profile("Thirteenth", Difficulty::Standard, None, T0),
        Err(WorldError::ProfileLimit(12))
    ));
}

#[test]
fn single_session_select_replace_switch_and_leave() {
    let mut world = new_world();
    let first = create(&mut world, "First", Difficulty::Standard, T0);
    let second = create(&mut world, "Second", Difficulty::Standard, T0);

    let start = world
        .select_session(&first, false, T0 + 1_000)
        .expect("start");
    assert_eq!(start.session.profile_id, first);
    assert_eq!(start.session.speed, 1);
    assert!(!start.session.id.is_empty());
    assert_eq!(world.speed, 1);
    assert_eq!(
        world.active_profile().map(|p| p.id.as_str()),
        Some(first.as_str())
    );
    let first_session = start.session.id.clone();

    let revision = world
        .set_speed(&first_session, 25, T0 + 2_000)
        .expect("speed");
    assert_eq!(revision, world.revision);
    assert_eq!(world.speed, 25);

    let err = world
        .select_session(&second, false, T0 + 3_000)
        .expect_err("single active session");
    match err {
        WorldError::SessionActive {
            profile_id,
            profile_name,
        } => {
            assert_eq!(profile_id, first);
            assert_eq!(profile_name, "First");
        }
        other => panic!("unexpected error: {other}"),
    }

    let replaced = world
        .select_session(&second, true, T0 + 4_000)
        .expect("replace");
    assert_eq!(replaced.session.profile_id, second);
    assert_eq!(replaced.session.speed, 1);
    assert_eq!(world.speed, 1);
    assert_eq!(
        world.active_profile().map(|p| p.id.as_str()),
        Some(second.as_str())
    );
    assert!(world.heartbeat(&first_session, T0 + 4_000).is_err());

    let ended = world
        .leave_session(Some(&replaced.session.id), T0 + 5_000)
        .expect("leave");
    assert_eq!(ended.profile_id, second);
    assert!(world.active_session.is_none());
    assert_eq!(world.speed, 1);
    assert_eq!(world.session_ended_at_ms, Some(T0 + 5_000));
    assert!(matches!(
        world.leave_session(None, T0 + 6_000),
        Err(WorldError::NoActiveSession)
    ));

    // Reconnect/restart the first profile while offline: catch-up runs at x1.
    let resumed = world
        .select_session(&first, false, T0 + 5_000 + 2 * TICK_MS)
        .expect("resume");
    assert_eq!(resumed.offline.elapsed_real_ms, 2 * TICK_MS);
    assert_eq!(resumed.offline.game_ms, 2 * TICK_MS);
    assert_eq!(resumed.offline.ticks, 2);
    assert!(world.world_time_ms >= T0 + 2 * TICK_MS);
    assert!(world.ticks_processed >= 2);
    assert_eq!(world.speed, 1);
}

#[test]
fn heartbeat_and_idle_timeout_end_session_at_x1() {
    let mut world = new_world();
    let profile = create(&mut world, "Idle", Difficulty::Standard, T0);
    let start = world.select_session(&profile, false, T0).expect("start");
    let session_id = start.session.id;
    let revision_before = world.set_speed(&session_id, 10, T0).expect("speed");
    assert_eq!(revision_before, world.revision);

    world
        .heartbeat(&session_id, T0 + 10_000)
        .expect("heartbeat");
    assert_eq!(
        world.active_session.as_ref().map(|s| s.last_heartbeat_ms),
        Some(T0 + 10_000)
    );
    assert!(world.end_idle_session(T0 + 39_999).is_none());
    let ended = world.end_idle_session(T0 + 40_000).expect("idle end");
    assert_eq!(ended.session_id, session_id);
    assert!(world.active_session.is_none());
    assert_eq!(world.speed, 1);
    assert_eq!(world.session_ended_at_ms, Some(T0 + 40_000));
    // Online from T0 to T0+40s at x10 = 400 s game; 1 tick crossed, 100 s into next.
    assert_eq!(world.world_time_ms, T0 + 400_000);
    assert_eq!(world.ticks_processed, 1);
}

#[test]
fn reject_speed_presets_and_heartbeat_mismatch() {
    let mut world = new_world();
    let profile = create(&mut world, "Speed", Difficulty::Standard, T0);
    let start = world.select_session(&profile, false, T0).expect("start");
    assert!(matches!(
        world.set_speed(&start.session.id, 3, T0 + 1),
        Err(WorldError::InvalidSpeed { speed: 3 })
    ));
    assert!(matches!(
        world.heartbeat("s_wrong", T0 + 1),
        Err(WorldError::SessionMismatch)
    ));
    assert!(matches!(
        world.set_speed("s_wrong", 5, T0 + 1),
        Err(WorldError::SessionMismatch)
    ));
}

#[test]
fn offline_catchup_is_exact_x1_and_records_last_catchup() {
    let mut world = new_world_at(T0);
    let profile = create(&mut world, "Catchup", Difficulty::Standard, T0);
    let start = world.select_session(&profile, false, T0).expect("start");
    let session_id = start.session.id;
    world.set_speed(&session_id, 100, T0).expect("speed");
    // Leave after 6 real seconds at x100 => 600 s game (2 ticks).
    let leave_at = T0 + 6_000;
    world
        .leave_session(Some(&session_id), leave_at)
        .expect("leave");
    assert_eq!(world.world_time_ms, T0 + 600_000);
    assert_eq!(world.ticks_processed, 2);

    let return_at = leave_at + 5 * TICK_MS + 123;
    let resumed = world
        .select_session(&profile, false, return_at)
        .expect("resume");
    assert_eq!(resumed.offline.elapsed_real_ms, 5 * TICK_MS + 123);
    assert_eq!(resumed.offline.game_ms, 5 * TICK_MS + 123);
    assert_eq!(resumed.offline.ticks, 5);
    assert_eq!(world.world_time_ms, T0 + 600_000 + 5 * TICK_MS + 123);
    assert_eq!(world.ticks_processed, 7);
    let record = world.last_catchup.expect("record");
    assert_eq!(record.ticks, 5);
    assert_eq!(record.completed_at_ms, return_at);
    assert_eq!(world.speed, 1);
}

#[test]
fn retire_ends_session_keeps_history_and_frees_name() {
    let mut world = new_world();
    let profile = create(&mut world, "Retire Me", Difficulty::Casual, T0);
    let start = world
        .select_session(&profile, false, T0 + 1_000)
        .expect("start");
    world
        .set_speed(&start.session.id, 10, T0 + 2_000)
        .expect("speed");
    let retired = world.retire_profile(&profile, T0 + 3_000).expect("retire");
    assert!(retired.retired);
    assert_eq!(retired.retired_at_ms, Some(T0 + 3_000));
    assert!(world.active_session.is_none());
    assert_eq!(world.speed, 1);
    assert_eq!(world.active_profile_count(), 0);
    assert!(world.profile(&profile).is_some());

    assert!(matches!(
        world.select_session(&profile, false, T0 + 4_000),
        Err(WorldError::ProfileRetired)
    ));
    assert!(matches!(
        world.retire_profile(&profile, T0 + 4_000),
        Err(WorldError::ProfileAlreadyRetired)
    ));
    assert!(matches!(
        world.retire_profile("p_missing", T0 + 4_000),
        Err(WorldError::ProfileNotFound)
    ));

    let replacement = world
        .create_profile("Retire Me", Difficulty::Casual, None, T0 + 5_000)
        .expect("name is reusable");
    assert_ne!(replacement.id, profile);
    assert!(!replacement.retired);
}

#[test]
fn recover_after_restart_clears_session_and_catches_up_offline() {
    let mut world = new_world();
    let profile = create(&mut world, "Restart", Difficulty::Standard, T0);
    let start = world.select_session(&profile, false, T0).expect("start");
    world.set_speed(&start.session.id, 25, T0).expect("speed");
    let ended = world
        .recover_after_restart(T0 + 2 * TICK_MS)
        .expect("ended");
    assert_eq!(ended.profile_id, profile);
    assert!(world.active_session.is_none());
    assert_eq!(world.speed, 1);
    assert_eq!(world.session_ended_at_ms, Some(T0 + 2 * TICK_MS));
    // Offline x1 catch-up, not x25.
    assert_eq!(world.world_time_ms, T0 + 2 * TICK_MS);
    assert_eq!(world.ticks_processed, 2);
    assert!(world.recover_after_restart(T0 + 3 * TICK_MS).is_none());
}

#[test]
fn snapshot_roundtrip_preserves_revision_time_profiles_codes_and_session() {
    let mut world = new_world();
    let profile = create(&mut world, "Snapshot", Difficulty::Standard, T0);
    let start = world.select_session(&profile, false, T0).expect("start");
    world.set_speed(&start.session.id, 5, T0).expect("speed");
    let tick = world.advance_online_to(T0 + TICK_MS);
    assert_eq!(tick.ticks, 5);
    let new_code = NewCode {
        code: Some("SNAP-SHOT".to_string()),
        wallet: domain::enums::Wallet::Vault,
        amount_cents: 1234,
        max_redemptions: None,
        per_profile_once: None,
        expires_at_ms: None,
        note: None,
    };
    world.create_code(&new_code, T0 + TICK_MS).expect("code");
    let revision = world.revision;
    let world_time = world.world_time_ms;
    assert!(revision > 2);
    assert_eq!(world_time, T0 + 5 * TICK_MS);

    let value = world.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value.clone()).expect("decode");
    let (catalog, content) = common::load_catalog_and_content(&data_dir());
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate decoded snapshot");
    assert_eq!(decoded, world);
    assert_eq!(decoded.revision, revision);
    assert_eq!(decoded.world_time_ms, world_time);
    assert_eq!(decoded.active_session.as_ref().map(|s| s.speed), Some(5));
    assert!(decoded.codes.contains_key("SNAP-SHOT"));

    let mut newer = value;
    newer["schema_version"] = json!(world.schema_version + 1);
    let err = World::from_snapshot_value(newer).expect_err("newer schema rejected");
    assert!(matches!(
        err,
        WorldError::Domain(domain::DomainError::UnsupportedSchema { .. })
    ));
}

#[test]
fn session_ids_are_unique_per_session_and_deterministic() {
    let mut world = new_world();
    let first_profile = create(&mut world, "First", Difficulty::Standard, T0);
    let second_profile = create(&mut world, "Second", Difficulty::Standard, T0);
    let first = world
        .select_session(&first_profile, false, T0 + 1_000)
        .expect("first session");
    world
        .leave_session(Some(&first.session.id), T0 + 2_000)
        .expect("leave");
    let second = world
        .select_session(&second_profile, false, T0 + 3_000)
        .expect("second session");
    assert_ne!(first.session.id, second.session.id);
    assert_ne!(
        first.session.id.rsplit('_').next(),
        second.session.id.rsplit('_').next(),
        "session suffix must be salted per serial"
    );
    assert!(world.rng.draws >= 2);

    let mut replay = new_world();
    let replay_first = create(&mut replay, "First", Difficulty::Standard, T0);
    let replay_second = create(&mut replay, "Second", Difficulty::Standard, T0);
    let replay_s1 = replay
        .select_session(&replay_first, false, T0 + 1_000)
        .expect("replay first");
    replay
        .leave_session(Some(&replay_s1.session.id), T0 + 2_000)
        .expect("replay leave");
    let replay_s2 = replay
        .select_session(&replay_second, false, T0 + 3_000)
        .expect("replay second");
    assert_eq!(replay_s1.session.id, first.session.id);
    assert_eq!(replay_s2.session.id, second.session.id);
}

#[test]
fn idle_world_time_projection_is_read_only_and_paused_while_online() {
    let mut world = new_world();
    let profile = create(&mut world, "Clock", Difficulty::Standard, T0);
    world.last_clock_real_ms = T0;
    world.world_time_ms = T0;
    assert_eq!(world.projected_world_time_ms(T0 + 60_000), T0 + 60_000);
    assert_eq!(world.world_time_ms, T0, "projection must not mutate");
    world
        .select_session(&profile, false, T0 + 1_000)
        .expect("session");
    world.world_time_ms = T0 + 5_000;
    assert_eq!(world.projected_world_time_ms(T0 + 60_000), T0 + 5_000);
}

#[test]
fn config_validation_requires_offline_catchup_speed_one() {
    let (catalog, content) = common::load_catalog_and_content(&data_dir());
    let mut config = content.config.clone();
    config.clock.offline_catchup_speed = 2;
    let err = initialize_new_world(&catalog, &content, &config, 730, T0).unwrap_err();
    assert!(matches!(
        err,
        WorldError::Domain(domain::DomainError::InvalidConfig(_))
    ));
}

#[test]
fn portfolio_history_is_bounded_and_records_day_boundaries() {
    let mut world = new_world_at(0);
    let profile = create(&mut world, "History", Difficulty::Standard, 0);
    let initial = world
        .portfolio_history(&profile, 90)
        .expect("initial history");
    assert_eq!(initial.len(), 1);
    assert_eq!(initial[0].world_time_ms, 0);
    world.world_time_ms = 86_400_000;
    world.on_day_boundary(world.world_time_ms);
    // Repeated call for the same day does not duplicate the sample.
    world.on_day_boundary(world.world_time_ms);
    assert_eq!(world.portfolio_history(&profile, 90).unwrap().len(), 2);
    for day in 2..=100_i64 {
        world.world_time_ms = day * 86_400_000;
        world.record_portfolio_day_history(world.world_time_ms);
    }
    let bounded = world.portfolio_history(&profile, 90).unwrap();
    assert_eq!(bounded.len(), engine::profile::MAX_NET_WORTH_HISTORY);
    // Newest sample is retained; oldest beyond the cap is dropped.
    assert_eq!(
        bounded.last().map(|point| point.world_time_ms),
        Some(100 * 86_400_000)
    );
    assert!(matches!(
        world.portfolio_history("missing", 10),
        Err(WorldError::ProfileNotFound)
    ));
}

#[test]
#[allow(clippy::too_many_lines)]
fn live_marks_and_portfolio_history_reflect_market_moves_without_profile_actions() {
    use engine::predictions::{OutcomeSide, PredictionMarketStatus, PredictionTradeRequest};

    let mut world = new_world_at(T0);
    let profile = create(&mut world, "Marks", Difficulty::Standard, T0);
    let sku = "skin-24736fc09703_fn_normal";
    let float_micro = world
        .catalog
        .sku(sku)
        .and_then(|meta| meta.min_float_micro)
        .unwrap_or(50_000);
    world
        .mint_instance(
            &profile,
            sku,
            float_micro,
            None,
            None,
            1_000,
            "test",
            None,
            None,
        )
        .expect("mint");
    let initial_live = world.live_inventory_fvm_cents(&profile);
    assert!(initial_live > 0);
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .inventory_fvm_cents,
        0,
        "cached profile mark starts stale until an action/offline report"
    );
    assert_eq!(
        world.live_unrealized_pnl_cents(&profile),
        Some(initial_live - 1_000)
    );

    // Prediction marks are live too.
    world.ensure_prediction_markets(T0);
    let market_id = world
        .predictions
        .markets
        .values()
        .find(|market| market.status == PredictionMarketStatus::Open)
        .expect("open prediction")
        .id
        .clone();
    world
        .execute_prediction_trade(
            &profile,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: OutcomeSide::Yes.as_str().to_string(),
                action: "buy".to_string(),
                amount_cents: Some(500),
                ..PredictionTradeRequest::default()
            },
            T0,
        )
        .expect("prediction buy");
    let pred_before = world.live_prediction_value_cents(&profile);
    assert!(pred_before > 0);
    {
        let market = world
            .predictions
            .markets
            .get_mut(&market_id)
            .expect("market");
        market.price_yes_cents = (market.price_yes_cents + 15).min(95);
    }
    let pred_after = world.live_prediction_value_cents(&profile);
    assert_ne!(pred_after, pred_before, "prediction mark must move live");
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .prediction_value_cents,
        pred_before,
        "cached prediction mark did not refresh on the manual price move"
    );

    // Market move with no profile action: reference shock + tick.
    world.apply_reference_shock(sku, 5_000).expect("shock");
    world.advance_ticks(1);
    let moved_live = world.live_inventory_fvm_cents(&profile);
    assert_ne!(
        moved_live, initial_live,
        "live inventory FVM must follow market marks"
    );
    let live_net_worth = world
        .live_profile_net_worth_cents(&profile)
        .expect("live net worth");
    let live_unrealized = world.live_unrealized_pnl_cents(&profile).unwrap();
    assert_eq!(live_unrealized, moved_live - 1_000);
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .inventory_fvm_cents,
        0,
        "cached profile mark remains stale while live valuation moved"
    );

    // Day boundary sample uses live marks.
    let pred_at_boundary = world.live_prediction_value_cents(&profile);
    let next_day = world.world_time_ms + 86_400_000;
    world.world_time_ms = next_day;
    world.on_day_boundary(next_day);
    let history = world.portfolio_history(&profile, 90).unwrap();
    let latest = history.last().expect("history sample");
    assert_eq!(latest.world_time_ms, next_day);
    assert_eq!(latest.inventory_value_cents, moved_live);
    assert_eq!(latest.prediction_value_cents, pred_at_boundary);
    assert_eq!(latest.net_worth_cents, live_net_worth);
    assert!(
        latest.net_worth_cents > history[0].net_worth_cents,
        "sample must show non-zero movement after marks rose"
    );
}
