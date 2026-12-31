use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use persistence::MemoryWorldStore;
use serde_json::json;

use super::{MAX_TICKS_PER_TICK_SLICE, idle_check_once, tick_once};
use crate::bootstrap::{ServerConfig, bootstrap_with_store};
use crate::hardening::HardeningConfig;
use crate::state::{PersistOutcome, now_ms};

fn test_data_dir() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated")
}

async fn test_state() -> crate::state::AppState {
    let config = ServerConfig {
        data_dir: test_data_dir(),
        database_url: None,
        operator_key: "test-key".to_string(),
        session_secret: "test-secret".to_string(),
        world_seed: Some(42),
        version: "0.1.0",
        test_helpers: false,
        startup_catchup_max_ticks: None,
        allow_memory_store: true,
        database_connect_attempts: Some(1),
        tick_persist_interval_ms: None,
        hardening: HardeningConfig::permissive_for_tests(),
    };
    bootstrap_with_store(config, Arc::new(MemoryWorldStore::new()))
        .await
        .expect("test state")
}

#[tokio::test]
async fn default_tick_persist_interval_bootstraps_to_15_seconds() {
    let state = test_state().await;
    assert_eq!(state.tick_persist_interval_ms, 15_000);
}

#[tokio::test]
async fn tick_once_records_tick_breakdown_histograms() {
    let state = test_state().await;
    {
        let mut world = state.world.lock().await;
        let now = now_ms();
        let profile = world
            .create_profile("Tick Perf", domain::Difficulty::Standard, None, now)
            .expect("profile");
        world
            .select_session(&profile.id, false, now)
            .expect("session");
        let tick_ms = world.rules.tick_ms.max(1);
        world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(2));
    }
    tick_once(&state).await;
    let metrics = state.observability.metrics();
    let perf = metrics.tick_perf_metrics();
    // Two due ticks -> two one-tick lock slices within one tick_once pass.
    assert_eq!(perf.batch_total_ms.count, 2);
    assert_eq!(perf.wait_save_lock_ms.count, 2);
    assert_eq!(perf.wait_world_lock_ms.count, 2);
    assert_eq!(perf.work_ms.count, 2);
    assert_eq!(perf.ticks_per_batch.count, 2);
    assert_eq!(perf.ticks_per_batch.sum, 2);
    assert_eq!(perf.ticks_per_batch.min, 1);
    assert_eq!(perf.ticks_per_batch.max, 1);
    assert_eq!(perf.backlog_ticks.count, 2);
    assert_eq!(perf.backlog_ticks.min, 1);
    assert_eq!(perf.backlog_ticks.max, 2);
    assert_eq!(perf.backlog_ticks.sum, 3);
    let tick = metrics.tick_latency_metrics();
    assert_eq!(tick.batches_total, 1);
    assert_eq!(tick.ticks_total, perf.ticks_per_batch.sum);
    assert!(tick.last_ms >= perf.batch_total_ms.max);
}

#[tokio::test]
async fn tick_once_advances_due_tick_while_save_lock_is_held() {
    let state = test_state().await;
    let initial_ticks = {
        let mut world = state.world.lock().await;
        let now = now_ms();
        let profile = world
            .create_profile("Save Lock Held", domain::Difficulty::Standard, None, now)
            .expect("profile");
        world
            .select_session(&profile.id, false, now)
            .expect("session");
        let tick_ms = world.rules.tick_ms.max(1);
        world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(2));
        world.ticks_processed
    };
    // Persistence-style external contention on save_lock must not stall the
    // ticker, which serializes with trial commits via tick_commit_lock only.
    let _save_guard = state.save_lock.lock().await;
    tokio::time::timeout(std::time::Duration::from_secs(2), tick_once(&state))
        .await
        .expect("tick_once must not block on save_lock");
    let world = state.world.lock().await;
    assert_eq!(world.ticks_processed, initial_ticks + 2);
    assert!(!world.online_batch_pending());
    let perf = state.observability.metrics().tick_perf_metrics();
    assert_eq!(perf.wait_save_lock_ms.count, 2);
    assert_eq!(perf.wait_world_lock_ms.count, 2);
    assert_eq!(perf.ticks_per_batch.sum, 2);
}

