//! Compact full-catalog Screener query endpoint tests: row parity, filters,
//! sorts, pagination, saved-screen summaries, ETag/cache semantics and
//! validation errors.

mod common;

use std::sync::atomic::Ordering;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use serde_json::{Value, json};

async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

fn pct(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len() * 2);
    for byte in raw.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(char::from(byte));
        } else {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "%{byte:02X}");
        }
    }
    out
}

fn conditions_query(conditions: &Value) -> String {
    pct(&serde_json::to_string(conditions).expect("serialize conditions"))
}

fn screener_uri(query: &str) -> String {
    format!("/api/screener?{query}")
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn screener_rows_match_market_consensus_and_intake_contracts() {
    let (app, _state) = test_app(301).await;
    let first = get(&app, "/api/screener").await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.json["page"], 1);
    assert_eq!(first.json["per_page"], 50);
    assert_eq!(first.json["total"], 4081);
    assert_eq!(first.json["market_count"], 4081);
    assert_eq!(first.json["total_pages"], 82);
    assert_eq!(first.json["items"].as_array().map(Vec::len), Some(50));
    assert_eq!(first.json["screens"], json!([]));

    let consensus_count = get(&app, "/api/analyst/consensus?per_page=1").await;
    assert_eq!(
        first.json["consensus_count"], consensus_count.json["total"],
        "screener consensus_count must match the filtered analyst consensus endpoint"
    );
    assert_eq!(first.json["consensus_count"], first.json["total"]);
    assert_eq!(consensus_count.json["total"], 4081);

    for sku in ["sticker-34_stack", "skin-24736fc09703_fn_normal"] {
        let market = get(&app, &format!("/api/market/items?search={sku}&per_page=10")).await;
        let market_row = market.json["items"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["sku"] == sku))
            .expect("market row");
        let consensus = get(&app, &format!("/api/analyst/consensus?sku={sku}")).await;
        let consensus_row = consensus.json["items"]
            .as_array()
            .and_then(|items| items.first())
            .expect("consensus row");
        let intake = get(&app, &format!("/api/vault/intake?skus={sku}")).await;
        let intake_row = intake.json["items"]
            .as_array()
            .and_then(|items| items.first())
            .expect("intake row");
        let screener = get(&app, &format!("/api/screener?search={sku}&per_page=10")).await;
        assert_eq!(screener.status, StatusCode::OK);
        let row = screener.json["items"]
            .as_array()
            .and_then(|items| items.iter().find(|item| item["sku"] == sku))
            .expect("screener row");

        let expected_price = market_row["best_ask_cents"]
            .as_i64()
            .unwrap_or_else(|| market_row["reference_price_cents"].as_i64().expect("ref"));
        assert_eq!(row["name"], market_row["name"]);
        assert_eq!(row["image"], market_row["image"]);
        assert_eq!(row["category"], market_row["category"]);
        assert_eq!(row["category_name"], market_row["category_name"]);
        assert_eq!(row["rarity"], market_row["rarity"]);
        assert_eq!(row["rarity_name"], market_row["rarity_name"]);
        assert_eq!(row["rarity_color"], market_row["rarity_color"]);
        assert_eq!(row["price_cents"], expected_price);
        assert_eq!(
            row["reference_price_cents"],
            market_row["reference_price_cents"]
        );
        assert_eq!(row["fvm_cents"], market_row["fvm_cents"]);
        assert_eq!(
            row["discount_vs_reference_bps"],
            market_row["discount_vs_reference_bps"]
        );
        assert_eq!(row["spread_bps"], market_row["spread_bps"]);
        assert_eq!(row["change_24h_bps"], market_row["change_24h_bps"]);
        assert_eq!(row["change_7d_bps"], market_row["change_7d_bps"]);
        assert_eq!(
            row["volume_24h_gross_cents"],
            market_row["volume_24h_gross_cents"]
        );
        assert_eq!(row["demand_label"], market_row["demand"]["label"]);
        assert_eq!(row["demand_score_bps"], market_row["demand"]["score_bps"]);
        assert_eq!(row["confidence_bps"], market_row["confidence_bps"]);
        assert_eq!(row["intake_state"], intake_row["intake_state"]);
        assert_eq!(row["vault_demand_label"], intake_row["demand_label"]);
        assert_eq!(
            row["consensus_median_target_cents"],
            consensus_row["median_target_cents"]
        );
        assert_eq!(
            row["consensus_expected_change_bps"],
            consensus_row["expected_change_bps"]
        );
        assert_eq!(row["consensus_bullish_bps"], consensus_row["bullish_bps"]);
        assert_eq!(
            row["consensus_confidence_bps"],
            consensus_row["confidence_bps"]
        );
        assert_eq!(
            row["consensus_low_target_cents"],
            consensus_row["low_target_cents"]
        );
        assert_eq!(
            row["consensus_high_target_cents"],
            consensus_row["high_target_cents"]
        );
    }
}

