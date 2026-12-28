//! Phase-B games result-action HTTP tests: read-only preview, atomic
//! idempotent Sell-below-to-Vault execution, error extras, exact stack-lot
//! identity and docs route parity.
#![allow(clippy::too_many_lines)]

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use common::{
    create_profile, send_json, session_cookie, test_app, test_app_full, test_config_full,
};
use domain::enums::{LockKind, Wallet};
use domain::rng::StreamRng;
use engine::games::{BattleMode, BattleRequest};
use engine::inventory::StackMintSpec;
use engine::progression::time::week_index;
use engine::vault::IntakeState;
use engine::world::World;
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::state::AppState;
use tower::ServiceExt;

const STICKER: &str = "sticker-34_stack";
const KEY: &str = "key-1385_stack";
const UPGRADER_TARGET: &str = "keychain-5_stack";
const BATTLE_CASE: &str = "gcase_0072";

struct RawResponse {
    status: StatusCode,
    bytes: Vec<u8>,
}

impl RawResponse {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or(Value::Null)
    }
}

async fn request_raw(
    app: &Router,
    method: Method,
    uri: &str,
    headers: &[(&str, &str)],
    body: Option<&str>,
) -> RawResponse {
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
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body collects")
        .to_bytes()
        .to_vec();
    RawResponse { status, bytes }
}

async fn full_app_with_store(seed: u64, store: Arc<MemoryWorldStore>) -> (Router, AppState) {
    let fresh = store.peek().await.is_none();
    let state = bootstrap_with_store(test_config_full(seed), store)
        .await
        .expect("bootstrap full app");
    if fresh {
        common::align_fresh_world_clock(&state).await;
    }
    let router = build_router(state.clone());
    (router, state)
}

async fn set_vault_balance(state: &AppState, profile_id: &str, cents: i64) {
    state
        .commit_mutation(|world| {
            if world.profile(profile_id).is_none() {
                return Ok(());
            }
            let now = world.world_time_ms;
            let current = world
                .profile(profile_id)
                .map_or(0, |profile| profile.balances.vault_cents);
            if cents > current {
                engine::economy::fund_external_contribution(
                    world,
                    profile_id,
                    Wallet::Vault,
                    cents - current,
                    engine::economy::ExternalFundingKind::ExternalTopUp,
                    Some("test_set_vault_balance".to_string()),
                    "test fund profile",
                    now,
                )?;
            } else if cents < current {
                engine::economy::remit_to_external(
                    world,
                    profile_id,
                    Wallet::Vault,
                    current - cents,
                    "test fund profile",
                    now,
                )?;
            }
            Ok(())
        })
        .await
        .expect("fund profile");
}

async fn funded_app(seed: u64) -> (Router, AppState, String, String) {
    let (app, state) = test_app_full(seed).await;
    let profile_id = create_profile(&app, "Result Tester", "standard").await;
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    (app, state, profile_id, cookie)
}

async fn open_case(app: &Router, cookie: &str, key: &str, case_id: &str, qty: u64) -> Value {
    let response = send_json(
        app,
        Method::POST,
        &format!("/api/games/cases/{case_id}/open"),
        &[("Cookie", cookie), ("X-Idempotency-Key", key)],
        Some(json!({ "qty": qty })),
    )
    .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    response.json
}

fn outcome_refs(outcomes: &[Value]) -> Vec<Value> {
    outcomes
        .iter()
        .map(|outcome| {
            json!({
                "kind": outcome["kind"],
                "item_id": outcome["item_id"],
            })
        })
        .collect()
}

fn outcome_skus(outcomes: &[Value]) -> Vec<String> {
    let mut skus: Vec<String> = outcomes
        .iter()
        .filter_map(|outcome| outcome["sku"].as_str().map(str::to_string))
        .collect();
    skus.sort();
    skus.dedup();
    skus
}

fn set_reference(world: &mut World, sku: &str, cents: i64) {
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), cents);
    if let Some(seed) = world.market.seeds.get_mut(sku) {
        seed.seed_price_cents = cents;
    }
    if let Some(state) = world.market.skus.get_mut(sku) {
        state.seed_price_cents = cents;
        state.reference_price_cents = cents;
        state.reference_anchor_cents = cents;
        state.fvm_cents = cents;
        state.fvm_tick_start_cents = cents;
    }
}

fn reset_buyback_locked(world: &mut World, skus: &[String]) {
    for sku in skus {
        world.vault.stock_units.insert(sku.clone(), 0);
        if let Some(state) = world.vault.skus.get_mut(sku) {
            state.intake_state = IntakeState::Open;
            state.state_since_ms = world.world_time_ms;
        }
        let category = world
            .catalog
            .sku(sku)
            .map_or_else(String::new, |meta| meta.category.clone());
        let _ = world.refresh_vault_category_state(&category);
    }
    world.vault.house.treasury.reserve_cents = world
        .vault
        .house
        .treasury
        .reserve_cents
        .max(world.vault.house.treasury.target_cents.max(1));
}

async fn reset_buyback(state: &AppState, skus: &[String]) {
    let mut world = state.world.lock().await;
    reset_buyback_locked(&mut world, skus);
}

fn mint_stack(
    world: &mut World,
    profile: &str,
    sku: &str,
    qty: u64,
    basis: i64,
    source: &str,
    unlock_at_ms: Option<i64>,
) -> String {
    world
        .mint_stack_with_origin(
            profile,
            sku,
            qty,
            basis,
            source,
            source,
            unlock_at_ms,
            unlock_at_ms.map(|_| LockKind::Reward),
        )
        .expect("mint stack")
}

async fn wallet_balance(state: &AppState, profile: &str) -> i64 {
    let world = state.world.lock().await;
    world.venue_balance(profile, Wallet::Vault)
}

async fn world_snapshot(state: &AppState) -> Value {
    let world = state.world.lock().await;
    serde_json::to_value(&*world).expect("world snapshot")
}

fn find_upgrade_seed(serial: u64, chance_bps: i64, want_win: bool) -> u64 {
    for seed in 0..=2_000_000_u64 {
        let mut rng = StreamRng::derive(seed, "games_upgrade", serial);
        let roll = i64::try_from(rng.below(10_000)).expect("roll fits i64");
        if (roll < chance_bps) == want_win {
            return seed;
        }
    }
    panic!("no upgrade seed found for requested win/loss");
}

fn reset_case_buyback_locked(world: &mut World, case_id: &str) {
    let skus: Vec<String> = world
        .games_catalog
        .case(case_id)
        .unwrap_or_else(|| panic!("case {case_id} exists"))
        .drop_table
        .iter()
        .map(|entry| entry.sku.clone())
        .collect();
    reset_buyback_locked(world, &skus);
    world.vault.house.treasury.reserve_cents =
        world.vault.house.treasury.reserve_cents.max(100_000_000);
}

