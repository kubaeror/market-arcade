//! T47 transaction/COW/incremental journal tests and 1k/2k benchmarks.

#![allow(
    clippy::items_after_statements,
    clippy::similar_names,
    clippy::too_many_lines
)]

mod common;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use axum::Router;
use axum::http::{Method, StatusCode};
use common::{
    create_profile, select_profile, send_json, test_app_with_store, test_config_with_helpers,
};
use domain::enums::Difficulty;
use engine::error::WorldError;
use engine::profile::Profile;
use engine::sim::bots::BotFirm;
use engine::trade_journal::TradeJournalNoteRequest;
use engine::world::{World, initialize_new_world};
use persistence::{MemoryWorldStore, StoreError, StoredDelta, StoredWorld, WorldStore};
use serde_json::json;
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::error::ApiError;
use server::state::{AppState, now_ms};
use tokio::sync::{Notify, Semaphore};

struct JournalFaultStore {
    inner: MemoryWorldStore,
    fail_next_append: AtomicBool,
    block_next_append: AtomicBool,
    appends: AtomicU64,
    active_appends: AtomicU64,
    max_concurrent_appends: AtomicU64,
    entered: Notify,
    allow: Semaphore,
}

impl Default for JournalFaultStore {
    fn default() -> Self {
        Self {
            inner: MemoryWorldStore::new(),
            fail_next_append: AtomicBool::new(false),
            block_next_append: AtomicBool::new(false),
            appends: AtomicU64::new(0),
            active_appends: AtomicU64::new(0),
            max_concurrent_appends: AtomicU64::new(0),
            entered: Notify::new(),
            allow: Semaphore::new(0),
        }
    }
}

impl JournalFaultStore {
    fn fail_next_append(&self) {
        self.fail_next_append.store(true, Ordering::SeqCst);
    }

    fn block_next_append(&self) {
        self.block_next_append.store(true, Ordering::SeqCst);
    }

    async fn wait_for_blocked_append(&self) {
        tokio::time::timeout(Duration::from_secs(5), self.entered.notified())
            .await
            .expect("journal append entered");
    }

    fn release_blocked_append(&self) {
        self.allow.add_permits(1);
    }

    fn append_calls(&self) -> u64 {
        self.appends.load(Ordering::SeqCst)
    }
}

struct ActiveAppendGuard<'a> {
    counter: &'a AtomicU64,
}

impl Drop for ActiveAppendGuard<'_> {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::SeqCst);
    }
}

#[async_trait]
impl WorldStore for JournalFaultStore {
    fn supports_journal(&self) -> bool {
        true
    }

    async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
        self.inner.load().await
    }

    async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.inner.save(snapshot).await
    }

    async fn save_checkpoint(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.inner.save_checkpoint(snapshot).await
    }

    async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
        self.inner.replace(snapshot).await
    }

    async fn clear(&self) -> Result<(), StoreError> {
        self.inner.clear().await
    }

    async fn append_delta(&self, delta: StoredDelta) -> Result<(), StoreError> {
        let active = self.active_appends.fetch_add(1, Ordering::SeqCst) + 1;
        self.max_concurrent_appends
            .fetch_max(active, Ordering::SeqCst);
        let _guard = ActiveAppendGuard {
            counter: &self.active_appends,
        };
        self.appends.fetch_add(1, Ordering::SeqCst);
        if self.block_next_append.swap(false, Ordering::SeqCst) {
            self.entered.notify_one();
            let permit = self
                .allow
                .acquire()
                .await
                .expect("blocked append release permit");
            permit.forget();
        }
        if self.fail_next_append.swap(false, Ordering::SeqCst) {
            return Err(StoreError::Journal(
                "injected durable journal append failure".to_string(),
            ));
        }
        self.inner.append_delta(delta).await
    }

    async fn load_journal(&self) -> Result<Vec<StoredDelta>, StoreError> {
        self.inner.load_journal().await
    }

    async fn journal_len(&self) -> Result<usize, StoreError> {
        self.inner.journal_len().await
    }
}

async fn app_with_store(
    seed: u64,
    store: Arc<dyn WorldStore>,
    tick_persist_interval_ms: Option<u64>,
) -> (Router, AppState) {
    let mut config = test_config_with_helpers(seed, true);
    config.tick_persist_interval_ms = tick_persist_interval_ms;
    let state = bootstrap_with_store(config, store)
        .await
        .expect("bootstrap custom store app");
    let app = build_router(state.clone());
    (app, state)
}

