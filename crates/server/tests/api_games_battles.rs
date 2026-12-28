//! Phase-B Case Battle HTTP tests: read-only quote, idempotent execute,
//! revalidation, weekly budget exhaustion, route validation, error mapping
//! and docs route parity.
#![allow(clippy::doc_markdown, clippy::similar_names, clippy::too_many_lines)]

mod common;

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::response::IntoResponse;
use common::{
    create_profile, send_json, session_cookie, test_app, test_app_full, test_config_full,
    test_config_with_dir,
};
use domain::enums::Wallet;
use engine::WorldError;
use engine::games::BattleRequest;
use engine::progression::time::{DAY_MS, week_index};
use engine::sim::bots::BotFirm;
use engine::world::World;
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::error::ApiError;
use server::state::AppState;
use tower::ServiceExt;

const CHEAP_CASE: &str = "gcase_0072";
const STANDARD_CASE: &str = "gcase_0015";
const TEST_BOT_FUNDS_CENTS: i64 = 100_000_000;
const QUOTE_URI: &str = "/api/games/battles/quote";
const EXECUTE_URI: &str = "/api/games/battles";

struct RawResponse {
    status: StatusCode,
    headers: HeaderMap,
    bytes: Vec<u8>,
}

impl RawResponse {
    fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or(Value::Null)
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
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
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body collects")
        .to_bytes()
        .to_vec();
    RawResponse {
        status,
        headers,
        bytes,
    }
}

async fn post_json_raw(
    app: &Router,
    uri: &str,
    headers: &[(&str, &str)],
    body: &Value,
) -> RawResponse {
    let text = body.to_string();
    request_raw(app, Method::POST, uri, headers, Some(&text)).await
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

fn temp_full_data_with_population_disabled() -> tempfile::TempDir {
    let full = common::full_data_dir();
    let dir = tempfile::tempdir().expect("tempdir");
    for name in ["catalog.json", "pricebook.json", "games.json", "images"] {
        let source = full.join(name);
        if source.exists() {
            std::os::unix::fs::symlink(&source, dir.path().join(name))
                .unwrap_or_else(|err| panic!("symlink {name}: {err}"));
        }
    }
    let content_source = full.join("content");
    let content_target = dir.path().join("content");
    fs::create_dir(&content_target).expect("create content dir");
    for entry in fs::read_dir(&content_source).expect("read content dir") {
        let entry = entry.expect("content entry");
        let name = entry.file_name();
        if name == "config.json" {
            continue;
        }
        std::os::unix::fs::symlink(entry.path(), content_target.join(&name))
            .unwrap_or_else(|err| panic!("symlink content {}: {err}", name.to_string_lossy()));
    }
    let mut config: Value = serde_json::from_str(
        &fs::read_to_string(content_source.join("config.json")).expect("read config"),
    )
    .expect("parse config");
    config["simulation"]["population"]["enabled"] = json!(false);
    fs::write(
        content_target.join("config.json"),
        serde_json::to_vec_pretty(&config).expect("serialize config"),
    )
    .expect("write config");
    dir
}

async fn world_snapshot(state: &AppState) -> Value {
    let world = state.world.lock().await;
    serde_json::to_value(&*world).expect("world snapshot")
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

/// Explicit full-data bot seeding helper: initializes the deterministic bot
/// ecosystem at game time `now_ms` and guarantees every active non-analyst
/// firm has Vault funds and weekly budget sufficient for test battles.
async fn seed_test_bots(state: &AppState, now_ms: i64) {
    state
        .commit_mutation(|world| {
            world.ensure_bots_initialized(now_ms);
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
                    bot.weekly_budget_cents = bot.weekly_budget_cents.max(TEST_BOT_FUNDS_CENTS);
                    bot.weekly_budget_overridden = true;
                    bot.weekly_spent_cents = 0;
                    bot.week_index = week;
                    bot.status = "active".to_string();
                }
                if !world.venue_account_exists(&actor_id, Wallet::Vault) {
                    engine::economy::open_venue_account(world, &actor_id)?;
                }
                let current = world.venue_balance(&actor_id, Wallet::Vault);
                if current < TEST_BOT_FUNDS_CENTS {
                    engine::economy::fund_external_contribution(
                        world,
                        &actor_id,
                        Wallet::Vault,
                        TEST_BOT_FUNDS_CENTS - current,
                        engine::economy::ExternalFundingKind::EntrantCapital,
                        Some("test_bot_funding".to_string()),
                        "test bot funding",
                        now_ms,
                    )?;
                }
            }
            Ok(())
        })
        .await
        .expect("seed test bots");
    let world = state.world.lock().await;
    assert!(world.bots.initialized);
    assert!(
        world
            .bots
            .bots
            .values()
            .any(|bot| bot.is_active() && !bot.is_analyst),
        "seeded bot ecosystem must include active non-analyst firms"
    );
}

async fn install_single_budget_bot(
    state: &AppState,
    vault_cents: i64,
    weekly_budget_cents: i64,
) -> (String, String) {
    let ((firm_id, actor_id), _, _) = state
        .commit_mutation(|world| {
            let firm_id = "firm_battle_budget".to_string();
            let actor_id = "bot_battle_budget".to_string();
            let week = week_index(world.world_time_ms);
            let now = world.world_time_ms;
            world.bots.initialized = true;
            world.bots.bots.clear();
            world.bots.bots.insert(
                firm_id.clone(),
                BotFirm {
                    id: firm_id.clone(),
                    actor_id: actor_id.clone(),
                    name: "Budget Bot".to_string(),
                    archetype: "flipper".to_string(),
                    initials: "BB".to_string(),
                    avatar_color: "#123456".to_string(),
                    status: "active".to_string(),
                    weekly_budget_cents,
                    weekly_budget_overridden: true,
                    weekly_spent_cents: 0,
                    week_index: week,
                    is_analyst: false,
                    ..BotFirm::default()
                },
            );
            if !world.venue_account_exists(&actor_id, Wallet::Vault) {
                engine::economy::open_venue_account(world, &actor_id)?;
            }
            engine::economy::fund_external_contribution(
                world,
                &actor_id,
                Wallet::Vault,
                vault_cents,
                engine::economy::ExternalFundingKind::EntrantCapital,
                Some("test_budget_bot_funding".to_string()),
                "test budget bot funding",
                now,
            )?;
            Ok((firm_id, actor_id))
        })
        .await
        .expect("install single budget bot");
    (firm_id, actor_id)
}

