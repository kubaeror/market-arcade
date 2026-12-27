#![allow(clippy::too_many_lines)]

//! Task 9 HTTP integration tests: calendar, news/Gazette/wires, rivals,
//! challenges, analyst desk, league/leaderboard and world status extension.

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use domain::enums::{ObjectiveKind, Venue};
use engine::market::OrderSide;
use engine::progression::events::ProgressEvent;
use engine::tape::TapePrintInput;
use engine::world_events::news::sanitize_plain;
use serde_json::{Value, json};

async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, method, uri, &[("Cookie", cookie)], body).await,
        None => send_json(app, method, uri, &[], body).await,
    }
}

async fn get(app: &Router, uri: &str) -> TestResponse {
    send(app, Method::GET, uri, None, None).await
}

async fn get_cookie(app: &Router, uri: &str, cookie: &str) -> TestResponse {
    send(app, Method::GET, uri, Some(cookie), None).await
}

async fn post(app: &Router, uri: &str, cookie: Option<&str>, body: Value) -> TestResponse {
    send(app, Method::POST, uri, cookie, Some(body)).await
}

#[tokio::test]
async fn calendar_news_gazette_wires_route_flow_and_get_reads_are_read_only() {
    let (app, state) = test_app(91).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    // GET read-only lazy endpoints never change the revision/snapshot.
    let (revision_before, snapshot_before) = {
        let world = state.world.lock().await;
        (world.revision, world.to_snapshot_value().expect("snapshot"))
    };
    let calendar = get(&app, "/api/calendar").await;
    assert_eq!(calendar.status, StatusCode::OK);
    assert!(
        calendar.json["known_events"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    );
    assert!(calendar.json["macro_state"].is_object());
    assert!(calendar.json["prediction_schedules"].is_object());
    let status = get(&app, "/api/world/status").await;
    assert_eq!(status.status, StatusCode::OK);
    assert!(status.json["week_index"].is_number());
    assert!(status.json["macro_modifiers"].is_object());
    assert!(status.json["active_event_kinds"].is_array());
    let news = get(&app, "/api/news").await;
    assert_eq!(news.status, StatusCode::OK);
    assert!(news.json["items"].is_array());
    let gazette = get(&app, "/api/gazette").await;
    assert_eq!(gazette.status, StatusCode::OK);
    assert_eq!(gazette.json["current"]["issue_number"], 1);
    let preview = get(&app, "/api/gazette/1").await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["issue_number"], 1);
    assert_eq!(preview.json["title"], "The Vault Gazette");
    let wires = get(&app, "/api/wires").await;
    assert_eq!(wires.status, StatusCode::OK);
    assert!(
        wires.json["channels"]
            .as_array()
            .is_some_and(|a| a.len() == 4)
    );
    let bad_issue = get(&app, "/api/gazette/not-a-number").await;
    assert_eq!(bad_issue.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_issue.json["error"]["code"], "invalid_issue");
    let missing_issue = get(&app, "/api/gazette/9999").await;
    assert_eq!(missing_issue.status, StatusCode::NOT_FOUND);
    assert_eq!(missing_issue.json["error"]["code"], "gazette_not_found");
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, revision_before);
        assert_eq!(
            world.to_snapshot_value().expect("snapshot"),
            snapshot_before
        );
    }

    // Script a world event, rumor and big print via engine hooks.
    let event_id = {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        let event = world
            .trigger_event_template("evt_capsule_flood", "test", now)
            .expect("event");
        let event_id = event.id.clone();
        let next = now + 600_000;
        world.world_time_ms = next;
        let sku = world.market.seeds.keys().next().cloned().expect("sku");
        let _ = world.record_tape_print(TapePrintInput {
            sku,
            qty: 10,
            unit_price_cents: 50_000,
            gross_cents: 500_000,
            venue: Venue::Market,
            buyer_id: alice.clone(),
            seller_id: "bot_nova_liquidity_group".to_string(),
            side: Some(OrderSide::Buy),
            trade_id: None,
            order_id: None,
            maker_order_id: None,
            related_ids: Vec::new(),
            fee_cents: 0,
        });
        world.on_day_boundary(next);
        world.on_world_events_tick(next);
        event_id
    };
    let news = get(&app, &format!("/api/news?event_id={event_id}")).await;
    assert_eq!(news.status, StatusCode::OK);
    let items = news.json["items"].as_array().expect("items");
    assert!(!items.is_empty());
    let article_id = items[0]["id"].as_str().expect("article id").to_string();
    for item in items {
        for field in ["headline", "lead", "body"] {
            let text = item[field].as_str().unwrap_or_default();
            assert!(!text.contains('<') && !text.contains('>'));
            assert_eq!(text, sanitize_plain(text));
        }
    }
    let detail = get(&app, &format!("/api/news/{article_id}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["id"], article_id);
    let missing = get(&app, "/api/news/nope").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "news_not_found");
    // Token auth on mark-read mutation.
    let unauth = post(
        &app,
        &format!("/api/news/{article_id}/read"),
        None,
        json!({}),
    )
    .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
    let read = post(
        &app,
        &format!("/api/news/{article_id}/read"),
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(read.status, StatusCode::OK, "{:?}", read.json);
    assert_eq!(read.json["read"], true);
    assert_eq!(read.json["channel"], "newsroom_headlines");

    // Wires include the scripted Market Wire big print.
    let wires = get(&app, "/api/wires?channel=market_wire").await;
    assert_eq!(wires.status, StatusCode::OK);
    assert!(
        wires.json["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["body"]
                .as_str()
                .is_some_and(|body| body.contains("BIG PRINT"))))
    );
    let bad_channel = get(&app, "/api/wires?channel=nope").await;
    assert_eq!(bad_channel.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_channel.json["error"]["code"], "invalid_channel");
    assert_eq!(
        get_cookie(&app, "/api/news?category=rumours", &cookie)
            .await
            .status,
        StatusCode::OK
    );
    let filtered = get(
        &app,
        "/api/news?channel=newsroom_headlines&page=1&per_page=5",
    )
    .await;
    assert_eq!(filtered.status, StatusCode::OK);
    assert_eq!(filtered.json["per_page"].as_u64(), Some(5));

    // Week boundary archives The Vault Gazette issue #1.
    {
        let mut world = state.world.lock().await;
        let next_week =
            engine::progression::time::week_start_ms(world.world_time_ms) + 7 * 86_400_000;
        world.world_time_ms = next_week;
        world.on_week_boundary(next_week);
    }
    let archive = get(&app, "/api/gazette").await;
    assert_eq!(archive.status, StatusCode::OK);
    let archived = archive.json["items"].as_array().expect("items");
    assert!(
        archived
            .iter()
            .any(|issue| issue["issue_number"] == 1 && issue["title"] == "The Vault Gazette")
    );
    let issue = get(&app, "/api/gazette/1").await;
    assert_eq!(issue.status, StatusCode::OK);
    assert!(issue.json["cover_headline"].is_string());
    assert!(issue.json["top_prints"].is_array());
    assert!(issue.json["analyst_desk"].is_object());
    assert!(issue.json["firm_reports"].is_array());
    assert!(issue.json["npc_rivalries"].is_array());
    assert!(issue.json["sections"].is_array());
}