async fn seed_battle_bots(state: &AppState) {
    state
        .commit_mutation(|world| {
            world.ensure_bots_initialized(world.world_time_ms);
            let week = week_index(world.world_time_ms);
            let actors: Vec<(String, String)> = world
                .bots
                .bots
                .values()
                .filter(|bot| bot.is_active() && !bot.is_analyst)
                .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
                .collect();
            for (firm_id, actor_id) in actors {
                if let Some(bot) = world.bots.bots.get_mut(&firm_id) {
                    bot.weekly_budget_cents = 100_000_000;
                    bot.weekly_budget_overridden = true;
                    bot.weekly_spent_cents = 0;
                    bot.week_index = week;
                    bot.status = "active".to_string();
                }
                world
                    .venue_accounts
                    .accounts
                    .entry(actor_id)
                    .or_default()
                    .vault_cents = 100_000_000;
            }
            Ok(())
        })
        .await
        .expect("seed battle bots");
}

async fn find_battle_seed(
    state: &AppState,
    profile_id: &str,
    request: &BattleRequest,
    want_player_win: bool,
) -> u64 {
    let world = state.world.lock().await;
    let now_ms = world.world_time_ms;
    for attempt in 0..=256_u64 {
        let mut probe = world.clone();
        probe.seed = world.seed.wrapping_add(attempt);
        let result = probe
            .execute_case_battle(profile_id, request, now_ms)
            .expect("probe battle executes");
        if (result.winner_seat == 0) == want_player_win {
            return probe.seed;
        }
    }
    panic!("no battle seed found for requested winner");
}