fn populate_synthetic_world(world: &mut World, accounts: usize) {
    let template = world
        .create_profile(
            "Synthetic Template",
            Difficulty::Standard,
            None,
            world.world_time_ms,
        )
        .expect("template profile");
    world.profiles.clear();
    world.next_profile_serial = u64::try_from(accounts).expect("accounts fit") + 1;
    let skus: Vec<String> = world.catalog.skus.keys().take(4).cloned().collect();
    for index in 0..accounts {
        let mut profile: Profile = template.clone();
        profile.id = format!("synth_{index:05}");
        profile.name = format!("Synthetic Agent {index:05}");
        let index_i64 = i64::try_from(index).expect("fits");
        profile.balances.market_cents = 1_000_000 + index_i64 * 137;
        profile.balances.vault_cents = 500_000 + index_i64 * 113;
        for sku in &skus {
            profile.watchlist.insert(sku.clone());
        }
        profile.push_journal(
            world.world_time_ms,
            world.world_time_ms,
            "synthetic_birth",
            &format!("synthetic account {index:05} funded for transaction scale"),
        );
        world.profiles.push(profile);

        let firm = BotFirm {
            id: format!("bot_{index:05}"),
            actor_id: format!("bot_actor_{index:05}"),
            name: format!("Synthetic Firm {index:05}"),
            archetype: "flipper".to_string(),
            status: "active".to_string(),
            capital_tier: 2,
            initial_capital_cents: 2_000_000,
            weekly_budget_cents: 1_000_000,
            weekly_spent_cents: index_i64 * 31,
            focus_skus: skus.clone(),
            home_categories: vec!["rifles".to_string(), "cases".to_string()],
            ..BotFirm::default()
        };
        world.bots.bots.insert(firm.id.clone(), firm);
    }
    // The synthetic fixture replaces profiles with directly populated
    // wallets; align the tracked external counters so hydrated snapshots keep
    // exact money conservation.
    let residual = engine::economy::money_supply(world).conservation_residual_cents;
    if residual > 0 {
        world.economy.external_net_inflow_cents = world
            .economy
            .external_net_inflow_cents
            .saturating_add(residual);
        world.economy.external_issuance_cents = world
            .economy
            .external_issuance_cents
            .saturating_add(residual);
        world.economy.external_sector_balance_cents = world
            .economy
            .external_sector_balance_cents
            .saturating_sub(residual);
    } else if residual < 0 {
        let remitted = residual.saturating_neg();
        world.economy.external_net_inflow_cents = world
            .economy
            .external_net_inflow_cents
            .saturating_sub(remitted);
        world.economy.external_remittance_cents = world
            .economy
            .external_remittance_cents
            .saturating_add(remitted);
        world.economy.external_sector_balance_cents = world
            .economy
            .external_sector_balance_cents
            .saturating_add(remitted);
    }
}

async fn synthetic_app(
    seed: u64,
    accounts: usize,
    store: Arc<dyn WorldStore>,
) -> (Router, AppState) {
    let state = bootstrap_with_store(test_config_with_helpers(seed, true), store)
        .await
        .expect("bootstrap synthetic app");
    let mut world = state.world.lock().await.clone();
    populate_synthetic_world(&mut world, accounts);
    state
        .replace_world(world)
        .await
        .expect("store synthetic baseline snapshot");
    let app = build_router(state.clone());
    (app, state)
}

fn journal_note_request(note: &str) -> TradeJournalNoteRequest {
    TradeJournalNoteRequest {
        note: Some(note.to_string()),
        ..TradeJournalNoteRequest::default()
    }
}

async fn journal_note_commit(
    state: &AppState,
    profile_id: &str,
    entry_id: &str,
    note: &str,
) -> Result<u64, ApiError> {
    let request = journal_note_request(note);
    let entry_id = entry_id.to_string();
    let profile_id = profile_id.to_string();
    let ((), revision, _) = state
        .commit_mutation(|world| {
            world
                .upsert_trade_journal_note(&profile_id, &entry_id, &request, now_ms())
                .map(|_| ())
                .map_err(ApiError::from)
        })
        .await?;
    Ok(revision)
}

async fn assert_store_matches_live(state: &AppState, store: &dyn WorldStore) -> StoredWorld {
    let stored = store
        .load()
        .await
        .expect("load materialized store")
        .expect("stored snapshot exists");
    let live = state.world.lock().await.clone();
    assert_eq!(stored.revision, live.revision);
    assert_eq!(
        stored.decoded_value().expect("decode stored snapshot"),
        live.to_snapshot_value().expect("live snapshot value"),
        "journal-materialized snapshot must equal a full world serialization"
    );
    stored
}