async fn case_price(state: &AppState, case_id: &str) -> i64 {
    let world = state.world.lock().await;
    world
        .games_catalog
        .case(case_id)
        .unwrap_or_else(|| panic!("case {case_id} exists"))
        .price_cents
}

/// Returns `(available_seasonal_case, off_season_case, current_event_case)`.
async fn seasonal_case_ids(state: &AppState) -> (String, String, String) {
    let world = state.world.lock().await;
    let season = world
        .games_catalog
        .current_season(world.world_time_ms)
        .expect("current season");
    let mut aligned = None;
    let mut off_season = None;
    let mut event = None;
    for case in world.games_catalog.cases() {
        let Some(season_id) = case.season_id.as_deref() else {
            continue;
        };
        if season_id == season.id {
            if case.event_tag.is_some() {
                event = Some(case.id.clone());
            } else if aligned.is_none()
                && world
                    .games_catalog
                    .case_availability(&world, case)
                    .available
            {
                aligned = Some(case.id.clone());
            }
        } else if off_season.is_none() {
            off_season = Some(case.id.clone());
        }
    }
    (
        aligned.expect("available seasonal case"),
        off_season.expect("off-season case"),
        event.expect("event-gated seasonal case"),
    )
}

async fn clear_world_events(state: &AppState) {
    state
        .commit_mutation(|world| {
            let now = world.world_time_ms;
            world.world_events.active_booms.clear();
            for event in &mut world.world_events.events {
                if event.end_at_ms > now {
                    event.end_at_ms = now;
                }
            }
            world.world_events.boom_history.clear();
            Ok(())
        })
        .await
        .expect("clear world events");
}

fn owned_item_count(world: &World, owner_id: &str) -> usize {
    world.owned_stacks(owner_id).len() + world.owned_instances(owner_id).len()
}

#[allow(clippy::type_complexity)]
async fn battle_tracking(
    state: &AppState,
    profile_id: &str,
    bot_actor_id: &str,
    bot_firm_id: &str,
) -> (u64, usize, i64, i64, i64, usize, usize) {
    let world = state.world.lock().await;
    (
        world.games.next_serial,
        world
            .games
            .profile(profile_id)
            .map_or(0, |profile| profile.history.len()),
        world.venue_balance(profile_id, Wallet::Vault),
        world.venue_balance(bot_actor_id, Wallet::Vault),
        world
            .bots
            .bots
            .get(bot_firm_id)
            .map_or(0, |firm| firm.weekly_spent_cents),
        owned_item_count(&world, profile_id),
        owned_item_count(&world, bot_actor_id),
    )
}

fn contains_key_recursive(value: &Value, predicate: &impl Fn(&str) -> bool) -> bool {
    match value {
        Value::Object(map) => map
            .iter()
            .any(|(key, child)| predicate(key) || contains_key_recursive(child, predicate)),
        Value::Array(items) => items
            .iter()
            .any(|child| contains_key_recursive(child, predicate)),
        _ => false,
    }
}

fn assert_no_favorite_fields(value: &Value, context: &str) {
    let found = contains_key_recursive(value, &|key| {
        key.contains("favorite") || key == "preferences" || key == "instant_resolve"
    });
    assert!(
        !found,
        "{context} must not embed favorite/preference fields: {value}"
    );
}

#[tokio::test]
async fn fresh_full_world_battle_quote_reports_insufficient_bots_until_bots_initialized() {
    let data_dir = temp_full_data_with_population_disabled();
    let state = bootstrap_with_store(
        test_config_with_dir(5101, data_dir.path().to_path_buf()),
        Arc::new(MemoryWorldStore::new()),
    )
    .await
    .expect("bootstrap full app");
    common::align_fresh_world_clock(&state).await;
    let app = build_router(state.clone());
    let boot = send_json(&app, Method::GET, "/api/bootstrap", &[], None).await;
    assert_eq!(boot.status, StatusCode::OK, "{:?}", boot.json);
    assert_eq!(boot.json["games"]["available"], json!(true));
    assert_eq!(boot.json["games"]["version"], json!("1.0.0"));
    let regime = send_json(&app, Method::GET, "/api/regime", &[], None).await;
    assert_eq!(regime.status, StatusCode::OK, "{:?}", regime.json);
    assert_eq!(regime.json["bots"]["initialized"], json!(false));
    assert_eq!(regime.json["bots"]["active_count"], json!(0));
    {
        let world = state.world.lock().await;
        assert!(!world.bots.initialized);
        assert!(
            world.bots.bots.is_empty(),
            "fresh full world must start with empty bots"
        );
    }

    let profile_id = create_profile(&app, "Fresh Battle", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    let body = json!({ "case_ids": [CHEAP_CASE], "opponents": 1 });
    let snapshot_before = world_snapshot(&state).await;
    let quote = post_json_raw(&app, QUOTE_URI, &[("Cookie", cookie.as_str())], &body).await;
    assert_eq!(quote.status, StatusCode::OK, "{:?}", quote.json());
    assert_eq!(quote.header("etag"), None);
    assert_eq!(quote.header("cache-control"), None);
    let q = quote.json();
    assert_eq!(q["valid"], json!(false));
    assert_eq!(q["can_execute"], json!(false));
    let errors = q["errors"].as_array().expect("errors");
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0]["code"], json!("insufficient_battle_bots"));
    assert_eq!(
        errors[0]["message"],
        json!("insufficient battle bots: requested 1, available 0")
    );
    assert_eq!(errors[0]["field"], json!("opponents"));
    assert_eq!(q["mode"], json!("highest"));
    assert_eq!(q["case_ids"], json!([CHEAP_CASE]));
    assert_eq!(q["entry_fee_cents"], json!(28));
    assert_eq!(q["case_cards"].as_array().map(Vec::len), Some(1));
    assert_eq!(q["case_cards"][0]["id"], json!(CHEAP_CASE));
    assert_eq!(q["eligible_bots"], json!([]));
    assert_eq!(q["selected_bots"], json!([]));
    assert_no_favorite_fields(&q, "battle quote");
    assert_eq!(
        world_snapshot(&state).await,
        snapshot_before,
        "insufficient-bot quote must be read-only"
    );

    let now_ms = state.world.lock().await.world_time_ms;
    seed_test_bots(&state, now_ms).await;

    let quote_after = post_json_raw(&app, QUOTE_URI, &[("Cookie", cookie.as_str())], &body).await;
    assert_eq!(
        quote_after.status,
        StatusCode::OK,
        "{:?}",
        quote_after.json()
    );
    let qa = quote_after.json();
    assert_eq!(qa["valid"], json!(true), "{qa}");
    assert_eq!(qa["can_execute"], json!(true), "{qa}");
    assert_eq!(qa["errors"], json!([]));
    assert!(
        qa["eligible_bots"]
            .as_array()
            .is_some_and(|bots| !bots.is_empty())
    );
    assert_eq!(qa["selected_bots"].as_array().map(Vec::len), Some(1));

    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "fresh-battle-exec"),
    ];
    let executed = post_json_raw(&app, EXECUTE_URI, &headers, &body).await;
    assert_eq!(executed.status, StatusCode::OK, "{:?}", executed.json());
    let result = executed.json();
    assert_eq!(result["record_id"], json!("game_000001"));
    assert_eq!(result["serial"], json!(1));
    assert_eq!(result["mode"], json!("highest"));
    assert_eq!(result["seats"].as_array().map(Vec::len), Some(2));
    assert!(result["winner_seat"].as_u64().is_some_and(|seat| seat < 2));
    let regime_after = send_json(&app, Method::GET, "/api/regime", &[], None).await;
    assert_eq!(regime_after.status, StatusCode::OK);
    assert_eq!(regime_after.json["bots"]["initialized"], json!(true));
    assert!(
        regime_after.json["bots"]["active_count"]
            .as_u64()
            .is_some_and(|count| count > 0)
    );
}

