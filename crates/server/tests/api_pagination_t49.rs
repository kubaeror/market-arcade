//! Task T49: shared pagination/cursor/filter envelopes, exact tape/candle
//! rollups, payload caps at 1k agents / 10k prints and projection counters.

#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use domain::enums::{ContactId, Venue};
use engine::cow;
use engine::market::Candle;
use engine::tape::{TAPE_ROLLUP_BUCKET_MS, TapePrintInput};
use serde_json::json;

async fn get(app: &Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

async fn get_cookie(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await
}

async fn unlock_cipher(state: &server::state::AppState, profile: &str) {
    let mut world = state.world.lock().await;
    let entry = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&ContactId::CipherNowak)
        .expect("cipher");
    entry.unlocked = true;
    entry.level = 1;
}

fn tape_print(index: u64, _t_ms: i64, qty: u64, price: i64) -> TapePrintInput {
    TapePrintInput {
        sku: "sticker-34_stack".to_string(),
        qty,
        unit_price_cents: price,
        gross_cents: price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
        venue: Venue::Market,
        buyer_id: "buyer".to_string(),
        seller_id: "seller".to_string(),
        side: Some(if index.is_multiple_of(2) {
            engine::market::OrderSide::Buy
        } else {
            engine::market::OrderSide::Sell
        }),
        trade_id: Some(index),
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    }
}

