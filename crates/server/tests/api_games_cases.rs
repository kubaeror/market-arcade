//! Phase-B games HTTP tests: public case overview/detail + ETags, atomic
//! idempotent case opens (single/bulk/restart), history/stats/feed and
//! bounded game preferences.
#![allow(clippy::doc_markdown, clippy::similar_names, clippy::too_many_lines)]

mod common;

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use common::{
    OPERATOR_KEY, TestResponse, bearer, create_profile, send_json, session_cookie, test_app,
    test_app_full, test_config_full,
};
use domain::enums::Wallet;
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::state::AppState;
use tower::ServiceExt;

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

async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

async fn get_cookie(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await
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
    let text = value.to_string().to_ascii_lowercase();
    for forbidden in ["favorite", "instant_resolve", "auto_sell_threshold"] {
        assert!(
            !text.contains(forbidden),
            "{context} must not embed `{forbidden}`"
        );
    }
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

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn public_overview_filters_sorts_cases_without_favorite_fields_and_etag() {
    let (app, _state) = test_app_full(101).await;

    let raw = request_raw(&app, Method::GET, "/api/games/overview", &[], None).await;
    assert_eq!(raw.status, StatusCode::OK);
    let body = raw.json();
    assert_eq!(body["available"], json!(true));
    assert_eq!(body["games_version"], json!("1.0.0"));
    assert_eq!(body["case_count"], json!(100));
    assert!(body["revision"].is_u64());
    assert!(body["world_time_ms"].is_i64());
    assert!(body["current_season"]["id"].is_string());
    assert!(body["case_of_day"].is_string());
    let cases = body["cases"].as_array().expect("cases array");
    assert_eq!(cases.len(), 100);
    for card in cases {
        for key in [
            "id",
            "name",
            "description",
            "family",
            "rarity",
            "pool_type",
            "season_id",
            "event_tag",
            "price_cents",
            "top_chance_bps",
            "theme",
            "tags",
            "available",
            "unavailable_reason",
            "reference_ev_cents",
            "reference_rtp_bps",
            "live_ev_cents",
            "live_rtp_bps",
            "drop_count",
            "pricing_source",
        ] {
            assert!(card.get(key).is_some(), "case card missing `{key}`: {card}");
        }
        assert!(card["live_ev_cents"].as_i64().unwrap_or(0) > 0);
        assert!(card["live_rtp_bps"].as_i64().unwrap_or(0) > 0);
    }
    assert_no_favorite_fields(&body, "overview");

    for (family, expected_count) in [
        ("standard", 24usize),
        ("seasonal", 20),
        ("chance_1", 14),
        ("chance_5", 12),
        ("chance_10", 12),
        ("coinflip_50_50", 8),
        ("ultra_0_1", 10),
    ] {
        let response = get(&app, &format!("/api/games/overview?family={family}")).await;
        assert_eq!(response.status, StatusCode::OK, "{family}");
        let filtered = response.json["cases"].as_array().expect("cases");
        assert_eq!(filtered.len(), expected_count, "{family}");
        assert!(
            filtered
                .iter()
                .all(|card| card["family"].as_str() == Some(family)),
            "{family} filter mismatch"
        );
        assert_no_favorite_fields(&response.json, family);
    }

    let rarity = get(&app, "/api/games/overview?rarity=mythic").await;
    assert_eq!(rarity.status, StatusCode::OK);
    let rarity_cases = rarity.json["cases"].as_array().expect("cases");
    assert_eq!(rarity_cases.len(), 15);
    assert!(
        rarity_cases
            .iter()
            .all(|card| card["rarity"].as_str() == Some("mythic"))
    );

    let pool = get(&app, "/api/games/overview?pool_type=knife_only").await;
    assert_eq!(pool.status, StatusCode::OK);
    let pool_cases = pool.json["cases"].as_array().expect("cases");
    assert_eq!(pool_cases.len(), 13);
    assert!(
        pool_cases
            .iter()
            .all(|card| card["pool_type"].as_str() == Some("knife_only"))
    );

    let available = get(&app, "/api/games/overview?available=true").await;
    assert_eq!(available.status, StatusCode::OK);
    let available_cases = available.json["cases"].as_array().expect("cases");
    assert!(
        available_cases.len() >= 80,
        "at least 80 always purchasable"
    );
    assert!(
        available_cases
            .iter()
            .all(|card| card["available"] == json!(true))
    );
    let unavailable = get(&app, "/api/games/overview?available=false").await;
    assert_eq!(unavailable.status, StatusCode::OK);
    assert!(
        unavailable.json["cases"]
            .as_array()
            .expect("cases")
            .iter()
            .all(|card| card["available"] == json!(false))
    );

    let spring = get(&app, "/api/games/overview?season=spring").await;
    assert_eq!(spring.status, StatusCode::OK);
    let spring_cases = spring.json["cases"].as_array().expect("cases");
    assert_eq!(spring_cases.len(), 5);
    assert!(
        spring_cases
            .iter()
            .all(|card| card["season_id"].as_str() == Some("spring"))
    );

    let event_tag = cases
        .iter()
        .find_map(|card| card["event_tag"].as_str())
        .expect("artifact has an event-tagged case")
        .to_string();
    let tagged = get(&app, &format!("/api/games/overview?event_tag={event_tag}")).await;
    assert_eq!(tagged.status, StatusCode::OK);
    let tagged_cases = tagged.json["cases"].as_array().expect("cases");
    assert!(!tagged_cases.is_empty());
    assert!(
        tagged_cases
            .iter()
            .all(|card| card["event_tag"].as_str() == Some(event_tag.as_str()))
    );

    let price_desc = get(
        &app,
        "/api/games/overview?rarity=mythic&sort=price&order=desc",
    )
    .await;
    assert_eq!(price_desc.status, StatusCode::OK);
    let ordered = price_desc.json["cases"].as_array().expect("cases");
    assert!(
        ordered
            .iter()
            .all(|card| card["rarity"].as_str() == Some("mythic"))
    );
    for pair in ordered.windows(2) {
        let left = pair[0]["price_cents"].as_i64().expect("price");
        let right = pair[1]["price_cents"].as_i64().expect("price");
        assert!(left >= right, "price desc violated: {left} < {right}");
    }

    let name_asc = get(&app, "/api/games/overview?sort=name&order=asc").await;
    assert_eq!(name_asc.status, StatusCode::OK);
    let names: Vec<&str> = name_asc.json["cases"]
        .as_array()
        .expect("cases")
        .iter()
        .map(|card| card["name"].as_str().expect("name"))
        .collect();
    let mut sorted_names = names.clone();
    sorted_names.sort_unstable();
    assert_eq!(names, sorted_names, "name asc ordering");

    for bad in [
        "/api/games/overview?family=standard_1",
        "/api/games/overview?family=chance",
        "/api/games/overview?rarity=legend",
        "/api/games/overview?pool_type=knife",
        "/api/games/overview?sort=drop",
        "/api/games/overview?order=ascending",
        "/api/games/overview?available=1",
        "/api/games/overview?event_tag=flash",
        "/api/games/overview?event_tag=world_event:",
        "/api/games/overview?season=",
        "/api/games/overview?season=unknown",
        "/api/games/overview?bogus=1",
        "/api/games/overview?family=standard&family=seasonal",
        "/api/games/overview?sort=rarity&sort=price",
        "/api/games/overview?family=standard&unknown=1",
    ] {
        let response = get(&app, bad).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(
            response.json["error"]["code"], "invalid_request",
            "{bad}: {:?}",
            response.json
        );
    }

    let etag = raw.header("etag").expect("strong etag").to_string();
    assert!(etag.starts_with('"') && etag.ends_with('"') && !etag.starts_with("W/"));
    assert_eq!(etag.len(), 66);
    assert_eq!(
        raw.header("cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    assert_eq!(raw.header("vary"), None);

    let repeat = request_raw(&app, Method::GET, "/api/games/overview", &[], None).await;
    assert_eq!(repeat.status, StatusCode::OK);
    assert_eq!(repeat.header("etag"), Some(etag.as_str()));
    assert_eq!(
        repeat.bytes, raw.bytes,
        "repeated anonymous GET is identical"
    );

    let other = request_raw(
        &app,
        Method::GET,
        "/api/games/overview?family=standard",
        &[],
        None,
    )
    .await;
    assert_eq!(other.status, StatusCode::OK);
    assert_ne!(other.header("etag"), Some(etag.as_str()));

    let not_modified = request_raw(
        &app,
        Method::GET,
        "/api/games/overview",
        &[("If-None-Match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(not_modified.status, StatusCode::NOT_MODIFIED);
    assert!(not_modified.bytes.is_empty());
    assert_eq!(not_modified.header("etag"), Some(etag.as_str()));
    assert_eq!(
        not_modified.header("cache-control"),
        Some("public, no-cache, must-revalidate")
    );

    let wildcard = request_raw(
        &app,
        Method::GET,
        "/api/games/overview",
        &[("If-None-Match", "*")],
        None,
    )
    .await;
    assert_eq!(wildcard.status, StatusCode::NOT_MODIFIED);

    let invalid_with_conditional = request_raw(
        &app,
        Method::GET,
        "/api/games/overview?family=bad",
        &[("If-None-Match", "*")],
        None,
    )
    .await;
    assert_eq!(invalid_with_conditional.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn case_detail_odds_and_missing_artifact_behavior() {
    let (app, _state) = test_app_full(102).await;

    let raw = request_raw(&app, Method::GET, "/api/games/cases/gcase_0001", &[], None).await;
    assert_eq!(raw.status, StatusCode::OK);
    let body = raw.json();
    let card = &body["card"];
    assert_eq!(card["id"], json!("gcase_0001"));
    assert_eq!(card["family"], json!("standard"));
    assert_eq!(card["rarity"], json!("common"));
    assert!(matches!(
        card["pool_type"].as_str(),
        Some(
            "knife_only"
                | "glove_only"
                | "sticker_only"
                | "agent_only"
                | "charm_only"
                | "weapon_only"
                | "mixed"
        )
    ));
    assert_eq!(card["available"], json!(true));
    assert!(card["price_cents"].as_i64().unwrap_or(0) > 0);
    assert!(body["revision"].is_u64());
    assert!(body["world_time_ms"].is_i64());
    assert_no_favorite_fields(&body, "case detail");
    let drops = body["drop_table"].as_array().expect("drop table");
    assert!(!drops.is_empty());
    let mut probability_sum = 0i64;
    let mut top_sum = 0i64;
    for drop in drops {
        for key in [
            "sku",
            "name",
            "image",
            "category",
            "rarity",
            "stackable",
            "probability_bps",
            "is_top_tier",
            "expected_intrinsic_value_cents",
            "live_intrinsic_value_cents",
        ] {
            assert!(drop.get(key).is_some(), "drop missing `{key}`: {drop}");
        }
        let probability = drop["probability_bps"].as_i64().expect("probability");
        assert!(probability > 0);
        probability_sum += probability;
        if drop["is_top_tier"] == json!(true) {
            top_sum += probability;
        }
    }
    assert_eq!(probability_sum, 10_000);
    assert!(top_sum > 0);
    assert_eq!(
        top_sum,
        card["top_chance_bps"].as_i64().expect("top chance")
    );

    let etag = raw.header("etag").expect("detail etag").to_string();
    assert!(etag.starts_with('"') && etag.ends_with('"'));
    assert_eq!(
        raw.header("cache-control"),
        Some("public, no-cache, must-revalidate")
    );
    let conditional = request_raw(
        &app,
        Method::GET,
        "/api/games/cases/gcase_0001",
        &[("If-None-Match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(conditional.status, StatusCode::NOT_MODIFIED);
    assert!(conditional.bytes.is_empty());
    assert_eq!(conditional.header("etag"), Some(etag.as_str()));

    let unknown = get(&app, "/api/games/cases/gcase_9999").await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json["error"]["code"], "game_case_not_found");
    let unknown_conditional = request_raw(
        &app,
        Method::GET,
        "/api/games/cases/gcase_9999",
        &[("If-None-Match", "*")],
        None,
    )
    .await;
    assert_eq!(unknown_conditional.status, StatusCode::NOT_FOUND);

    // Curated world without data/games.json: reads report unavailable, detail
    // and open fail closed with games_unavailable.
    let (curated, curated_state) = test_app(103).await;
    let overview = get(&curated, "/api/games/overview").await;
    assert_eq!(overview.status, StatusCode::OK);
    assert_eq!(overview.json["available"], json!(false));
    assert_eq!(overview.json["games_version"], Value::Null);
    assert_eq!(overview.json["case_count"], json!(0));
    assert_eq!(overview.json["cases"], json!([]));
    assert!(overview.json["revision"].is_u64());
    assert!(overview.json["world_time_ms"].is_i64());
    assert_no_favorite_fields(&overview.json, "unavailable overview");

    let detail = get(&curated, "/api/games/cases/gcase_0001").await;
    assert_eq!(detail.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(detail.json["error"]["code"], "games_unavailable");
    let detail_unknown = get(&curated, "/api/games/cases/gcase_9999").await;
    assert_eq!(detail_unknown.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(detail_unknown.json["error"]["code"], "games_unavailable");

    let profile_id = create_profile(&curated, "Curated Opener", "standard").await;
    let _ = curated_state;
    let (cookie, _) = common::select_profile(&curated, &profile_id, false).await;
    let open = send_json(
        &curated,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "curated-open"),
        ],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(open.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(open.json["error"]["code"], "games_unavailable");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn open_requires_idempotency_key_and_replays_after_restart() {
    let store = Arc::new(MemoryWorldStore::new());
    let seed = 104;
    let (app, state) = full_app_with_store(seed, Arc::clone(&store)).await;
    let profile_id = create_profile(&app, "Case Opener", "standard").await;
    set_vault_balance(&state, &profile_id, 10_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    let missing_key = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[("Cookie", cookie.as_str())],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(missing_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_key.json["error"]["code"], "invalid_request");

    let unknown_field = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "bad-body"),
        ],
        Some(json!({ "qty": 1, "stop_on_win": true })),
    )
    .await;
    assert_eq!(unknown_field.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown_field.json["error"]["code"], "invalid_request");

    let balance_before = {
        let world = state.world.lock().await;
        world.venue_balance(&profile_id, domain::enums::Wallet::Vault)
    };
    assert_eq!(balance_before, 10_000_000);
    let (owned_before, serial_before) = {
        let world = state.world.lock().await;
        (
            world.owned_stacks(&profile_id).len() + world.owned_instances(&profile_id).len(),
            world.games.next_serial,
        )
    };
    assert_eq!(serial_before, 1);

    let first = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", "open-1")],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK, "{:?}", first.json);
    assert_eq!(first.json["case_id"], json!("gcase_0001"));
    assert_eq!(first.json["qty"], json!(1));
    assert_eq!(first.json["serial"], json!(1));
    assert_eq!(first.json["record_id"], json!("game_000001"));
    let price = first.json["price_per_open_cents"].as_i64().expect("price");
    assert_eq!(first.json["total_cost_cents"], json!(price));
    let outcomes = first.json["outcomes"].as_array().expect("outcomes");
    assert_eq!(outcomes.len(), 1);
    assert!(outcomes[0]["item_id"].is_string());
    assert!(outcomes[0]["sku"].is_string());
    let minted_id = outcomes[0]["item_id"]
        .as_str()
        .expect("item id")
        .to_string();

    let (balance_after, owned_after, serial_after, history_len) = {
        let world = state.world.lock().await;
        let owned =
            world.owned_stacks(&profile_id).len() + world.owned_instances(&profile_id).len();
        let history_len = world
            .games
            .profile(&profile_id)
            .map_or(0, |profile| profile.history.len());
        (
            world.venue_balance(&profile_id, domain::enums::Wallet::Vault),
            owned,
            world.games.next_serial,
            history_len,
        )
    };
    assert_eq!(balance_after, balance_before - price);
    assert_eq!(owned_after, owned_before + 1);
    assert_eq!(serial_after, 2);
    assert_eq!(history_len, 1);
    {
        let world = state.world.lock().await;
        assert!(
            world.inventory.stacks.contains_key(&minted_id)
                || world.inventory.instances.contains_key(&minted_id),
            "minted outcome exists in inventory"
        );
    }

    let retry = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", "open-1")],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(retry.status, StatusCode::OK);
    assert_eq!(
        retry.json, first.json,
        "replay returns identical body/revision"
    );
    let (balance_replay, owned_replay, serial_replay) = {
        let world = state.world.lock().await;
        (
            world.venue_balance(&profile_id, domain::enums::Wallet::Vault),
            world.owned_stacks(&profile_id).len() + world.owned_instances(&profile_id).len(),
            world.games.next_serial,
        )
    };
    assert_eq!(balance_replay, balance_after, "no double charge");
    assert_eq!(owned_replay, owned_after, "no duplicate item");
    assert_eq!(serial_replay, serial_after, "no reroll/reserial");

    // Reusing the key with a different case or qty is rejected.
    let same_key_qty = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", "open-1")],
        Some(json!({ "qty": 2 })),
    )
    .await;
    assert_eq!(same_key_qty.status, StatusCode::CONFLICT);
    assert_eq!(same_key_qty.json["error"]["code"], "idempotency_key_reused");
    let same_key_case = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0002/open",
        &[("Cookie", cookie.as_str()), ("X-Idempotency-Key", "open-1")],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(same_key_case.status, StatusCode::CONFLICT);
    assert_eq!(
        same_key_case.json["error"]["code"],
        "idempotency_key_reused"
    );

    // Failed validation is not cached: the same key succeeds once valid.
    let invalid_qty = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "retry-after-error"),
        ],
        Some(json!({ "qty": 0 })),
    )
    .await;
    assert_eq!(invalid_qty.status, StatusCode::BAD_REQUEST);
    assert_eq!(invalid_qty.json["error"]["code"], "invalid_game_request");
    let valid_after_error = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "retry-after-error"),
        ],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(
        valid_after_error.status,
        StatusCode::OK,
        "{:?}",
        valid_after_error.json
    );
    let (
        balance_before_restart,
        owned_before_restart,
        serial_before_restart,
        history_before_restart,
    ) = {
        let world = state.world.lock().await;
        (
            world.venue_balance(&profile_id, domain::enums::Wallet::Vault),
            world.owned_stacks(&profile_id).len() + world.owned_instances(&profile_id).len(),
            world.games.next_serial,
            world
                .games
                .profile(&profile_id)
                .map_or(0, |profile| profile.history.len()),
        )
    };
    assert_eq!(serial_before_restart, 3);
    assert_eq!(history_before_restart, 2);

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

    let replay_after_restart = send_json(
        &restarted_app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", restarted_cookie.as_str()),
            ("X-Idempotency-Key", "open-1"),
        ],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(
        replay_after_restart.status,
        StatusCode::OK,
        "{:?}",
        replay_after_restart.json
    );
    assert_eq!(
        replay_after_restart.json, first.json,
        "replay after restart returns original body/revision"
    );
    let world = restarted_state.world.lock().await;
    assert_eq!(
        world.venue_balance(&profile_id, domain::enums::Wallet::Vault),
        balance_before_restart,
        "restart replay did not recharge"
    );
    assert_eq!(
        world.owned_stacks(&profile_id).len() + world.owned_instances(&profile_id).len(),
        owned_before_restart,
        "restart replay did not duplicate items"
    );
    assert_eq!(world.games.next_serial, serial_before_restart);
    assert_eq!(
        world
            .games
            .profile(&profile_id)
            .map_or(0, |profile| profile.history.len()),
        history_before_restart
    );
}

#[tokio::test]
async fn open_bulk_100_http_body_under_32kib_and_roundtrip_replay() {
    let (app, state) = test_app_full(105).await;
    let profile_id = create_profile(&app, "Bulk Opener", "standard").await;
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    let balance_before = {
        let world = state.world.lock().await;
        world.venue_balance(&profile_id, domain::enums::Wallet::Vault)
    };
    let headers = [
        ("Cookie", cookie.as_str()),
        ("X-Idempotency-Key", "bulk-100"),
    ];
    let first = request_raw(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &headers,
        Some(r#"{"qty":100}"#),
    )
    .await;
    assert_eq!(first.status, StatusCode::OK);
    assert!(
        first.bytes.len() <= domain::games::GAME_WIRE_MAX_BYTES,
        "bulk response {} bytes exceeds {}",
        first.bytes.len(),
        domain::games::GAME_WIRE_MAX_BYTES
    );
    let body = first.json();
    assert_eq!(body["qty"], json!(100));
    assert_eq!(body["serial"], json!(1));
    let price = body["price_per_open_cents"].as_i64().expect("price");
    assert_eq!(body["total_cost_cents"], json!(price * 100));
    let outcomes = body["outcomes"].as_array().expect("outcomes");
    assert_eq!(outcomes.len(), 100);
    for outcome in outcomes {
        for key in [
            "kind",
            "item_id",
            "sku",
            "estimated_value_cents",
            "roll_bps",
        ] {
            assert!(outcome.get(key).is_some(), "outcome missing {key}");
        }
        for forbidden in ["name", "image", "description"] {
            assert!(
                outcome.get(forbidden).is_none(),
                "compact outcome must not embed `{forbidden}`"
            );
        }
        if let Some(display_name) = outcome.get("display_name").and_then(Value::as_str) {
            assert!(!display_name.is_empty());
            assert_ne!(display_name, outcome["sku"].as_str().unwrap_or_default());
        }
    }
    let balance_after = {
        let world = state.world.lock().await;
        world.venue_balance(&profile_id, domain::enums::Wallet::Vault)
    };
    assert_eq!(balance_after, balance_before - price * 100);

    let replay = request_raw(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &headers,
        Some(r#"{"qty":100}"#),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.bytes, first.bytes, "bulk replay byte-identical");
    {
        let world = state.world.lock().await;
        assert_eq!(
            world.venue_balance(&profile_id, domain::enums::Wallet::Vault),
            balance_after,
            "bulk replay did not double charge"
        );
    }

    let history = get_cookie(&app, "/api/games/history?limit=50", &cookie).await;
    assert_eq!(history.status, StatusCode::OK, "{:?}", history.json);
    assert_eq!(history.json["total"], json!(1));
    let items = history.json["items"].as_array().expect("history items");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["kind"], json!("case_open"));
    assert_eq!(items[0]["id"], json!("game_000001"));
    assert_eq!(items[0]["qty"], json!(100));
    assert_eq!(items[0]["outcomes"].as_array().map(Vec::len), Some(100));
    assert!(history.json["revision"].is_u64());
    assert!(history.json["world_time_ms"].is_i64());

    let stats = get_cookie(&app, "/api/games/stats", &cookie).await;
    assert_eq!(stats.status, StatusCode::OK, "{:?}", stats.json);
    assert_eq!(stats.json["lifetime"]["cases_opened"], json!(100));
    assert_eq!(stats.json["lifetime"]["case_open_requests"], json!(1));
    assert_eq!(
        stats.json["lifetime"]["case_spend_cents"],
        json!(price * 100)
    );
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn preferences_get_patch_idempotency_and_bounds() {
    let (app, _state) = test_app_full(106).await;
    let profile_id = create_profile(&app, "Prefs Tester", "standard").await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    let defaults = get_cookie(&app, "/api/games/preferences", &cookie).await;
    assert_eq!(defaults.status, StatusCode::OK, "{:?}", defaults.json);
    assert_eq!(defaults.json["favorite_case_ids"], json!([]));
    assert_eq!(defaults.json["favorite_target_skus"], json!([]));
    assert_eq!(defaults.json["instant_resolve"], json!(false));
    assert_eq!(defaults.json["default_battle_mode"], json!("highest"));
    assert_eq!(defaults.json["auto_sell_threshold_cents"], Value::Null);
    assert!(defaults.json["revision"].is_u64());
    assert!(defaults.json["world_time_ms"].is_i64());
    let revision_before = defaults.json["revision"].as_u64().expect("revision");

    let missing_key = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[("Cookie", cookie.as_str())],
        Some(json!({ "instant_resolve": true })),
    )
    .await;
    assert_eq!(missing_key.status, StatusCode::BAD_REQUEST);
    assert_eq!(missing_key.json["error"]["code"], "invalid_request");
    let unchanged = get_cookie(&app, "/api/games/preferences", &cookie).await;
    assert_eq!(
        unchanged.json["revision"].as_u64(),
        Some(revision_before),
        "missing key request did not mutate"
    );

    let valid_body = json!({
        "favorite_case_ids": ["gcase_0001", "gcase_0002"],
        "instant_resolve": true,
        "default_battle_mode": "underdog",
        "auto_sell_threshold_cents": 500
    });
    let updated = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-1"),
        ],
        Some(valid_body.clone()),
    )
    .await;
    assert_eq!(updated.status, StatusCode::OK, "{:?}", updated.json);
    assert_eq!(
        updated.json["favorite_case_ids"],
        json!(["gcase_0001", "gcase_0002"])
    );
    assert_eq!(updated.json["favorite_target_skus"], json!([]));
    assert_eq!(updated.json["instant_resolve"], json!(true));
    assert_eq!(updated.json["default_battle_mode"], json!("underdog"));
    assert_eq!(updated.json["auto_sell_threshold_cents"], json!(500));
    assert!(updated.json["revision"].as_u64().expect("revision") > revision_before);
    let updated_revision = updated.json["revision"].as_u64().expect("revision");

    let replay = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-1"),
        ],
        Some(valid_body),
    )
    .await;
    assert_eq!(replay.status, StatusCode::OK);
    assert_eq!(replay.json, updated.json, "preferences replay identical");

    let same_key_other_body = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-1"),
        ],
        Some(json!({ "instant_resolve": false })),
    )
    .await;
    assert_eq!(same_key_other_body.status, StatusCode::CONFLICT);
    assert_eq!(
        same_key_other_body.json["error"]["code"],
        "idempotency_key_reused"
    );

    // Absent patch and explicit null serialize differently and therefore
    // cannot reuse the same key.
    let empty_patch = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-empty"),
        ],
        Some(json!({})),
    )
    .await;
    assert_eq!(empty_patch.status, StatusCode::OK, "{:?}", empty_patch.json);
    assert_eq!(empty_patch.json["auto_sell_threshold_cents"], json!(500));
    let reused_null = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-empty"),
        ],
        Some(json!({ "auto_sell_threshold_cents": null })),
    )
    .await;
    assert_eq!(reused_null.status, StatusCode::CONFLICT);
    assert_eq!(reused_null.json["error"]["code"], "idempotency_key_reused");

    // Explicit null on first use clears only the threshold.
    let cleared = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-clear"),
        ],
        Some(json!({ "auto_sell_threshold_cents": null })),
    )
    .await;
    assert_eq!(cleared.status, StatusCode::OK, "{:?}", cleared.json);
    assert_eq!(cleared.json["auto_sell_threshold_cents"], Value::Null);
    assert_eq!(
        cleared.json["favorite_case_ids"],
        json!(["gcase_0001", "gcase_0002"])
    );
    assert_eq!(cleared.json["instant_resolve"], json!(true));
    assert_eq!(cleared.json["default_battle_mode"], json!("underdog"));
    assert!(cleared.json["revision"].as_u64().expect("revision") > updated_revision);

    let fetched = get_cookie(&app, "/api/games/preferences", &cookie).await;
    assert_eq!(fetched.status, StatusCode::OK);
    assert_eq!(fetched.json["auto_sell_threshold_cents"], Value::Null);
    assert_eq!(
        fetched.json["favorite_case_ids"],
        json!(["gcase_0001", "gcase_0002"])
    );
    assert_eq!(fetched.json["instant_resolve"], json!(true));

    let invalid_favorite = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-bad"),
        ],
        Some(json!({ "favorite_case_ids": ["gcase_9999"] })),
    )
    .await;
    assert_eq!(invalid_favorite.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        invalid_favorite.json["error"]["code"],
        "invalid_game_preferences"
    );
    let valid_after_error = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-bad"),
        ],
        Some(json!({ "instant_resolve": false })),
    )
    .await;
    assert_eq!(
        valid_after_error.status,
        StatusCode::OK,
        "{:?}",
        valid_after_error.json
    );
    assert_eq!(valid_after_error.json["instant_resolve"], json!(false));

    for body in [
        json!({ "favorite_case_ids": [], "favorite_target_skus": [], "auto_sell_threshold_cents": 0 }),
        json!({ "favorite_case_ids": ["gcase_0001", "gcase_0001"] }),
    ] {
        let response = send_json(
            &app,
            Method::PATCH,
            "/api/games/preferences",
            &[
                ("Cookie", cookie.as_str()),
                ("X-Idempotency-Key", "prefs-invalid-bound"),
            ],
            Some(body),
        )
        .await;
        assert_eq!(
            response.status,
            StatusCode::BAD_REQUEST,
            "{:?}",
            response.json
        );
        assert_eq!(response.json["error"]["code"], "invalid_game_preferences");
    }

    let unknown_field = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-unknown"),
        ],
        Some(json!({ "stop_on_win": true })),
    )
    .await;
    assert_eq!(unknown_field.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(unknown_field.json["error"]["code"], "invalid_request");
    let invalid_mode = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "prefs-mode"),
        ],
        Some(json!({ "default_battle_mode": "best_of_3" })),
    )
    .await;
    assert_eq!(invalid_mode.status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(invalid_mode.json["error"]["code"], "invalid_request");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn history_stats_feed_session_and_public_reads() {
    let (app, state) = test_app_full(107).await;
    let profile_id = create_profile(&app, "History Tester", "standard").await;
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;

    for uri in [
        "/api/games/history",
        "/api/games/stats",
        "/api/games/preferences",
    ] {
        let response = get(&app, uri).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(response.json["error"]["code"], "unauthorized");
    }

    let open_one = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "hist-open-1"),
        ],
        Some(json!({ "qty": 3 })),
    )
    .await;
    assert_eq!(open_one.status, StatusCode::OK, "{:?}", open_one.json);
    let first_world_time = open_one.json["world_time_ms"].as_i64().expect("world time");
    let first_qualifying = open_one.json["outcomes"]
        .as_array()
        .expect("outcomes")
        .iter()
        .filter(|outcome| outcome["estimated_value_cents"].as_i64().unwrap_or(0) >= 500)
        .count();

    let open_two = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0002/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "hist-open-2"),
        ],
        Some(json!({ "qty": 2 })),
    )
    .await;
    assert_eq!(open_two.status, StatusCode::OK, "{:?}", open_two.json);
    let second_qualifying = open_two.json["outcomes"]
        .as_array()
        .expect("outcomes")
        .iter()
        .filter(|outcome| outcome["estimated_value_cents"].as_i64().unwrap_or(0) >= 500)
        .count();

    let history = get_cookie(&app, "/api/games/history", &cookie).await;
    assert_eq!(history.status, StatusCode::OK, "{:?}", history.json);
    assert_eq!(history.json["total"], json!(2));
    let items = history.json["items"].as_array().expect("items");
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["id"], json!("game_000002"));
    assert_eq!(items[1]["id"], json!("game_000001"));
    assert_eq!(items[0]["kind"], json!("case_open"));
    assert!(history.json["revision"].is_u64());
    assert!(history.json["world_time_ms"].is_i64());

    let page_one = get_cookie(&app, "/api/games/history?limit=1", &cookie).await;
    assert_eq!(page_one.status, StatusCode::OK, "{:?}", page_one.json);
    assert_eq!(page_one.json["total"], json!(2));
    assert_eq!(page_one.json["items"].as_array().map(Vec::len), Some(1));
    assert_eq!(page_one.json["items"][0]["id"], json!("game_000002"));
    let cursor = page_one.json["next_cursor"]
        .as_str()
        .expect("next cursor")
        .to_string();
    assert_eq!(cursor, "o:1");
    let page_two = get_cookie(
        &app,
        &format!("/api/games/history?limit=1&cursor={cursor}"),
        &cookie,
    )
    .await;
    assert_eq!(page_two.status, StatusCode::OK, "{:?}", page_two.json);
    assert_eq!(page_two.json["items"][0]["id"], json!("game_000001"));
    assert_eq!(page_two.json["next_cursor"], Value::Null);

    for bad in [
        "/api/games/history?limit=0",
        "/api/games/history?limit=51",
        "/api/games/history?limit=abc",
        "/api/games/history?limit=1&limit=2",
        "/api/games/history?cursor=bad",
        "/api/games/history?cursor=o:",
        "/api/games/history?unknown=1",
    ] {
        let response = get_cookie(&app, bad, &cookie).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(
            response.json["error"]["code"], "invalid_request",
            "{bad}: {:?}",
            response.json
        );
    }

    let stats = get_cookie(&app, "/api/games/stats", &cookie).await;
    assert_eq!(stats.status, StatusCode::OK, "{:?}", stats.json);
    assert_eq!(stats.json["lifetime"]["cases_opened"], json!(5));
    assert_eq!(stats.json["lifetime"]["case_open_requests"], json!(2));
    assert_eq!(stats.json["history_limit"], json!(50));
    assert!(stats.json["season"]["season_index"].is_number());
    assert!(stats.json["revision"].is_u64());
    assert!(stats.json["world_time_ms"].is_i64());

    let feed = get(&app, "/api/games/feed").await;
    assert_eq!(feed.status, StatusCode::OK, "{:?}", feed.json);
    assert!(feed.json["revision"].is_u64());
    assert!(feed.json["world_time_ms"].is_i64());
    let feed_items = feed.json["items"].as_array().expect("feed items");
    let expected_feed_total = first_qualifying + second_qualifying;
    assert_eq!(feed.json["total"], json!(expected_feed_total));
    assert_eq!(feed_items.len(), expected_feed_total);
    assert!(
        expected_feed_total > 0,
        "open outcomes produced feed entries"
    );
    for item in feed_items {
        assert!(item["id"].is_string());
        assert!(item["kind"].is_string());
        assert!(item["actor_name"].is_string());
        assert!(item["value_cents"].as_i64().unwrap_or(0) >= 500);
        for forbidden in [
            "balance",
            "wallet",
            "password",
            "secret",
            "email",
            "vault_cents",
            "market_cents",
        ] {
            assert!(item.get(forbidden).is_none(), "feed leaks {forbidden}");
        }
    }
    // The second request's entries were inserted newest-first in front of the
    // first request's entries.
    let second_feed = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0002/open",
        &[
            ("Cookie", cookie.as_str()),
            ("X-Idempotency-Key", "hist-open-3"),
        ],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(second_feed.status, StatusCode::OK, "{:?}", second_feed.json);
    let feed_after = get(&app, "/api/games/feed?limit=50").await;
    assert_eq!(feed_after.status, StatusCode::OK);
    let feed_after_items = feed_after.json["items"].as_array().expect("feed");
    assert!(feed_after_items.len() >= feed_items.len());
    let added = second_feed.json["outcomes"]
        .as_array()
        .expect("outcomes")
        .iter()
        .filter(|outcome| outcome["estimated_value_cents"].as_i64().unwrap_or(0) >= 500)
        .count();
    if added > 0 {
        assert_eq!(feed_after_items.len(), feed_items.len() + added);
        let newest = &feed_after_items[0];
        assert!(newest["value_cents"].as_i64().unwrap_or(0) >= 500);
        let second_skus: Vec<&str> = second_feed.json["outcomes"]
            .as_array()
            .expect("outcomes")
            .iter()
            .filter(|outcome| outcome["estimated_value_cents"].as_i64().unwrap_or(0) >= 500)
            .filter_map(|outcome| outcome["sku"].as_str())
            .collect();
        assert!(
            second_skus.contains(&newest["sku"].as_str().unwrap_or_default()),
            "newest feed entry comes from the latest open"
        );
    }
    for bad in [
        "/api/games/feed?limit=0",
        "/api/games/feed?limit=51",
        "/api/games/feed?limit=abc",
        "/api/games/feed?limit=1&limit=2",
        "/api/games/feed?unknown=1",
    ] {
        let response = get(&app, bad).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{bad}");
        assert_eq!(response.json["error"]["code"], "invalid_request");
    }
    let _ = first_world_time;
}