#[tokio::test]
async fn small_mutation_uses_journal_without_full_clone_or_snapshot_at_1k_and_2k() {
    for accounts in [1_000_usize, 2_000_usize] {
        let store = Arc::new(MemoryWorldStore::new());
        let (_app, state) = synthetic_app(700 + accounts as u64, accounts, store.clone()).await;
        let target_profile = format!("synth_{:05}", accounts - 1);
        let baseline_live = state.world.lock().await.clone();
        let full_snapshot_bytes = u64::try_from(
            serde_json::to_vec(&baseline_live.to_snapshot_value().expect("snapshot value"))
                .expect("snapshot JSON")
                .len(),
        )
        .expect("length fits");
        let baseline_stats = state.persistence_metrics();
        let started = Instant::now();
        let revision =
            journal_note_commit(&state, &target_profile, "tape-delta-1", "small delta note")
                .await
                .expect("journal commit succeeds");
        let commit_elapsed = started.elapsed();
        let stats = state.persistence_metrics();
        assert_eq!(
            stats.full_snapshot_serializes, baseline_stats.full_snapshot_serializes,
            "hot mutation must not serialize a full snapshot"
        );
        assert_eq!(stats.journal_attempted, 1, "{stats:?}");
        assert_eq!(stats.journal_succeeded, 1, "{stats:?}");
        assert_eq!(stats.journal_failed, 0, "{stats:?}");
        assert!(stats.last_journal_delta_bytes > 0, "{stats:?}");
        assert!(
            stats.last_journal_delta_bytes < full_snapshot_bytes / 2,
            "delta {} bytes must stay well below full snapshot {full_snapshot_bytes} bytes at {accounts} accounts",
            stats.last_journal_delta_bytes
        );
        assert!(
            stats.last_journal_stored_bytes <= stats.last_journal_delta_bytes,
            "{stats:?}"
        );
        assert_eq!(
            stats.last_commit_changed_cow_partitions, 1,
            "one trade-journal mutation must change exactly one COW partition: {stats:?}"
        );
        assert_eq!(
            stats.last_commit_raw_fields_written, 1,
            "only the revision header field changes for a trade-journal note: {stats:?}"
        );
        assert_eq!(
            stats.last_commit_header_bytes,
            u64::try_from(std::mem::size_of::<World>()).expect("size fits"),
            "header copy counter documents the shallow World control-block clone size"
        );
        assert!(
            stats.last_commit_cow_partition_copy_bytes > 0,
            "touched partition must report measured COW inline copy bytes: {stats:?}"
        );
        assert!(
            stats.last_commit_cow_partition_copy_bytes
                >= u64::try_from(std::mem::size_of::<engine::trade_journal::TradeJournalState>())
                    .expect("size fits"),
            "{stats:?}"
        );
        assert!(
            stats.last_commit_cow_partition_copy_bytes < full_snapshot_bytes,
            "{stats:?}"
        );
        assert!(
            stats.last_journal_delta_bytes < full_snapshot_bytes / 10,
            "delta {} bytes should be far below full snapshot {full_snapshot_bytes} bytes",
            stats.last_journal_delta_bytes
        );
        let journal = store.load_journal().await.expect("journal rows");
        assert_eq!(journal.len(), 1);
        assert_eq!(journal[0].revision, revision);
        let stored = assert_store_matches_live(&state, store.as_ref()).await;
        assert_eq!(stored.revision, revision);

        // Simulated crash/restart without a shutdown checkpoint: bootstrap
        // materializes the committed delta journal to the last committed
        // revision and the mutation is restored.
        let restarted = bootstrap_with_store(
            test_config_with_helpers(900 + accounts as u64, true),
            store.clone(),
        )
        .await
        .expect("restart replays journal");
        {
            let world = restarted.world.lock().await;
            assert_eq!(world.revision, revision);
            assert_eq!(
                world.trade_journal.profiles[&target_profile]["tape-delta-1"].note,
                "small delta note"
            );
            assert_eq!(world.profiles.len(), accounts);
            assert_eq!(world.bots.bots.len(), accounts);
        }
        let restarted_stored = store.load().await.expect("load").expect("snapshot");
        assert_eq!(restarted_stored.revision, revision);
        println!(
            "transaction_perf: accounts={accounts} commit_ms={} delta_bytes={} stored_delta_bytes={} full_snapshot_bytes={} header_bytes={} cow_copy_bytes={} changed_cow_partitions={} raw_fields_written={} journal_rows={}",
            commit_elapsed.as_millis(),
            stats.last_journal_delta_bytes,
            stats.last_journal_stored_bytes,
            full_snapshot_bytes,
            stats.last_commit_header_bytes,
            stats.last_commit_cow_partition_copy_bytes,
            stats.last_commit_changed_cow_partitions,
            stats.last_commit_raw_fields_written,
            journal.len()
        );
    }
}

