//! Full-catalog games artifact bootstrap, availability, reset and packaging
//! tests. Curated worlds remain artifact-free and report games unavailable.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use common::{
    OPERATOR_KEY, bearer, create_profile, full_data_dir, send_json, test_app, test_app_full,
    test_app_with_store, test_config, test_config_with_dir,
};
use domain::DomainError;
use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::Wallet;
use domain::games::{
    GAME_HISTORY_RECORD_MAX_BYTES, GAME_WIRE_MAX_BYTES, GameCaseFamily, GameCaseRarity,
    GamesArtifact, PoolType,
};
use domain::pricebook::{Availability, PriceBook, PriceBookCoverage, PriceBookEntry};
use engine::games::{CompactOutcome, GameRecord, OutcomeKind};
use engine::progression::time::week_index;
use http_body_util::BodyExt;
use persistence::{MemoryWorldStore, WorldStore};
use serde_json::{Value, json};
use server::bootstrap::{
    BootstrapError, bootstrap_with_store, load_catalog_data, load_content_data,
};
use server::pricebook::load_pricebook_data;
use server::state::AppState;
use tower::ServiceExt;

struct FullInputs {
    catalog: Catalog,
    content: ContentBundle,
    book: PriceBook,
}

fn full_inputs() -> &'static FullInputs {
    static FULL: OnceLock<FullInputs> = OnceLock::new();
    FULL.get_or_init(|| {
        let dir = full_data_dir();
        let catalog = load_catalog_data(&dir).expect("load full catalog");
        let content = load_content_data(&dir.join("content")).expect("load full content");
        let book = load_pricebook_data(&dir)
            .expect("load full pricebook")
            .expect("pricebook present")
            .book;
        FullInputs {
            catalog,
            content,
            book,
        }
    })
}

async fn get(app: &Router, uri: &str) -> common::TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn temp_full_data_dir(games_json: &str, pricebook_json: Option<&str>) -> tempfile::TempDir {
    let dir = tempfile::tempdir().expect("tempdir");
    let full = full_data_dir();
    for name in ["catalog.json", "content", "images"] {
        std::os::unix::fs::symlink(full.join(name), dir.path().join(name))
            .unwrap_or_else(|err| panic!("symlink {name}: {err}"));
    }
    fs::write(dir.path().join("games.json"), games_json).expect("write games.json");
    if let Some(book) = pricebook_json {
        fs::write(dir.path().join("pricebook.json"), book).expect("write pricebook.json");
    }
    dir
}

async fn bootstrap_dir(dir: &Path) -> Result<server::state::AppState, BootstrapError> {
    bootstrap_with_store(
        test_config_with_dir(4242, dir.to_path_buf()),
        Arc::new(MemoryWorldStore::new()),
    )
    .await
}

fn pick_drop_and_hero(artifact: &GamesArtifact, catalog: &Catalog) -> (String, String) {
    let hero_sku = artifact
        .cases
        .iter()
        .flat_map(|case| case.theme.hero_skus.iter())
        .find(|sku| catalog.skus.iter().any(|entry| entry.id == **sku))
        .expect("hero sku in catalog")
        .clone();
    let drop_sku = artifact
        .cases
        .iter()
        .flat_map(|case| case.drop_table.iter().map(|entry| entry.sku.clone()))
        .find(|sku| *sku != hero_sku && catalog.skus.iter().any(|entry| entry.id == *sku))
        .expect("drop sku in catalog");
    (drop_sku, hero_sku)
}

fn pricebook_key(catalog: &Catalog, sku_id: &str) -> (String, Option<String>) {
    let sku = catalog
        .skus
        .iter()
        .find(|sku| sku.id == sku_id)
        .expect("sku in catalog");
    (
        sku.market_hash_name.clone().expect("market hash name"),
        domain::games::pricebook_version_for(sku.phase.as_deref()).map(str::to_string),
    )
}

fn entry_mut<'a>(
    book: &'a mut PriceBook,
    catalog: &Catalog,
    sku_id: &str,
) -> &'a mut PriceBookEntry {
    let (market_hash_name, version) = pricebook_key(catalog, sku_id);
    book.entries
        .iter_mut()
        .find(|entry| entry.market_hash_name == market_hash_name && entry.version == version)
        .expect("pricebook entry")
}

#[derive(Debug, Clone, Copy)]
enum BookMutation {
    SuggestedOnly,
    Unavailable,
    ZeroQuantity,
    MedianZero,
    Removed,
}

fn mutate_book(book: &mut PriceBook, catalog: &Catalog, sku_id: &str, mutation: BookMutation) {
    if matches!(mutation, BookMutation::Removed) {
        let (market_hash_name, version) = pricebook_key(catalog, sku_id);
        let index = book
            .entries
            .iter()
            .position(|entry| {
                entry.market_hash_name == market_hash_name && entry.version == version
            })
            .expect("pricebook entry");
        book.entries.remove(index);
        return;
    }
    let entry = entry_mut(book, catalog, sku_id);
    match mutation {
        BookMutation::SuggestedOnly => {
            entry.quantity = 0;
            entry.availability = Availability::SuggestedOnly;
            entry.suggested_price_cents = Some(100);
            entry.min_price_cents = None;
            entry.median_price_cents = None;
            entry.mean_price_cents = None;
            entry.max_price_cents = None;
        }
        BookMutation::Unavailable => {
            entry.quantity = 0;
            entry.availability = Availability::Unavailable;
            entry.suggested_price_cents = None;
            entry.min_price_cents = None;
            entry.median_price_cents = None;
            entry.mean_price_cents = None;
            entry.max_price_cents = None;
        }
        BookMutation::ZeroQuantity => {
            entry.quantity = 0;
        }
        BookMutation::MedianZero => {
            entry.median_price_cents = Some(0);
        }
        BookMutation::Removed => unreachable!("removed handled above"),
    }
}

fn sample_case_open_record() -> GameRecord {
    GameRecord::CaseOpen {
        id: "game_000001".to_string(),
        serial: 1,
        at_ms: 1_700_006_400_001,
        world_time_ms: 1_700_006_400_000,
        case_id: "gcase_0001".to_string(),
        family: GameCaseFamily::Standard,
        rarity: GameCaseRarity::Common,
        pool_type: PoolType::Mixed,
        qty: 1,
        price_per_open_cents: 100,
        total_cost_cents: 100,
        outcomes: vec![CompactOutcome {
            kind: OutcomeKind::Stack,
            item_id: "stack_000001".to_string(),
            sku: "sticker-34_stack".to_string(),
            estimated_value_cents: 500,
            roll_bps: 999,
            float_micro: None,
            pattern_tier: None,
            pattern_seed: None,
        }],
        total_estimated_value_cents: 500,
        best_value_cents: 500,
        big_pull_count: 1,
    }
}