#[tokio::test]
async fn rivals_challenges_analyst_and_market_consensus_routes() {
    let (app, state) = test_app(92).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    // Rivals/challenges public read + viewer read.
    let public_rivals = get(&app, "/api/rivals").await;
    assert_eq!(public_rivals.status, StatusCode::OK);
    assert_eq!(public_rivals.json["profile_id"], Value::Null);
    assert!(
        public_rivals.json["templates"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    );
    assert!(public_rivals.json["npc_rivalries"].is_array());
    assert!(
        public_rivals.json["npc_rivalry_stats"]["total_pairs"]
            .as_u64()
            .is_some()
    );
    {
        let mut world = state.world.lock().await;
        let wt = world.world_time_ms;
        world.ensure_rivals_for_profile(&alice, wt);
    }
    let rivals = get_cookie(&app, "/api/rivals", &cookie).await;
    assert_eq!(rivals.status, StatusCode::OK);
    let list = rivals.json["rivals"].as_array().expect("rivals");
    assert!(!list.is_empty() && list.len() <= 3);
    let firm_id = list[0]["firm_id"].as_str().expect("firm id").to_string();
    assert!(list[0]["capital_condition"].is_string());
    assert!(list[0]["ledger"].is_object());
    assert!(
        rivals.json["inbox"]
            .as_array()
            .is_some_and(|m| !m.is_empty())
    );
    let profile = get(&app, &format!("/api/rivals/{firm_id}")).await;
    assert_eq!(profile.status, StatusCode::OK);
    assert_eq!(profile.json["firm"]["firm_id"], firm_id);
    assert!(profile.json["recent_public_prints"].is_array());
    assert!(profile.json["npc_rivalries"].is_array());
    let unknown = get(&app, "/api/rivals/nope").await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json["error"]["code"], "rival_not_found");

    // Declining existing offers frees the rival, then offer/accept/claim via HTTP.
    let challenges = get_cookie(&app, "/api/challenges", &cookie).await;
    assert_eq!(challenges.status, StatusCode::OK);
    let existing: Vec<Value> = challenges.json["items"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut used_templates = std::collections::BTreeSet::new();
    for challenge in &existing {
        if let Some(template) = challenge["template_id"].as_str() {
            used_templates.insert(template.to_string());
        }
        if challenge["status"] == "offered" {
            let id = challenge["id"].as_str().expect("id");
            let declined = post(
                &app,
                &format!("/api/challenges/{id}/decline"),
                Some(&cookie),
                json!({}),
            )
            .await;
            assert_eq!(declined.status, StatusCode::OK, "{:?}", declined.json);
            assert_eq!(declined.json["challenge"]["status"], "declined");
        }
    }
    let templates: Vec<String> = challenges.json["templates"]
        .as_array()
        .expect("templates")
        .iter()
        .filter_map(|template| template["id"].as_str().map(str::to_string))
        .collect();
    let template_id = templates
        .iter()
        .find(|template| !used_templates.contains(*template))
        .cloned()
        .expect("free template");
    let unauth_offer = post(
        &app,
        "/api/challenges/offer",
        None,
        json!({ "rival_id": firm_id, "template_id": template_id }),
    )
    .await;
    assert_eq!(unauth_offer.status, StatusCode::UNAUTHORIZED);
    let offered = post(
        &app,
        "/api/challenges/offer",
        Some(&cookie),
        json!({ "rival_id": firm_id, "template_id": template_id }),
    )
    .await;
    assert_eq!(offered.status, StatusCode::OK, "{:?}", offered.json);
    let challenge_id = offered.json["challenge"]["id"]
        .as_str()
        .expect("challenge id")
        .to_string();
    assert_eq!(offered.json["challenge"]["status"], "offered");
    let accepted = post(
        &app,
        &format!("/api/challenges/{challenge_id}/accept"),
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(accepted.status, StatusCode::OK, "{:?}", accepted.json);
    assert_eq!(accepted.json["challenge"]["status"], "active");
    let objective_kind = accepted.json["challenge"]["objective_kind"]
        .as_str()
        .expect("objective kind")
        .to_string();
    let required = accepted.json["challenge"]["required_value"]
        .as_i64()
        .unwrap_or(1);
    {
        let mut world = state.world.lock().await;
        let event = match objective_kind.as_str() {
            "realized_profit" => ProgressEvent::new(ObjectiveKind::RealizedProfit, 1)
                .with_realized(required.max(1) + 100),
            "vault_purchase" => ProgressEvent::new(
                ObjectiveKind::VaultPurchase,
                required.max(1).cast_unsigned(),
            ),
            "quiet_trade" => {
                ProgressEvent::new(ObjectiveKind::QuietTrade, required.max(1).cast_unsigned())
            }
            "auction_win" => {
                ProgressEvent::new(ObjectiveKind::AuctionWin, required.max(1).cast_unsigned())
            }
            _ => ProgressEvent::new(ObjectiveKind::AuctionWin, 1),
        };
        world.record_progress_event(&alice, event);
    }
    let claimed = post(
        &app,
        &format!("/api/challenges/{challenge_id}/claim"),
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(claimed.status, StatusCode::OK, "{:?}", claimed.json);
    assert_eq!(claimed.json["challenge"]["status"], "claimed");
    assert!(claimed.json["revision"].as_u64().is_some());
    let firm_after_claim = get(&app, &format!("/api/rivals/{firm_id}")).await;
    assert_eq!(firm_after_claim.status, StatusCode::OK);
    assert!(
        firm_after_claim.json["firm"]["ledger"]["challenges_played"]
            .as_u64()
            .is_some_and(|played| played >= 1),
        "firm profile ledger reflects real challenge records"
    );
    let double = post(
        &app,
        &format!("/api/challenges/{challenge_id}/claim"),
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(double.status, StatusCode::CONFLICT);
    assert_eq!(double.json["error"]["code"], "challenge_not_available");

    // Analyst desk consensus + sentiment + embedded item detail.
    let sku = state.catalog.skus[0].id.clone();
    let consensus = get(&app, &format!("/api/analyst/consensus?sku={sku}")).await;
    assert_eq!(consensus.status, StatusCode::OK);
    let items = consensus.json["items"].as_array().expect("items");
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["sku"], sku);
    for field in [
        "median_target_cents",
        "low_target_cents",
        "high_target_cents",
        "confidence_bps",
        "bullish_bps",
        "bearish_bps",
        "neutral_bps",
    ] {
        assert!(items[0][field].is_i64(), "missing {field}");
    }
    assert!(consensus.json["signal_board"].is_object());
    assert!(
        consensus.json["signal_board"]["retained_signals"]
            .as_u64()
            .is_some()
    );
    let consensus_again = get(&app, &format!("/api/analyst/consensus?sku={sku}")).await;
    assert_eq!(consensus.json["items"], consensus_again.json["items"]);
    let all = get(&app, "/api/analyst/consensus?limit=5").await;
    assert_eq!(all.status, StatusCode::OK);
    assert_eq!(all.json["items"].as_array().map(Vec::len), Some(5));
    let bad_sku = get(&app, "/api/analyst/consensus?sku=nope").await;
    assert_eq!(bad_sku.status, StatusCode::NOT_FOUND);
    let sentiment = get(&app, "/api/analyst/sentiment").await;
    assert_eq!(sentiment.status, StatusCode::OK);
    assert!(sentiment.json["signal_board"].is_object());
    assert_eq!(
        sentiment.json["bullish_bps"].as_i64().unwrap_or(0)
            + sentiment.json["bearish_bps"].as_i64().unwrap_or(0)
            + sentiment.json["neutral_bps"].as_i64().unwrap_or(0),
        10_000
    );
    assert!(
        sentiment.json["analysts"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
    );
    let item = get(&app, &format!("/api/market/items/{sku}")).await;
    assert_eq!(item.status, StatusCode::OK);
    assert_eq!(item.json["consensus"]["sku"], sku);
}

#[tokio::test]
async fn rival_profile_populates_real_public_ledger_and_zero_activity_firm() {
    let (app, state) = test_app(94).await;
    let _alice = create_profile(&app, "Ledger Alice", "standard").await;
    let (active_id, quiet_id) = {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        world.ensure_bots_initialized(now);
        let active_id = world.birth_agent("flipper", now).expect("active firm");
        let quiet_id = world.birth_agent("sniper", now).expect("quiet firm");
        let actor = world
            .bots
            .bots
            .get(&active_id)
            .expect("active actor")
            .actor_id
            .clone();
        world.record_tape_print(TapePrintInput {
            sku: "crate-4090_stack".to_string(),
            qty: 1,
            unit_price_cents: 5_000,
            gross_cents: 5_000,
            venue: Venue::Market,
            buyer_id: actor.clone(),
            seller_id: "vault_retail".to_string(),
            side: Some(OrderSide::Buy),
            trade_id: None,
            order_id: None,
            maker_order_id: None,
            related_ids: Vec::new(),
            fee_cents: 0,
        });
        world.record_tape_print(TapePrintInput {
            sku: "crate-4090_stack".to_string(),
            qty: 1,
            unit_price_cents: 6_000,
            gross_cents: 6_000,
            venue: Venue::Market,
            buyer_id: "vault_retail".to_string(),
            seller_id: actor,
            side: Some(OrderSide::Sell),
            trade_id: None,
            order_id: None,
            maker_order_id: None,
            related_ids: Vec::new(),
            fee_cents: 0,
        });
        (active_id, quiet_id)
    };

    let active = get(&app, &format!("/api/rivals/{active_id}")).await;
    assert_eq!(active.status, StatusCode::OK);
    let firm = &active.json["firm"];
    assert_eq!(firm["public_prints"], 2);
    assert_eq!(firm["public_volume_cents"], 11_000);
    let ledger = &firm["ledger"];
    assert_eq!(ledger["rival_id"], active_id);
    assert_eq!(ledger["rival_volume_cents"], 11_000);
    assert_eq!(ledger["rival_public_pnl_cents"], 1_000);
    assert_eq!(ledger["profile_volume_cents"], 0);
    assert_eq!(ledger["profile_public_pnl_cents"], 0);
    assert!(
        ledger["shared_skus"]
            .as_array()
            .is_some_and(|skus| skus.iter().any(|sku| sku == "crate-4090_stack"))
    );
    assert!(
        active.json["ledger_with_profiles"]
            .as_array()
            .is_some_and(|rows| !rows.is_empty())
    );

    let quiet = get(&app, &format!("/api/rivals/{quiet_id}")).await;
    assert_eq!(quiet.status, StatusCode::OK);
    assert_eq!(quiet.json["firm"]["public_prints"], 0);
    assert_eq!(quiet.json["firm"]["public_volume_cents"], 0);
    assert_eq!(quiet.json["firm"]["ledger"]["rival_volume_cents"], 0);
    assert_eq!(quiet.json["firm"]["ledger"]["rival_public_pnl_cents"], 0);
    assert_eq!(
        quiet.json["firm"]["ledger"]["shared_skus"]
            .as_array()
            .expect("quiet shared skus")
            .len(),
        0
    );
}

#[tokio::test]
async fn league_join_leave_leaderboard_and_auth() {
    let (app, _state) = test_app(93).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let before_view = get(&app, "/api/league").await;
    assert_eq!(before_view.status, StatusCode::OK);
    assert_eq!(before_view.json["joined"], false);
    assert_eq!(
        before_view.json["divisions"].as_array().map(Vec::len),
        Some(6)
    );
    let unauth_join = post(&app, "/api/league/join", None, json!({})).await;
    assert_eq!(unauth_join.status, StatusCode::UNAUTHORIZED);
    let joined = post(&app, "/api/league/join", Some(&cookie), json!({})).await;
    assert_eq!(joined.status, StatusCode::OK, "{:?}", joined.json);
    assert_eq!(joined.json["joined"], true);
    assert_eq!(joined.json["membership"]["division_id"], "bronze");
    assert!(
        joined.json["revision"].as_u64().unwrap_or(0)
            > before_view.json["revision"].as_u64().unwrap_or(0)
    );
    let double_join = post(&app, "/api/league/join", Some(&cookie), json!({})).await;
    assert_eq!(double_join.status, StatusCode::CONFLICT);
    assert_eq!(double_join.json["error"]["code"], "already_in_league");
    let view = get_cookie(&app, "/api/league", &cookie).await;
    assert_eq!(view.status, StatusCode::OK);
    assert_eq!(view.json["joined"], true);
    assert!(
        view.json["current_tables"]
            .as_array()
            .is_some_and(|tables| { tables.iter().any(|table| table["division_id"] == "bronze") })
    );
    let leaderboard = get(&app, "/api/leaderboard").await;
    assert_eq!(leaderboard.status, StatusCode::OK);
    assert!(
        leaderboard.json["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["participant_id"] == alice))
    );
    assert!(
        leaderboard.json["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["participant_type"] == "bot"))
    );
    let bots = get(&app, "/api/leaderboard?type=bots").await;
    assert_eq!(bots.status, StatusCode::OK);
    assert_eq!(bots.json["profiles_count"], 0);
    let bad_type = get(&app, "/api/leaderboard?type=nope").await;
    assert_eq!(bad_type.status, StatusCode::BAD_REQUEST);
    let leave = post(&app, "/api/league/leave", Some(&cookie), json!({})).await;
    assert_eq!(leave.status, StatusCode::OK, "{:?}", leave.json);
    assert_eq!(leave.json["left"], true);
    let leave_again = post(&app, "/api/league/leave", Some(&cookie), json!({})).await;
    assert_eq!(leave_again.status, StatusCode::CONFLICT);
    assert_eq!(leave_again.json["error"]["code"], "not_in_league");
}