#[tokio::test]
async fn tick_once_drains_backlog_in_slices_deterministically() {
    let state = test_state().await;
    let mut rx = state.events.subscribe();
    let initial = {
        let mut world = state.world.lock().await;
        let now = now_ms();
        let profile = world
            .create_profile("Backlog Tester", domain::Difficulty::Standard, None, now)
            .expect("profile");
        world
            .select_session(&profile.id, false, now)
            .expect("session");
        let tick_ms = world.rules.tick_ms.max(1);
        world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(8));
        world.clone()
    };
    tick_once(&state).await;
    let (world, final_target) = {
        let world = state.world.lock().await;
        (world.clone(), world.last_clock_real_ms)
    };
    assert_eq!(world.ticks_processed, initial.ticks_processed + 8);
    assert_eq!(world.pending_online_ticks(final_target), 0);
    assert!(!world.online_batch_pending());
    let perf = state.observability.metrics().tick_perf_metrics();
    assert_eq!(perf.ticks_per_batch.count, 8);
    assert_eq!(perf.ticks_per_batch.max, MAX_TICKS_PER_TICK_SLICE);
    assert_eq!(perf.ticks_per_batch.min, 1);
    assert_eq!(perf.ticks_per_batch.sum, 8);
    assert_eq!(perf.backlog_ticks.count, 8);
    assert_eq!(perf.backlog_ticks.min, 1);
    assert_eq!(perf.backlog_ticks.max, 8);
    assert_eq!(perf.backlog_ticks.sum, 36);
    assert_eq!(
        state
            .observability
            .metrics()
            .tick_latency_metrics()
            .batches_total,
        1
    );
    let event = rx.try_recv().expect("tick event");
    assert_eq!(event["type"], "tick");
    assert_eq!(event["ticks"], 8);
    assert_eq!(event["revision"], world.revision);

    let mut baseline = initial.clone();
    let baseline_summary = baseline.advance_online_to(final_target);
    assert_eq!(baseline_summary.ticks, 8);
    assert_eq!(world.world_time_ms, baseline.world_time_ms);
    assert_eq!(world.ticks_processed, baseline.ticks_processed);
    assert_eq!(world.revision, baseline.revision);
    assert_eq!(
        world.to_snapshot_value().expect("world snapshot"),
        baseline.to_snapshot_value().expect("baseline snapshot")
    );
}

#[tokio::test]
async fn tick_once_finalizes_pending_batch_when_interrupted() {
    let state = test_state().await;
    let mut rx = state.events.subscribe();
    let initial = {
        let mut world = state.world.lock().await;
        let now = now_ms();
        let profile = world
            .create_profile("Interrupt Tester", domain::Difficulty::Standard, None, now)
            .expect("profile");
        world
            .select_session(&profile.id, false, now)
            .expect("session");
        let tick_ms = world.rules.tick_ms.max(1);
        world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(8));
        world.clone()
    };
    let initial_ticks = initial.ticks_processed;
    let pause_state = state.clone();
    let pauser = tokio::spawn(async move {
        loop {
            let mut world = pause_state.world.lock().await;
            if world.ticks_processed > initial_ticks {
                world.operator_paused = true;
                break;
            }
            drop(world);
            tokio::task::yield_now().await;
        }
    });
    let (pause_result, ()) = tokio::join!(pauser, tick_once(&state));
    pause_result.expect("pauser task");
    let world = state.world.lock().await.clone();
    assert_eq!(world.ticks_processed, initial_ticks + 1);
    assert!(world.operator_paused);
    assert!(!world.online_batch_pending());
    let mut baseline = initial;
    let baseline_summary = baseline.advance_online_to(world.last_clock_real_ms);
    assert_eq!(baseline_summary.ticks, 1);
    assert_eq!(world.revision, baseline.revision);
    assert_eq!(world.ticks_processed, baseline.ticks_processed);
    assert_eq!(world.world_time_ms, baseline.world_time_ms);
    baseline.operator_paused = true;
    assert_eq!(
        world.to_snapshot_value().expect("world snapshot"),
        baseline.to_snapshot_value().expect("baseline snapshot")
    );
    let event = rx.try_recv().expect("tick event");
    assert_eq!(event["type"], "tick");
    assert_eq!(event["ticks"], 1);
    assert_eq!(event["revision"], world.revision);
}