#[tokio::test]
async fn shared_cursor_envelope_validation_and_pagination_across_routes() {
    let (app, state) = test_app(4901).await;
    let alice = create_profile(&app, "Pager Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    unlock_cipher(&state, &alice).await;

    // Invalid cursors/limits produce structured 400 invalid_request everywhere.
    for uri in [
        "/api/actors?limit=0",
        "/api/actors?cursor=bad%20cursor",
        "/api/agents?limit=0",
        "/api/agents?cursor=bad%20cursor",
        "/api/exchange/partners?limit=0",
        "/api/exchange/partners?cursor=bad%20cursor",
        "/api/leaderboard?limit=0",
        "/api/leaderboard?cursor=bad%20cursor",
        "/api/exchange/offers?cursor=nope",
        "/api/exchange/offers?cursor=p%3A999999999999999999999999",
        "/api/exchange/trade/items?cursor=nope",
        "/api/vault/intake?cursor=nope",
        "/api/market/items?cursor=nope",
        "/api/vault/items?cursor=nope",
        "/api/tape?limit=0",
        "/api/tape?cursor=bad%20cursor",
        "/api/tape?rollup_ms=123",
        "/api/market/items/sticker-34_stack/candles?limit=0",
        "/api/market/items/sticker-34_stack/candles?cursor=bad%20cursor",
        "/api/market/items/sticker-34_stack/candles?bucket_ticks=0",
        "/api/market/items/sticker-34_stack/trades?cursor=bad%20cursor",
        "/api/quiet/indications?limit=0",
        "/api/quiet/indications?cursor=nope",
        "/api/quiet/history?cursor=bad%20cursor",
        "/api/quiet/deals?cursor=bad%20cursor",
        "/api/quiet/counterparties?cursor=bad%20cursor",
        "/api/lots?limit=0",
        "/api/lots?cursor=nope",
        "/api/predictions?limit=0",
        "/api/predictions?cursor=nope",
        "/api/predictions/positions?cursor=nope",
        "/api/news?cursor=nope",
        "/api/news?per_page=0",
        "/api/gazette?cursor=nope",
        "/api/wires?limit=0",
        "/api/wires?cursor=nope",
        "/api/rivals?cursor=bad%20cursor",
        "/api/rivals?status=bogus",
        "/api/portfolio/history?cursor=nope",
        "/api/trade-journal?cursor=nope",
        "/api/me/notifications?cursor=nope",
        "/api/me/notifications?limit=0",
    ] {
        let response = get_cookie(&app, uri, &cookie).await;
        assert_eq!(response.status, StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(
            response.json["error"]["code"], "invalid_request",
            "{uri}: {}",
            response.json
        );
        if uri.contains("cursor=") {
            assert_eq!(response.json["error"]["message"], "invalid cursor", "{uri}");
        }
    }

    // Capped limits and additive envelope fields.
    let actors = get(&app, "/api/actors?limit=9999").await;
    assert_eq!(actors.status, StatusCode::OK);
    assert_eq!(actors.json["limit"], 200);
    let agents = get(&app, "/api/agents?limit=9999").await;
    assert_eq!(agents.status, StatusCode::OK);
    assert_eq!(agents.json["limit"], 100);
    let leaderboard = get(&app, "/api/leaderboard?limit=9999").await;
    assert_eq!(leaderboard.status, StatusCode::OK);
    assert_eq!(leaderboard.json["limit"], 200);
    let tape = get(&app, "/api/tape?limit=9999").await;
    assert_eq!(tape.status, StatusCode::OK);
    assert_eq!(tape.json["limit"], 200);
    let market = get(&app, "/api/market/items?limit=9999").await;
    assert_eq!(market.status, StatusCode::OK);
    assert_eq!(market.json["per_page"], 100);
    let vault = get(&app, "/api/vault/items?limit=9999").await;
    assert_eq!(vault.status, StatusCode::OK);
    assert_eq!(vault.json["per_page"], 100);

    // Market items cursor pages are deterministic, non-overlapping and stable.
    let first = get(&app, "/api/market/items?limit=2&sort=best_price").await;
    assert_eq!(first.status, StatusCode::OK);
    let first_items = first.json["items"].as_array().expect("market items");
    assert_eq!(first_items.len(), 2);
    let next_cursor = first.json["next_cursor"].as_str().expect("next cursor");
    assert!(next_cursor.starts_with("p:"), "offset cursor {next_cursor}");
    let second = get(
        &app,
        &format!("/api/market/items?limit=2&sort=best_price&cursor={next_cursor}"),
    )
    .await;
    assert_eq!(second.status, StatusCode::OK);
    let second_items = second.json["items"]
        .as_array()
        .expect("second market items");
    assert_eq!(second_items.len(), 2);
    let first_skus: Vec<&str> = first_items
        .iter()
        .map(|item| item["sku"].as_str().unwrap())
        .collect();
    assert!(
        second_items
            .iter()
            .all(|item| !first_skus.contains(&item["sku"].as_str().unwrap()))
    );
    assert_eq!(second.json["page"], 2);

    // Vault items cursor pages also do not overlap.
    let vault_first = get(&app, "/api/vault/items?limit=2").await;
    let vault_cursor = vault_first.json["next_cursor"]
        .as_str()
        .expect("vault cursor");
    let vault_second = get(
        &app,
        &format!("/api/vault/items?limit=2&cursor={vault_cursor}"),
    )
    .await;
    assert_eq!(vault_second.status, StatusCode::OK);
    assert_eq!(vault_second.json["page"], 2);
    let vault_first_skus: Vec<&str> = vault_first.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["sku"].as_str().unwrap())
        .collect();
    assert!(
        vault_second.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| !vault_first_skus.contains(&item["sku"].as_str().unwrap()))
    );

    // Auth-scoped empty lists still expose the shared envelope.
    for uri in [
        "/api/quiet/indications?limit=1",
        "/api/quiet/history?limit=1",
        "/api/quiet/deals?limit=1",
        "/api/quiet/counterparties?limit=1",
        "/api/lots?limit=1",
        "/api/predictions?limit=1",
        "/api/predictions/positions?limit=1",
        "/api/news?limit=1",
        "/api/gazette?limit=1",
        "/api/wires?limit=1",
        "/api/portfolio/history?limit=1",
        "/api/trade-journal?limit=1",
        "/api/me/notifications?limit=1",
    ] {
        let response = get_cookie(&app, uri, &cookie).await;
        assert_eq!(response.status, StatusCode::OK, "{uri}: {}", response.json);
        assert_eq!(response.json["limit"], 1, "{uri}");
        assert!(
            response.json["items"].is_array(),
            "{uri} missing items array"
        );
        assert!(response.json["total"].is_number(), "{uri} missing total");
    }
    let rivals = get_cookie(&app, "/api/rivals?limit=1", &cookie).await;
    assert_eq!(rivals.status, StatusCode::OK);
    assert_eq!(rivals.json["limit"], 1);
    assert!(rivals.json["rivals"].is_array());
    assert!(rivals.json["rivals"].as_array().unwrap().len() <= 1);
    assert!(rivals.json["total"].is_number());

    // Exchange offers cursor is validated and its envelope is bounded.
    let offers = get_cookie(&app, "/api/exchange/offers?limit=1", &cookie).await;
    assert_eq!(offers.status, StatusCode::OK);
    assert_eq!(offers.json["limit"], 1);
    assert!(offers.json["items"].is_array());
    let bad_offer_cursor = get_cookie(&app, "/api/exchange/offers?cursor=nope", &cookie).await;
    assert_eq!(bad_offer_cursor.status, StatusCode::BAD_REQUEST);

    // Exchange Trade inventory and Vault intake share the cursor/page contract.
    let trade = get(&app, "/api/exchange/trade/items?limit=1").await;
    assert_eq!(trade.status, StatusCode::OK);
    assert_eq!(trade.json["limit"], 1);
    assert_eq!(trade.json["per_page"], 1);
    assert!(trade.json["next_cursor"].is_null() || trade.json["next_cursor"].is_string());
    let intake = get(&app, "/api/vault/intake?limit=1").await;
    assert_eq!(intake.status, StatusCode::OK);
    assert_eq!(intake.json["per_page"], 1);
    assert!(intake.json["next_cursor"].is_null() || intake.json["next_cursor"].is_string());
}