#[tokio::test]
async fn battle_quote_read_only_and_execute_requires_idempotency() {
    let store = Arc::new(MemoryWorldStore::new());
    let seed = 5111;
    let (app, state) = full_app_with_store(seed, Arc::clone(&store)).await;
    let profile_id = create_profile(&app, "Battle Caller", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    let world_time = state.world.lock().await.world_time_ms;
    seed_test_bots(&state, world_time).await;

    let body = json!({ "case_ids": [CHEAP_CASE], "opponents": 1 });
    let body_text = body.to_string();
    let quote_headers = [("Cookie", cookie.as_str())];
    let mut rx = state.events.subscribe();
    let quote_before = world_snapshot(&state).await;
    let (rev_before, world_time_before) = {
        let world = state.world.lock().await;
        (world.revision, world.world_time_ms)
    };

    let quote = request_raw(
        &app,
        Method::POST,
        QUOTE_URI,
        &quote_headers,
        Some(&body_text),
    )
    .await;
    assert_eq!(quote.status, StatusCode::OK, "{:?}", quote.json());
    assert!(rx.try_recv().is_err(), "quote must not broadcast SSE");
    assert_eq!(quote.header("etag"), None, "quote must not be cached");
    assert_eq!(quote.header("cache-control"), None);
    let q = quote.json();
    assert_eq!(q["revision"], json!(rev_before));
    assert_eq!(q["world_time_ms"], json!(world_time_before));
    assert_eq!(q["valid"], json!(true), "{q}");
    assert_eq!(q["errors"], json!([]));
    assert_eq!(q["mode"], json!("highest"));
    assert_eq!(q["case_ids"], json!([CHEAP_CASE]));
    assert_eq!(q["opponents"], json!(1));
    let cards = q["case_cards"].as_array().expect("case cards");
    assert_eq!(cards.len(), 1);
    for key in [
        "id",
        "name",
        "price_cents",
        "rarity",
        "pool_type",
        "available",
        "unavailable_reason",
        "theme",
    ] {
        assert!(
            cards[0].get(key).is_some(),
            "battle case card missing `{key}`: {}",
            cards[0]
        );
    }
    assert_eq!(cards[0]["id"], json!(CHEAP_CASE));
    assert_eq!(cards[0]["available"], json!(true));
    let fee = q["entry_fee_cents"].as_i64().expect("entry fee");
    assert_eq!(fee, cards[0]["price_cents"].as_i64().expect("price"));
    assert!(fee > 0);
    let eligible = q["eligible_bots"].as_array().expect("eligible bots");
    assert!(!eligible.is_empty());
    let actor_ids: Vec<&str> = eligible
        .iter()
        .map(|bot| bot["actor_id"].as_str().expect("bot actor id"))
        .collect();
    let mut sorted_actor_ids = actor_ids.clone();
    sorted_actor_ids.sort_unstable();
    assert_eq!(actor_ids, sorted_actor_ids, "eligible bots sorted by actor");
    for bot in eligible {
        for key in [
            "firm_id",
            "actor_id",
            "name",
            "archetype",
            "initials",
            "avatar_color",
            "vault_balance_cents",
            "weekly_budget_remaining_cents",
        ] {
            assert!(
                bot.get(key).is_some(),
                "battle bot view missing `{key}`: {bot}"
            );
        }
        assert!(
            bot["vault_balance_cents"]
                .as_i64()
                .is_some_and(|value| value >= fee)
        );
        assert!(
            bot["weekly_budget_remaining_cents"]
                .as_i64()
                .is_some_and(|value| value >= fee)
        );
    }
    let selected = q["selected_bots"].as_array().expect("selected bots");
    assert_eq!(selected.len(), 1);
    assert_eq!(q["can_execute"], json!(true));
    assert_no_favorite_fields(&q, "battle quote");
    let selected_firm = selected[0]["firm_id"]
        .as_str()
        .expect("selected firm")
        .to_string();
    let selected_actor = selected[0]["actor_id"]
        .as_str()
        .expect("selected actor")
        .to_string();
    assert_eq!(
        world_snapshot(&state).await,
        quote_before,
        "quote must not mutate world state"
    );

    let missing_key = request_raw(
        &app,
        Method::POST,
        EXECUTE_URI,
        &quote_headers,
        Some(&body_text),
    )
    .await;
    assert_eq!(
        missing_key.status,
        StatusCode::BAD_REQUEST,
        "{:?}",
        missing_key.json()
    );
    assert_eq!(
        missing_key.json()["error"]["code"],
        json!("invalid_request")
    );
    assert!(rx.try_recv().is_err(), "missing key must not broadcast");
    assert_eq!(world_snapshot(&state).await, quote_before);

    let bad_key = request_raw(
        &app,
        Method::POST,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "bad key"),
        ],
        Some(&body_text),
    )
    .await;
    assert_eq!(bad_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_key.json()["error"]["code"], json!("invalid_request"));
    assert_eq!(world_snapshot(&state).await, quote_before);

    let pre_exec = battle_tracking(&state, &profile_id, &selected_actor, &selected_firm).await;
    let exec_headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "battle-exec-1"),
    ];
    let first = request_raw(
        &app,
        Method::POST,
        EXECUTE_URI,
        &exec_headers,
        Some(&body_text),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json());
    assert_eq!(first.header("etag"), None);
    assert_eq!(first.header("cache-control"), None);
    let result = first.json();
    assert_eq!(result["record_id"], json!("game_000001"));
    assert_eq!(result["serial"], json!(1));
    assert_eq!(result["mode"], json!("highest"));
    assert_eq!(result["case_ids"], json!([CHEAP_CASE]));
    assert_eq!(result["case_cards"].as_array().map(Vec::len), Some(1));
    assert_eq!(result["entry_fee_cents"], json!(fee));
    let seats = result["seats"].as_array().expect("seats");
    assert_eq!(seats.len(), 2);
    for (index, seat) in seats.iter().enumerate() {
        assert_eq!(seat["seat_index"], json!(index));
        for key in [
            "actor_id",
            "actor_kind",
            "actor_name",
            "is_winner",
            "entry_fee_cents",
            "outcome_value_cents",
            "outcomes",
        ] {
            assert!(seat.get(key).is_some(), "seat missing `{key}`: {seat}");
        }
        assert_eq!(seat["entry_fee_cents"], json!(fee));
        let outcomes = seat["outcomes"].as_array().expect("seat outcomes");
        assert_eq!(outcomes.len(), 1);
        assert_eq!(outcomes[0]["case_index"], json!(0));
        let outcome = &outcomes[0]["outcome"];
        for key in [
            "kind",
            "item_id",
            "sku",
            "estimated_value_cents",
            "roll_bps",
        ] {
            assert!(
                outcome.get(key).is_some(),
                "battle outcome missing `{key}`: {outcome}"
            );
        }
        for key in ["float_micro", "pattern_tier", "pattern_seed"] {
            if let Some(value) = outcome.get(key) {
                assert!(
                    value.is_i64() || value.is_u64() || value.is_string(),
                    "battle outcome `{key}` has unexpected shape: {outcome}"
                );
            }
        }
    }
    assert_eq!(seats[0]["actor_id"], json!(profile_id));
    assert_eq!(seats[0]["actor_kind"], json!("profile"));
    assert_eq!(seats[1]["actor_id"], json!(selected_actor));
    assert_eq!(seats[1]["actor_kind"], json!("bot"));
    let winner_seat = usize::try_from(result["winner_seat"].as_u64().expect("winner seat"))
        .expect("winner seat fits");
    assert!(winner_seat < 2);
    assert_eq!(
        seats
            .iter()
            .filter(|seat| seat["is_winner"] == json!(true))
            .count(),
        1
    );
    assert_eq!(seats[winner_seat]["is_winner"], json!(true));
    let seat_total: i64 = seats
        .iter()
        .map(|seat| seat["outcome_value_cents"].as_i64().expect("seat value"))
        .sum();
    assert_eq!(result["total_outcome_value_cents"], json!(seat_total));
    if winner_seat == 0 {
        assert_eq!(result["player_outcome_value_cents"], json!(seat_total));
    } else {
        assert_eq!(result["player_outcome_value_cents"], json!(0));
    }
    assert_eq!(
        result["player_net_cents"],
        json!(result["player_outcome_value_cents"].as_i64().unwrap_or(0) - fee)
    );
    assert!(
        result["message"]
            .as_str()
            .is_some_and(|message| !message.is_empty())
    );
    assert!(result["tie_break"].is_null() || result["tie_break"].is_object());
    assert_no_favorite_fields(&result, "battle result");

    let event = rx.try_recv().expect("battle execute revision broadcast");
    assert_eq!(event["type"], json!("revision"));
    assert_eq!(event["revision"], result["revision"]);
    assert_eq!(event["world_time_ms"], result["world_time_ms"]);
    assert_eq!(event["reason"], json!("games_battle_execute"));
    assert!(rx.try_recv().is_err(), "execute broadcasts exactly once");

    let revision_after = state.world.lock().await.revision;
    assert_eq!(result["revision"], json!(revision_after));
    assert!(revision_after > rev_before);
    let post_exec = battle_tracking(&state, &profile_id, &selected_actor, &selected_firm).await;
    assert_eq!(post_exec.0, 2);
    assert_eq!(post_exec.1, 1);
    assert_eq!(post_exec.2, pre_exec.2 - fee);
    assert_eq!(post_exec.3, pre_exec.3 - fee);
    assert_eq!(post_exec.5 - pre_exec.5 + post_exec.6 - pre_exec.6, 2);
    let winner_actor = seats[winner_seat]["actor_id"]
        .as_str()
        .expect("winner actor")
        .to_string();
    {
        let world = state.world.lock().await;
        for seat in seats {
            for outcome in seat["outcomes"].as_array().expect("outcomes") {
                let item_id = outcome["outcome"]["item_id"]
                    .as_str()
                    .expect("outcome item id");
                let owner = if let Some(stack) = world.inventory.stacks.get(item_id) {
                    stack.owner_id.clone()
                } else if let Some(instance) = world.inventory.instances.get(item_id) {
                    instance.owner_id.clone()
                } else {
                    panic!("minted outcome item `{item_id}` missing from inventory");
                };
                assert_eq!(owner, winner_actor);
            }
        }
        let entry = world
            .idempotency
            .entries
            .values()
            .find(|entry| {
                entry.profile_id == profile_id
                    && entry.scope == "games.battles.execute"
                    && entry.status == 200
            })
            .expect("battle idempotency cache entry");
        let parsed: BattleRequest =
            serde_json::from_value(json!({ "case_ids": [CHEAP_CASE], "opponents": 1 }))
                .expect("battle request parses");
        assert_eq!(
            entry.request_hash,
            server::idempotency::request_hash(&parsed).expect("request hash")
        );
    }

    let after_first = world_snapshot(&state).await;
    let replay = request_raw(
        &app,
        Method::POST,
        EXECUTE_URI,
        &exec_headers,
        Some(&body_text),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK, "{:?}", replay.json());
    assert_eq!(replay.bytes, first.bytes, "same key replay is identical");
    assert!(rx.try_recv().is_err(), "replay must not broadcast");
    assert_eq!(world_snapshot(&state).await, after_first);

    let reordered = r#"{"opponents":1,"case_ids":["gcase_0072"],"mode":"highest"}"#;
    let replay_reordered = request_raw(
        &app,
        Method::POST,
        EXECUTE_URI,
        &exec_headers,
        Some(reordered),
    )
    .await;
    assert_eq!(
        replay_reordered.status,
        StatusCode::OK,
        "{:?}",
        replay_reordered.json()
    );
    assert_eq!(
        replay_reordered.bytes, first.bytes,
        "canonical decoded request replay is identical"
    );
    assert_eq!(world_snapshot(&state).await, after_first);

    for (label, different) in [
        (
            "mode",
            json!({ "case_ids": [CHEAP_CASE], "opponents": 1, "mode": "underdog" }),
        ),
        (
            "case_ids",
            json!({ "case_ids": [STANDARD_CASE], "opponents": 1 }),
        ),
        (
            "opponents",
            json!({ "case_ids": [CHEAP_CASE], "opponents": 2 }),
        ),
    ] {
        let reused = post_json_raw(&app, EXECUTE_URI, &exec_headers, &different).await;
        assert_eq!(
            reused.status,
            StatusCode::CONFLICT,
            "{label}: {:?}",
            reused.json()
        );
        assert_eq!(
            reused.json()["error"]["code"],
            json!("idempotency_key_reused"),
            "{label}"
        );
        assert!(rx.try_recv().is_err(), "{label}: key reuse no broadcast");
        assert_eq!(
            world_snapshot(&state).await,
            after_first,
            "{label}: key reuse must not mutate"
        );
    }

    let pre_restart = battle_tracking(&state, &profile_id, &selected_actor, &selected_firm).await;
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
        ("X-Idempotency-Key", "battle-exec-1"),
    ];
    assert_eq!(
        battle_tracking(
            &restarted_state,
            &profile_id,
            &selected_actor,
            &selected_firm
        )
        .await,
        pre_restart,
        "restart preserves executed battle state"
    );
    let replay_restart = request_raw(
        &restarted_app,
        Method::POST,
        EXECUTE_URI,
        &restarted_headers,
        Some(&body_text),
    )
    .await;
    assert_eq!(
        replay_restart.status,
        StatusCode::OK,
        "{:?}",
        replay_restart.json()
    );
    assert_eq!(
        replay_restart.bytes, first.bytes,
        "restart replay returns original body/revision"
    );
    assert_eq!(
        battle_tracking(
            &restarted_state,
            &profile_id,
            &selected_actor,
            &selected_firm
        )
        .await,
        pre_restart,
        "restart replay must not double debit or mint"
    );
}

