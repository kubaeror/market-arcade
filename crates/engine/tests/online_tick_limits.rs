//! Bounded online advance chunk invariance and edge-case coverage.

use domain::enums::Difficulty;
use engine::world::World;

mod common;

const T0: i64 = 1_700_006_400_000;

fn world_with_session(speed: u64) -> World {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    let profile = world
        .create_profile("Chunk Tester", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let start = world
        .select_session(&profile, false, T0)
        .expect("session select");
    world
        .set_speed(&start.session.id, speed, T0)
        .expect("speed preset");
    world
}

fn target_with_residual(speed: u64, tick_ms: i64) -> i64 {
    // Game time = 3.7 ticks regardless of speed; integer real elapsed for
    // speed 1, 100 and 1000 with the 300_000 ms curated tick.
    let game_ms = tick_ms * 3 + tick_ms * 7 / 10;
    T0 + game_ms / i64::try_from(speed).expect("speed fits i64")
}

#[test]
fn bounded_advance_matches_unlimited_snapshot_and_revision_for_all_limits() {
    let data_dir = common::curated_data_dir();
    let (_, content) = common::load_catalog_and_content(&data_dir);
    let tick_ms = i64::try_from(content.config.clock.tick_ms).expect("tick ms");
    for speed in [1_u64, 100, 1000] {
        let target = target_with_residual(speed, tick_ms);
        let initial = world_with_session(speed);
        let mut baseline = initial.clone();
        let baseline_summary = baseline.advance_online_to(target);
        let game_ms = tick_ms * 3 + tick_ms * 7 / 10;
        assert_eq!(baseline_summary.ticks, 3, "speed {speed}");
        assert_eq!(baseline.world_time_ms, T0 + game_ms, "speed {speed}");
        assert_eq!(baseline.last_clock_real_ms, target, "speed {speed}");

        for limit in [1_u64, 2, 3] {
            let mut chunked = initial.clone();
            let mut total_ticks = 0_u64;
            let mut calls = 0_usize;
            loop {
                let summary = chunked.advance_online_with_limit(target, limit);
                assert!(
                    summary.ticks <= limit,
                    "limit {limit} speed {speed}: summary ticks {}",
                    summary.ticks
                );
                total_ticks += summary.ticks;
                calls += 1;
                assert!(calls < 16, "bounded advance made no progress");
                if summary.ticks == 0 {
                    break;
                }
            }
            assert_eq!(
                total_ticks, baseline_summary.ticks,
                "speed {speed} limit {limit}"
            );
            assert_eq!(
                chunked.world_time_ms, baseline.world_time_ms,
                "speed {speed} limit {limit}"
            );
            assert_eq!(
                chunked.last_clock_real_ms, baseline.last_clock_real_ms,
                "speed {speed} limit {limit}"
            );
            assert_eq!(
                chunked.ticks_processed, baseline.ticks_processed,
                "speed {speed} limit {limit}"
            );
            assert_eq!(
                chunked.revision, baseline.revision,
                "speed {speed} limit {limit}"
            );
            assert_eq!(chunked.speed_replay_key(), baseline.speed_replay_key());
            assert_eq!(
                chunked.to_snapshot_value().expect("chunked snapshot"),
                baseline.to_snapshot_value().expect("baseline snapshot"),
                "full snapshot mismatch for speed {speed} limit {limit}"
            );
            let extra = chunked.advance_online_with_limit(target, limit);
            assert_eq!(extra.ticks, 0, "exhausted advance must not progress");
            assert_eq!(extra.revision, baseline.revision);
            assert_eq!(chunked.world_time_ms, baseline.world_time_ms);
            assert_eq!(chunked.revision, baseline.revision);
        }
    }
}

#[test]
fn bounded_advance_zero_less_more_and_paused_cases() {
    let data_dir = common::curated_data_dir();
    let (_, content) = common::load_catalog_and_content(&data_dir);
    let tick_ms = i64::try_from(content.config.clock.tick_ms).expect("tick ms");

    // Sub-tick elapsed: advances the clock and game time, no ticks/revision.
    let mut world = world_with_session(1);
    let revision = world.revision;
    let target = T0 + tick_ms / 2;
    let summary = world.advance_online_with_limit(target, 2);
    assert_eq!(summary.ticks, 0);
    assert_eq!(summary.world_time_ms, target);
    assert_eq!(summary.revision, revision);
    assert_eq!(world.world_time_ms, target);
    assert_eq!(world.last_clock_real_ms, target);
    assert_eq!(world.ticks_processed, 0);
    assert_eq!(world.revision, revision);
    let repeat = world.advance_online_with_limit(target, 2);
    assert_eq!(repeat.ticks, 0);
    assert_eq!(repeat.revision, revision);

    // Fewer due ticks than the limit finish in one call.
    let mut world = world_with_session(1);
    let target = T0 + 2 * tick_ms;
    let mut baseline = world.clone();
    let baseline_summary = baseline.advance_online_to(target);
    let summary = world.advance_online_with_limit(target, 5);
    assert_eq!(summary.ticks, 2);
    assert_eq!(summary.revision, baseline_summary.revision);
    assert_eq!(world.world_time_ms, target);
    assert_eq!(world.last_clock_real_ms, target);
    assert_eq!(world.ticks_processed, 2);
    assert_eq!(world.revision, baseline.revision);
    let repeat = world.advance_online_with_limit(target, 5);
    assert_eq!(repeat.ticks, 0);
    assert_eq!(world.revision, baseline.revision);

    // More due ticks than the limit: split slices converge to the same final
    // revision and snapshot as one unlimited advance (no per-slice apply bump).
    let mut world = world_with_session(1);
    let target = T0 + 5 * tick_ms;
    let mut baseline = world.clone();
    let baseline_summary = baseline.advance_online_to(target);
    assert_eq!(baseline_summary.ticks, 5);
    let first = world.advance_online_with_limit(target, 2);
    assert_eq!(first.ticks, 2);
    assert!(world.online_batch_pending());
    assert!(world.world_time_ms < target);
    assert!(world.last_clock_real_ms < target);
    let second = world.advance_online_with_limit(target, 2);
    assert_eq!(second.ticks, 2);
    assert!(world.online_batch_pending());
    assert!(world.world_time_ms < target);
    let third = world.advance_online_with_limit(target, 2);
    assert_eq!(third.ticks, 1);
    assert!(!world.online_batch_pending());
    assert_eq!(world.world_time_ms, target);
    assert_eq!(world.last_clock_real_ms, target);
    assert_eq!(world.ticks_processed, 5);
    assert_eq!(world.revision, baseline.revision);
    assert_eq!(
        world.to_snapshot_value().expect("chunked"),
        baseline.to_snapshot_value().expect("baseline")
    );
    let exhausted = world.advance_online_with_limit(target, 2);
    assert_eq!(exhausted.ticks, 0);
    assert_eq!(exhausted.revision, baseline.revision);
    assert_eq!(world.revision, baseline.revision);

    // An interrupted sliced batch finalizes its single deferred bump once.
    let mut world = world_with_session(1);
    let target = T0 + 3 * tick_ms;
    let slice = world.advance_online_with_limit(target, 1);
    assert_eq!(slice.ticks, 1);
    assert!(world.online_batch_pending());
    let before_finalize = world.revision;
    let finalized = world.finalize_online_batch();
    assert!(!world.online_batch_pending());
    assert_eq!(finalized.revision, before_finalize + 1);
    assert_eq!(world.revision, before_finalize + 1);
    let finalized_again = world.finalize_online_batch();
    assert_eq!(finalized_again.revision, finalized.revision);

    // Zero limit is a no-op that leaves the clock anchor untouched.
    let mut world = world_with_session(1);
    let revision = world.revision;
    let target = T0 + 3 * tick_ms;
    let zero_limit = world.advance_online_with_limit(target, 0);
    assert_eq!(zero_limit.ticks, 0);
    assert_eq!(world.world_time_ms, T0);
    assert_eq!(world.last_clock_real_ms, T0);
    assert_eq!(world.revision, revision);

    // Operator pause freezes virtual time and advances the clock anchor.
    let mut world = world_with_session(1);
    world.operator_paused = true;
    let revision = world.revision;
    let target = T0 + 5 * tick_ms;
    let paused = world.advance_online_with_limit(target, 1);
    assert_eq!(paused.ticks, 0);
    assert_eq!(paused.revision, revision);
    assert_eq!(world.world_time_ms, T0);
    assert_eq!(world.last_clock_real_ms, target);
    assert_eq!(world.ticks_processed, 0);
    assert_eq!(world.revision, revision);
}

#[test]
fn bounded_advance_offline_without_session_matches_unlimited() {
    let data_dir = common::curated_data_dir();
    let (_, content) = common::load_catalog_and_content(&data_dir);
    let tick_ms = i64::try_from(content.config.clock.tick_ms).expect("tick ms");
    let target = T0 + 2 * tick_ms + tick_ms / 3;
    let mut initial = world_with_session(1);
    initial.active_session = None;
    initial.speed = 1;
    let mut baseline = initial.clone();
    let baseline_summary = baseline.advance_online_to(target);
    assert_eq!(baseline_summary.ticks, 2);
    let mut chunked = initial;
    let mut total = 0_u64;
    for _ in 0..8 {
        let summary = chunked.advance_online_with_limit(target, 1);
        assert!(summary.ticks <= 1);
        total += summary.ticks;
        if summary.ticks == 0 {
            break;
        }
    }
    assert_eq!(total, baseline_summary.ticks);
    assert_eq!(chunked.world_time_ms, baseline.world_time_ms);
    assert_eq!(chunked.ticks_processed, baseline.ticks_processed);
    assert_eq!(chunked.revision, baseline.revision);
    assert_eq!(
        chunked.to_snapshot_value().expect("chunked"),
        baseline.to_snapshot_value().expect("baseline")
    );
}