#[tokio::test]
async fn notifications_and_portfolio_history_page_with_cursors_and_filters() {
    let (app, state) = test_app(4902).await;
    let alice = create_profile(&app, "History Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let notification_ids = {
        let mut world = state.world.lock().await;
        let profile = world.profile_mut(&alice).expect("profile");
        for index in 0..5_u64 {
            let id = profile.push_notification(
                1_000 + i64::try_from(index).unwrap_or(0),
                1_000 + i64::try_from(index).unwrap_or(0),
                "test",
                &format!("Title {index}"),
                &format!("Message body {index}"),
            );
            if index == 1 {
                let _ = profile.mark_notifications_read(false, &[id], 2_000);
            }
        }
        // Append deterministic net-worth samples (engine keeps bounded history).
        for index in 0..5_i64 {
            profile.record_net_worth_point(1_000 + index * 1_000, index * 100, index * 50, 0);
        }
        profile
            .notifications
            .iter()
            .map(|n| n.id)
            .collect::<Vec<_>>()
    };

    let first = get_cookie(&app, "/api/me/notifications?limit=2", &cookie).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.json["limit"], 2);
    assert_eq!(first.json["items"].as_array().unwrap().len(), 2);
    assert_eq!(
        first.json["items"][0]["id"],
        json!(*notification_ids.last().unwrap())
    );
    assert_eq!(first.json["unread_count"], 4);
    let cursor = first.json["next_cursor"].as_str().expect("cursor");
    let second = get_cookie(
        &app,
        &format!("/api/me/notifications?limit=2&cursor={cursor}"),
        &cookie,
    )
    .await;
    assert_eq!(second.status, StatusCode::OK);
    let first_ids: Vec<u64> = first.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_u64().unwrap())
        .collect();
    assert!(
        second.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| !first_ids.contains(&item["id"].as_u64().unwrap()))
    );
    let unread = get_cookie(&app, "/api/me/notifications?unread=true", &cookie).await;
    assert_eq!(unread.json["total"], 4);
    let search = get_cookie(&app, "/api/me/notifications?query=body%203", &cookie).await;
    assert_eq!(search.json["total"], 1);
    let kind = get_cookie(&app, "/api/me/notifications?kind=other", &cookie).await;
    assert_eq!(kind.json["total"], 0);

    let history = get_cookie(&app, "/api/portfolio/history?limit=2", &cookie).await;
    assert_eq!(history.status, StatusCode::OK);
    assert_eq!(history.json["items"].as_array().unwrap().len(), 2);
    assert_eq!(history.json["limit"], 2);
    let total = history.json["total"].as_u64().expect("total");
    assert!(total >= 5);
    let history_cursor = history.json["next_cursor"]
        .as_str()
        .expect("history cursor");
    let next = get_cookie(
        &app,
        &format!("/api/portfolio/history?limit=2&cursor={history_cursor}"),
        &cookie,
    )
    .await;
    assert_eq!(next.status, StatusCode::OK);
    assert_eq!(next.json["items"].as_array().unwrap().len(), 2);
    let first_times: Vec<i64> = history.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["world_time_ms"].as_i64().unwrap())
        .collect();
    assert!(
        next.json["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| !first_times.contains(&row["world_time_ms"].as_i64().unwrap()))
    );
}