#[tokio::test]
async fn profile_and_volatile_mutations_chain_roundtrip_and_checkpoint_reset() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = test_app_with_store(41, store.clone()).await;
    let alice = create_profile(&app, "Chain Alice", "standard").await;
    let _cookie = select_profile(&app, &alice, false).await;
    let baseline_rows = store.load_journal().await.expect("journal").len();
    let baseline_stats = state.persistence_metrics();
    let baseline = state.world.lock().await.clone();
    let full_snapshot_bytes = u64::try_from(
        serde_json::to_vec(&baseline.to_snapshot_value().expect("snapshot"))
            .expect("encode")
            .len(),
    )
    .expect("fits");

    let snapshot = state
        .world
        .lock()
        .await
        .to_snapshot_value()
        .expect("snapshot");
    let declared = engine::world::World::persisted_snapshot_field_names();
    for key in snapshot.as_object().expect("snapshot object").keys() {
        assert!(
            declared.contains(&key.as_str()),
            "persisted World key `{key}` is missing from delta partition coverage"
        );
    }

    // Profile state mutation updates the `profiles` COW partition.
    let first_revision = journal_note_commit(&state, &alice, "tape-1", "first note")
        .await
        .expect("first journal commit");
    let before_volatile = state.world.lock().await.clone();
    let ((), volatile_revision, _) = state
        .commit_mutation_if(|world| {
            world.world_time_ms = world.world_time_ms.saturating_add(1);
            Ok(((), true))
        })
        .await
        .expect("volatile-only journal commit");
    let volatile_stats = state.persistence_metrics();
    assert_eq!(volatile_stats.last_commit_changed_cow_partitions, 0);
    assert_eq!(volatile_stats.last_commit_raw_fields_written, 2);
    assert!(
        volatile_revision > first_revision,
        "volatile-only mutation must bump revision for optimistic persistence"
    );
    assert_eq!(state.world.lock().await.revision, volatile_revision);
    assert_eq!(store.load_journal().await.unwrap().len(), baseline_rows + 2);
    let stored = assert_store_matches_live(&state, store.as_ref()).await;
    let stored_value = stored.decoded_value().expect("decode");
    assert_eq!(
        stored_value["trade_journal"]["profiles"][alice.as_str()]["tape-1"]["note"],
        json!("first note")
    );
    assert_eq!(
        stored_value["world_time_ms"],
        before_volatile.world_time_ms + 1
    );
    let stats = state.persistence_metrics();
    assert_eq!(
        stats.journal_succeeded,
        baseline_stats.journal_succeeded + 2
    );
    assert!(stats.last_journal_delta_bytes < full_snapshot_bytes);

    // Revision-neutral full checkpoint writes one compressed snapshot and
    // prunes the journal atomically without bumping the revision.
    let serializes_before = state.persistence_metrics().full_snapshot_serializes;
    let checkpoint_revision = state
        .persist_checkpoint()
        .await
        .expect("checkpoint persist");
    assert_eq!(checkpoint_revision, volatile_revision);
    assert_eq!(
        state.persistence_metrics().full_snapshot_serializes,
        serializes_before + 1
    );
    assert_eq!(
        store
            .load_journal()
            .await
            .expect("journal after checkpoint")
            .len(),
        0,
        "checkpoint must prune committed journal rows"
    );
    assert_store_matches_live(&state, store.as_ref()).await;

    // New mutations resume journal commits on top of the checkpoint revision.
    let after_checkpoint = journal_note_commit(&state, &alice, "tape-2", "second note")
        .await
        .expect("journal after checkpoint");
    assert!(after_checkpoint > checkpoint_revision);
    assert_eq!(store.load_journal().await.unwrap().len(), 1);
    assert_store_matches_live(&state, store.as_ref()).await;

    // A repeat strict persist after a journal commit is a true no-op.
    let repeated = state.persist_world().await.expect("repeat persist no-op");
    assert_eq!(repeated, after_checkpoint);
    assert_eq!(store.load_journal().await.unwrap().len(), 1);

    // Operator reset atomically replaces the snapshot and clears the journal.
    let reset_world =
        initialize_new_world(&state.catalog, &state.content, &state.config, 777, now_ms())
            .expect("fresh reset world");
    let reset_revision = state.replace_world(reset_world).await.expect("reset");
    assert_eq!(state.world.lock().await.revision, reset_revision);
    assert_eq!(
        store.load_journal().await.unwrap().len(),
        0,
        "operator reset must clear old journal deltas"
    );
    let reset_stored = store.load().await.unwrap().expect("reset snapshot");
    assert_eq!(reset_stored.revision, reset_revision);
    assert_eq!(reset_stored.decoded_value().unwrap()["profiles"], json!([]));

    // A mutation after reset journals against the reset snapshot revision.
    let post_reset = journal_note_commit(&state, "p_0001", "tape-reset", "reset note")
        .await
        .expect_err("reset world has no p_0001 profile");
    assert_eq!(post_reset.status(), StatusCode::NOT_FOUND);
    assert_eq!(store.load_journal().await.unwrap().len(), 0);

    // Invalid/erroring apply does not append or mutate the world.
    let before = state.world.lock().await.clone();
    let err = state
        .commit_mutation_if(|_world| {
            Err::<(u64, bool), ApiError>(ApiError::new(
                StatusCode::CONFLICT,
                "test_rejected",
                "apply rejected",
            ))
        })
        .await
        .expect_err("apply error propagates");
    assert_eq!(err.status(), StatusCode::CONFLICT);
    assert_eq!(*state.world.lock().await, before);
    assert_eq!(store.load_journal().await.unwrap().len(), 0);
}

#[tokio::test]
async fn coalesced_tick_requests_checkpoint_once_and_keep_journal_bounded() {
    let store = Arc::new(MemoryWorldStore::new());
    let (_app, state) = app_with_store(55, store.clone(), Some(1_500)).await;
    let first = state
        .commit_mutation(|world| {
            world.world_time_ms = world.world_time_ms.saturating_add(1);
            world.revision = world.revision.saturating_add(1);
            Ok(())
        })
        .await
        .expect("initial journal commit");
    assert_eq!(first.1, 2);
    assert_eq!(store.load_journal().await.unwrap().len(), 1);
    let full_before = state.persistence_metrics().full_snapshot_serializes;
    for _ in 0..20 {
        state.request_tick_persist();
    }
    assert!(state.tick_persist_pending());
    let stats = state.persistence_metrics();
    assert_eq!(stats.tick_persist_requests, 20);
    assert_eq!(stats.tick_persist_coalesced, 19);
    assert_eq!(store.load_journal().await.unwrap().len(), 1);
    let outcome = state
        .flush_tick_persist_if_due(1_000_000)
        .await
        .expect("due tick flush")
        .expect("flush outcome");
    assert!(
        matches!(outcome, server::state::PersistOutcome::Saved(_)),
        "{outcome:?}"
    );
    assert!(!state.tick_persist_pending());
    assert_eq!(
        state.persistence_metrics().full_snapshot_serializes,
        full_before + 1,
        "20 coalesced requests must cause exactly one bounded checkpoint serialize"
    );
    assert_eq!(
        store.load_journal().await.unwrap().len(),
        0,
        "tick checkpoint prunes journal rows"
    );
    assert_store_matches_live(&state, store.as_ref()).await;
    // Within the cadence window another request must not trigger a snapshot.
    state.request_tick_persist();
    assert!(state.flush_tick_persist_if_due(1_000_100).await.is_none());
    assert_eq!(
        state.persistence_metrics().full_snapshot_serializes,
        full_before + 1
    );
}