#[tokio::test]
async fn screener_sorts_and_pagination_match_market_item_order() {
    let (app, _state) = test_app(302).await;
    for sort in [
        "best_price",
        "price_asc",
        "price_desc",
        "biggest_discount",
        "biggest_spread",
        "newly_listed",
        "top_volume",
        "below_steam",
        "price_to_steam_asc",
    ] {
        for page in [1, 2] {
            let market = get(
                &app,
                &format!("/api/market/items?sort={sort}&per_page=100&page={page}"),
            )
            .await;
            let screener = get(
                &app,
                &format!("/api/screener?sort={sort}&per_page=100&page={page}"),
            )
            .await;
            assert_eq!(screener.status, StatusCode::OK, "sort {sort} page {page}");
            let market_skus: Vec<&str> = market.json["items"]
                .as_array()
                .expect("market items")
                .iter()
                .filter_map(|item| item["sku"].as_str())
                .collect();
            let screener_skus: Vec<&str> = screener.json["items"]
                .as_array()
                .expect("screener items")
                .iter()
                .filter_map(|item| item["sku"].as_str())
                .collect();
            assert_eq!(screener_skus, market_skus, "sort {sort} page {page}");
        }
    }
    let page_high = get(&app, "/api/screener?per_page=100&page=999").await;
    assert_eq!(page_high.status, StatusCode::OK);
    assert_eq!(page_high.json["total_pages"], 41);
    assert_eq!(page_high.json["items"], json!([]));
    let clamped = get(&app, "/api/screener?per_page=1000").await;
    assert_eq!(clamped.json["per_page"], 100);
    let minimum = get(&app, "/api/screener?per_page=0").await;
    assert_eq!(minimum.json["per_page"], 1);
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn screener_conditions_search_saved_screens_and_alerts_summary() {
    let (app, _state) = test_app(303).await;
    let baseline = get(
        &app,
        "/api/screener?search=Sticker%20%7C%20Banana&per_page=10",
    )
    .await;
    assert_eq!(baseline.status, StatusCode::OK);
    let baseline_total = baseline.json["total"].as_u64().expect("total");
    assert!(baseline_total >= 1);
    let baseline_items = baseline.json["items"].as_array().expect("items");
    let sample = &baseline_items[0];
    let sample_sku = sample["sku"].as_str().expect("sku").to_string();
    let sample_price = sample["price_cents"].as_i64().expect("price");

    let eq_conditions = json!([
        {"field": "price_cents", "op": "eq", "value": sample_price.to_string()},
        {"field": "category", "op": "contains", "value": "stick"}
    ]);
    let narrowed = get(
        &app,
        &screener_uri(&format!(
            "search=Sticker%20%7C%20Banana&per_page=10&logic=and&conditions={}",
            conditions_query(&eq_conditions)
        )),
    )
    .await;
    assert_eq!(narrowed.status, StatusCode::OK);
    assert!(narrowed.json["total"].as_u64().unwrap_or(0) >= 1);
    assert!(
        narrowed.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| item["price_cents"] == sample_price
                && item["category"]
                    .as_str()
                    .is_some_and(|category| category.contains("stick")))
    );

    // OR logic: matching condition plus impossible condition still finds the sample.
    let or_conditions = json!([
        {"field": "price_cents", "op": "eq", "value": sample_price.to_string()},
        {"field": "spread_bps", "op": "eq", "value": "-1"}
    ]);
    let or_result = get(
        &app,
        &screener_uri(&format!(
            "search=Sticker%20%7C%20Banana&per_page=10&logic=or&conditions={}",
            conditions_query(&or_conditions)
        )),
    )
    .await;
    assert_eq!(or_result.status, StatusCode::OK);
    assert!(
        or_result.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|item| item["sku"] == sample_sku)
    );

    // Blank condition values are ignored like the web evaluator.
    let blank = json!([{"field": "price_cents", "op": "gte", "value": "   "}]);
    let blank_result = get(
        &app,
        &screener_uri(&format!(
            "search=Sticker%20%7C%20Banana&per_page=10&conditions={}",
            conditions_query(&blank)
        )),
    )
    .await;
    assert_eq!(blank_result.json["total"], baseline_total);

    // Numeric non-finite/invalid target never matches.
    let invalid_number = json!([{"field": "price_cents", "op": "gte", "value": "abc"}]);
    let invalid_number_result = get(
        &app,
        &screener_uri(&format!(
            "conditions={}&per_page=10",
            conditions_query(&invalid_number)
        )),
    )
    .await;
    assert_eq!(invalid_number_result.json["total"], 0);

    // Numeric contains matches decimal string form.
    let contains_number = json!([
        {"field": "price_cents", "op": "contains", "value": sample_price.to_string()}
    ]);
    let contains_result = get(
        &app,
        &screener_uri(&format!(
            "search=Sticker%20%7C%20Banana&per_page=10&conditions={}",
            conditions_query(&contains_number)
        )),
    )
    .await;
    assert!(
        contains_result.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .any(|item| item["sku"] == sample_sku)
    );

    // Saved screens return counts and optional SKU lists in request order.
    let screen_conditions = json!([
        {"field": "category", "op": "eq", "value": "stickers"}
    ]);
    let screens = json!([
        {
            "id": "alert_screen",
            "logic": "and",
            "conditions": screen_conditions,
            "include_skus": true
        },
        {
            "id": "all_screen",
            "logic": "or",
            "conditions": [],
            "include_skus": false
        }
    ]);
    let screens_result = get(
        &app,
        &screener_uri(&format!(
            "per_page=10&screens={}",
            pct(&serde_json::to_string(&screens).expect("screens"))
        )),
    )
    .await;
    assert_eq!(screens_result.status, StatusCode::OK);
    let screen_rows = screens_result.json["screens"].as_array().expect("screens");
    assert_eq!(screen_rows.len(), 2);
    assert_eq!(screen_rows[0]["id"], "alert_screen");
    let sticker_total = get(
        &app,
        &screener_uri(&format!(
            "per_page=1&conditions={}",
            conditions_query(&screen_conditions)
        )),
    )
    .await;
    assert_eq!(screen_rows[0]["total"], sticker_total.json["total"]);
    let skus = screen_rows[0]["skus"].as_array().expect("skus");
    assert_eq!(
        skus.len() as u64,
        screen_rows[0]["total"].as_u64().expect("total")
    );
    assert!(skus.iter().all(|sku| sku.as_str().is_some()));
    assert_eq!(screen_rows[1]["id"], "all_screen");
    assert_eq!(screen_rows[1]["total"], 4081);
    assert!(screen_rows[1].get("skus").is_none());

    // Screen SKU order follows canonical top_volume row order.
    let sticker_page = get(
        &app,
        &screener_uri(&format!(
            "per_page=100&conditions={}",
            conditions_query(&screen_conditions)
        )),
    )
    .await;
    let page_skus: Vec<&str> = sticker_page.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .take(10)
        .filter_map(|item| item["sku"].as_str())
        .collect();
    let screen_skus: Vec<&str> = skus.iter().take(10).filter_map(Value::as_str).collect();
    assert_eq!(screen_skus, page_skus);
}