#[tokio::test]
async fn tape_rollups_and_candles_http_exact_at_ten_thousand_prints_and_capped_payloads() {
    let (app, state) = test_app(4903).await;
    let sku = "sticker-34_stack";
    let mut expected_qty = 0_u64;
    let mut expected_gross = 0_i64;
    let mut expected_prints = 0_u64;
    {
        let mut world = state.world.lock().await;
        let base = world.world_time_ms - world.world_time_ms.rem_euclid(TAPE_ROLLUP_BUCKET_MS);
        for bucket in 0..5_i64 {
            world.world_time_ms = base + bucket * TAPE_ROLLUP_BUCKET_MS + 1_000;
            let at_ms = world.world_time_ms;
            for index in 0..2_000_u64 {
                let qty = 1 + (index % 3);
                let price = 1_000 + i64::try_from(index % 17).unwrap_or(0);
                let _ = world.record_tape_print(tape_print(index, at_ms, qty, price));
                expected_prints += 1;
                expected_qty += qty;
                expected_gross += price * i64::try_from(qty).unwrap_or(0);
            }
        }
        // Deterministic candle source (120 five-minute bars) with exact totals.
        let tick_ms = world.rules.tick_ms.max(1);
        let state_market = world.market.ensure_state(sku).expect("market state");
        state_market.candles = (1..=120_u64)
            .map(|tick| Candle {
                tick,
                start_ms: i64::try_from(tick).unwrap_or(0) * tick_ms,
                open_cents: 1_000 + i64::try_from(tick).unwrap_or(0),
                high_cents: 1_010 + i64::try_from(tick).unwrap_or(0),
                low_cents: 990 + i64::try_from(tick).unwrap_or(0),
                close_cents: 1_005 + i64::try_from(tick).unwrap_or(0),
                volume_qty: tick,
                volume_gross_cents: 2_000,
                trades: 2,
            })
            .collect();
    }
    assert_eq!(expected_prints, 10_000);

    let tape = get(
        &app,
        "/api/tape?limit=100&rollup_ms=300000&include_rollups=true",
    )
    .await;
    assert_eq!(tape.status, StatusCode::OK);
    assert_eq!(tape.json["items"].as_array().unwrap().len(), 100);
    assert_eq!(tape.json["limit"], 100);
    assert_eq!(tape.json["rollup_bucket_ms"], TAPE_ROLLUP_BUCKET_MS);
    let rollups = tape.json["rollups"].as_array().expect("rollups");
    assert_eq!(rollups.len(), 5);
    let sum_prints: u64 = rollups.iter().map(|r| r["prints"].as_u64().unwrap()).sum();
    let sum_qty: u64 = rollups.iter().map(|r| r["qty"].as_u64().unwrap()).sum();
    let sum_gross: i64 = rollups
        .iter()
        .map(|r| r["gross_cents"].as_i64().unwrap())
        .sum();
    assert_eq!(sum_prints, expected_prints);
    assert_eq!(sum_qty, expected_qty);
    assert_eq!(sum_gross, expected_gross);
    let tape_bytes = serde_json::to_vec(&tape.json).unwrap().len();
    assert!(tape_bytes < 1_000_000, "tape payload {tape_bytes} bytes");

    let candles = get(
        &app,
        &format!("/api/market/items/{sku}/candles?interval=5m&limit=10&bucket_ticks=2"),
    )
    .await;
    assert_eq!(candles.status, StatusCode::OK);
    assert_eq!(candles.json["limit"], 10);
    assert_eq!(candles.json["rollup_bucket_ticks"], 2);
    let items = candles.json["items"].as_array().expect("candles");
    assert_eq!(items.len(), 10);
    let volume: u64 = items
        .iter()
        .map(|c| c["volume_qty"].as_u64().unwrap())
        .sum();
    let gross: i64 = items
        .iter()
        .map(|c| c["volume_gross_cents"].as_i64().unwrap())
        .sum();
    let trades: u64 = items.iter().map(|c| c["trades"].as_u64().unwrap()).sum();
    assert_eq!(candles.json["volume_qty"], volume);
    assert_eq!(candles.json["volume_gross_cents"], gross);
    assert_eq!(candles.json["trades"], trades);
    let source_count = candles.json["source_count"].as_u64().unwrap();
    assert!(source_count >= 10);
    assert_eq!(gross, 2_000 * i64::try_from(source_count).unwrap());
    assert_eq!(trades, 2 * source_count);
    assert!(candles.json["next_cursor"].as_str().is_some());
    let older = get(
        &app,
        &format!(
            "/api/market/items/{sku}/candles?interval=5m&limit=10&bucket_ticks=2&cursor={}",
            candles.json["next_cursor"].as_str().unwrap()
        ),
    )
    .await;
    assert_eq!(older.status, StatusCode::OK);
    assert_eq!(older.json["items"].as_array().unwrap().len(), 10);
}