#[tokio::test]
async fn tick_once_defers_mid_backlog_persist_without_extra_revision_bump() {
    let state = test_state().await;
    let mut rx = state.events.subscribe();
    {
        let mut world = state.world.lock().await;
        let now = now_ms();
        let profile = world
            .create_profile(
                "Persist Race Tester",
                domain::Difficulty::Standard,
                None,
                now,
            )
            .expect("profile");
        world
            .select_session(&profile.id, false, now)
            .expect("session");
        let tick_ms = world.rules.tick_ms.max(1);
        world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(8));
    }
    let saved_revision = state.persist_world().await.expect("persist baseline");
    let initial = state.world.lock().await.clone();
    assert_eq!(initial.revision, saved_revision);
    let initial_ticks = initial.ticks_processed;
    // Pre-arm a coalesced persist request (as if the previous ticker pass
    // had not flushed yet) so the flush races the in-progress slices.
    state.request_tick_persist();
    let flush_now = now_ms().saturating_add(60_000);
    let flusher_state = state.clone();
    let flusher = tokio::spawn(async move {
        loop {
            let progressed = {
                let world = flusher_state.world.lock().await;
                world.ticks_processed > initial_ticks
            };
            if progressed {
                break;
            }
            tokio::task::yield_now().await;
        }
        flusher_state.flush_tick_persist_if_due(flush_now).await
    });
    let (flush_result, ()) = tokio::join!(flusher, tick_once(&state));
    let flush_outcome = flush_result
        .expect("flusher task")
        .expect("mid-backlog flush attempt");
    assert!(
        matches!(flush_outcome, Ok(PersistOutcome::Unchanged(_))),
        "mid-backlog coalesced flush must defer without bumping: {flush_outcome:?}"
    );
    assert!(
        state.persistence_metrics().save_skipped_unchanged >= 1,
        "mid-backlog deferral must be counted as skipped unchanged"
    );
    let final_saved = state
        .flush_tick_persist_if_due(flush_now + 60_000)
        .await
        .expect("final flush attempt")
        .expect("final save");
    let final_saved_revision = match final_saved {
        PersistOutcome::Saved(revision) | PersistOutcome::Unchanged(revision) => revision,
        other @ PersistOutcome::Stale { .. } => {
            panic!("unexpected final persistence outcome: {other:?}")
        }
    };
    let world = state.world.lock().await.clone();
    assert_eq!(world.ticks_processed, initial_ticks + 8);
    assert!(!world.online_batch_pending());
    let mut baseline = initial;
    let baseline_summary = baseline.advance_online_to(world.last_clock_real_ms);
    assert_eq!(baseline_summary.ticks, 8);
    assert_eq!(world.revision, baseline.revision);
    assert_eq!(final_saved_revision, world.revision);
    assert_eq!(
        state.last_saved_revision.load(Ordering::SeqCst),
        world.revision
    );
    assert_eq!(world.ticks_processed, baseline.ticks_processed);
    assert_eq!(world.world_time_ms, baseline.world_time_ms);
    assert_eq!(
        world.to_snapshot_value().expect("world snapshot"),
        baseline.to_snapshot_value().expect("baseline snapshot")
    );
    let event = rx.try_recv().expect("tick event");
    assert_eq!(event["type"], "tick");
    assert_eq!(event["ticks"], 8);
    assert_eq!(event["revision"], world.revision);
}

#[tokio::test]
async fn tick_once_releases_world_lock_between_slices() {
    let state = test_state().await;
    let initial_ticks = {
        let mut world = state.world.lock().await;
        let now = now_ms();
        let profile = world
            .create_profile("Lock Yield Tester", domain::Difficulty::Standard, None, now)
            .expect("profile");
        world
            .select_session(&profile.id, false, now)
            .expect("session");
        let tick_ms = world.rules.tick_ms.max(1);
        world.last_clock_real_ms = now.saturating_sub(tick_ms.saturating_mul(8));
        world.ticks_processed
    };
    let stop = Arc::new(AtomicBool::new(false));
    let observed = Arc::new(Mutex::new(Vec::new()));
    let observer_state = state.clone();
    let observer_stop = Arc::clone(&stop);
    let observer_observed = Arc::clone(&observed);
    let observer_task = tokio::spawn(async move {
        while !observer_stop.load(Ordering::SeqCst) {
            let ticks = {
                let world = observer_state.world.lock().await;
                world.ticks_processed
            };
            observer_observed.lock().expect("observed").push(ticks);
            tokio::task::yield_now().await;
        }
    });
    tick_once(&state).await;
    stop.store(true, Ordering::SeqCst);
    observer_task.await.expect("observer task");
    let final_ticks = state.world.lock().await.ticks_processed;
    assert_eq!(final_ticks, initial_ticks + 8);
    let observed = observed.lock().expect("observed");
    assert!(
        observed
            .iter()
            .any(|&ticks| ticks > initial_ticks && ticks < final_ticks),
        "world lock was not acquired between slices: observed={observed:?} initial={initial_ticks} final={final_ticks}"
    );
}