#[tokio::test]
async fn battle_quote_to_execute_revalidates_atomically() {
    let (app, state) = test_app_full(5121).await;
    let profile_id = create_profile(&app, "Revalidate Battle", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    let world_time = state.world.lock().await.world_time_ms;
    seed_test_bots(&state, world_time).await;
    let fee = case_price(&state, CHEAP_CASE).await;
    let body = json!({ "case_ids": [CHEAP_CASE], "opponents": 1 });
    let quote_headers = [("Cookie", cookie.as_str())];

    let quote = post_json_raw(&app, QUOTE_URI, &quote_headers, &body).await;
    assert_eq!(quote.status, StatusCode::OK, "{:?}", quote.json());
    assert_eq!(quote.json()["valid"], json!(true), "{:?}", quote.json());
    assert_eq!(quote.json()["can_execute"], json!(true));
    assert_eq!(quote.json()["entry_fee_cents"], json!(fee));

    // Player Vault funds mutated after the quote: execute rejects atomically.
    set_vault_balance(&state, &profile_id, fee - 1).await;
    let before_funds = world_snapshot(&state).await;
    let serial_before_funds = state.world.lock().await.games.next_serial;
    let funds_fail = post_json_raw(
        &app,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-reval-funds"),
        ],
        &body,
    )
    .await;
    assert_eq!(
        funds_fail.status,
        StatusCode::BAD_REQUEST,
        "{:?}",
        funds_fail.json()
    );
    let error = funds_fail.json();
    assert_eq!(error["error"]["code"], json!("insufficient_funds"));
    assert_eq!(error["error"]["required_cents"], json!(fee));
    assert_eq!(error["error"]["available_cents"], json!(fee - 1));
    assert_eq!(world_snapshot(&state).await, before_funds);
    assert_eq!(
        state.world.lock().await.games.next_serial,
        serial_before_funds
    );

    // Bots mutated after the quote: execute re-selects and rejects atomically.
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let bots_snapshot = state.world.lock().await.bots.bots.clone();
    state
        .commit_mutation(|world| {
            world.bots.bots.clear();
            Ok(())
        })
        .await
        .expect("clear bots");
    let before_bots = world_snapshot(&state).await;
    let serial_before_bots = state.world.lock().await.games.next_serial;
    let bots_fail = post_json_raw(
        &app,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-reval-bots"),
        ],
        &body,
    )
    .await;
    assert_eq!(
        bots_fail.status,
        StatusCode::CONFLICT,
        "{:?}",
        bots_fail.json()
    );
    let error = bots_fail.json();
    assert_eq!(error["error"]["code"], json!("insufficient_battle_bots"));
    assert_eq!(error["error"]["requested"], json!(1));
    assert_eq!(error["error"]["available"], json!(0));
    assert_eq!(world_snapshot(&state).await, before_bots);
    assert_eq!(
        state.world.lock().await.games.next_serial,
        serial_before_bots
    );

    state
        .commit_mutation(|world| {
            world.bots.bots = bots_snapshot;
            Ok(())
        })
        .await
        .expect("restore bots");

    // Seasonal quote in-season, execute after crossing the season boundary.
    let (aligned_case, _off_season_case, _event_case) = seasonal_case_ids(&state).await;
    let season_body = json!({ "case_ids": [aligned_case], "opponents": 1 });
    let season_quote = post_json_raw(&app, QUOTE_URI, &quote_headers, &season_body).await;
    assert_eq!(
        season_quote.status,
        StatusCode::OK,
        "{:?}",
        season_quote.json()
    );
    assert_eq!(
        season_quote.json()["valid"],
        json!(true),
        "{:?}",
        season_quote.json()
    );
    assert_eq!(season_quote.json()["can_execute"], json!(true));
    state
        .commit_mutation(|world| {
            world.world_time_ms = world.world_time_ms.saturating_add(30 * DAY_MS);
            Ok(())
        })
        .await
        .expect("advance to next season");
    let before_season = world_snapshot(&state).await;
    let serial_before_season = state.world.lock().await.games.next_serial;
    let season_fail = post_json_raw(
        &app,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-reval-season"),
        ],
        &season_body,
    )
    .await;
    assert_eq!(
        season_fail.status,
        StatusCode::CONFLICT,
        "{:?}",
        season_fail.json()
    );
    assert_eq!(
        season_fail.json()["error"]["code"],
        json!("game_case_unavailable_season")
    );
    assert_eq!(world_snapshot(&state).await, before_season);
    assert_eq!(
        state.world.lock().await.games.next_serial,
        serial_before_season
    );
}