fn line_for<'a>(lines: &'a [Value], item_id: &str) -> &'a Value {
    lines
        .iter()
        .find(|line| line["item_id"].as_str() == Some(item_id))
        .unwrap_or_else(|| panic!("missing preview line for {item_id}"))
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn result_preview_requires_session_and_is_read_only() {
    let (app, state, profile_id, cookie) = funded_app(201).await;
    let preview_uri = "/api/games/result-actions/sell-to-vault/preview";

    let no_session = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": "stk_missing" }],
            "threshold_cents": 1000
        })),
    )
    .await;
    assert_eq!(no_session.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_session.json["error"]["code"], "unauthorized");

    let opened = open_case(&app, &cookie, "preview-open", "gcase_0001", 4).await;
    let outcomes = opened["outcomes"].as_array().expect("outcomes");
    let items = outcome_refs(outcomes);
    let skus = outcome_skus(outcomes);
    reset_buyback(&state, &skus).await;

    let body = json!({
        "items": items,
        "threshold_cents": 1_000_000_000_i64
    });
    let before_snapshot = world_snapshot(&state).await;
    let (before_revision, before_serial, before_balance) = {
        let world = state.world.lock().await;
        (
            world.revision,
            world.games.next_serial,
            world.venue_balance(&profile_id, Wallet::Vault),
        )
    };
    let preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(body.clone()),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert!(
        preview.headers.get("etag").is_none(),
        "preview must not emit ETag"
    );
    assert!(
        preview.headers.get("cache-control").is_none(),
        "preview must not emit cache headers"
    );
    assert!(preview.json["revision"].is_u64());
    assert!(preview.json["world_time_ms"].is_i64());
    assert_eq!(preview.json["selected_count"], json!(items.len()));
    assert_eq!(preview.json["can_execute"], json!(true));
    assert_eq!(preview.json["wallet_vault_cents"], json!(before_balance));
    let lines = preview.json["lines"].as_array().expect("lines");
    assert_eq!(lines.len(), items.len());
    let mut total_proceeds = 0i64;
    for line in lines {
        assert_eq!(line["selected"], json!(true), "{line}");
        assert_eq!(line["error"], Value::Null);
        assert!(line["current_intrinsic_value_cents"].as_i64().unwrap_or(0) > 0);
        assert!(line["buyback_unit_cents"].as_i64().unwrap_or(0) > 0);
        assert_eq!(line["buyback_unit_cents"], line["buyback_total_cents"]);
        total_proceeds += line["buyback_total_cents"].as_i64().expect("line total");
        assert_eq!(line["qty"], json!(1));
    }
    assert_eq!(preview.json["total_proceeds_cents"], json!(total_proceeds));
    assert!(total_proceeds > 0);
    let after_preview_snapshot = world_snapshot(&state).await;
    assert_eq!(
        after_preview_snapshot, before_snapshot,
        "preview must not mutate world"
    );
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, before_revision);
        assert_eq!(world.games.next_serial, before_serial);
    }

    // Unknown / malformed fields are 422 invalid_request.
    let unknown_field = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": "stk_x" }],
            "threshold_cents": 1000,
            "stop_on_win": true
        })),
    )
    .await;
    assert_eq!(unknown_field.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown_field.json["error"]["code"], "invalid_request");
    let missing_items = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({ "threshold_cents": 1000 })),
    )
    .await;
    assert_eq!(missing_items.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing_items.json["error"]["code"], "invalid_request");

    // Missing usable price for a referenced line is a 200 preview line error.
    let missing_sku = outcomes[0]["sku"].as_str().expect("sku").to_string();
    let missing_ref = outcomes[0].clone();
    let missing_item_id = missing_ref["item_id"].as_str().expect("item id");
    state
        .commit_mutation(|world| {
            world.market.pricebook_references.remove(&missing_sku);
            Ok(())
        })
        .await
        .expect("remove price reference");
    let missing_before = world_snapshot(&state).await;
    let missing_preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({
            "items": [{ "kind": missing_ref["kind"], "item_id": missing_ref["item_id"] }],
            "threshold_cents": 1_000_000_000_i64
        })),
    )
    .await;
    assert_eq!(
        missing_preview.status,
        StatusCode::OK,
        "{:?}",
        missing_preview.json
    );
    assert_eq!(missing_preview.json["can_execute"], json!(false));
    assert_eq!(missing_preview.json["selected_count"], json!(0));
    assert_eq!(missing_preview.json["total_proceeds_cents"], json!(0));
    let line = line_for(
        missing_preview.json["lines"].as_array().expect("lines"),
        missing_item_id,
    );
    assert_eq!(line["selected"], json!(false));
    assert_eq!(line["sku"], json!(missing_sku));
    assert_eq!(line["error"]["code"], json!("games_unavailable"));
    assert_eq!(line["error"]["item_id"], json!(missing_item_id));
    assert_eq!(
        world_snapshot(&state).await,
        missing_before,
        "missing-price preview must not mutate"
    );

    // Curated world without games artifact: preview fails closed 503.
    let (curated, curated_state) = test_app(202).await;
    let profile_id = create_profile(&curated, "Curated Result", "standard").await;
    let _ = curated_state;
    let (curated_cookie, _) = common::select_profile(&curated, &profile_id, false).await;
    let absent = send_json(
        &curated,
        Method::POST,
        preview_uri,
        &[("Cookie", curated_cookie.as_str())],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": "stk_missing" }],
            "threshold_cents": 1000
        })),
    )
    .await;
    assert_eq!(absent.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(absent.json["error"]["code"], "games_unavailable");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn result_batch_execute_requires_key_replays_after_restart_and_409() {
    let store = Arc::new(MemoryWorldStore::new());
    let seed = 203;
    let (app, state) = full_app_with_store(seed, Arc::clone(&store)).await;
    let profile_id = create_profile(&app, "Batch Seller", "standard").await;
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    let opened = open_case(&app, &cookie, "batch-open", "gcase_0001", 3).await;
    let outcomes = opened["outcomes"].as_array().expect("outcomes");
    let items = outcome_refs(outcomes);
    let skus = outcome_skus(outcomes);
    reset_buyback(&state, &skus).await;

    let sell_uri = "/api/games/result-actions/sell-to-vault";
    let preview_uri = "/api/games/result-actions/sell-to-vault/preview";
    let body_value = json!({
        "items": items,
        "threshold_cents": 1_000_000_000_i64
    });
    let body_text = body_value.to_string();

    let preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(body_value.clone()),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert_eq!(preview.json["can_execute"], json!(true));
    let expected_total = preview.json["total_proceeds_cents"]
        .as_i64()
        .expect("preview total");
    assert!(expected_total > 0);

    let balance_before = wallet_balance(&state, &profile_id).await;
    let (history_before, serial_before, ledger_before) = {
        let world = state.world.lock().await;
        (
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            world.games.next_serial,
            world.ledger.len(),
        )
    };
    let snapshot_before = world_snapshot(&state).await;

    let missing_key = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[("Cookie", cookie.as_str())],
        Some(body_value.clone()),
    )
    .await;
    assert_eq!(missing_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_key.json["error"]["code"], "invalid_request");
    let no_cookie = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[("X-Idempotency-Key", "exec-no-auth")],
        Some(body_value.clone()),
    )
    .await;
    assert_eq!(no_cookie.status, StatusCode::UNAUTHORIZED);
    assert_eq!(no_cookie.json["error"]["code"], "unauthorized");
    let unknown_field = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "exec-unknown"),
        ],
        Some(json!({
            "items": items,
            "threshold_cents": 1_000_000_000_i64,
            "stop_on_win": true
        })),
    )
    .await;
    assert_eq!(unknown_field.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown_field.json["error"]["code"], "invalid_request");
    let missing_items = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "exec-missing"),
        ],
        Some(json!({ "threshold_cents": 1_000_000_000_i64 })),
    )
    .await;
    assert_eq!(missing_items.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(missing_items.json["error"]["code"], "invalid_request");
    assert_eq!(
        world_snapshot(&state).await,
        snapshot_before,
        "rejected requests did not mutate"
    );
    assert_eq!(wallet_balance(&state, &profile_id).await, balance_before);

    let headers = [("Cookie", cookie.as_str()), ("X-Idempotency-Key", "exec-1")];
    let first = request_raw(&app, Method::POST, sell_uri, &headers, Some(&body_text)).await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json());
    let result = first.json();
    assert!(result["revision"].is_u64());
    assert!(result["world_time_ms"].is_i64());
    let sold = result["sold"].as_array().expect("sold");
    assert_eq!(sold.len(), items.len());
    let mut sold_total = 0i64;
    for (sold_line, item) in sold.iter().zip(&items) {
        assert_eq!(sold_line["item_id"], item["item_id"]);
        assert_eq!(sold_line["kind"], item["kind"]);
        assert_eq!(sold_line["qty"], json!(1));
        assert!(
            sold_line["current_intrinsic_value_cents"]
                .as_i64()
                .unwrap_or(0)
                > 0
        );
        let proceeds = sold_line["proceeds_cents"].as_i64().expect("proceeds");
        assert!(proceeds > 0);
        sold_total += proceeds;
    }
    assert_eq!(result["skipped"], json!([]));
    assert_eq!(result["total_proceeds_cents"], json!(sold_total));
    assert_eq!(sold_total, expected_total, "execute matches preview total");
    assert_eq!(
        result["wallet_vault_after_cents"],
        json!(balance_before + sold_total)
    );
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before + sold_total,
        "actual Vault balance credits match sum of sold proceeds"
    );
    {
        let world = state.world.lock().await;
        for item in &items {
            let id = item["item_id"].as_str().expect("item id");
            let still_owned = world
                .inventory
                .stacks
                .get(id)
                .is_some_and(|stack| stack.owner_id == profile_id)
                || world
                    .inventory
                    .instances
                    .get(id)
                    .is_some_and(|instance| instance.owner_id == profile_id);
            assert!(!still_owned, "sold item {id} must leave the profile");
        }
        let new_ledger = &world.ledger[ledger_before..];
        assert_eq!(new_ledger.len(), items.len());
        assert_eq!(
            new_ledger
                .iter()
                .map(|entry| entry.amount_cents)
                .sum::<i64>(),
            sold_total
        );
        assert_eq!(
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            history_before,
            "result sale must not add game history"
        );
        assert_eq!(world.games.next_serial, serial_before);
    }
    let ledger_after_first = {
        let world = state.world.lock().await;
        world.ledger.len()
    };

    let replay = request_raw(&app, Method::POST, sell_uri, &headers, Some(&body_text)).await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(
        replay.bytes, first.bytes,
        "same key replay is byte-identical"
    );
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before + sold_total
    );
    {
        let world = state.world.lock().await;
        assert_eq!(world.ledger.len(), ledger_after_first, "no double credit");
        assert_eq!(
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            history_before
        );
    }

    // Same key with a different body (order, threshold, qty omission vs
    // explicit 1, or item) returns 409 idempotency_key_reused.
    let mut reversed = items.clone();
    reversed.reverse();
    let explicit_qty_items: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(index, item)| {
            if index == 0 {
                json!({ "kind": item["kind"], "item_id": item["item_id"], "qty": 1 })
            } else {
                item.clone()
            }
        })
        .collect();
    let mut other_items = items.clone();
    other_items[0] = json!({ "kind": "stack", "item_id": "stk_other" });
    for other_body in [
        json!({ "items": reversed, "threshold_cents": 1_000_000_000_i64 }),
        json!({ "items": items, "threshold_cents": 999_999_999_i64 }),
        json!({ "items": explicit_qty_items, "threshold_cents": 1_000_000_000_i64 }),
        json!({ "items": other_items, "threshold_cents": 1_000_000_000_i64 }),
        json!({ "items": items, "threshold_cents": null }),
    ] {
        let conflict = send_json(&app, Method::POST, sell_uri, &headers, Some(other_body)).await;
        assert_eq!(conflict.status, StatusCode::CONFLICT, "{:?}", conflict.json);
        assert_eq!(conflict.json["error"]["code"], "idempotency_key_reused");
    }
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before + sold_total
    );

    drop(state);
    drop(app);
    let (restarted_app, restarted_state) = full_app_with_store(seed, Arc::clone(&store)).await;
    let select = send_json(
        &restarted_app,
        Method::POST,
        "/api/session/select",
        &[],
        Some(json!({ "profile_id": profile_id })),
    )
    .await;
    assert_eq!(select.status, StatusCode::OK, "{:?}", select.json);
    let restarted_cookie = session_cookie(&select.headers).expect("session cookie");
    let restarted_headers = [
        ("Cookie", restarted_cookie.as_str()),
        ("X-Idempotency-Key", "exec-1"),
    ];
    let replay_after_restart = request_raw(
        &restarted_app,
        Method::POST,
        sell_uri,
        &restarted_headers,
        Some(&body_text),
    )
    .await;
    assert_eq!(
        replay_after_restart.status,
        StatusCode::OK,
        "{:?}",
        replay_after_restart.json()
    );
    assert_eq!(replay_after_restart.bytes, first.bytes);
    assert_eq!(
        wallet_balance(&restarted_state, &profile_id).await,
        balance_before + sold_total,
        "restart replay does not re-sell or double-credit"
    );
    {
        let world = restarted_state.world.lock().await;
        assert_eq!(world.ledger.len(), ledger_after_first);
        assert_eq!(
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            history_before
        );
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn result_batch_atomic_failure_error_extras_and_missing_price() {
    let (app, state, profile_id, cookie) = funded_app(204).await;
    let sell_uri = "/api/games/result-actions/sell-to-vault";
    let preview_uri = "/api/games/result-actions/sell-to-vault/preview";

    let (good, locked, promo, collateral, older, game_one, game_two, non_tradable_game) = {
        let mut world = state.world.lock().await;
        let mut skus = vec![STICKER.to_string()];
        reset_buyback_locked(&mut world, &skus);
        set_reference(&mut world, STICKER, 300);
        skus.clear();
        let world_time = world.world_time_ms;
        let good = mint_stack(&mut world, &profile_id, STICKER, 1, 300, "game_case", None);
        let locked = mint_stack(
            &mut world,
            &profile_id,
            STICKER,
            1,
            300,
            "game_case",
            Some(world_time + 50_000),
        );
        let promo = world
            .mint_stack_with_metadata(StackMintSpec {
                owner_id: profile_id.clone(),
                sku: STICKER.to_string(),
                qty: 1,
                cost_basis_total_cents: 300,
                source: "game_case".to_string(),
                origin_source: "game_case".to_string(),
                promo_purchase: true,
                ..StackMintSpec::default()
            })
            .expect("promo stack");
        let collateral = world
            .mint_stack_with_metadata(StackMintSpec {
                owner_id: profile_id.clone(),
                sku: STICKER.to_string(),
                qty: 1,
                cost_basis_total_cents: 300,
                source: "game_case".to_string(),
                origin_source: "game_case".to_string(),
                collateral_id: Some("col_1".to_string()),
                ..StackMintSpec::default()
            })
            .expect("collateral stack");
        let older = mint_stack(
            &mut world,
            &profile_id,
            STICKER,
            3,
            900,
            "vault_purchase",
            None,
        );
        // Distinct game-origin sources keep the two merged test lots separate
        // under the stack merge key.
        let game_one = mint_stack(&mut world, &profile_id, STICKER, 1, 300, "upgrader", None);
        let game_two = mint_stack(
            &mut world,
            &profile_id,
            STICKER,
            1,
            300,
            "game_battle",
            None,
        );
        let non_tradable_game = mint_stack(&mut world, &profile_id, KEY, 1, 100, "game_case", None);
        (
            good,
            locked,
            promo,
            collateral,
            older,
            game_one,
            game_two,
            non_tradable_game,
        )
    };

    for (failing_id, expected_code, key) in [
        (locked.as_str(), "item_locked", "exec-locked"),
        (promo.as_str(), "invalid_game_request", "exec-promo"),
        (collateral.as_str(), "collateral_locked", "exec-collateral"),
        (
            non_tradable_game.as_str(),
            "item_not_tradable",
            "exec-nontradable",
        ),
    ] {
        let body = json!({
            "items": [
                { "kind": "stack", "item_id": good },
                { "kind": "stack", "item_id": failing_id }
            ],
            "threshold_cents": 1_000_000_000_i64
        });
        let snapshot_before = world_snapshot(&state).await;
        let balance_before = wallet_balance(&state, &profile_id).await;
        let preview = send_json(
            &app,
            Method::POST,
            preview_uri,
            &[("Cookie", cookie.as_str())],
            Some(body.clone()),
        )
        .await;
        assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
        assert_eq!(preview.json["can_execute"], json!(false));
        let lines = preview.json["lines"].as_array().expect("lines");
        let failing_line = line_for(lines, failing_id);
        assert_eq!(failing_line["selected"], json!(false));
        assert_eq!(failing_line["error"]["code"], json!(expected_code));
        assert_eq!(failing_line["error"]["item_id"], json!(failing_id));
        assert_eq!(
            world_snapshot(&state).await,
            snapshot_before,
            "preview with failure must not mutate"
        );

        let failure = send_json(
            &app,
            Method::POST,
            sell_uri,
            &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", key)],
            Some(body),
        )
        .await;
        assert_eq!(
            failure.status,
            StatusCode::BAD_REQUEST,
            "{:?}",
            failure.json
        );
        assert_eq!(
            failure.json["error"]["code"], "game_result_action_failed",
            "{:?}",
            failure.json
        );
        assert_eq!(failure.json["error"]["item_id"], json!(failing_id));
        assert_eq!(failure.json["error"]["item_code"], json!(expected_code));
        assert!(failure.json["error"]["message"].is_string());
        assert_eq!(
            world_snapshot(&state).await,
            snapshot_before,
            "failed batch must be atomic and leave world byte-identical"
        );
        assert_eq!(wallet_balance(&state, &profile_id).await, balance_before);
        {
            let world = state.world.lock().await;
            assert!(world.inventory.stacks.contains_key(&good));
            assert!(
                world
                    .games
                    .profile(&profile_id)
                    .is_none_or(|profile| profile.history.is_empty()),
                "result failures must not add game history"
            );
        }
    }

    // Exact stack-lot identity: selling the two game-origin stacks consumes
    // only those exact lots and leaves a pre-existing same-SKU older stack
    // untouched.
    let older_before = {
        let world = state.world.lock().await;
        world
            .inventory
            .stacks
            .get(&older)
            .expect("older stack")
            .clone()
    };
    let identity_items = vec![
        json!({ "kind": "stack", "item_id": game_one }),
        json!({ "kind": "stack", "item_id": game_two }),
    ];
    let identity_body = json!({
        "items": identity_items,
        "threshold_cents": 1_000_000_000_i64
    });
    let preview_identity = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(identity_body.clone()),
    )
    .await;
    assert_eq!(
        preview_identity.status,
        StatusCode::OK,
        "{:?}",
        preview_identity.json
    );
    assert_eq!(preview_identity.json["can_execute"], json!(true));
    let expected_identity_total = preview_identity.json["total_proceeds_cents"]
        .as_i64()
        .expect("total");
    let identity_balance_before = wallet_balance(&state, &profile_id).await;
    let identity_history_before = {
        let world = state.world.lock().await;
        world
            .games
            .profile(&profile_id)
            .map_or(0, |profile| profile.history.len())
    };
    let identity_serial_before = {
        let world = state.world.lock().await;
        world.games.next_serial
    };
    let identity_sale = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "exec-exact-lots"),
        ],
        Some(identity_body),
    )
    .await;
    assert_eq!(
        identity_sale.status,
        StatusCode::OK,
        "{:?}",
        identity_sale.json
    );
    assert_eq!(identity_sale.json["sold"].as_array().map(Vec::len), Some(2));
    let sold_ids: Vec<&str> = identity_sale.json["sold"]
        .as_array()
        .expect("sold")
        .iter()
        .map(|line| line["item_id"].as_str().expect("item id"))
        .collect();
    assert_eq!(sold_ids, vec![game_one.as_str(), game_two.as_str()]);
    assert_eq!(
        identity_sale.json["total_proceeds_cents"],
        json!(expected_identity_total)
    );
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        identity_balance_before + expected_identity_total
    );
    {
        let world = state.world.lock().await;
        assert!(!world.inventory.stacks.contains_key(&game_one));
        assert!(!world.inventory.stacks.contains_key(&game_two));
        let older_after = world.inventory.stacks.get(&older).expect("older remains");
        assert_eq!(older_after.qty, older_before.qty);
        assert_eq!(
            older_after.cost_basis_total_cents,
            older_before.cost_basis_total_cents
        );
        assert_eq!(
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            identity_history_before,
            "result sale must not pollute game history"
        );
        assert_eq!(world.games.next_serial, identity_serial_before);
    }

    // Missing usable price reference: preview reports a line error and
    // execute fails closed with 503 games_unavailable without mutation.
    let missing_stack = {
        let mut world = state.world.lock().await;
        let stack = mint_stack(&mut world, &profile_id, STICKER, 1, 300, "game_case", None);
        world.market.pricebook_references.remove(STICKER);
        stack
    };
    let missing_body = json!({
        "items": [{ "kind": "stack", "item_id": missing_stack }],
        "threshold_cents": 1_000_000_000_i64
    });
    let missing_snapshot = world_snapshot(&state).await;
    let missing_preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(missing_body.clone()),
    )
    .await;
    assert_eq!(
        missing_preview.status,
        StatusCode::OK,
        "{:?}",
        missing_preview.json
    );
    assert_eq!(missing_preview.json["can_execute"], json!(false));
    assert_eq!(missing_preview.json["selected_count"], json!(0));
    let missing_line = line_for(
        missing_preview.json["lines"].as_array().expect("lines"),
        &missing_stack,
    );
    assert_eq!(missing_line["selected"], json!(false));
    assert_eq!(missing_line["error"]["code"], json!("games_unavailable"));
    assert_eq!(missing_line["error"]["item_id"], json!(missing_stack));
    assert_eq!(
        world_snapshot(&state).await,
        missing_snapshot,
        "missing-price preview must not mutate"
    );
    let missing_execute = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "exec-missing-price"),
        ],
        Some(missing_body),
    )
    .await;
    assert_eq!(
        missing_execute.status,
        StatusCode::SERVICE_UNAVAILABLE,
        "{:?}",
        missing_execute.json
    );
    assert_eq!(missing_execute.json["error"]["code"], "games_unavailable");
    assert_eq!(
        world_snapshot(&state).await,
        missing_snapshot,
        "missing-price execute must not mutate"
    );
    {
        let world = state.world.lock().await;
        assert!(world.inventory.stacks.contains_key(&missing_stack));
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn result_batch_stack_qty_aggregates_refs_and_sells_exact_units() {
    let (app, state, profile_id, cookie) = funded_app(205).await;
    let preview_uri = "/api/games/result-actions/sell-to-vault/preview";
    let sell_uri = "/api/games/result-actions/sell-to-vault";
    let stack_id = {
        let mut world = state.world.lock().await;
        reset_buyback_locked(&mut world, &[STICKER.to_string()]);
        set_reference(&mut world, STICKER, 300);
        mint_stack(&mut world, &profile_id, STICKER, 3, 900, "game_case", None)
    };

    let preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": stack_id, "qty": 2 }]
        })),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK, "{:?}", preview.json);
    assert_eq!(preview.json["can_execute"], json!(true));
    let line = &preview.json["lines"][0];
    assert_eq!(line["qty"], json!(2));
    assert_eq!(line["current_intrinsic_value_cents"], json!(300));
    let unit = line["buyback_unit_cents"].as_i64().expect("unit");
    assert_eq!(line["buyback_total_cents"], json!(unit * 2));
    assert_eq!(preview.json["total_proceeds_cents"], json!(unit * 2));

    let repeated_preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({
            "items": [
                { "kind": "stack", "item_id": stack_id, "qty": 1 },
                { "kind": "stack", "item_id": stack_id }
            ]
        })),
    )
    .await;
    assert_eq!(
        repeated_preview.status,
        StatusCode::OK,
        "{:?}",
        repeated_preview.json
    );
    assert_eq!(
        repeated_preview.json["lines"].as_array().map(Vec::len),
        Some(1),
        "repeated canonical stack refs aggregate into one line"
    );
    assert_eq!(repeated_preview.json["lines"][0]["qty"], json!(2));
    assert_eq!(
        repeated_preview.json["total_proceeds_cents"],
        preview.json["total_proceeds_cents"]
    );

    let executed = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "exec-stack-qty"),
        ],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": stack_id, "qty": 2 }]
        })),
    )
    .await;
    assert_eq!(executed.status, StatusCode::OK, "{:?}", executed.json);
    assert_eq!(executed.json["sold"][0]["qty"], json!(2));
    assert_eq!(
        executed.json["sold"][0]["proceeds_cents"],
        preview.json["total_proceeds_cents"]
    );
    {
        let world = state.world.lock().await;
        assert_eq!(
            world
                .inventory
                .stacks
                .get(&stack_id)
                .expect("remainder stack")
                .qty,
            1
        );
    }

    // Requesting more than the remaining stack quantity is a per-line
    // insufficient_items preview error and atomic execute error.
    let over_preview = send_json(
        &app,
        Method::POST,
        preview_uri,
        &[("Cookie", cookie.as_str())],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": stack_id, "qty": 2 }]
        })),
    )
    .await;
    assert_eq!(over_preview.status, StatusCode::OK);
    assert_eq!(over_preview.json["can_execute"], json!(false));
    assert_eq!(
        over_preview.json["lines"][0]["error"]["code"],
        json!("insufficient_items")
    );
    let over_execute = send_json(
        &app,
        Method::POST,
        sell_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "exec-stack-over"),
        ],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": stack_id, "qty": 2 }]
        })),
    )
    .await;
    assert_eq!(over_execute.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        over_execute.json["error"]["code"],
        json!("game_result_action_failed")
    );
    assert_eq!(
        over_execute.json["error"]["item_code"],
        json!("insufficient_items")
    );

    // Instance refs remain qty 1 only; qty > 1 or duplicate instance refs are
    // shape errors (400 invalid_game_request).
    for (key, items) in [
        (
            "shape-instance-qty",
            json!([{ "kind": "instance", "item_id": "inst_x", "qty": 2 }]),
        ),
        (
            "shape-instance-dup",
            json!([
                { "kind": "instance", "item_id": "inst_x" },
                { "kind": "instance", "item_id": "inst_x" }
            ]),
        ),
        (
            "shape-stack-zero",
            json!([{ "kind": "stack", "item_id": stack_id, "qty": 0 }]),
        ),
    ] {
        let response = send_json(
            &app,
            Method::POST,
            &format!("{sell_uri}?probe={key}"),
            &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", key)],
            Some(json!({ "items": items })),
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{key}: {:?}",
            response.json
        );
        assert_eq!(
            response.json["error"]["code"],
            json!("invalid_game_request")
        );
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn open_case_opt_in_auto_sell_is_server_authoritative_grouped_and_idempotent() {
    let (app, state, profile_id, cookie) = funded_app(206).await;
    let drop_skus: Vec<String> = {
        let mut world = state.world.lock().await;
        let skus: Vec<String> = world
            .games_catalog
            .case("gcase_0001")
            .expect("gcase_0001 exists")
            .drop_table
            .iter()
            .map(|entry| entry.sku.clone())
            .collect();
        for sku in &skus {
            set_reference(&mut world, sku, 100);
        }
        reset_buyback_locked(&mut world, &skus);
        world.vault.house.treasury.reserve_cents =
            world.vault.house.treasury.reserve_cents.max(100_000_000);
        skus
    };
    assert!(!drop_skus.is_empty());
    let pref_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "auto-sell-pref-set"),
    ];
    let pref = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &pref_headers,
        Some(json!({ "auto_sell_threshold_cents": 500 })),
    )
    .await;
    assert_eq!(pref.status, StatusCode::OK, "{:?}", pref.json);
    assert_eq!(pref.json["auto_sell_threshold_cents"], json!(500));

    let balance_before = wallet_balance(&state, &profile_id).await;
    let (serial_before, history_before, ledger_before) = {
        let world = state.world.lock().await;
        (
            world.games.next_serial,
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            world.ledger.len(),
        )
    };
    let open_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "auto-sell-open-1"),
    ];
    let body = json!({ "qty": 4 });
    let first = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &open_headers,
        Some(body.clone()),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json);
    let auto_sell = &first.json["auto_sell"];
    assert_eq!(auto_sell["threshold_cents"], json!(500));
    assert_eq!(auto_sell["skipped_groups"], json!([]));
    let sold_groups = auto_sell["sold_groups"]
        .as_array()
        .expect("sold_groups array");
    assert!(!sold_groups.is_empty());
    assert_eq!(
        sold_groups
            .iter()
            .map(|group| group["qty"].as_u64().unwrap_or(0))
            .sum::<u64>(),
        4,
        "all four outcomes sold in grouped summaries"
    );
    for group in sold_groups {
        assert!(group["sku"].is_string());
        assert!(group["display_name"].is_string());
        assert!(group["qty"].as_u64().unwrap_or(0) >= 1);
        assert!(group["proceeds_cents"].as_i64().unwrap_or(0) > 0);
    }
    let total_proceeds = auto_sell["total_proceeds_cents"]
        .as_i64()
        .expect("total proceeds");
    assert_eq!(
        total_proceeds,
        sold_groups
            .iter()
            .map(|group| group["proceeds_cents"].as_i64().unwrap_or(0))
            .sum::<i64>()
    );
    let total_cost = first.json["total_cost_cents"].as_i64().expect("cost");
    let wallet_after = auto_sell["wallet_vault_after_cents"]
        .as_i64()
        .expect("wallet after");
    assert_eq!(wallet_after, balance_before - total_cost + total_proceeds);
    assert_eq!(wallet_balance(&state, &profile_id).await, wallet_after);
    {
        let world = state.world.lock().await;
        assert_eq!(world.games.next_serial, serial_before + 1);
        assert_eq!(
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
            history_before + 1
        );
        let buyback_entries = world.ledger[ledger_before..]
            .iter()
            .filter(|entry| entry.kind == engine::ledger::LedgerKind::VaultBuyback)
            .count();
        assert!(buyback_entries >= 1);
        for outcome in first.json["outcomes"].as_array().expect("outcomes") {
            let id = outcome["item_id"].as_str().expect("item id");
            if outcome["kind"] == json!("stack") {
                assert!(
                    world
                        .inventory
                        .stacks
                        .get(id)
                        .is_none_or(|stack| stack.owner_id != profile_id),
                    "auto-sold stack outcome must leave the profile: {id}"
                );
            } else {
                assert!(
                    world
                        .inventory
                        .instances
                        .get(id)
                        .is_none_or(|instance| instance.owner_id != profile_id),
                    "auto-sold instance outcome must leave the profile: {id}"
                );
            }
        }
    }

    // Replaying the same open idempotency key returns the identical body and
    // never double-sells or double-credits.
    let replay = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &open_headers,
        Some(body),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK, "{:?}", replay.json);
    assert_eq!(replay.json, first.json);
    assert_eq!(wallet_balance(&state, &profile_id).await, wallet_after);
    {
        let world = state.world.lock().await;
        assert_eq!(world.games.next_serial, serial_before + 1);
    }

    // Clearing the saved threshold disables auto-sell (default off): a fresh
    // result keeps every delivered outcome.
    let clear = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "auto-sell-pref-clear"),
        ],
        Some(json!({ "auto_sell_threshold_cents": null })),
    )
    .await;
    assert_eq!(clear.status, StatusCode::OK, "{:?}", clear.json);
    assert_eq!(clear.json["auto_sell_threshold_cents"], Value::Null);
    let balance_before_second = wallet_balance(&state, &profile_id).await;
    let second = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "auto-sell-open-off"),
        ],
        Some(json!({ "qty": 2 })),
    )
    .await;
    assert_eq!(second.status, StatusCode::OK, "{:?}", second.json);
    assert!(second.json.get("auto_sell").is_none() || second.json["auto_sell"].is_null());
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before_second - second.json["total_cost_cents"].as_i64().expect("cost")
    );
    {
        let world = state.world.lock().await;
        for outcome in second.json["outcomes"].as_array().expect("outcomes") {
            let id = outcome["item_id"].as_str().expect("item id");
            if outcome["kind"] == json!("stack") {
                assert_eq!(
                    world
                        .inventory
                        .stacks
                        .get(id)
                        .expect("retained stack")
                        .owner_id,
                    profile_id
                );
            } else {
                assert_eq!(
                    world
                        .inventory
                        .instances
                        .get(id)
                        .expect("retained instance")
                        .owner_id,
                    profile_id
                );
            }
        }
    }
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn upgrader_opt_in_auto_sell_is_grouped_credited_idempotent_and_default_off() {
    let chance_bps = 4_750;
    let seed = find_upgrade_seed(1, chance_bps, true);
    let (app, state) = test_app_full(seed).await;
    let profile_id = create_profile(&app, "Upgrader Auto Seller", "standard").await;
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    {
        let mut world = state.world.lock().await;
        set_reference(&mut world, STICKER, 10_000);
        set_reference(&mut world, UPGRADER_TARGET, 20_000);
        reset_buyback_locked(&mut world, &[UPGRADER_TARGET.to_string()]);
        world.vault.house.treasury.reserve_cents =
            world.vault.house.treasury.reserve_cents.max(100_000_000);
        mint_stack(&mut world, &profile_id, STICKER, 3, 5_000, "market", None);
    }
    let execute_uri = "/api/games/upgrader/execute";
    let body = json!({
        "stacks": [{ "sku": STICKER, "qty": 1 }],
        "target_sku": UPGRADER_TARGET
    });
    let body_text = body.to_string();

    let pref = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "upg-auto-pref-set"),
        ],
        Some(json!({ "auto_sell_threshold_cents": 25_000 })),
    )
    .await;
    assert_eq!(pref.status, StatusCode::OK, "{:?}", pref.json);
    assert_eq!(pref.json["auto_sell_threshold_cents"], json!(25_000));

    let balance_before = wallet_balance(&state, &profile_id).await;
    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "upg-auto-sell-1"),
    ];
    let first = request_raw(&app, Method::POST, execute_uri, &headers, Some(&body_text)).await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json());
    let result = first.json();
    assert_eq!(result["won"], json!(true));
    let auto_sell = &result["auto_sell"];
    assert_eq!(auto_sell["threshold_cents"], json!(25_000));
    assert_eq!(auto_sell["skipped_groups"], json!([]));
    let sold_groups = auto_sell["sold_groups"]
        .as_array()
        .expect("sold groups array");
    assert_eq!(sold_groups.len(), 1);
    assert_eq!(sold_groups[0]["sku"], json!(UPGRADER_TARGET));
    assert_eq!(sold_groups[0]["qty"], json!(1));
    assert!(sold_groups[0]["display_name"].is_string());
    let proceeds = sold_groups[0]["proceeds_cents"]
        .as_i64()
        .expect("sold proceeds");
    assert!(proceeds > 0);
    assert_eq!(auto_sell["total_proceeds_cents"], json!(proceeds));
    assert_eq!(
        auto_sell["wallet_vault_after_cents"],
        json!(balance_before + proceeds)
    );
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before + proceeds
    );
    let delivered_id = result["delivered"]["item_id"]
        .as_str()
        .expect("delivered id")
        .to_string();
    {
        let world = state.world.lock().await;
        assert!(
            world
                .inventory
                .stacks
                .get(&delivered_id)
                .is_none_or(|stack| stack.owner_id != profile_id),
            "auto-sold upgrader target leaves the profile"
        );
        assert_eq!(world.games.next_serial, 2);
    }

    let replay = request_raw(&app, Method::POST, execute_uri, &headers, Some(&body_text)).await;
    assert_eq!(replay.status, StatusCode::OK, "{:?}", replay.json());
    assert_eq!(replay.bytes, first.bytes, "replay is byte-identical");
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before + proceeds
    );

    // Clearing preference turns auto-sell off: next win retains the target.
    let clear = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "upg-auto-pref-clear"),
        ],
        Some(json!({ "auto_sell_threshold_cents": null })),
    )
    .await;
    assert_eq!(clear.status, StatusCode::OK, "{:?}", clear.json);
    let second_seed = find_upgrade_seed(2, chance_bps, true);
    {
        let mut world = state.world.lock().await;
        world.seed = second_seed;
    }
    let balance_before_off = wallet_balance(&state, &profile_id).await;
    let off = request_raw(
        &app,
        Method::POST,
        execute_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "upg-auto-sell-off"),
        ],
        Some(&body_text),
    )
    .await;
    assert_eq!(off.status, StatusCode::OK, "{:?}", off.json());
    let off_result = off.json();
    assert_eq!(off_result["won"], json!(true));
    assert!(off_result.get("auto_sell").is_none() || off_result["auto_sell"].is_null());
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before_off
    );
    let off_delivered_id = off_result["delivered"]["item_id"]
        .as_str()
        .expect("delivered id")
        .to_string();
    {
        let world = state.world.lock().await;
        assert_eq!(
            world
                .inventory
                .stacks
                .get(&off_delivered_id)
                .expect("retained delivered stack")
                .owner_id,
            profile_id
        );
    }

    // Loss with preference enabled returns no auto_sell summary and no credit.
    let pref_again = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "upg-auto-pref-again"),
        ],
        Some(json!({ "auto_sell_threshold_cents": 25_000 })),
    )
    .await;
    assert_eq!(pref_again.status, StatusCode::OK, "{:?}", pref_again.json);
    let loss_seed = find_upgrade_seed(3, chance_bps, false);
    {
        let mut world = state.world.lock().await;
        world.seed = loss_seed;
    }
    let balance_before_loss = wallet_balance(&state, &profile_id).await;
    let loss = request_raw(
        &app,
        Method::POST,
        execute_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "upg-auto-sell-loss"),
        ],
        Some(&body_text),
    )
    .await;
    assert_eq!(loss.status, StatusCode::OK, "{:?}", loss.json());
    let loss_result = loss.json();
    assert_eq!(loss_result["won"], json!(false));
    assert!(loss_result["delivered"].is_null());
    assert!(loss_result.get("auto_sell").is_none() || loss_result["auto_sell"].is_null());
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before_loss
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn battle_opt_in_auto_sell_is_grouped_credited_idempotent_and_default_off() {
    let (app, state) = test_app_full(5121).await;
    let profile_id = create_profile(&app, "Battle Auto Seller", "standard").await;
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    seed_battle_bots(&state).await;
    {
        let mut world = state.world.lock().await;
        reset_case_buyback_locked(&mut world, BATTLE_CASE);
    }
    let request = BattleRequest {
        case_ids: vec![BATTLE_CASE.to_string()],
        opponents: 1,
        mode: BattleMode::Highest,
    };
    let body = json!({ "case_ids": [BATTLE_CASE], "opponents": 1 });
    let body_text = body.to_string();
    let execute_uri = "/api/games/battles";

    // Find a player-win seed first (default-off probe), then enable opt-in.
    let win_seed = find_battle_seed(&state, &profile_id, &request, true).await;
    {
        let mut world = state.world.lock().await;
        world.seed = win_seed;
    }
    let pref = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-auto-pref-set"),
        ],
        Some(json!({ "auto_sell_threshold_cents": 1_000_000_000_i64 })),
    )
    .await;
    assert_eq!(pref.status, StatusCode::OK, "{:?}", pref.json);
    assert_eq!(
        pref.json["auto_sell_threshold_cents"],
        json!(1_000_000_000_i64)
    );

    let balance_before = wallet_balance(&state, &profile_id).await;
    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "battle-auto-sell-1"),
    ];
    let first = request_raw(&app, Method::POST, execute_uri, &headers, Some(&body_text)).await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json());
    let result = first.json();
    assert_eq!(result["winner_seat"], json!(0));
    let fee = result["entry_fee_cents"].as_i64().expect("entry fee");
    let auto_sell = &result["auto_sell"];
    assert_eq!(auto_sell["threshold_cents"], json!(1_000_000_000_i64));
    assert_eq!(auto_sell["skipped_groups"], json!([]));
    let sold_groups = auto_sell["sold_groups"]
        .as_array()
        .expect("sold groups array");
    assert!(!sold_groups.is_empty());
    let total_outcomes: u64 = result["seats"]
        .as_array()
        .expect("seats")
        .iter()
        .map(|seat| seat["outcomes"].as_array().map_or(0, Vec::len) as u64)
        .sum();
    assert_eq!(
        sold_groups
            .iter()
            .map(|group| group["qty"].as_u64().unwrap_or(0))
            .sum::<u64>(),
        total_outcomes
    );
    for group in sold_groups {
        assert!(group["sku"].is_string());
        assert!(group["display_name"].is_string());
        assert!(group["proceeds_cents"].as_i64().unwrap_or(0) > 0);
    }
    let proceeds = auto_sell["total_proceeds_cents"]
        .as_i64()
        .expect("total proceeds");
    assert_eq!(
        proceeds,
        sold_groups
            .iter()
            .map(|group| group["proceeds_cents"].as_i64().unwrap_or(0))
            .sum::<i64>()
    );
    assert_eq!(
        auto_sell["wallet_vault_after_cents"],
        json!(balance_before - fee + proceeds)
    );
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before - fee + proceeds
    );
    {
        let world = state.world.lock().await;
        for seat in result["seats"].as_array().expect("seats") {
            for entry in seat["outcomes"].as_array().expect("seat outcomes") {
                let outcome = &entry["outcome"];
                let id = outcome["item_id"].as_str().expect("item id");
                if outcome["kind"] == json!("stack") {
                    assert!(
                        world
                            .inventory
                            .stacks
                            .get(id)
                            .is_none_or(|stack| stack.owner_id != profile_id),
                        "auto-sold battle stack leaves profile"
                    );
                } else {
                    assert!(
                        world
                            .inventory
                            .instances
                            .get(id)
                            .is_none_or(|instance| instance.owner_id != profile_id),
                        "auto-sold battle instance leaves profile"
                    );
                }
            }
        }
        assert_eq!(world.games.next_serial, 2);
    }

    let replay = request_raw(&app, Method::POST, execute_uri, &headers, Some(&body_text)).await;
    assert_eq!(replay.status, StatusCode::OK, "{:?}", replay.json());
    assert_eq!(replay.bytes, first.bytes, "replay is byte-identical");
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before - fee + proceeds
    );

    // Default-off: clear preference, find a player-win seed and retain items.
    let clear = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-auto-pref-clear"),
        ],
        Some(json!({ "auto_sell_threshold_cents": null })),
    )
    .await;
    assert_eq!(clear.status, StatusCode::OK, "{:?}", clear.json);
    let off_seed = find_battle_seed(&state, &profile_id, &request, true).await;
    {
        let mut world = state.world.lock().await;
        world.seed = off_seed;
    }
    let balance_before_off = wallet_balance(&state, &profile_id).await;
    let off = request_raw(
        &app,
        Method::POST,
        execute_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-auto-sell-off"),
        ],
        Some(&body_text),
    )
    .await;
    assert_eq!(off.status, StatusCode::OK, "{:?}", off.json());
    let off_result = off.json();
    assert_eq!(off_result["winner_seat"], json!(0));
    assert!(off_result.get("auto_sell").is_none() || off_result["auto_sell"].is_null());
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before_off - off_result["entry_fee_cents"].as_i64().expect("fee")
    );
    {
        let world = state.world.lock().await;
        for seat in off_result["seats"].as_array().expect("seats") {
            for entry in seat["outcomes"].as_array().expect("seat outcomes") {
                let outcome = &entry["outcome"];
                let id = outcome["item_id"].as_str().expect("item id");
                if outcome["kind"] == json!("stack") {
                    assert_eq!(
                        world
                            .inventory
                            .stacks
                            .get(id)
                            .expect("retained stack")
                            .owner_id,
                        profile_id
                    );
                } else {
                    assert_eq!(
                        world
                            .inventory
                            .instances
                            .get(id)
                            .expect("retained instance")
                            .owner_id,
                        profile_id
                    );
                }
            }
        }
    }

    // Loss with preference set returns no auto_sell and only charges entry.
    let pref_again = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-auto-pref-again"),
        ],
        Some(json!({ "auto_sell_threshold_cents": 1_000_000_000_i64 })),
    )
    .await;
    assert_eq!(pref_again.status, StatusCode::OK, "{:?}", pref_again.json);
    let loss_seed = find_battle_seed(&state, &profile_id, &request, false).await;
    {
        let mut world = state.world.lock().await;
        world.seed = loss_seed;
    }
    let balance_before_loss = wallet_balance(&state, &profile_id).await;
    let loss = request_raw(
        &app,
        Method::POST,
        execute_uri,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-auto-sell-loss"),
        ],
        Some(&body_text),
    )
    .await;
    assert_eq!(loss.status, StatusCode::OK, "{:?}", loss.json());
    let loss_result = loss.json();
    assert_ne!(loss_result["winner_seat"], json!(0));
    assert_eq!(loss_result["player_outcome_value_cents"], json!(0));
    assert!(loss_result.get("auto_sell").is_none() || loss_result["auto_sell"].is_null());
    assert_eq!(
        wallet_balance(&state, &profile_id).await,
        balance_before_loss - loss_result["entry_fee_cents"].as_i64().expect("fee")
    );
}

#[test]
fn result_batch_docs_route_parity() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let docs = fs::read_to_string(root.join("docs/API.md")).expect("read docs/API.md");
    for row in [
        "| `POST` | `/api/games/result-actions/sell-to-vault/preview` |",
        "| `POST` | `/api/games/result-actions/sell-to-vault` |",
    ] {
        assert!(docs.contains(row), "docs/API.md route index missing {row}");
    }
    for code in [
        "invalid_game_request",
        "invalid_game_preferences",
        "games_unavailable",
        "game_result_action_failed",
    ] {
        assert!(
            docs.contains(&format!("`{code}`")),
            "docs/API.md error index missing {code}"
        );
    }
}