#[tokio::test]
async fn idle_watchdog_ends_session_and_sets_x1() {
    let state = test_state().await;
    let mut rx = state.events.subscribe();
    let (profile_id, session_id) = {
        let mut world = state.world.lock().await;
        let profile = world
            .create_profile("Idle Tester", domain::Difficulty::Standard, None, now_ms())
            .expect("profile");
        let start = world
            .select_session(&profile.id, false, now_ms())
            .expect("session");
        // Pretend the last heartbeat was over 30 s ago.
        world
            .active_session
            .as_mut()
            .expect("active")
            .last_heartbeat_ms -= 31_000;
        world
            .set_speed(&start.session.id, 25, now_ms())
            .expect("speed");
        (profile.id, start.session.id)
    };
    idle_check_once(&state).await;
    {
        let world = state.world.lock().await;
        assert!(world.active_session.is_none());
        assert_eq!(world.speed, 1);
        assert!(world.session_ended_at_ms.is_some());
    }
    let event = rx.recv().await.expect("broadcast event");
    assert_eq!(event["type"], "session");
    assert_eq!(event["reason"], "idle_timeout");
    assert_eq!(event["active"], json!(null));
    assert_eq!(event["ended_profile_id"], json!(profile_id));
    assert_eq!(event["ended_session_id"], json!(session_id));
}

#[tokio::test]
async fn stale_runtime_heartbeat_does_not_extend_different_session() {
    let state = test_state().await;
    let session_id = {
        let mut world = state.world.lock().await;
        let now = now_ms();
        let profile = world
            .create_profile("Session B", domain::Difficulty::Standard, None, now)
            .expect("profile");
        let start = world
            .select_session(&profile.id, false, now)
            .expect("session");
        let active = world.active_session.as_mut().expect("active");
        active.last_heartbeat_ms = now.saturating_sub(31_000);
        start.session.id
    };
    state.record_runtime_heartbeat("s_stale_other_session", now_ms());
    idle_check_once(&state).await;
    let world = state.world.lock().await;
    assert!(
        world.active_session.is_none(),
        "stale cache for another session must not extend {session_id}"
    );
}

#[tokio::test]
async fn trial_heartbeat_merge_preserves_shared_cache_until_authoritative_swap() {
    let state = test_state().await;
    let session_id = {
        let mut world = state.world.lock().await;
        let now = now_ms();
        let profile = world
            .create_profile("Trial Merge", domain::Difficulty::Standard, None, now)
            .expect("profile");
        let start = world
            .select_session(&profile.id, false, now)
            .expect("session");
        start.session.id
    };
    state.record_runtime_heartbeat("s_failed_trial_other", 12_345);
    let mut trial = state.world.lock().await.clone();

    state.merge_runtime_heartbeat_into_trial(&mut trial);
    assert_eq!(
        trial
            .active_session
            .as_ref()
            .map(|session| session.id.as_str()),
        Some(session_id.as_str())
    );
    assert!(
        state
            .runtime_heartbeat
            .lock()
            .expect("runtime cache")
            .as_ref()
            .is_some_and(|entry| entry.session_id == "s_failed_trial_other"),
        "non-authoritative trial merge must not clear the shared cache"
    );

    let mut live = state.world.lock().await.clone();
    state.merge_runtime_heartbeat(&mut live);
    assert!(
        state
            .runtime_heartbeat
            .lock()
            .expect("runtime cache")
            .is_none(),
        "authoritative live merge clears a mismatched stale entry"
    );
}