#[tokio::test]
async fn curated_without_games_artifact_bootstraps_and_reports_unavailable() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = test_app_with_store(5, Arc::clone(&store)).await;
    let boot = get(&app, "/api/bootstrap").await;
    assert_eq!(boot.status, StatusCode::OK);
    assert_eq!(boot.json["games"]["available"], json!(false));
    assert_eq!(boot.json["games"]["version"], Value::Null);
    assert_eq!(boot.json["games"]["case_count"], json!(0));
    assert_eq!(boot.json["games"]["season_count"], json!(0));
    {
        let world = state.world.lock().await;
        assert!(!world.games_available());
        assert_eq!(world.games_catalog.case_count(), 0);
    }
    assert!(state.games_catalog.is_none());
    let snapshot = store.load().await.expect("load").expect("snapshot");
    let snapshot_value = snapshot.decoded_value().expect("decode snapshot");
    assert!(
        snapshot_value.get("games").is_none(),
        "empty games state must stay omitted from snapshots"
    );
    assert!(
        snapshot_value.get("games_catalog").is_none(),
        "transient games catalog must never serialize"
    );
}

#[tokio::test]
async fn full_data_bootstraps_with_validated_games_artifact() {
    let (app, state) = test_app_full(7).await;
    let boot = get(&app, "/api/bootstrap").await;
    assert_eq!(boot.status, StatusCode::OK);
    assert_eq!(boot.json["games"]["available"], json!(true));
    assert_eq!(boot.json["games"]["version"], json!("1.0.0"));
    assert_eq!(boot.json["games"]["case_count"], json!(100));
    assert_eq!(boot.json["games"]["season_count"], json!(4));
    let world = state.world.lock().await;
    assert!(world.games_available());
    assert_eq!(world.games_catalog.version(), Some("1.0.0"));
    assert_eq!(world.games_catalog.case_count(), 100);
    assert_eq!(world.games_catalog.seasons().len(), 4);
    assert!(world.games_artifact().is_some());
    let snapshot = world.to_snapshot_value().expect("serialize world snapshot");
    assert!(snapshot.get("games").is_none());
    assert!(snapshot.get("games_catalog").is_none());
    assert_eq!(
        state
            .games_catalog
            .as_ref()
            .map(|catalog| catalog.case_count()),
        Some(100)
    );
}

#[tokio::test]
async fn malformed_or_invalid_games_file_fails_bootstrap_closed() {
    let inputs = full_inputs();

    let dir = tempfile::tempdir().expect("tempdir");
    fs::write(dir.path().join("games.json"), b"{").expect("write malformed games");
    let err = server::games::load_games_data(
        dir.path(),
        &inputs.catalog,
        &inputs.content,
        Some(&inputs.book),
    )
    .expect_err("malformed games must fail loader");
    match &err {
        DomainError::Load { path, message } => {
            assert!(path.ends_with("games.json"), "{path}");
            assert!(
                message.contains("games") || message.contains("JSON"),
                "{message}"
            );
        }
        other => panic!("expected DomainError::Load, got {other:?}"),
    }

    let bad = temp_full_data_dir("{", None);
    let Err(err) = bootstrap_dir(bad.path()).await else {
        panic!("malformed games.json must abort bootstrap");
    };
    match err {
        BootstrapError::Domain(DomainError::Load { path, message }) => {
            assert!(path.ends_with("games.json"), "{path}");
            assert!(
                message.contains("games") || message.contains("JSON"),
                "{message}"
            );
        }
        other => panic!("expected BootstrapError::Domain, got {other:?}"),
    }

    let invalid = temp_full_data_dir("{}", None);
    let Err(err) = bootstrap_dir(invalid.path()).await else {
        panic!("invalid games.json must abort bootstrap");
    };
    match err {
        BootstrapError::Domain(DomainError::Load { path, message }) => {
            assert!(path.ends_with("games.json"), "{path}");
            assert!(message.contains("games"), "{message}");
        }
        other => panic!("expected BootstrapError::Domain, got {other:?}"),
    }
}

#[tokio::test]
async fn games_artifact_missing_or_mismatched_pricebook_fails_bootstrap_closed() {
    let inputs = full_inputs();
    let full = full_data_dir();
    let games_raw = fs::read_to_string(full.join("games.json")).expect("read games.json");
    let loaded =
        server::games::load_games_data(&full, &inputs.catalog, &inputs.content, Some(&inputs.book))
            .expect("full games load")
            .expect("games present");
    let (drop_sku, hero_sku) = pick_drop_and_hero(&loaded.artifact, &inputs.catalog);

    // Missing pricebook.json in a bootstrap data dir fails closed (not fallback).
    let missing = temp_full_data_dir(&games_raw, None);
    let Err(err) = bootstrap_dir(missing.path()).await else {
        panic!("games.json without pricebook must abort bootstrap");
    };
    match err {
        BootstrapError::Domain(DomainError::Load { path, message }) => {
            assert!(path.ends_with("games.json"), "{path}");
            assert!(message.to_lowercase().contains("pricebook"), "{message}");
        }
        other => panic!("expected BootstrapError::Domain, got {other:?}"),
    }

    // A valid PriceBook whose drop SKU row is suggested-only fails closed.
    let mut suggested = inputs.book.clone();
    mutate_book(
        &mut suggested,
        &inputs.catalog,
        &drop_sku,
        BookMutation::SuggestedOnly,
    );
    suggested.coverage = PriceBookCoverage::compute(&suggested.entries);
    let mutated_pricebook = serde_json::to_string(&suggested).expect("serialize pricebook");
    let mismatched = temp_full_data_dir(&games_raw, Some(&mutated_pricebook));
    let Err(err) = bootstrap_dir(mismatched.path()).await else {
        panic!("mismatched pricebook must abort bootstrap");
    };
    match err {
        BootstrapError::Domain(DomainError::Load { path, message }) => {
            assert!(path.ends_with("games.json"), "{path}");
            assert!(message.contains(&drop_sku), "{message}");
        }
        other => panic!("expected BootstrapError::Domain, got {other:?}"),
    }

    let mutations = [
        BookMutation::SuggestedOnly,
        BookMutation::Unavailable,
        BookMutation::ZeroQuantity,
        BookMutation::MedianZero,
        BookMutation::Removed,
    ];
    for mutation in mutations {
        let mut book = inputs.book.clone();
        mutate_book(&mut book, &inputs.catalog, &drop_sku, mutation);
        let err =
            server::games::load_games_data(&full, &inputs.catalog, &inputs.content, Some(&book))
                .expect_err("unusable drop SKU price must fail loader");
        match &err {
            DomainError::Load { path, .. } => assert!(path.ends_with("games.json"), "{path}"),
            other => panic!("expected DomainError::Load, got {other:?}"),
        }
        assert!(err.to_string().contains(&drop_sku), "{mutation:?}: {err}");
    }

    let mut hero_book = inputs.book.clone();
    mutate_book(
        &mut hero_book,
        &inputs.catalog,
        &hero_sku,
        BookMutation::Unavailable,
    );
    let err =
        server::games::load_games_data(&full, &inputs.catalog, &inputs.content, Some(&hero_book))
            .expect_err("unusable hero SKU price must fail loader");
    assert!(err.to_string().contains(&hero_sku), "{err}");

    // Curated dir with no games and no pricebook still returns None and boots.
    let curated = common::curated_data_dir();
    let curated_catalog = load_catalog_data(&curated).expect("curated catalog");
    let curated_content = load_content_data(&curated.join("content")).expect("curated content");
    let none = server::games::load_games_data(&curated, &curated_catalog, &curated_content, None)
        .expect("absent games without pricebook is valid");
    assert!(none.is_none());
    let (app, _state) = test_app(13).await;
    let boot = get(&app, "/api/bootstrap").await;
    assert_eq!(boot.status, StatusCode::OK);
    assert_eq!(boot.json["games"]["available"], json!(false));
}