#[tokio::test]
async fn battle_repeated_executions_consume_weekly_budget_then_reject_atomically() {
    let (app, state) = test_app_full(5131).await;
    let profile_id = create_profile(&app, "Budget Battle", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    let world_time = state.world.lock().await.world_time_ms;
    seed_test_bots(&state, world_time).await;
    let fee = case_price(&state, CHEAP_CASE).await;
    let start_vault = 10_000_000_i64;
    set_vault_balance(&state, &profile_id, start_vault).await;
    let bot_vault = 5_000_000_i64;
    let (firm_id, actor_id) = install_single_budget_bot(&state, bot_vault, fee * 2).await;

    let body = json!({ "case_ids": [CHEAP_CASE], "opponents": 1 });
    let quote_headers = [("Cookie", cookie.as_str())];
    let quote = post_json_raw(&app, QUOTE_URI, &quote_headers, &body).await;
    assert_eq!(quote.status, StatusCode::OK, "{:?}", quote.json());
    let q = quote.json();
    assert_eq!(q["valid"], json!(true), "{q}");
    assert_eq!(q["selected_bots"].as_array().map(Vec::len), Some(1));
    assert_eq!(q["selected_bots"][0]["firm_id"], json!(firm_id));
    assert_eq!(q["selected_bots"][0]["actor_id"], json!(actor_id));
    assert_eq!(
        q["selected_bots"][0]["weekly_budget_remaining_cents"],
        json!(fee * 2)
    );

    for attempt in 1..=2_i64 {
        let key = format!("battle-budget-{attempt}");
        let headers = [
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", key.as_str()),
        ];
        let response = post_json_raw(&app, EXECUTE_URI, &headers, &body).await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "attempt {attempt}: {:?}",
            response.json()
        );
        let result = response.json();
        assert_eq!(result["record_id"], json!(format!("game_{attempt:06}")));
        assert_eq!(result["entry_fee_cents"], json!(fee));
        let tracking = battle_tracking(&state, &profile_id, &actor_id, &firm_id).await;
        assert_eq!(tracking.0, u64::try_from(attempt + 1).expect("serial fits"));
        assert_eq!(tracking.1, usize::try_from(attempt).expect("history fits"));
        assert_eq!(tracking.2, start_vault - fee * attempt);
        assert_eq!(tracking.3, bot_vault - fee * attempt);
        assert_eq!(tracking.4, fee * attempt);
    }

    let before_quote = world_snapshot(&state).await;
    let quote_exhausted = post_json_raw(&app, QUOTE_URI, &quote_headers, &body).await;
    assert_eq!(
        quote_exhausted.status,
        StatusCode::OK,
        "{:?}",
        quote_exhausted.json()
    );
    let qe = quote_exhausted.json();
    assert_eq!(qe["valid"], json!(false));
    assert_eq!(qe["can_execute"], json!(false));
    assert_eq!(qe["errors"].as_array().map(Vec::len), Some(1), "{qe}");
    assert_eq!(qe["errors"][0]["code"], json!("insufficient_battle_bots"));
    assert_eq!(qe["eligible_bots"], json!([]));
    assert_eq!(qe["selected_bots"], json!([]));
    assert_eq!(qe["entry_fee_cents"], json!(fee));
    assert_eq!(world_snapshot(&state).await, before_quote);

    let before_fail = world_snapshot(&state).await;
    let tracking_before = battle_tracking(&state, &profile_id, &actor_id, &firm_id).await;
    let failed = post_json_raw(
        &app,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-budget-3"),
        ],
        &body,
    )
    .await;
    assert_eq!(failed.status, StatusCode::CONFLICT, "{:?}", failed.json());
    let error = failed.json();
    assert_eq!(error["error"]["code"], json!("insufficient_battle_bots"));
    assert_eq!(error["error"]["requested"], json!(1));
    assert_eq!(error["error"]["available"], json!(0));
    assert_eq!(world_snapshot(&state).await, before_fail);
    assert_eq!(
        battle_tracking(&state, &profile_id, &actor_id, &firm_id).await,
        tracking_before,
        "budget rejection must not debit wallets, mint items or bump serial/history"
    );
}