#[tokio::test]
async fn read_projections_avoid_world_clone_serialize_and_cache_projection_bytes() {
    let (app, state) = test_app(4904).await;
    {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        world.ensure_bots_initialized(now);
    }
    let profile = create_profile(&app, "Projection Viewer", "standard").await;
    let (cookie, _) = select_profile(&app, &profile, false).await;
    let full_serializes_before = state.persistence_metrics().full_snapshot_serializes;
    let clones_before = cow::clone_count();
    let serializes_before = cow::serialize_count();
    for uri in [
        "/api/actors?limit=5",
        "/api/leaderboard?limit=5",
        "/api/agents?limit=5",
        "/api/rivals?limit=5",
        "/api/tape?limit=5",
        "/api/market/items?per_page=2",
        "/api/vault/items?per_page=2",
    ] {
        let response = get_cookie(&app, uri, &cookie).await;
        assert_eq!(response.status, StatusCode::OK, "{uri}: {}", response.json);
    }
    assert_eq!(
        cow::clone_count(),
        clones_before,
        "read projections must not clone the full world"
    );
    assert_eq!(
        cow::serialize_count(),
        serializes_before,
        "read projections must not serialize world partitions"
    );
    assert_eq!(
        state.persistence_metrics().full_snapshot_serializes,
        full_serializes_before,
        "read projections must not trigger snapshot serialization"
    );

    let before = state.projection_metrics();
    let first = get(&app, "/api/actors?limit=6").await;
    let second = get(&app, "/api/actors?limit=6").await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(first.json, second.json);
    let after = state.projection_metrics();
    assert!(
        after.hits > before.hits,
        "second actors read is a cache hit"
    );
    assert!(
        after.bytes_serialized > before.bytes_serialized,
        "miss serialized projection bytes"
    );
    assert!(after.entries >= 1);
    assert!(after.entries <= server::projection::MAX_PROJECTION_CACHE_ENTRIES);
    assert!(after.cached_bytes <= server::projection::MAX_PROJECTION_CACHE_BYTES);

    let metrics = get(&app, "/api/metrics").await;
    assert_eq!(metrics.status, StatusCode::OK);
    assert!(
        metrics.json["projection"]["cache_hits"]
            .as_u64()
            .unwrap_or(0)
            >= 1
    );
    assert!(metrics.json["projection"]["builds"].as_u64().unwrap_or(0) >= 1);
    assert!(metrics.json["sse"]["coalesced_events_total"].is_number());
    assert_eq!(
        cow::clone_count(),
        clones_before,
        "cache hits must stay clone-free"
    );
}

#[tokio::test]
async fn one_thousand_agent_fixture_reads_are_bounded_capped_payloads() {
    let (app, state) = test_app(4905).await;
    {
        let mut world = state.world.lock().await;
        world.rules.make_mut().simulation.population.enabled = true;
        let now = world.world_time_ms;
        assert!(world.initialize_agent_population(now, false));
        assert_eq!(world.active_agent_count(), 1_000);
    }
    let profile = create_profile(&app, "Scale Viewer", "standard").await;
    let (cookie, _) = select_profile(&app, &profile, false).await;
    let clones_before = cow::clone_count();
    let serializes_before = cow::serialize_count();

    let agents = get(&app, "/api/agents?limit=100").await;
    assert_eq!(agents.status, StatusCode::OK);
    assert_eq!(agents.json["items"].as_array().unwrap().len(), 100);
    assert!(agents.json["total"].as_u64().unwrap() >= 1_000);
    assert!(serde_json::to_vec(&agents.json).unwrap().len() < 3_000_000);

    let actors = get(&app, "/api/actors?limit=200").await;
    assert_eq!(actors.status, StatusCode::OK);
    assert_eq!(actors.json["items"].as_array().unwrap().len(), 200);
    assert!(actors.json["total"].as_u64().unwrap() >= 1_000);
    assert!(serde_json::to_vec(&actors.json).unwrap().len() < 3_000_000);

    let leaderboard = get(&app, "/api/leaderboard?type=bots&limit=200").await;
    assert_eq!(leaderboard.status, StatusCode::OK);
    assert_eq!(leaderboard.json["items"].as_array().unwrap().len(), 200);
    assert!(leaderboard.json["total"].as_u64().unwrap() >= 1_000);
    assert!(serde_json::to_vec(&leaderboard.json).unwrap().len() < 3_000_000);

    let rivals = get_cookie(&app, "/api/rivals?limit=50", &cookie).await;
    assert_eq!(rivals.status, StatusCode::OK);
    assert!(rivals.json["rivals"].as_array().unwrap().len() <= 50);
    assert!(rivals.json["next_cursor"].is_null() || rivals.json["next_cursor"].is_string());
    assert!(serde_json::to_vec(&rivals.json).unwrap().len() < 3_000_000);

    assert_eq!(cow::clone_count(), clones_before);
    assert_eq!(cow::serialize_count(), serializes_before);
}