#[tokio::test]
async fn screener_saved_screen_sku_budget_and_evaluation_work_are_bounded() {
    let (app, _state) = test_app(306).await;
    let screens: Vec<Value> = (0..8)
        .map(|index| {
            json!({
                "id": format!("s{index}"),
                "logic": "and",
                "conditions": [],
                "include_skus": true
            })
        })
        .collect();
    let response = get(
        &app,
        &screener_uri(&format!(
            "per_page=1&screens={}",
            pct(&serde_json::to_string(&screens).expect("screens"))
        )),
    )
    .await;
    assert_eq!(response.status, StatusCode::OK);
    let results = response.json["screens"].as_array().expect("screens");
    assert_eq!(results.len(), 8);
    let mut returned_skus = 0usize;
    for (index, result) in results.iter().enumerate() {
        assert_eq!(result["total"], 4081);
        let skus = result["skus"].as_array().expect("skus");
        returned_skus += skus.len();
        if index == 0 {
            assert_eq!(skus.len(), 4081);
            assert!(result.get("skus_truncated").is_none());
        } else if index == 1 {
            assert_eq!(skus.len(), 919);
            assert_eq!(result["skus_truncated"], true);
        } else {
            assert_eq!(skus.len(), 0);
            assert_eq!(result["skus_truncated"], true);
        }
    }
    assert_eq!(returned_skus, 5_000);
    let encoded = serde_json::to_vec(&response.json).expect("encode response");
    assert!(
        encoded.len() < 1_000_000,
        "bounded screen sku response grew to {} bytes",
        encoded.len()
    );

    let too_many: Vec<Value> = (0..9)
        .map(|index| {
            json!({
                "id": format!("s{index}"),
                "logic": "and",
                "conditions": [],
                "include_skus": false
            })
        })
        .collect();
    let rejected = get(
        &app,
        &screener_uri(&format!(
            "screens={}",
            pct(&serde_json::to_string(&too_many).expect("screens"))
        )),
    )
    .await;
    assert_eq!(rejected.status, StatusCode::BAD_REQUEST);
    assert_eq!(rejected.json["error"]["code"], "invalid_request");
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn screener_conditional_get_cache_viewer_and_concurrency_semantics() {
    let (app, state) = test_app(304).await;
    let uri = "/api/screener?per_page=10&search=banana&conditions=%5B%7B%22field%22%3A%22price_cents%22%2C%22op%22%3A%22gte%22%2C%22value%22%3A%221%22%7D%5D";
    let first = get(&app, uri).await;
    assert_eq!(first.status, StatusCode::OK);
    let etag = first
        .headers
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .expect("etag")
        .to_string();
    assert!(etag.starts_with('"') && etag.ends_with('"') && !etag.starts_with("W/"));
    assert_eq!(
        first
            .headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("public, no-cache, must-revalidate")
    );
    assert_eq!(
        first.headers.get("vary").and_then(|v| v.to_str().ok()),
        Some("Cookie")
    );
    let builds_after_first = state.read_model_builds.load(Ordering::Relaxed);
    let second = get(&app, uri).await;
    assert_eq!(second.json, first.json);
    assert_eq!(second.headers.get("etag"), first.headers.get("etag"));
    assert_eq!(
        state.read_model_builds.load(Ordering::Relaxed),
        builds_after_first
    );

    let cached = send_json(
        &app,
        Method::GET,
        uri,
        &[("If-None-Match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(cached.status, StatusCode::NOT_MODIFIED);
    assert_eq!(cached.json, Value::Null);
    assert_eq!(
        cached.headers.get("etag").and_then(|v| v.to_str().ok()),
        Some(etag.as_str())
    );
    assert_eq!(
        state.read_model_builds.load(Ordering::Relaxed),
        builds_after_first
    );
    let head_hit = send_json(
        &app,
        Method::HEAD,
        uri,
        &[("If-None-Match", etag.as_str())],
        None,
    )
    .await;
    assert_eq!(head_hit.status, StatusCode::NOT_MODIFIED);

    for variant in [
        "/api/screener?per_page=11&search=banana&conditions=%5B%7B%22field%22%3A%22price_cents%22%2C%22op%22%3A%22gte%22%2C%22value%22%3A%221%22%7D%5D",
        "/api/screener?per_page=10&page=2&search=banana&conditions=%5B%7B%22field%22%3A%22price_cents%22%2C%22op%22%3A%22gte%22%2C%22value%22%3A%221%22%7D%5D",
        "/api/screener?per_page=10&search=sticker&conditions=%5B%7B%22field%22%3A%22price_cents%22%2C%22op%22%3A%22gte%22%2C%22value%22%3A%221%22%7D%5D",
        "/api/screener?per_page=10&sort=price_asc&search=banana&conditions=%5B%7B%22field%22%3A%22price_cents%22%2C%22op%22%3A%22gte%22%2C%22value%22%3A%221%22%7D%5D",
        "/api/screener?per_page=10&logic=or&search=banana&conditions=%5B%7B%22field%22%3A%22price_cents%22%2C%22op%22%3A%22gte%22%2C%22value%22%3A%221%22%7D%5D",
    ] {
        let response = send_json(
            &app,
            Method::GET,
            variant,
            &[("If-None-Match", etag.as_str())],
            None,
        )
        .await;
        assert_eq!(response.status, StatusCode::OK, "variant {variant}");
        assert_ne!(
            response.headers.get("etag").and_then(|v| v.to_str().ok()),
            Some(etag.as_str())
        );
    }

    // Invalid query errors are never turned into 304.
    let bad = send_json(
        &app,
        Method::GET,
        "/api/screener?sort=nope",
        &[("If-None-Match", "*")],
        None,
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.json["error"]["code"], "invalid_sort");

    // Viewer adds profile-specific ETag/cache policy and rebuilds that viewer snapshot.
    let alice = create_profile(&app, "Alice Screener", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let anon_after = get(&app, uri).await;
    let with_alice = send_json(&app, Method::GET, uri, &[("Cookie", cookie.as_str())], None).await;
    assert_eq!(with_alice.status, StatusCode::OK);
    assert_ne!(
        with_alice.headers.get("etag").and_then(|v| v.to_str().ok()),
        anon_after.headers.get("etag").and_then(|v| v.to_str().ok())
    );
    assert_eq!(
        with_alice
            .headers
            .get("cache-control")
            .and_then(|v| v.to_str().ok()),
        Some("private, no-cache")
    );
    let alice_etag = with_alice
        .headers
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .expect("alice etag")
        .to_string();
    let alice_304 = send_json(
        &app,
        Method::GET,
        uri,
        &[("Cookie", cookie.as_str()), ("If-None-Match", &alice_etag)],
        None,
    )
    .await;
    assert_eq!(alice_304.status, StatusCode::NOT_MODIFIED);

    // Revision changes miss/rebuild; concurrent requests in one revision build once.
    {
        let mut world = state.world.lock().await;
        world.revision = world.revision.saturating_add(1);
    }
    let misses = get(&app, uri).await;
    assert_eq!(misses.status, StatusCode::OK);
    let new_etag = misses
        .headers
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .expect("new etag")
        .to_string();
    assert_ne!(new_etag, etag);
    {
        let mut world = state.world.lock().await;
        world.revision = world.revision.saturating_add(1);
    }
    let before_concurrent = state.read_model_builds.load(Ordering::Relaxed);
    let concurrent_uri = "/api/screener?per_page=25&search=banana";
    let (left, right) = tokio::join!(get(&app, concurrent_uri), get(&app, concurrent_uri));
    assert_eq!(left.status, StatusCode::OK);
    assert_eq!(right.status, StatusCode::OK);
    assert_eq!(left.json, right.json);
    assert_eq!(
        state.read_model_builds.load(Ordering::Relaxed),
        before_concurrent + 1
    );
}

#[tokio::test]
async fn screener_cache_invalidates_on_world_time_change_without_revision_bump() {
    let (app, state) = test_app(306).await;
    let uri = "/api/screener?per_page=5&search=banana";
    let first = get(&app, uri).await;
    assert_eq!(first.status, StatusCode::OK);
    let old_etag = first
        .headers
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .expect("etag")
        .to_string();
    let sku = first.json["items"][0]["sku"]
        .as_str()
        .expect("screened sku")
        .to_string();
    let builds_before = state.read_model_builds.load(Ordering::Relaxed);
    {
        let mut world = state.world.lock().await;
        let revision = world.revision;
        world.world_time_ms = world.world_time_ms.saturating_add(300_000);
        world.vault_ensure_sku_state(&sku).demand_bps = 12_345;
        assert_eq!(
            world.revision, revision,
            "test must keep revision unchanged"
        );
    }
    let second = send_json(
        &app,
        Method::GET,
        uri,
        &[("If-None-Match", old_etag.as_str())],
        None,
    )
    .await;
    assert_eq!(second.status, StatusCode::OK);
    assert_ne!(
        second.headers.get("etag").and_then(|v| v.to_str().ok()),
        Some(old_etag.as_str())
    );
    assert_eq!(second.json["items"][0]["sku"], sku);
    assert_eq!(second.json["items"][0]["demand_score_bps"], 12_345);
    assert!(
        state.read_model_builds.load(Ordering::Relaxed) > builds_before,
        "changed world time without revision bump must rebuild rows"
    );
}

#[tokio::test]
async fn screener_validates_query_parameters_and_bounds() {
    let (app, _state) = test_app(305).await;
    let cases = [
        ("/api/screener?logic=nope", "invalid_request"),
        ("/api/screener?conditions=not-json", "invalid_request"),
        (
            "/api/screener?conditions=%5B%7B%22field%22%3A%22nope%22%2C%22op%22%3A%22eq%22%2C%22value%22%3A%221%22%7D%5D",
            "invalid_request",
        ),
        (
            "/api/screener?conditions=%5B%7B%22field%22%3A%22price_cents%22%2C%22op%22%3A%22nope%22%2C%22value%22%3A%221%22%7D%5D",
            "invalid_request",
        ),
        ("/api/screener?page=abc", "invalid_request"),
        ("/api/screener?per_page=abc", "invalid_request"),
        ("/api/screener?sort=nope", "invalid_sort"),
        ("/api/screener?screens=not-json", "invalid_request"),
    ];
    for (uri, code) in cases {
        let response = get(&app, uri).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(response.json["error"]["code"], code, "{uri}");
    }

    let too_many_conditions: Vec<Value> = (0..33)
        .map(|_| json!({"field": "price_cents", "op": "gte", "value": "1"}))
        .collect();
    let too_many = get(
        &app,
        &screener_uri(&format!(
            "conditions={}",
            conditions_query(&json!(too_many_conditions))
        )),
    )
    .await;
    assert_eq!(too_many.status, StatusCode::BAD_REQUEST);
    assert_eq!(too_many.json["error"]["code"], "invalid_request");

    let duplicate_screens = json!([
        {"id": "dup", "logic": "and", "conditions": [], "include_skus": false},
        {"id": "dup", "logic": "and", "conditions": [], "include_skus": false}
    ]);
    let duplicate = get(
        &app,
        &screener_uri(&format!(
            "screens={}",
            pct(&serde_json::to_string(&duplicate_screens).expect("screens"))
        )),
    )
    .await;
    assert_eq!(duplicate.status, StatusCode::BAD_REQUEST);
    assert_eq!(duplicate.json["error"]["code"], "invalid_request");

    let too_many_screens: Vec<Value> = (0..9)
        .map(|index| {
            json!({
                "id": format!("s{index}"),
                "logic": "and",
                "conditions": [],
                "include_skus": false
            })
        })
        .collect();
    let too_many_screens_result = get(
        &app,
        &screener_uri(&format!(
            "screens={}",
            pct(&serde_json::to_string(&too_many_screens).expect("screens"))
        )),
    )
    .await;
    assert_eq!(too_many_screens_result.status, StatusCode::BAD_REQUEST);
    assert_eq!(
        too_many_screens_result.json["error"]["code"],
        "invalid_request"
    );

    let overlong_id = json!([{
        "id": "x".repeat(65),
        "logic": "and",
        "conditions": [],
        "include_skus": false
    }]);
    let overlong = get(
        &app,
        &screener_uri(&format!(
            "screens={}",
            pct(&serde_json::to_string(&overlong_id).expect("screens"))
        )),
    )
    .await;
    assert_eq!(overlong.status, StatusCode::BAD_REQUEST);
    assert_eq!(overlong.json["error"]["code"], "invalid_request");
}