#[tokio::test]
async fn retired_profile_and_session_auth_errors() {
    let (app, state) = test_app_full(108).await;
    let alice = create_profile(&app, "Retired Games", "standard").await;
    let (alice_cookie, _) = common::select_profile(&app, &alice, false).await;

    // No session / missing cookie: 401 unauthorized.
    for uri in [
        "/api/games/history",
        "/api/games/stats",
        "/api/games/preferences",
    ] {
        let response = get(&app, uri).await;
        assert_eq!(response.status, StatusCode::UNAUTHORIZED, "{uri}");
        assert_eq!(response.json["error"]["code"], "unauthorized");
    }
    let patch_no_session = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[("X-Idempotency-Key", "no-session")],
        Some(json!({ "instant_resolve": true })),
    )
    .await;
    assert_eq!(patch_no_session.status, StatusCode::UNAUTHORIZED);
    let open_no_session = send_json(
        &app,
        Method::POST,
        "/api/games/cases/gcase_0001/open",
        &[("X-Idempotency-Key", "no-session-open")],
        Some(json!({ "qty": 1 })),
    )
    .await;
    assert_eq!(open_no_session.status, StatusCode::UNAUTHORIZED);

    // Tampered cookie: 401 unauthorized.
    let tampered = get_cookie(&app, "/api/games/stats", "vault_session=bad.value").await;
    assert_eq!(tampered.status, StatusCode::UNAUTHORIZED);

    // Retired profile with the session still bound -> 409 profile_retired.
    {
        let mut world = state.world.lock().await;
        let profile = world.profile_mut(&alice).expect("profile exists");
        profile.retired = true;
    }
    for uri in [
        "/api/games/history",
        "/api/games/stats",
        "/api/games/preferences",
    ] {
        let response = get_cookie(&app, uri, &alice_cookie).await;
        assert_eq!(response.status, StatusCode::CONFLICT, "{uri}");
        assert_eq!(response.json["error"]["code"], "profile_retired", "{uri}");
    }
    let preview_retired = send_json(
        &app,
        Method::POST,
        "/api/games/result-actions/sell-to-vault/preview",
        &[("Cookie", alice_cookie.as_str())],
        Some(json!({
            "items": [{ "kind": "stack", "item_id": "stk_missing" }],
            "threshold_cents": 1000
        })),
    )
    .await;
    assert_eq!(preview_retired.status, StatusCode::CONFLICT);
    assert_eq!(preview_retired.json["error"]["code"], "profile_retired");
    let patch_retired = send_json(
        &app,
        Method::PATCH,
        "/api/games/preferences",
        &[
            ("Cookie", alice_cookie.as_str()),
            ("X-Idempotency-Key", "retired-patch"),
        ],
        Some(json!({ "instant_resolve": true })),
    )
    .await;
    assert_eq!(patch_retired.status, StatusCode::CONFLICT);
    assert_eq!(patch_retired.json["error"]["code"], "profile_retired");

    // Operator retirement ends the session; a stale cookie reports
    // no_active_session and a different profile's session reports mismatch.
    {
        let mut world = state.world.lock().await;
        world.active_session = None;
    }
    let bob = create_profile(&app, "Bob Games", "standard").await;
    let (bob_cookie, _) = common::select_profile(&app, &bob, true).await;
    let alice_stale = get_cookie(&app, "/api/games/stats", &alice_cookie).await;
    assert_eq!(alice_stale.status, StatusCode::CONFLICT);
    assert_eq!(
        alice_stale.json["error"]["code"], "session_mismatch",
        "{:?}",
        alice_stale.json
    );

    let leave = send_json(
        &app,
        Method::POST,
        "/api/session/leave",
        &[("Cookie", bob_cookie.as_str())],
        None,
    )
    .await;
    assert_eq!(leave.status, StatusCode::OK, "{:?}", leave.json);
    let after_leave = get_cookie(&app, "/api/games/stats", &bob_cookie).await;
    assert_eq!(after_leave.status, StatusCode::CONFLICT);
    assert_eq!(after_leave.json["error"]["code"], "no_active_session");

    // Operator retire on an active profile cleans the active session.
    let carol = create_profile(&app, "Carol Games", "standard").await;
    let (carol_cookie, _) = common::select_profile(&app, &carol, false).await;
    let retire = send_json(
        &app,
        Method::POST,
        &format!("/api/operator/profiles/{carol}/retire"),
        &[("Authorization", bearer(OPERATOR_KEY).as_str())],
        None,
    )
    .await;
    assert_eq!(retire.status, StatusCode::OK, "{:?}", retire.json);
    let carol_stale = get_cookie(&app, "/api/games/stats", &carol_cookie).await;
    assert_eq!(carol_stale.status, StatusCode::CONFLICT);
    assert_eq!(carol_stale.json["error"]["code"], "no_active_session");
}
