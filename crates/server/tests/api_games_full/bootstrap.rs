use std::fs;
use std::sync::Arc;

use axum::http::{Method, StatusCode};
use domain::DomainError;
use domain::pricebook::PriceBookCoverage;
use persistence::{MemoryWorldStore, WorldStore};
use serde_json::{Value, json};
use server::bootstrap::{
    BootstrapError, bootstrap_with_store, load_catalog_data, load_content_data,
};

use super::support::*;
use crate::common::{
    self, OPERATOR_KEY, bearer, create_profile, full_data_dir, send_json, test_app, test_app_full,
    test_app_with_store, test_config,
};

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