#[tokio::test]
async fn games_catalog_reattached_after_operator_world_reset_and_games_state_cleared() {
    let (app, state) = test_app_full(21).await;
    let profile_id = create_profile(&app, "Resetter", "standard").await;
    {
        let mut world = state.world.lock().await;
        assert!(world.games_available());
        let profile = world.games.profile_mut_or_insert(&profile_id);
        profile
            .preferences
            .favorite_case_ids
            .push("gcase_0001".to_string());
        profile
            .preferences
            .favorite_target_skus
            .push("skin-76a854adcfa8_bs_normal".to_string());
        assert!(!world.games.is_empty());
    }
    let reset = send_json(
        &app,
        Method::POST,
        "/api/operator/world/reset",
        &[("Authorization", bearer(OPERATOR_KEY).as_str())],
        Some(json!({ "confirm": "RESET", "seed": 77 })),
    )
    .await;
    assert_eq!(reset.status, StatusCode::OK, "{:?}", reset.json);
    assert_eq!(reset.json["seed"], json!(77));
    let boot = get(&app, "/api/bootstrap").await;
    assert_eq!(boot.status, StatusCode::OK);
    assert_eq!(boot.json["games"]["available"], json!(true));
    assert_eq!(boot.json["games"]["version"], json!("1.0.0"));
    assert_eq!(boot.json["games"]["case_count"], json!(100));
    assert_eq!(boot.json["games"]["season_count"], json!(4));
    let world = state.world.lock().await;
    assert_eq!(world.seed, 77);
    assert!(world.games_available());
    assert_eq!(world.games_catalog.case_count(), 100);
    assert!(
        world.games.is_empty(),
        "reset must start with empty games state"
    );
    assert!(world.games.profiles.is_empty());
}

#[tokio::test]
async fn absent_artifact_preserves_persisted_games_state_in_snapshot() {
    let store = Arc::new(MemoryWorldStore::new());
    let (app, state) = test_app_with_store(31, Arc::clone(&store)).await;
    let profile_id = create_profile(&app, "Saved Games", "standard").await;
    let record = sample_case_open_record();
    let profile_for_commit = profile_id.clone();
    state
        .commit_mutation(move |world| {
            world.games.next_serial = 2;
            world.games.push_history(&profile_for_commit, record);
            let profile = world.games.profile_mut_or_insert(&profile_for_commit);
            profile
                .preferences
                .favorite_case_ids
                .push("gcase_0001".to_string());
            Ok(())
        })
        .await
        .expect("persist games state");
    drop(app);
    drop(state);
    let stored = store.load().await.expect("load").expect("stored snapshot");
    let stored_value = stored.decoded_value().expect("decode stored snapshot");
    assert!(
        stored_value.get("games").is_some(),
        "non-empty games state must persist"
    );
    assert!(stored_value.get("games_catalog").is_none());

    let state = bootstrap_with_store(test_config(31), store)
        .await
        .expect("bootstrap succeeds with persisted games state and no artifact");
    let app = server::app::build_router(state.clone());
    let boot = get(&app, "/api/bootstrap").await;
    assert_eq!(boot.status, StatusCode::OK);
    assert_eq!(boot.json["games"]["available"], json!(false));
    assert_eq!(boot.json["games"]["version"], Value::Null);
    assert_eq!(boot.json["games"]["case_count"], json!(0));
    let world = state.world.lock().await;
    assert!(!world.games_available());
    let profile = world
        .games
        .profile(&profile_id)
        .expect("profile games state preserved");
    assert_eq!(profile.history.len(), 1);
    assert_eq!(profile.history[0].id(), "game_000001");
    assert_eq!(
        profile.preferences.favorite_case_ids,
        vec!["gcase_0001".to_string()]
    );
}

#[test]
fn packaging_includes_games_artifact_and_validates_it() {
    let root = repo_root();
    let games = root.join("data/games.json");
    assert!(games.is_file(), "data/games.json must be committed");
    assert!(
        fs::metadata(&games).expect("games metadata").len() > 0,
        "data/games.json must not be empty"
    );
    let dockerfile = fs::read_to_string(root.join("Dockerfile")).expect("read Dockerfile");
    assert!(dockerfile.contains("COPY data ./data"));
    assert!(dockerfile.contains("COPY data /data"));
    assert!(dockerfile.contains("validate-games"));
    let compose = fs::read_to_string(root.join("compose.yaml")).expect("read compose.yaml");
    assert!(compose.contains("./data:/data:ro"));
    let dockerignore = fs::read_to_string(root.join(".dockerignore")).expect("read .dockerignore");
    for line in dockerignore.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        assert!(
            !line.contains("games.json") && line != "data" && line != "data/" && line != "*.json",
            ".dockerignore must not exclude data/games.json: {line}"
        );
    }
}

struct RawHttpResponse {
    status: StatusCode,
    headers: HeaderMap,
    bytes: Vec<u8>,
}

impl RawHttpResponse {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or(Value::Null)
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }
}