#[tokio::test]
async fn failed_journal_append_rolls_back_world_and_idempotency_is_atomic() {
    let store = Arc::new(JournalFaultStore::default());
    let (app, state) = app_with_store(61, store.clone(), None).await;
    let baseline = state.world.lock().await.clone();
    let baseline_stats = state.persistence_metrics();
    store.fail_next_append();
    let mut applied = false;
    let err = state
        .commit_idempotent_mutation(
            "p_rollback",
            "scope",
            Some("key-1"),
            42,
            StatusCode::OK,
            |_world| Ok(()),
            |world| {
                applied = true;
                world.revision = world.revision.saturating_add(1);
                world
                    .trade_journal
                    .profiles
                    .entry("p_rollback".to_string())
                    .or_default()
                    .insert(
                        "tape-fail".to_string(),
                        engine::trade_journal::TradeJournalAnnotation {
                            entry_id: "tape-fail".to_string(),
                            note: "must roll back".to_string(),
                            updated_at_ms: 1,
                            ..Default::default()
                        },
                    );
                Ok(())
            },
            |(), revision, world_time_ms| {
                Ok(json!({"revision": revision, "world_time_ms": world_time_ms}))
            },
        )
        .await
        .expect_err("injected append failure");
    assert!(applied);
    assert_eq!(err.status(), StatusCode::INTERNAL_SERVER_ERROR);
    assert_eq!(
        *state.world.lock().await,
        baseline,
        "failed durable append must leave live world and idempotency cache untouched"
    );
    let stats = state.persistence_metrics();
    assert_eq!(
        stats.journal_attempted,
        baseline_stats.journal_attempted + 1
    );
    assert_eq!(stats.journal_failed, baseline_stats.journal_failed + 1);
    assert_eq!(stats.journal_succeeded, 0);
    assert_eq!(store.load_journal().await.unwrap().len(), 0);
    assert_eq!(
        store.load().await.unwrap().unwrap().revision,
        baseline.revision
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(ready.json["persistence"], "failed");

    // Retry with the same key executes once after persistence recovers.
    let commit = state
        .commit_idempotent_mutation(
            "p_rollback",
            "scope",
            Some("key-1"),
            42,
            StatusCode::OK,
            |_world| Ok(()),
            |world| {
                world.revision = world.revision.saturating_add(1);
                world
                    .trade_journal
                    .profiles
                    .entry("p_rollback".to_string())
                    .or_default()
                    .insert(
                        "tape-ok".to_string(),
                        engine::trade_journal::TradeJournalAnnotation {
                            entry_id: "tape-ok".to_string(),
                            note: "durable".to_string(),
                            updated_at_ms: 2,
                            ..Default::default()
                        },
                    );
                Ok(())
            },
            |(), revision, world_time_ms| {
                Ok(json!({"revision": revision, "world_time_ms": world_time_ms}))
            },
        )
        .await
        .expect("retry succeeds");
    assert!(!commit.replayed);
    assert_eq!(commit.revision, baseline.revision + 1);
    assert_eq!(store.load_journal().await.unwrap().len(), 1);
    assert_eq!(store.append_calls(), 2);
    let stored = assert_store_matches_live(&state, store.as_ref()).await;
    let stored_value = stored.decoded_value().unwrap();
    assert_eq!(stored_value["revision"], json!(commit.revision));
    assert_eq!(
        stored_value["idempotency"]["entries"]
            .as_object()
            .map(serde_json::Map::len),
        Some(1),
        "idempotency cache must persist in the same journal delta"
    );
    let ready = send_json(&app, Method::GET, "/api/ready", &[], None).await;
    assert_eq!(ready.status, StatusCode::OK);
    assert_eq!(ready.json["persistence"], "ok");

    let replay = state
        .commit_idempotent_mutation(
            "p_rollback",
            "scope",
            Some("key-1"),
            42,
            StatusCode::OK,
            |_world| Ok(()),
            |_world| panic!("replay must not apply"),
            |(), revision, world_time_ms| {
                Ok(json!({"revision": revision, "world_time_ms": world_time_ms}))
            },
        )
        .await
        .expect("replay");
    assert!(replay.replayed);
    assert_eq!(replay.body, commit.body);
    assert_eq!(replay.revision, commit.revision);
    assert_eq!(store.append_calls(), 2, "replay must not append");
    assert_eq!(store.load_journal().await.unwrap().len(), 1);
}

#[tokio::test]
async fn readers_see_committed_world_until_blocked_journal_append_completes() {
    let store = Arc::new(JournalFaultStore::default());
    let (app, state) = app_with_store(71, store.clone(), None).await;
    let alice = create_profile(&app, "Reader Alice", "standard").await;
    let baseline_revision = state.world.lock().await.revision;
    store.block_next_append();
    let committing = {
        let state = state.clone();
        let alice = alice.clone();
        tokio::spawn(async move {
            journal_note_commit(&state, &alice, "tape-blocked", "after append").await
        })
    };
    store.wait_for_blocked_append().await;
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, baseline_revision);
        assert!(
            !world.trade_journal.profiles.contains_key(&alice),
            "uncommitted trial must not leak to readers while append is in flight"
        );
    }
    let status = tokio::time::timeout(
        Duration::from_millis(500),
        send_json(&app, Method::GET, "/api/world/status", &[], None),
    )
    .await
    .expect("read completes while append blocked");
    assert_eq!(status.status, StatusCode::OK);
    // The trial mutation needs no profile validation for direct closure commit.
    store.release_blocked_append();
    let commit = tokio::time::timeout(Duration::from_secs(5), committing)
        .await
        .expect("commit completes")
        .expect("join");
    let revision = commit.expect("journal commit succeeds");
    assert!(revision > baseline_revision);
    assert_eq!(store.max_concurrent_appends.load(Ordering::SeqCst), 1);
    let stored = assert_store_matches_live(&state, store.as_ref()).await;
    assert_eq!(stored.revision, revision);
    assert_eq!(
        stored.decoded_value().unwrap()["trade_journal"]["profiles"][alice.as_str()]["tape-blocked"]
            ["note"],
        json!("after append")
    );
}