#[tokio::test]
async fn battle_route_validation_and_mode_errors() {
    let (app, state) = test_app_full(5141).await;
    let profile_id = create_profile(&app, "Battle Validation", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    let world_time = state.world.lock().await.world_time_ms;
    seed_test_bots(&state, world_time).await;
    let (_aligned_case, off_season_case, event_case) = seasonal_case_ids(&state).await;
    let snapshot = world_snapshot(&state).await;
    let quote_headers = [("Cookie", cookie.as_str())];

    for (label, body, expected_code, expected_field) in [
        (
            "zero cases",
            json!({ "case_ids": [], "opponents": 1 }),
            "invalid_game_request",
            "case_ids",
        ),
        (
            "six cases",
            json!({
                "case_ids": [CHEAP_CASE, CHEAP_CASE, CHEAP_CASE, CHEAP_CASE, CHEAP_CASE, CHEAP_CASE],
                "opponents": 1
            }),
            "invalid_game_request",
            "case_ids",
        ),
        (
            "zero opponents",
            json!({ "case_ids": [CHEAP_CASE], "opponents": 0 }),
            "invalid_game_request",
            "opponents",
        ),
        (
            "four opponents",
            json!({ "case_ids": [CHEAP_CASE], "opponents": 4 }),
            "invalid_game_request",
            "opponents",
        ),
        (
            "unknown case",
            json!({ "case_ids": ["gcase_9999"], "opponents": 1 }),
            "game_case_not_found",
            "case_ids",
        ),
        (
            "off season",
            json!({ "case_ids": [off_season_case], "opponents": 1 }),
            "game_case_unavailable_season",
            "case_ids",
        ),
    ] {
        let response = post_json_raw(&app, QUOTE_URI, &quote_headers, &body).await;
        assert_eq!(
            response.status,
            StatusCode::OK,
            "{label}: {:?}",
            response.json()
        );
        let json = response.json();
        assert_eq!(json["valid"], json!(false), "{label}: {json}");
        assert_eq!(json["can_execute"], json!(false), "{label}: {json}");
        let errors = json["errors"].as_array().expect("quote errors");
        assert!(!errors.is_empty(), "{label}");
        assert_eq!(
            errors[0]["code"],
            json!(expected_code),
            "{label}: {errors:?}"
        );
        assert_eq!(errors[0]["field"], json!(expected_field), "{label}");
        if expected_code == "game_case_unavailable_season" {
            let card = &json["case_cards"][0];
            assert_eq!(card["id"], json!(off_season_case));
            assert_eq!(card["available"], json!(false));
            assert_eq!(card["unavailable_reason"], json!("season"));
        }
        assert_no_favorite_fields(&json, label);
    }

    for body in [
        json!({ "case_ids": [CHEAP_CASE], "opponents": 1, "mode": "cheapest" }),
        json!({ "case_ids": [CHEAP_CASE], "opponents": 1, "bogus": true }),
    ] {
        let rejected = post_json_raw(&app, QUOTE_URI, &quote_headers, &body).await;
        assert_eq!(
            rejected.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{:?}",
            rejected.json()
        );
        assert_eq!(rejected.json()["error"]["code"], json!("invalid_request"));
    }
    let malformed_quote =
        request_raw(&app, Method::POST, QUOTE_URI, &quote_headers, Some("{")).await;
    assert_eq!(malformed_quote.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        malformed_quote.json()["error"]["code"],
        json!("invalid_request")
    );
    let anonymous_quote = post_json_raw(
        &app,
        QUOTE_URI,
        &[],
        &json!({ "case_ids": [CHEAP_CASE], "opponents": 1 }),
    )
    .await;
    assert_eq!(anonymous_quote.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        anonymous_quote.json()["error"]["code"],
        json!("unauthorized")
    );
    assert_eq!(
        world_snapshot(&state).await,
        snapshot,
        "quote validation failures must not mutate"
    );

    for (index, (label, body, expected_status, expected_code)) in [
        (
            "zero cases",
            json!({ "case_ids": [], "opponents": 1 }),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            "six cases",
            json!({
                "case_ids": [CHEAP_CASE, CHEAP_CASE, CHEAP_CASE, CHEAP_CASE, CHEAP_CASE, CHEAP_CASE],
                "opponents": 1
            }),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            "zero opponents",
            json!({ "case_ids": [CHEAP_CASE], "opponents": 0 }),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            "four opponents",
            json!({ "case_ids": [CHEAP_CASE], "opponents": 4 }),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            "unknown case",
            json!({ "case_ids": ["gcase_9999"], "opponents": 1 }),
            StatusCode::NOT_FOUND,
            "game_case_not_found",
        ),
        (
            "off season",
            json!({ "case_ids": [off_season_case], "opponents": 1 }),
            StatusCode::CONFLICT,
            "game_case_unavailable_season",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let key = format!("battle-invalid-{index}");
        let response = post_json_raw(
            &app,
            EXECUTE_URI,
            &[
                ("Cookie", cookie.as_str()),
                ("X-Idempotency-Key", key.as_str()),
            ],
            &body,
        )
        .await;
        assert_eq!(
            response.status,
            expected_status,
            "{label}: {:?}",
            response.json()
        );
        assert_eq!(
            response.json()["error"]["code"],
            json!(expected_code),
            "{label}: {:?}",
            response.json()
        );
        assert_eq!(
            world_snapshot(&state).await,
            snapshot,
            "{label}: failed execute must not mutate world"
        );
    }

    for (index, body) in [
        json!({ "case_ids": [CHEAP_CASE], "opponents": 1, "mode": "cheapest" }),
        json!({ "case_ids": [CHEAP_CASE], "opponents": 1, "bogus": true }),
    ]
    .into_iter()
    .enumerate()
    {
        let key = format!("battle-invalid-json-{index}");
        let response = post_json_raw(
            &app,
            EXECUTE_URI,
            &[
                ("Cookie", cookie.as_str()),
                ("X-Idempotency-Key", key.as_str()),
            ],
            &body,
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{:?}",
            response.json()
        );
        assert_eq!(response.json()["error"]["code"], json!("invalid_request"));
    }
    let malformed_execute = request_raw(
        &app,
        Method::POST,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-malformed"),
        ],
        Some("{"),
    )
    .await;
    assert_eq!(malformed_execute.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        malformed_execute.json()["error"]["code"],
        json!("invalid_request")
    );
    let anonymous_execute = post_json_raw(
        &app,
        EXECUTE_URI,
        &[("X-Idempotency-Key", "battle-anon")],
        &json!({ "case_ids": [CHEAP_CASE], "opponents": 1 }),
    )
    .await;
    assert_eq!(anonymous_execute.status, StatusCode::UNAUTHORIZED);
    assert_eq!(
        anonymous_execute.json()["error"]["code"],
        json!("unauthorized")
    );
    assert_eq!(world_snapshot(&state).await, snapshot);

    clear_world_events(&state).await;
    let after_clear = world_snapshot(&state).await;
    let event_body = json!({ "case_ids": [event_case], "opponents": 1 });
    let event_quote = post_json_raw(&app, QUOTE_URI, &quote_headers, &event_body).await;
    assert_eq!(
        event_quote.status,
        StatusCode::OK,
        "{:?}",
        event_quote.json()
    );
    let eq = event_quote.json();
    assert_eq!(eq["valid"], json!(false));
    assert_eq!(
        eq["errors"][0]["code"],
        json!("game_case_unavailable_event")
    );
    assert_eq!(eq["case_cards"][0]["id"], json!(event_case));
    assert_eq!(eq["case_cards"][0]["available"], json!(false));
    assert_eq!(eq["case_cards"][0]["unavailable_reason"], json!("event"));
    assert_eq!(world_snapshot(&state).await, after_clear);

    let event_execute = post_json_raw(
        &app,
        EXECUTE_URI,
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "battle-event-off"),
        ],
        &event_body,
    )
    .await;
    assert_eq!(
        event_execute.status,
        StatusCode::CONFLICT,
        "{:?}",
        event_execute.json()
    );
    assert_eq!(
        event_execute.json()["error"]["code"],
        json!("game_case_unavailable_event")
    );
    assert_eq!(world_snapshot(&state).await, after_clear);

    let (curated, _curated_state) = test_app(5142).await;
    let curated_profile = create_profile(&curated, "Curated Battle", "standard").await;
    let (curated_cookie, _) = common::select_profile(&curated, &curated_profile, false).await;
    let body = json!({ "case_ids": [CHEAP_CASE], "opponents": 1 });
    let curated_quote = post_json_raw(
        &curated,
        QUOTE_URI,
        &[("Cookie", curated_cookie.as_str())],
        &body,
    )
    .await;
    assert_eq!(curated_quote.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        curated_quote.json()["error"]["code"],
        json!("games_unavailable")
    );
    let curated_execute = post_json_raw(
        &curated,
        EXECUTE_URI,
        &[
            ("Cookie", curated_cookie.as_str()),
            ("X-Idempotency-Key", "curated-battle"),
        ],
        &body,
    )
    .await;
    assert_eq!(curated_execute.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        curated_execute.json()["error"]["code"],
        json!("games_unavailable")
    );
}