async fn request_raw_http(
    app: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> RawHttpResponse {
    let mut builder = Request::builder().method(method).uri(uri);
    for (name, value) in headers {
        builder = builder.header(*name, *value);
    }
    let request = match body {
        Some(body) => builder
            .header("content-type", "application/json")
            .body(Body::from(body.to_string()))
            .expect("request builds"),
        None => builder.body(Body::empty()).expect("request builds"),
    };
    let response = app.clone().oneshot(request).await.expect("router responds");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body collects")
        .to_bytes()
        .to_vec();
    RawHttpResponse {
        status,
        headers,
        bytes,
    }
}

async fn get_with_cookie(app: &Router, uri: &str, cookie: &str) -> common::TestResponse {
    send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await
}

async fn set_full_smoke_vault_balance(state: &AppState, profile_id: &str, cents: i64) {
    state
        .commit_mutation(|world| {
            if let Some(profile) = world.profile_mut(profile_id) {
                profile.balances.vault_cents = cents;
            }
            Ok(())
        })
        .await
        .expect("fund profile");
}

/// Explicit full-data bot setup for the smoke battles: initialize the seeded
/// ecosystem and guarantee active non-analyst firms cover test entry fees.
async fn seed_full_smoke_bots(state: &AppState) {
    state
        .commit_mutation(|world| {
            world.ensure_bots_initialized(world.world_time_ms);
            let week = week_index(world.world_time_ms);
            let updates: Vec<(String, String)> = world
                .bots
                .bots
                .values()
                .filter(|bot| bot.is_active() && !bot.is_analyst)
                .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
                .collect();
            for (firm_id, actor_id) in updates {
                if let Some(bot) = world.bots.bots.get_mut(&firm_id) {
                    bot.weekly_budget_cents = bot.weekly_budget_cents.max(100_000_000);
                    bot.weekly_budget_overridden = true;
                    bot.weekly_spent_cents = 0;
                    bot.week_index = week;
                    bot.status = "active".to_string();
                }
                let account = world.venue_accounts.accounts.entry(actor_id).or_default();
                account.vault_cents = account.vault_cents.max(100_000_000);
            }
            Ok(())
        })
        .await
        .expect("seed smoke bots");
}

fn outcome_slot(outcomes: &[Value], index: usize) -> &Value {
    outcomes
        .get(index)
        .unwrap_or_else(|| panic!("missing outcome {index}"))
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn full_catalog_games_smoke_cases_upgrader_battles_results_progression_and_cache() {
    let (app, state) = test_app_full(730).await;

    // 1. Full catalog overview: 100 cases, families, seasonal, rarities,
    // pools, sorting, event tags, >=80 always available and Case of the Day.
    let overview_raw = request_raw_http(&app, Method::GET, "/api/games/overview", &[], None).await;
    assert_eq!(overview_raw.status, StatusCode::OK);
    assert!(overview_raw.header("etag").is_some());
    let overview = overview_raw.json();
    assert_eq!(overview["available"], json!(true));
    assert_eq!(overview["games_version"], json!("1.0.0"));
    assert_eq!(overview["case_count"], json!(100));
    let cases = overview["cases"].as_array().expect("cases");
    assert_eq!(cases.len(), 100);

    let mut family_counts: BTreeMap<String, usize> = BTreeMap::new();
    let mut rarities: BTreeSet<String> = BTreeSet::new();
    let mut pools: BTreeSet<String> = BTreeSet::new();
    let mut seasonal_by_season: BTreeMap<String, usize> = BTreeMap::new();
    let mut event_tags: BTreeSet<String> = BTreeSet::new();
    let mut available_count = 0_usize;
    for card in cases {
        let family = card["family"].as_str().expect("family").to_string();
        *family_counts.entry(family.clone()).or_insert(0) += 1;
        rarities.insert(card["rarity"].as_str().expect("rarity").to_string());
        pools.insert(card["pool_type"].as_str().expect("pool").to_string());
        if let Some(season_id) = card["season_id"].as_str()
            && family == "seasonal"
        {
            *seasonal_by_season.entry(season_id.to_string()).or_insert(0) += 1;
        }
        if let Some(tag) = card["event_tag"].as_str() {
            event_tags.insert(tag.to_string());
        }
        if card["available"] == json!(true) {
            available_count += 1;
        }
    }
    assert_eq!(
        family_counts,
        BTreeMap::from([
            ("chance_1".to_string(), 14),
            ("chance_10".to_string(), 12),
            ("chance_5".to_string(), 12),
            ("coinflip_50_50".to_string(), 8),
            ("seasonal".to_string(), 20),
            ("standard".to_string(), 24),
            ("ultra_0_1".to_string(), 10),
        ])
    );
    assert_eq!(seasonal_by_season.len(), 4);
    assert!(seasonal_by_season.values().all(|count| *count == 5));
    assert_eq!(rarities.len(), 6);
    assert_eq!(pools.len(), 7);
    assert_eq!(event_tags.len(), 4);
    assert!(
        available_count >= 80,
        "full catalog must expose at least 80 always-purchasable cases, got {available_count}"
    );
    let case_of_day = overview["case_of_day"]
        .as_str()
        .expect("case of day")
        .to_string();
    let cod_card = cases
        .iter()
        .find(|card| card["id"] == json!(case_of_day))
        .expect("case of day exists in catalog");
    assert_eq!(cod_card["event_tag"], Value::Null);
    let overview_repeat =
        request_raw_http(&app, Method::GET, "/api/games/overview", &[], None).await;
    assert_eq!(
        overview_repeat.json()["case_of_day"],
        json!(case_of_day),
        "Case of the Day is stable for the same world time"
    );

    let price_desc = get(
        &app,
        "/api/games/overview?sort=price&order=desc&family=standard",
    )
    .await;
    assert_eq!(price_desc.status, StatusCode::OK);
    let price_desc_cases = price_desc.json["cases"].as_array().expect("cases");
    assert_eq!(price_desc_cases.len(), 24);
    for pair in price_desc_cases.windows(2) {
        let left = pair[0]["price_cents"].as_i64().expect("price");
        let right = pair[1]["price_cents"].as_i64().expect("price");
        assert!(left >= right, "price desc violated: {left} < {right}");
    }
    let first_event_tag = event_tags
        .iter()
        .next()
        .expect("event tags present")
        .clone();
    let tagged = get(
        &app,
        &format!("/api/games/overview?event_tag={first_event_tag}"),
    )
    .await;
    assert_eq!(tagged.status, StatusCode::OK);
    let tagged_cases = tagged.json["cases"].as_array().expect("tagged cases");
    assert!(
        matches!(tagged_cases.as_slice(), [_, ..]),
        "event-tag filter must return at least one case"
    );
    assert!(
        tagged_cases
            .iter()
            .all(|card| card["event_tag"].as_str() == Some(first_event_tag.as_str()))
    );

    // 2. Session, preferences and bounded full-data target-search cache.
    let profile_id = create_profile(&app, "Full Catalog Smoke", "standard").await;
    set_full_smoke_vault_balance(&state, &profile_id, 100_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    let target_search = tokio::time::timeout(
        Duration::from_secs(60),
        request_raw_http(
            &app,
            Method::POST,
            "/api/games/upgrader/targets",
            &[],
            Some(r#"{"limit":5}"#),
        ),
    )
    .await
    .expect("full-data target search completes within timeout");
    assert_eq!(target_search.status, StatusCode::OK);
    assert_eq!(target_search.header("etag"), None);
    let target_page = target_search.json();
    assert_eq!(target_page["items"].as_array().map(Vec::len), Some(5));
    assert!(target_page["total"].as_u64().unwrap_or(0) > 1_000);
    let (cache_len, computes, catalog_skus) = {
        let world = state.world.lock().await;
        (
            world.games_catalog.expected_premium_cache_len(),
            world.games_catalog.expected_premium_cache_computes(),
            world.catalog.skus.len(),
        )
    };
    assert!(computes > 0);
    assert!(cache_len > 0);
    assert!(cache_len <= catalog_skus);
    assert!(computes <= u64::try_from(cache_len).unwrap_or(u64::MAX));

    let preset_search = request_raw_http(
        &app,
        Method::POST,
        "/api/games/upgrader/targets",
        &[],
        Some(r#"{"preset":"fifty_fifty","stake_value_cents":100000,"limit":20}"#),
    )
    .await;
    assert_eq!(preset_search.status, StatusCode::OK);
    let preset_page = preset_search.json();
    let preset_items = preset_page["items"].as_array().expect("preset items");
    assert_eq!(preset_items.len(), 20);
    let mut previous_delta = 0_i64;
    for item in preset_items {
        let chance = item["advisory_chance_bps"].as_i64().expect("chance");
        let delta = (chance - 5_000).abs();
        assert!(delta >= previous_delta, "50/50 ordering: {chance}");
        previous_delta = delta;
    }
    {
        let world = state.world.lock().await;
        assert_eq!(world.games_catalog.expected_premium_cache_len(), cache_len);
        assert_eq!(
            world.games_catalog.expected_premium_cache_computes(),
            computes,
            "cached full-data target search must not recompute expected premiums"
        );
    }

    let x2_targets = request_raw_http(
        &app,
        Method::POST,
        "/api/games/upgrader/targets",
        &[],
        Some(r#"{"preset":"x2","stake_value_cents":85,"limit":5}"#),
    )
    .await;
    assert_eq!(x2_targets.status, StatusCode::OK);
    let x2_items = x2_targets.json()["items"]
        .as_array()
        .expect("x2 items")
        .clone();
    let target_one = x2_items[0]["sku"].as_str().expect("target one").to_string();
    let x5_targets = request_raw_http(
        &app,
        Method::POST,
        "/api/games/upgrader/targets",
        &[],
        Some(r#"{"preset":"x5","stake_value_cents":85,"limit":5}"#),
    )
    .await;
    assert_eq!(x5_targets.status, StatusCode::OK);
    let x5_items = x5_targets.json()["items"]
        .as_array()
        .expect("x5 items")
        .clone();
    let target_two = x5_items[0]["sku"].as_str().expect("target two").to_string();
    assert_ne!(target_one, target_two);
    {
        let world = state.world.lock().await;
        assert_eq!(world.games_catalog.expected_premium_cache_len(), cache_len);
        assert_eq!(
            world.games_catalog.expected_premium_cache_computes(),
            computes
        );
    }

    let preferences_body = json!({
        "favorite_case_ids": ["gcase_0013", "gcase_0001"],
        "favorite_target_skus": [target_one],
        "instant_resolve": true,
        "default_battle_mode": "underdog",
        "auto_sell_threshold_cents": 500
    });
    let preferences_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "smoke-preferences-1"),
    ];
    let preferences = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &preferences_headers,
        Some(preferences_body),
    )
    .await;
    assert_eq!(preferences.status, StatusCode::OK, "{:?}", preferences.json);
    assert_eq!(
        preferences.json["favorite_case_ids"],
        json!(["gcase_0013", "gcase_0001"])
    );
    assert_eq!(
        preferences.json["favorite_target_skus"],
        json!([target_one])
    );
    assert_eq!(preferences.json["instant_resolve"], json!(true));
    assert_eq!(preferences.json["default_battle_mode"], json!("underdog"));
    assert_eq!(preferences.json["auto_sell_threshold_cents"], json!(500));
    let preferences_replay = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &preferences_headers,
        Some(json!({
            "favorite_case_ids": ["gcase_0013", "gcase_0001"],
            "favorite_target_skus": [target_one],
            "instant_resolve": true,
            "default_battle_mode": "underdog",
            "auto_sell_threshold_cents": 500
        })),
    )
    .await;
    assert_eq!(
        preferences_replay.json, preferences.json,
        "preferences replay is identical"
    );
    let preferences_fetch = get_with_cookie(&app, "/api/games/preferences", &cookie).await;
    assert_eq!(preferences_fetch.status, StatusCode::OK);
    assert_eq!(
        preferences_fetch.json["default_battle_mode"],
        json!("underdog")
    );
    assert_eq!(
        preferences_fetch.json["auto_sell_threshold_cents"],
        json!(500)
    );
    // Clear the opt-in auto-sell threshold before the bulk-open smoke so it
    // observes all delivered outcomes in inventory (auto-sell itself is
    // covered by dedicated server result-action tests).
    let preferences_clear = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "smoke-preferences-clear"),
        ],
        Some(json!({ "auto_sell_threshold_cents": null })),
    )
    .await;
    assert_eq!(
        preferences_clear.status,
        StatusCode::OK,
        "{:?}",
        preferences_clear.json
    );
    assert_eq!(
        preferences_clear.json["auto_sell_threshold_cents"],
        Value::Null
    );

    // 3. Bulk 100 compact wire/history + atomic debit.
    let stake_sku = "sticker-34_stack";
    let stake_id = {
        let mut world = state.world.lock().await;
        world
            .mint_stack(&profile_id, stake_sku, 10, 850, "market", None, None)
            .expect("mint upgrader stake")
    };
    let bulk_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "smoke-bulk-100"),
    ];
    let bulk = request_raw_http(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0013/open",
        &bulk_headers,
        Some(r#"{"qty":100}"#),
    )
    .await;
    assert_eq!(bulk.status, StatusCode::OK, "{:?}", bulk.json());
    assert!(
        bulk.bytes.len() <= GAME_WIRE_MAX_BYTES,
        "bulk 100 wire {} > {}",
        bulk.bytes.len(),
        GAME_WIRE_MAX_BYTES
    );
    let bulk_json = bulk.json();
    assert_eq!(bulk_json["qty"], json!(100));
    assert_eq!(bulk_json["serial"], json!(1));
    assert_eq!(bulk_json["record_id"], json!("game_000001"));
    let price = bulk_json["price_per_open_cents"]
        .as_i64()
        .expect("open price");
    assert_eq!(bulk_json["total_cost_cents"], json!(price * 100));
    let bulk_outcomes = bulk_json["outcomes"]
        .as_array()
        .expect("bulk outcomes")
        .clone();
    assert_eq!(bulk_outcomes.len(), 100);
    for outcome in &bulk_outcomes {
        assert_eq!(outcome["kind"], json!("stack"));
        assert!(outcome["item_id"].is_string());
        assert!(outcome["sku"].is_string());
        assert!(outcome.get("name").is_none());
        assert!(outcome.get("image").is_none());
    }
    let wallet_after_bulk = {
        let world = state.world.lock().await;
        world.venue_balance(&profile_id, Wallet::Vault)
    };
    assert_eq!(wallet_after_bulk, 100_000_000 - price * 100);
    let bulk_replay = request_raw_http(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0013/open",
        &bulk_headers,
        Some(r#"{"qty":100}"#),
    )
    .await;
    assert_eq!(bulk_replay.status, StatusCode::OK);
    assert_eq!(bulk_replay.bytes, bulk.bytes, "bulk replay byte-identical");
    let history = get_with_cookie(&app, "/api/games/history?limit=50", &cookie).await;
    assert_eq!(history.status, StatusCode::OK, "{:?}", history.json);
    assert_eq!(history.json["total"], json!(1));
    let history_items = history.json["items"].as_array().expect("history items");
    assert_eq!(history_items.len(), 1);
    assert_eq!(history_items[0]["kind"], json!("case_open"));
    assert_eq!(
        history_items[0]["outcomes"].as_array().map(Vec::len),
        Some(100)
    );
    let history_record_bytes = serde_json::to_vec(&history_items[0])
        .expect("history record serializes")
        .len();
    assert!(
        history_record_bytes <= GAME_HISTORY_RECORD_MAX_BYTES,
        "history record {history_record_bytes} > {GAME_HISTORY_RECORD_MAX_BYTES}"
    );

    // 4. Result action batch preview/execute with exact stack-lot identity.
    let outcome = outcome_slot(&bulk_outcomes, 0);
    let outcome_kind = outcome["kind"].clone();
    let outcome_id = outcome["item_id"].as_str().expect("outcome id").to_string();
    let outcome_sku = outcome["sku"].as_str().expect("outcome sku").to_string();
    // Bulk openings merge identical stackable prizes into one canonical stack
    // lot; the result-action request must aggregate repeated outcome refs into
    // one `(kind, item_id)` ref carrying the full lot quantity (matching the
    // frontend GameResultActions request builder).
    let outcome_qty = u32::try_from(
        bulk_outcomes
            .iter()
            .filter(|candidate| {
                candidate["kind"] == outcome_kind
                    && candidate["item_id"].as_str() == Some(outcome_id.as_str())
            })
            .count(),
    )
    .expect("aggregated outcome qty fits u32");
    assert!(
        outcome_qty > 1,
        "bulk 100 opening must merge selected outcome into a shared canonical stack lot"
    );
    {
        let world = state.world.lock().await;
        assert_eq!(
            world
                .inventory
                .stacks
                .get(&outcome_id)
                .expect("merged outcome stack exists")
                .qty,
            u64::from(outcome_qty),
            "canonical outcome stack holds every matching bulk outcome"
        );
    }
    let older_stack = {
        let mut world = state.world.lock().await;
        world
            .mint_stack(
                &profile_id,
                &outcome_sku,
                2,
                1_234,
                "vault_purchase",
                None,
                None,
            )
            .expect("mint older same-sku stack")
    };
    let (older_qty_before, older_basis_before) = {
        let world = state.world.lock().await;
        let stack = world
            .inventory
            .stacks
            .get(&older_stack)
            .expect("older stack exists");
        (stack.qty, stack.cost_basis_total_cents)
    };
    let sell_line = json!({
        "items": [{ "kind": outcome_kind, "item_id": outcome_id, "qty": outcome_qty }],
        "threshold_cents": 1_000_000_000_i64
    });
    let preview = send_json(
        &app,
        Method::POST,
        "/api/games/result-actions/sell-to-vault/preview",
        &[("Cookie", cookie.as_str())],
        Some(sell_line.clone()),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert_eq!(preview.json["can_execute"], json!(true));
    assert_eq!(preview.json["selected_count"], json!(1));
    let preview_lines = preview.json["lines"].as_array().expect("lines");
    assert_eq!(preview_lines.len(), 1);
    assert_eq!(preview_lines[0]["item_id"], json!(outcome_id));
    assert_eq!(preview_lines[0]["qty"], json!(outcome_qty));
    assert_eq!(preview_lines[0]["selected"], json!(true));
    let expected_proceeds = preview.json["total_proceeds_cents"]
        .as_i64()
        .expect("proceeds");
    assert!(expected_proceeds > 0);
    let wallet_before_sell = {
        let world = state.world.lock().await;
        world.venue_balance(&profile_id, Wallet::Vault)
    };
    let sale = send_json(
        &app,
        Method::POST,
        "/api/games/result-actions/sell-to-vault",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "smoke-result-sell-1"),
        ],
        Some(sell_line),
    )
    .await;
    assert_eq!(sale.status, StatusCode::OK, "{:?}", sale.json);
    let sold = sale.json["sold"].as_array().expect("sold");
    assert_eq!(sold.len(), 1);
    assert_eq!(sold[0]["item_id"], json!(outcome_id));
    assert_eq!(sold[0]["qty"], json!(outcome_qty));
    assert_eq!(sale.json["total_proceeds_cents"], json!(expected_proceeds));
    let wallet_after_sell = {
        let world = state.world.lock().await;
        world.venue_balance(&profile_id, Wallet::Vault)
    };
    assert_eq!(wallet_after_sell, wallet_before_sell + expected_proceeds);
    {
        let world = state.world.lock().await;
        assert!(!world.inventory.stacks.contains_key(&outcome_id));
        assert!(!world.inventory.instances.contains_key(&outcome_id));
        let older = world
            .inventory
            .stacks
            .get(&older_stack)
            .expect("pre-existing same-SKU stack remains");
        assert_eq!(older.qty, older_qty_before);
        assert_eq!(older.cost_basis_total_cents, older_basis_before);
    }

    // 5. Arcade Pass progression: forfeit warning/copy, tier + mission claims,
    // idempotent replay and derived XP.
    let progression = get_with_cookie(&app, "/api/games/progression", &cookie).await;
    assert_eq!(progression.status, StatusCode::OK, "{:?}", progression.json);
    assert_eq!(progression.json["xp"], json!(100));
    assert_eq!(progression.json["current_tier"], json!(1));
    assert!(
        progression.json["forfeiting_unclaimed_tiers"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );
    assert_eq!(progression.json["forfeiting_unclaimed_missions"], json!(1));
    assert!(
        progression.json["forfeit_warning"]
            .as_str()
            .is_some_and(|text| text.contains("will forfeit at season rollover"))
    );
    let season_index = progression.json["season"]["season_index"]
        .as_u64()
        .expect("season index");
    let season_id = progression.json["season"]["id"]
        .as_str()
        .expect("season id")
        .to_string();
    let mission_id = format!("game_mission_{season_id}_cases_opened");
    let missions = progression.json["missions"].as_array().expect("missions");
    let mission = missions
        .iter()
        .find(|mission| mission["id"] == json!(mission_id))
        .expect("current-season opened mission");
    assert_eq!(mission["complete"], json!(true));
    assert_eq!(mission["claimed"], json!(false));
    assert!(
        progression.json["tiers"]
            .as_array()
            .expect("tiers")
            .first()
            .is_some_and(|tier| tier["tier"] == json!(1) && tier["unlocked"] == json!(true))
    );

    let claim_tier_body = json!({
        "season_index": season_index,
        "target": { "kind": "pass_tier", "tier": 1 }
    });
    let claim_tier_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "smoke-pass-tier-1"),
    ];
    let claim_tier = send_json(
        &app,
        Method::POST,
        "/api/games/progression/claim",
        &claim_tier_headers,
        Some(claim_tier_body),
    )
    .await;
    assert_eq!(claim_tier.status, StatusCode::OK, "{:?}", claim_tier.json);
    assert_eq!(claim_tier.json["claimed"], json!(true));
    assert!(claim_tier.json["title_id"].is_string());
    let claim_tier_replay = send_json(
        &app,
        Method::POST,
        "/api/games/progression/claim",
        &claim_tier_headers,
        Some(json!({
            "season_index": season_index,
            "target": { "kind": "pass_tier", "tier": 1 }
        })),
    )
    .await;
    assert_eq!(
        claim_tier_replay.json, claim_tier.json,
        "progression claim replay is identical"
    );
    let claim_mission = send_json(
        &app,
        Method::POST,
        "/api/games/progression/claim",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "smoke-pass-mission-1"),
        ],
        Some(json!({
            "season_index": season_index,
            "target": { "kind": "mission", "mission_id": mission_id }
        })),
    )
    .await;
    assert_eq!(
        claim_mission.status,
        StatusCode::OK,
        "{:?}",
        claim_mission.json
    );
    assert_eq!(claim_mission.json["claimed"], json!(true));
    let mission_xp = claim_mission.json["xp_awarded"]
        .as_u64()
        .expect("mission xp");
    assert!(mission_xp > 0);
    assert_eq!(claim_mission.json["xp_total"], json!(100 + mission_xp));
    let claimed_titles = get_with_cookie(&app, "/api/games/progression", &cookie).await;
    assert_eq!(claimed_titles.status, StatusCode::OK);
    assert!(
        claimed_titles.json["tiers"][0]["claimed"] == json!(true)
            && claimed_titles.json["titles"]
                .as_array()
                .is_some_and(|titles| !titles.is_empty())
    );

    // 6. Upgrader 2-step all-or-nothing ladder preview/execute/replay on full data.
    let ladder_body = json!({
        "stacks": [{ "sku": stake_sku, "qty": 1 }],
        "steps": [
            { "target_sku": target_one },
            { "target_sku": target_two }
        ]
    });
    let ladder_preview = send_json(
        &app,
        Method::POST,
        "/api/games/upgrader/preview",
        &[("Cookie", cookie.as_str())],
        Some(ladder_body.clone()),
    )
    .await;
    assert_eq!(
        ladder_preview.status,
        StatusCode::OK,
        "{:?}",
        ladder_preview.json
    );
    assert_eq!(ladder_preview.json["valid"], json!(true));
    let preview = &ladder_preview.json["preview"];
    assert_eq!(preview["stake_value_cents"], json!(85));
    let steps = preview["steps"].as_array().expect("ladder steps");
    assert_eq!(steps.len(), 2);
    assert!(
        steps[1]["target_expected_value_cents"]
            .as_i64()
            .unwrap_or(0)
            > steps[0]["target_expected_value_cents"]
                .as_i64()
                .unwrap_or(0)
    );
    assert!(
        preview["cumulative_success_bps"]
            .as_i64()
            .unwrap_or(i64::MAX)
            < steps[0]["chance_bps"].as_i64().unwrap_or(0)
    );
    let ladder_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "smoke-upgrade-ladder-1"),
    ];
    let ladder_execute = send_json(
        &app,
        Method::POST,
        "/api/games/upgrader/execute",
        &ladder_headers,
        Some(ladder_body),
    )
    .await;
    assert_eq!(
        ladder_execute.status,
        StatusCode::OK,
        "{:?}",
        ladder_execute.json
    );
    assert!(ladder_execute.json["won"].is_boolean());
    assert_eq!(
        ladder_execute.json["steps"].as_array().map(Vec::len),
        Some(2)
    );
    if ladder_execute.json["won"] == json!(true) {
        assert!(ladder_execute.json["delivered"].is_object());
    } else {
        assert_eq!(ladder_execute.json["delivered"], Value::Null);
    }
    let ladder_replay = send_json(
        &app,
        Method::POST,
        "/api/games/upgrader/execute",
        &ladder_headers,
        Some(json!({
            "stacks": [{ "sku": stake_sku, "qty": 1 }],
            "steps": [
                { "target_sku": target_one },
                { "target_sku": target_two }
            ]
        })),
    )
    .await;
    assert_eq!(ladder_replay.json, ladder_execute.json);
    {
        let world = state.world.lock().await;
        assert_eq!(
            world
                .inventory
                .stacks
                .get(&stake_id)
                .expect("stake lot remains")
                .qty,
            9,
            "ladder consumes exactly one stake unit"
        );
    }

    // 7. Case Battles: explicit bots, highest and underdog, rematch + replay.
    seed_full_smoke_bots(&state).await;
    let case_one = "gcase_0072";
    let case_two = "gcase_0015";
    let highest_body = json!({
        "case_ids": [case_one],
        "opponents": 1,
        "mode": "highest"
    });
    let highest_quote = send_json(
        &app,
        Method::POST,
        "/api/games/battles/quote",
        &[("Cookie", cookie.as_str())],
        Some(highest_body.clone()),
    )
    .await;
    assert_eq!(
        highest_quote.status,
        StatusCode::OK,
        "{:?}",
        highest_quote.json
    );
    assert_eq!(highest_quote.json["valid"], json!(true));
    assert_eq!(highest_quote.json["can_execute"], json!(true));
    assert_eq!(highest_quote.json["mode"], json!("highest"));
    let highest_fee = highest_quote.json["entry_fee_cents"].as_i64().expect("fee");
    assert!(highest_fee > 0);
    let highest_selected = highest_quote.json["selected_bots"]
        .as_array()
        .expect("selected bots");
    assert_eq!(highest_selected.len(), 1);
    assert!(
        highest_selected[0]["vault_balance_cents"]
            .as_i64()
            .is_some_and(|value| value >= highest_fee)
    );
    assert!(
        highest_selected[0]["weekly_budget_remaining_cents"]
            .as_i64()
            .is_some_and(|value| value >= highest_fee)
    );
    let wallet_before_highest = {
        let world = state.world.lock().await;
        world.venue_balance(&profile_id, Wallet::Vault)
    };
    let highest_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "smoke-battle-highest-1"),
    ];
    let highest_execute = send_json(
        &app,
        Method::POST,
        "/api/games/battles",
        &highest_headers,
        Some(highest_body),
    )
    .await;
    assert_eq!(
        highest_execute.status,
        StatusCode::OK,
        "{:?}",
        highest_execute.json
    );
    assert_eq!(highest_execute.json["mode"], json!("highest"));
    let highest_result = highest_execute.json.clone();
    assert_eq!(highest_result["seats"].as_array().map(Vec::len), Some(2));
    assert_eq!(highest_result["record_id"], json!("game_000003"));
    assert!(
        highest_result["winner_seat"]
            .as_u64()
            .is_some_and(|seat| seat < 2)
    );
    {
        let world = state.world.lock().await;
        assert_eq!(
            world.venue_balance(&profile_id, Wallet::Vault),
            wallet_before_highest - highest_fee
        );
    }
    let highest_replay = send_json(
        &app,
        Method::POST,
        "/api/games/battles",
        &highest_headers,
        Some(json!({
            "case_ids": [case_one],
            "opponents": 1,
            "mode": "highest"
        })),
    )
    .await;
    assert_eq!(highest_replay.json, highest_result);

    let underdog_body = json!({
        "case_ids": [case_one, case_two],
        "opponents": 2,
        "mode": "underdog"
    });
    let underdog_quote = send_json(
        &app,
        Method::POST,
        "/api/games/battles/quote",
        &[("Cookie", cookie.as_str())],
        Some(underdog_body.clone()),
    )
    .await;
    assert_eq!(
        underdog_quote.status,
        StatusCode::OK,
        "{:?}",
        underdog_quote.json
    );
    assert_eq!(underdog_quote.json["valid"], json!(true));
    assert_eq!(underdog_quote.json["mode"], json!("underdog"));
    assert_eq!(underdog_quote.json["opponents"], json!(2));
    let underdog_fee = underdog_quote.json["entry_fee_cents"]
        .as_i64()
        .expect("fee");
    assert!(underdog_fee > highest_fee);
    let underdog_selected = underdog_quote.json["selected_bots"]
        .as_array()
        .expect("selected bots");
    assert_eq!(underdog_selected.len(), 2);
    for bot in underdog_selected {
        assert!(
            bot["vault_balance_cents"]
                .as_i64()
                .is_some_and(|value| value >= underdog_fee)
        );
        assert!(
            bot["weekly_budget_remaining_cents"]
                .as_i64()
                .is_some_and(|value| value >= underdog_fee)
        );
    }
    let underdog_execute = send_json(
        &app,
        Method::POST,
        "/api/games/battles",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "smoke-battle-underdog-1"),
        ],
        Some(underdog_body.clone()),
    )
    .await;
    assert_eq!(
        underdog_execute.status,
        StatusCode::OK,
        "{:?}",
        underdog_execute.json
    );
    let underdog_result = underdog_execute.json.clone();
    assert_eq!(underdog_result["mode"], json!("underdog"));
    assert_eq!(underdog_result["seats"].as_array().map(Vec::len), Some(3));
    assert_eq!(underdog_result["record_id"], json!("game_000004"));
    for seat in underdog_result["seats"].as_array().expect("seats") {
        assert_eq!(seat["outcomes"].as_array().map(Vec::len), Some(2));
    }
    assert!(
        underdog_result["winner_seat"]
            .as_u64()
            .is_some_and(|seat| seat < 3)
    );

    // Rematch: fresh read-only quote remains valid, then a new key executes it.
    let rematch_quote = send_json(
        &app,
        Method::POST,
        "/api/games/battles/quote",
        &[("Cookie", cookie.as_str())],
        Some(underdog_body.clone()),
    )
    .await;
    assert_eq!(rematch_quote.status, StatusCode::OK);
    assert_eq!(rematch_quote.json["valid"], json!(true));
    assert_eq!(rematch_quote.json["can_execute"], json!(true));
    let rematch_execute = send_json(
        &app,
        Method::POST,
        "/api/games/battles",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "smoke-battle-underdog-rematch"),
        ],
        Some(underdog_body),
    )
    .await;
    assert_eq!(
        rematch_execute.status,
        StatusCode::OK,
        "{:?}",
        rematch_execute.json
    );
    assert_eq!(rematch_execute.json["mode"], json!("underdog"));
    assert_eq!(rematch_execute.json["record_id"], json!("game_000005"));
    assert_eq!(
        rematch_execute.json["seats"].as_array().map(Vec::len),
        Some(3)
    );

    // 8. Derived leaderboards reflect the recorded season XP and battle winner.
    let season_xp = get(
        &app,
        "/api/games/leaderboards?scope=season&board=season_xp&limit=20",
    )
    .await;
    assert_eq!(season_xp.status, StatusCode::OK, "{:?}", season_xp.json);
    let xp_entries = season_xp.json["entries"].as_array().expect("xp entries");
    let profile_entry = xp_entries
        .iter()
        .find(|entry| entry["actor_id"] == json!(profile_id))
        .expect("profile season XP entry");
    assert_eq!(profile_entry["actor_kind"], json!("profile"));
    assert_eq!(profile_entry["value_unit"], json!("xp"));
    assert!(
        profile_entry["value"].as_i64().unwrap_or(0)
            >= i64::try_from(100 + mission_xp).unwrap_or(300)
    );

    let battle_wins = get(
        &app,
        "/api/games/leaderboards?scope=lifetime&board=battle_wins&limit=20",
    )
    .await;
    assert_eq!(battle_wins.status, StatusCode::OK, "{:?}", battle_wins.json);
    let battle_entries = battle_wins.json["entries"]
        .as_array()
        .expect("battle entries");
    assert!(
        matches!(battle_entries.as_slice(), [_, ..]),
        "battle wins leaderboard must contain a winner entry"
    );
    let winner_seat = usize::try_from(
        rematch_execute.json["winner_seat"]
            .as_u64()
            .expect("winner seat"),
    )
    .expect("winner seat fits");
    let winner_actor = rematch_execute.json["seats"][winner_seat]["actor_id"]
        .as_str()
        .expect("winner actor");
    let winner_entry = battle_entries
        .iter()
        .find(|entry| entry["actor_id"] == json!(winner_actor))
        .expect("battle winner appears on leaderboard");
    assert_eq!(winner_entry["value_unit"], json!("wins"));
    assert!(winner_entry["value"].as_i64().unwrap_or(0) >= 1);
    for entry in battle_entries {
        assert!(
            matches!(entry["actor_kind"].as_str(), Some("profile" | "bot")),
            "unexpected leaderboard actor kind: {entry}"
        );
    }

    // 9. History includes compact case/upgrader/battle records with bounded size.
    let final_history = get_with_cookie(&app, "/api/games/history?limit=50", &cookie).await;
    assert_eq!(final_history.status, StatusCode::OK);
    assert_eq!(final_history.json["total"], json!(5));
    let final_items = final_history.json["items"].as_array().expect("items");
    assert_eq!(final_items.len(), 5);
    let mut kinds = BTreeSet::new();
    for record in final_items {
        kinds.insert(record["kind"].as_str().expect("kind").to_string());
        assert!(
            serde_json::to_vec(record).expect("record serializes").len()
                <= GAME_HISTORY_RECORD_MAX_BYTES
        );
    }
    assert!(kinds.contains("case_open"));
    assert!(kinds.contains("upgrade"));
    assert!(kinds.contains("battle"));
}