#[tokio::test]
async fn crash_restart_replays_multiple_journal_deltas_and_checkpoint_survives() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = test_app_with_store(81, store.clone()).await;
    let alice = create_profile(&app, "Crash Alice", "standard").await;
    let baseline_rows = store.load_journal().await.expect("journal").len();
    let r1 = journal_note_commit(&state, &alice, "tape-1", "first")
        .await
        .expect("r1");
    let r2 = journal_note_commit(&state, &alice, "tape-2", "second")
        .await
        .expect("r2");
    assert!(r2 > r1);
    let live_snapshot = state.world.lock().await.to_snapshot_value().unwrap();
    assert_eq!(store.load_journal().await.unwrap().len(), baseline_rows + 2);
    drop(state);

    // Crash without final snapshot: journal replay restores exact last
    // committed world state and revision.
    let restarted = bootstrap_with_store(test_config_with_helpers(82, true), store.clone())
        .await
        .expect("restart from journal");
    {
        let world = restarted.world.lock().await;
        assert_eq!(world.revision, r2);
        assert_eq!(world.to_snapshot_value().unwrap(), live_snapshot);
    }
    assert_eq!(store.load_journal().await.unwrap().len(), baseline_rows + 2);

    // Next revision-neutral checkpoint persists the full materialized world
    // and prunes the journal while keeping the committed revision.
    let checkpoint_revision = restarted.persist_checkpoint().await.expect("checkpoint");
    assert_eq!(checkpoint_revision, r2);
    assert_eq!(store.load_journal().await.unwrap().len(), 0);
    let stored = store.load().await.unwrap().unwrap();
    assert_eq!(stored.revision, checkpoint_revision);
    assert_eq!(
        stored.decoded_value().unwrap(),
        restarted.world.lock().await.to_snapshot_value().unwrap()
    );
    drop(restarted);
    let rebooted = bootstrap_with_store(test_config_with_helpers(83, true), store.clone())
        .await
        .expect("restart from checkpoint");
    assert_eq!(rebooted.world.lock().await.revision, checkpoint_revision);
    assert_eq!(
        rebooted.world.lock().await.to_snapshot_value().unwrap(),
        stored.decoded_value().unwrap()
    );
}