#[tokio::test]
async fn battle_error_mapping_and_docs_parity() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let docs = fs::read_to_string(root.join("docs/API.md")).expect("read docs/API.md");
    for row in [
        "| `POST` | `/api/games/battles/quote` | session cookie |",
        "| `POST` | `/api/games/battles` | session cookie |",
    ] {
        assert!(docs.contains(row), "docs/API.md route index missing {row}");
    }
    for phrase in [
        "games.battles.execute",
        "/api/games/battles/quote",
        "/api/games/battles",
        "BattleRequest",
        "BattleQuote",
        "BattleResult",
        "insufficient_battle_bots",
        "game_case_unavailable_season",
        "game_case_unavailable_event",
        "game_case_not_found",
        "insufficient_funds",
        "invalid_game_request",
        "games_unavailable",
        "idempotency_key_reused",
        "requested",
        "available",
        "no ETag",
    ] {
        assert!(
            docs.contains(phrase),
            "docs/API.md missing battle contract phrase `{phrase}`"
        );
    }

    for (err, expected_status, expected_code) in [
        (
            WorldError::InsufficientBattleBots {
                requested: 3,
                available: 1,
            },
            StatusCode::CONFLICT,
            "insufficient_battle_bots",
        ),
        (
            WorldError::GameCaseUnavailableSeason("gcase_0030".to_string()),
            StatusCode::CONFLICT,
            "game_case_unavailable_season",
        ),
        (
            WorldError::GameCaseUnavailableEvent("gcase_0032".to_string()),
            StatusCode::CONFLICT,
            "game_case_unavailable_event",
        ),
        (
            WorldError::GameCaseNotFound("gcase_9999".to_string()),
            StatusCode::NOT_FOUND,
            "game_case_not_found",
        ),
        (
            WorldError::InsufficientFunds {
                required_cents: 28,
                available_cents: 0,
            },
            StatusCode::BAD_REQUEST,
            "insufficient_funds",
        ),
        (
            WorldError::InvalidGameRequest("bad battle".to_string()),
            StatusCode::BAD_REQUEST,
            "invalid_game_request",
        ),
        (
            WorldError::GamesUnavailable,
            StatusCode::SERVICE_UNAVAILABLE,
            "games_unavailable",
        ),
    ] {
        let response = ApiError::from(err).into_response();
        assert_eq!(response.status(), expected_status, "{expected_code}");
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("error body");
        let json: Value = serde_json::from_slice(&bytes).expect("error json");
        assert_eq!(json["error"]["code"], json!(expected_code));
        if expected_code == "insufficient_battle_bots" {
            assert_eq!(json["error"]["requested"], json!(3));
            assert_eq!(json["error"]["available"], json!(1));
        }
        if expected_code == "insufficient_funds" {
            assert_eq!(json["error"]["required_cents"], json!(28));
            assert_eq!(json["error"]["available_cents"], json!(0));
        }
    }
}