#[tokio::test]
async fn corrupt_journal_bootstrap_fails_closed_without_writing() {
    struct FailingLoadStore {
        inner: MemoryWorldStore,
        corrupt: AtomicBool,
    }
    #[async_trait]
    impl WorldStore for FailingLoadStore {
        fn supports_journal(&self) -> bool {
            true
        }
        async fn load(&self) -> Result<Option<StoredWorld>, StoreError> {
            if self.corrupt.load(Ordering::SeqCst) {
                return Err(StoreError::Journal(
                    "simulated truncated/corrupt journal row".to_string(),
                ));
            }
            self.inner.load().await
        }
        async fn save(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
            self.inner.save(snapshot).await
        }
        async fn save_checkpoint(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
            self.inner.save_checkpoint(snapshot).await
        }
        async fn replace(&self, snapshot: StoredWorld) -> Result<(), StoreError> {
            self.inner.replace(snapshot).await
        }
        async fn clear(&self) -> Result<(), StoreError> {
            self.inner.clear().await
        }
        async fn append_delta(&self, delta: StoredDelta) -> Result<(), StoreError> {
            self.inner.append_delta(delta).await
        }
        async fn load_journal(&self) -> Result<Vec<StoredDelta>, StoreError> {
            self.inner.load_journal().await
        }
        async fn journal_len(&self) -> Result<usize, StoreError> {
            self.inner.journal_len().await
        }
    }
    let store = Arc::new(FailingLoadStore {
        inner: MemoryWorldStore::new(),
        corrupt: AtomicBool::new(false),
    });
    let (app, state) = app_with_store(91, store.clone(), None).await;
    let alice = create_profile(&app, "Corrupt Alice", "standard").await;
    journal_note_commit(&state, &alice, "tape-1", "persisted")
        .await
        .expect("commit");
    let stored_before = store.inner.load().await.unwrap().unwrap();
    let journal_before = store.inner.load_journal().await.unwrap();
    drop(state);
    store.corrupt.store(true, Ordering::SeqCst);
    let Err(err) = bootstrap_with_store(test_config_with_helpers(92, true), store.clone()).await
    else {
        panic!("corrupt journal must fail bootstrap closed");
    };
    assert!(
        matches!(
            err,
            server::bootstrap::BootstrapError::Store(StoreError::Journal(_))
        ),
        "{err:?}"
    );
    assert_eq!(
        store.inner.load_journal().await.unwrap(),
        journal_before,
        "failed recovery must not modify durable rows"
    );
    assert_eq!(
        store.inner.load().await.unwrap().unwrap().state,
        stored_before.state
    );
}

#[tokio::test]
async fn wholesale_cowslot_replacement_after_loaded_baseline_is_journaled() {
    let store = Arc::new(MemoryWorldStore::new());
    let (initial_app, initial_state) = app_with_store(401, store.clone(), None).await;
    drop(initial_app);
    drop(initial_state);
    // Boot from the persisted snapshot so every field is deserialized through
    // CowSlot::new and starts at generation 0 with a fresh lineage.
    let state = bootstrap_with_store(test_config_with_helpers(402, true), store.clone())
        .await
        .expect("loaded baseline");
    {
        let world = state.world.lock().await;
        assert_eq!(world.market_maker.generation(), 0);
        assert_eq!(world.liquidity.generation(), 0);
        assert_eq!(world.applied_pricebook.generation(), 0);
        assert!(world.market_maker.is_default());
        assert!(world.liquidity.is_default());
        assert!(world.applied_pricebook.is_none());
    }
    let applied: engine::market::AppliedPriceBook = serde_json::from_value(json!({
        "schema_version": 1,
        "pricebook_version": "1.0.0",
        "sha256": "promotion-test-sha",
        "fetched_at": "2026-01-01T00:00:00Z",
        "source": {
            "name": "test",
            "base_url": "https://example.invalid",
            "items": {"url": "https://example.invalid/items", "sha256": "i", "row_count": 0},
            "history": {"url": "https://example.invalid/history", "sha256": "h", "row_count": 0},
            "snapshot_sha256": "s",
            "attribution": "test",
            "caveats": "test"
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
        }
    }))
    .expect("applied pricebook fixture");
    let before = state.persistence_metrics();
    let ((), revision, _) = state
        .commit_mutation_if(|world| {
            // Wholesale `.into()` replacement (fresh CowSlot lineage + gen 0).
            world.market_maker = engine::market::MarketMakerVenueState {
                seeded: false,
                actor_id: "replacement_mm".to_string(),
                quote_generation: 5,
                ..Default::default()
            }
            .into();
            world.liquidity = engine::market::LiquidityState {
                enabled: false,
                revision: 7,
                ..Default::default()
            }
            .into();
            world.applied_pricebook = Some(applied.clone()).into();
            world.revision = world.revision.saturating_add(1);
            Ok(((), true))
        })
        .await
        .expect("journal commit with wholesale replacements");
    let stats = state.persistence_metrics();
    assert_eq!(
        stats.full_snapshot_serializes,
        before.full_snapshot_serializes
    );
    assert_eq!(stats.journal_succeeded, before.journal_succeeded + 1);
    assert_eq!(
        stats.last_commit_changed_cow_partitions, 3,
        "market_maker, liquidity and applied_pricebook replacements must all be delta partitions: {stats:?}"
    );
    assert_eq!(stats.last_commit_raw_fields_written, 1, "{stats:?}");
    assert_eq!(store.load_journal().await.unwrap().len(), 1);
    let stored = assert_store_matches_live(&state, store.as_ref()).await;
    assert_eq!(stored.revision, revision);
    let stored_value = stored.decoded_value().unwrap();
    assert_eq!(
        stored_value["market_maker"]["actor_id"],
        json!("replacement_mm")
    );
    assert_eq!(stored_value["liquidity"]["revision"], json!(7));
    assert_eq!(
        stored_value["applied_pricebook"]["sha256"],
        json!("promotion-test-sha")
    );
    drop(state);
    let restarted = bootstrap_with_store(test_config_with_helpers(403, true), store.clone())
        .await
        .expect("restart materializes wholesale replacements");
    let world = restarted.world.lock().await;
    assert_eq!(world.revision, revision);
    assert_eq!(world.market_maker.actor_id, "replacement_mm");
    assert_eq!(world.market_maker.quote_generation, 5);
    assert_eq!(
        world
            .applied_pricebook
            .as_ref()
            .map(|book| book.sha256.as_str()),
        Some("promotion-test-sha")
    );
    // `liquidity` is intentionally reset by hydration when simulation
    // population is disabled in the curated fixture; its committed delta was
    // already verified above from `store.load()` materialization.
    assert_eq!(stored_value["liquidity"]["revision"], json!(7));
}

#[tokio::test]
async fn unsaved_live_state_forces_full_snapshot_fallback_before_journal_commit() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = test_app_with_store(411, store.clone()).await;
    let alice = create_profile(&app, "Unsaved Alice", "standard").await;
    let before_time = state.world.lock().await.world_time_ms;
    let before = state.persistence_metrics();
    {
        let mut world = state.world.lock().await;
        world.world_time_ms = world.world_time_ms.saturating_add(777);
    }
    // Live state changed without updating the saved marker or revision.
    let revision = journal_note_commit(&state, &alice, "tape-unsaved", "after unsaved live edit")
        .await
        .expect("fallback commit succeeds");
    let stats = state.persistence_metrics();
    assert!(
        stats.full_snapshot_serializes > before.full_snapshot_serializes,
        "marker mismatch must use the full-snapshot fallback: {stats:?}"
    );
    assert_eq!(
        stats.journal_succeeded, before.journal_succeeded,
        "fallback must not emit a partial delta: {stats:?}"
    );
    assert_eq!(store.load_journal().await.unwrap().len(), 0);
    let stored = assert_store_matches_live(&state, store.as_ref()).await;
    assert_eq!(stored.revision, revision);
    let value = stored.decoded_value().unwrap();
    assert_eq!(value["world_time_ms"], json!(before_time + 777));
    assert_eq!(
        value["trade_journal"]["profiles"][alice.as_str()]["tape-unsaved"]["note"],
        json!("after unsaved live edit")
    );
    let restarted = bootstrap_with_store(test_config_with_helpers(412, true), store.clone())
        .await
        .expect("restart after fallback");
    let world = restarted.world.lock().await;
    assert_eq!(world.revision, revision);
    assert_eq!(world.world_time_ms, before_time + 777);
}

#[tokio::test]
#[ignore = "release transaction benchmark; run with --ignored --nocapture"]
async fn bench_transaction_commit_1k_2k() {
    for accounts in [1_000_usize, 2_000_usize] {
        let store = Arc::new(MemoryWorldStore::new());
        let (_app, state) = synthetic_app(1_000 + accounts as u64, accounts, store.clone()).await;
        let target = format!("synth_{:05}", accounts - 1);
        // Warm one journal commit and then checkpoint it into the baseline.
        let _ = journal_note_commit(&state, &target, "bench-warm", "warm")
            .await
            .unwrap();
        let _ = state.persist_checkpoint().await.unwrap();

        let snapshot_start = Instant::now();
        let live = state.world.lock().await.clone();
        let snapshot =
            runtime::snapshot::stored_world_from_world(&live, now_ms()).expect("full snapshot");
        let snapshot_ms = snapshot_start.elapsed();
        let mut latencies = Vec::new();
        for index in 0..20 {
            let started = Instant::now();
            journal_note_commit(
                &state,
                &target,
                &format!("bench-{index}"),
                &format!("benchmark note {index}"),
            )
            .await
            .expect("bench commit");
            latencies.push(started.elapsed());
        }
        let stats = state.persistence_metrics();
        let total: Duration = latencies.iter().sum();
        let count = f64::from(u32::try_from(latencies.len()).unwrap_or(u32::MAX));
        let avg_ms = total.as_secs_f64() * 1_000.0 / count;
        let max_ms = latencies.iter().max().copied().unwrap_or_default();
        println!(
            "transaction_perf: accounts={accounts} commit_avg_ms={avg_ms:.3} commit_max_ms={:.3} delta_bytes={} stored_delta_bytes={} full_snapshot_bytes={} full_snapshot_stored_bytes={} full_snapshot_ms={} header_bytes={} cow_copy_bytes={} changed_cow_partitions={} raw_fields_written={} journal_rows={}",
            max_ms.as_secs_f64() * 1_000.0,
            stats.last_journal_delta_bytes,
            stats.last_journal_stored_bytes,
            snapshot.uncompressed_bytes,
            snapshot.stored_bytes(),
            snapshot_ms.as_millis(),
            stats.last_commit_header_bytes,
            stats.last_commit_cow_partition_copy_bytes,
            stats.last_commit_changed_cow_partitions,
            stats.last_commit_raw_fields_written,
            store.load_journal().await.unwrap().len()
        );
        assert!(stats.last_journal_delta_bytes < snapshot.uncompressed_bytes);
        assert_eq!(stats.last_commit_changed_cow_partitions, 1);
    }
}

// Keep WorldError imported for compile-time error conversion coverage.
#[test]
fn world_error_converts_to_api_error() {
    let err = ApiError::from(WorldError::ProfileNotFound);
    assert_eq!(err.status(), StatusCode::NOT_FOUND);
}
