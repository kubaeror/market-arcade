//! Task 12 full HTTP journey (part 3): contacts, quests, paths, journal,
//! Armory, calendar, events/news/Gazette/wires, rivals, analyst and league.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeSet;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app_with_helpers};
use domain::enums::{ObjectiveKind, Venue};
use engine::market::OrderSide;
use engine::progression::events::ProgressEvent;
use engine::progression::state::{QuestRecord, QuestStatus};
use engine::tape::TapePrintInput;
use serde_json::{Value, json};

async fn call(
    app: &Router,
    method: Method,
    uri: &str,
    cookie: Option<&str>,
    body: Option<Value>,
) -> TestResponse {
    let headers: Vec<(&str, &str)> = cookie.map(|c| vec![("Cookie", c)]).unwrap_or_default();
    send_json(app, method, uri, &headers, body).await
}

async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    call(app, Method::GET, uri, cookie, None).await
}

async fn post(app: &Router, uri: &str, cookie: Option<&str>, body: Value) -> TestResponse {
    call(app, Method::POST, uri, cookie, Some(body)).await
}

async fn helper(app: &Router, uri: &str, body: Value) -> TestResponse {
    let response = post(app, uri, None, body).await;
    assert_eq!(
        response.status,
        StatusCode::OK,
        "helper {uri} failed: {:?}",
        response.json
    );
    response
}

#[tokio::test]
async fn journey_progression_world_quests_armory_events_rivals_league() {
    let (app, state) = test_app_with_helpers(921).await;
    let alice = create_profile(&app, "World Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    // Contacts directory, detail, inbox message read.
    let contacts_public = get(&app, "/api/contacts", None).await;
    assert_eq!(contacts_public.status, StatusCode::OK);
    assert_eq!(contacts_public.json["total"], 12);
    let contacts = get(&app, "/api/contacts", Some(&cookie)).await;
    assert_eq!(contacts.status, StatusCode::OK);
    let mara = get(&app, "/api/contacts/mara_voss", Some(&cookie)).await;
    assert_eq!(mara.status, StatusCode::OK);
    let missing_contact = get(&app, "/api/contacts/nope", Some(&cookie)).await;
    assert_eq!(missing_contact.status, StatusCode::NOT_FOUND);
    {
        let mut world = state.world.lock().await;
        world.record_article_read(&alice, "newsroom_headlines", false);
        world.record_article_read(&alice, "newsroom_headlines", false);
    }
    let mina = get(&app, "/api/contacts/mina_park", Some(&cookie)).await;
    assert_eq!(mina.status, StatusCode::OK);
    assert_eq!(mina.json["unlocked"], true);
    let message_id = mina.json["messages"]
        .as_array()
        .and_then(|items| items.first())
        .and_then(|message| message["id"].as_u64())
        .expect("mina message");
    let read_message = post(
        &app,
        &format!("/api/contacts/mina_park/messages/{message_id}/read"),
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(read_message.status, StatusCode::OK);
    assert_eq!(read_message.json["marked"], true);

    // Quests: list/filter/detail, accept alias, decline, track, claim, choose.
    let quests_unauth = get(&app, "/api/quests", None).await;
    assert_eq!(quests_unauth.status, StatusCode::UNAUTHORIZED);
    let quests = get(&app, "/api/quests?group=campaign&chapter=1", Some(&cookie)).await;
    assert_eq!(quests.status, StatusCode::OK);
    assert!(quests.json["total"].as_u64().unwrap_or(0) >= 4);
    let quest_detail = get(&app, "/api/quests/camp_1_1", Some(&cookie)).await;
    assert_eq!(quest_detail.status, StatusCode::OK);
    let claim = post(&app, "/api/quests/camp_1_4/claim", Some(&cookie), json!({})).await;
    assert_eq!(claim.status, StatusCode::OK, "{:?}", claim.json);
    assert_eq!(claim.json["quest"]["status"], "claimed");
    let daily = get(&app, "/api/quests?group=daily", Some(&cookie)).await;
    assert_eq!(daily.status, StatusCode::OK);
    let daily_items = daily.json["items"].as_array().expect("daily");
    let first_id = daily_items[0]["id"].as_str().expect("id").to_string();
    let second_id = daily_items[1]["id"].as_str().expect("id").to_string();
    let accepted_contract = post(
        &app,
        &format!("/api/contracts/{first_id}/accept"),
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(accepted_contract.status, StatusCode::OK);
    assert_eq!(accepted_contract.json["status"], "active");
    let declined = post(
        &app,
        &format!("/api/quests/{second_id}/decline"),
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(declined.status, StatusCode::OK);
    let tracked = post(
        &app,
        "/api/quests/camp_1_1/track",
        Some(&cookie),
        json!({ "tracked": true }),
    )
    .await;
    assert_eq!(tracked.status, StatusCode::OK);
    let untracked = post(
        &app,
        "/api/quests/camp_1_1/track",
        Some(&cookie),
        json!({ "tracked": false }),
    )
    .await;
    assert_eq!(untracked.status, StatusCode::OK);
    // Branching choice quest prepared via engine state (unlock contacts first).
    helper(
        &app,
        "/api/test/contacts",
        json!({ "profile_id": alice, "contact": "cipher_nowak", "level": 1 }),
    )
    .await;
    helper(
        &app,
        "/api/test/contacts",
        json!({ "profile_id": alice, "contact": "theo_ghost", "level": 1 }),
    )
    .await;
    {
        let mut world = state.world.lock().await;
        let now_world = world.world_time_ms;
        let progression = world.ensure_progression_mut(&alice).expect("progression");
        let mut record = QuestRecord::new(QuestStatus::ChoiceRequired, None);
        record.accepted_at_ms = Some(now_world);
        record.objectives = vec![engine::progression::state::ObjectiveProgress::default()];
        progression.quests.insert("camp_7_3".to_string(), record);
    }
    let chosen = post(
        &app,
        "/api/quests/camp_7_3/choose",
        Some(&cookie),
        json!({ "choice_id": "camp_7_3_choice" }),
    )
    .await;
    assert_eq!(chosen.status, StatusCode::OK, "{:?}", chosen.json);
    let choice_claim = post(&app, "/api/quests/camp_7_3/claim", Some(&cookie), json!({})).await;
    assert_eq!(choice_claim.status, StatusCode::OK);

    // Paths: locked gate, unlock chapters 1-8, declare and switch, journal.
    let paths = get(&app, "/api/paths", Some(&cookie)).await;
    assert_eq!(paths.status, StatusCode::OK);
    assert_eq!(paths.json["items"].as_array().map(Vec::len), Some(4));
    let locked_path = post(
        &app,
        "/api/paths/declare",
        Some(&cookie),
        json!({ "path": "architect" }),
    )
    .await;
    assert_eq!(locked_path.status, StatusCode::FORBIDDEN);
    assert_eq!(locked_path.json["error"]["code"], "path_locked");
    {
        let mut world = state.world.lock().await;
        let ids: Vec<String> = world
            .progression
            .content
            .quests
            .values()
            .filter(|quest| quest.category == "campaign" && quest.chapter.is_some_and(|c| c <= 8))
            .map(|quest| quest.id.clone())
            .collect();
        let now_world = world.world_time_ms;
        let progression = world.ensure_progression_mut(&alice).expect("progression");
        for id in ids {
            let mut record = QuestRecord::new(QuestStatus::Claimed, None);
            record.completed_at_ms = Some(now_world);
            record.claimed_at_ms = Some(now_world);
            progression.quests.insert(id, record);
        }
    }
    let declared = post(
        &app,
        "/api/paths/declare",
        Some(&cookie),
        json!({ "path": "architect" }),
    )
    .await;
    assert_eq!(declared.status, StatusCode::OK, "{:?}", declared.json);
    let switched = post(
        &app,
        "/api/paths/declare",
        Some(&cookie),
        json!({ "path_id": "curator" }),
    )
    .await;
    assert_eq!(switched.status, StatusCode::OK, "{:?}", switched.json);
    let journal = get(&app, "/api/journal", Some(&cookie)).await;
    assert_eq!(journal.status, StatusCode::OK);
    assert!(
        journal.json["campaign"]["current_chapter"]
            .as_u64()
            .unwrap_or(0)
            >= 9
    );
    let jobs = get(&app, "/api/quests?group=job", Some(&cookie)).await;
    assert_eq!(jobs.status, StatusCode::OK);
    let job_id = jobs.json["items"][0]["id"]
        .as_str()
        .expect("job")
        .to_string();
    let job_accept = post(
        &app,
        &format!("/api/jobs/{job_id}/accept"),
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(job_accept.status, StatusCode::OK);

    // Armory: rotation/offers/status, buy pass, grant credits, redeem, history.
    let rotation = get(&app, "/api/armory/rotation", None).await;
    assert_eq!(rotation.status, StatusCode::OK);
    let offers = get(&app, "/api/armory/offers", Some(&cookie)).await;
    assert_eq!(offers.status, StatusCode::OK);
    let offer_id = offers.json["items"][0]["id"]
        .as_str()
        .expect("offer")
        .to_string();
    let armory_status = get(&app, "/api/armory", Some(&cookie)).await;
    assert_eq!(armory_status.status, StatusCode::OK);
    let challenges = get(&app, "/api/armory/challenges", Some(&cookie)).await;
    assert_eq!(challenges.status, StatusCode::OK);
    assert_eq!(challenges.json["items"].as_array().map(Vec::len), Some(6));
    let pass = post(&app, "/api/armory/passes", Some(&cookie), json!({})).await;
    assert_eq!(pass.status, StatusCode::OK, "{:?}", pass.json);
    let passes = get(&app, "/api/armory/passes", Some(&cookie)).await;
    assert_eq!(passes.status, StatusCode::OK);
    helper(
        &app,
        "/api/test/armory",
        json!({ "profile_id": alice, "credits": 100 }),
    )
    .await;
    let redeem = post(
        &app,
        &format!("/api/armory/offers/{offer_id}/redeem"),
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(redeem.status, StatusCode::OK, "{:?}", redeem.json);
    let armory_history = get(&app, "/api/armory/history", Some(&cookie)).await;
    assert_eq!(armory_history.status, StatusCode::OK);
    let missing_offer = post(
        &app,
        "/api/armory/offers/nope/redeem",
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(missing_offer.status, StatusCode::NOT_FOUND);

    // Rivals and challenges: assign via engine hook, then offer/accept/claim.
    {
        let mut world = state.world.lock().await;
        let wt = world.world_time_ms;
        world.ensure_rivals_for_profile(&alice, wt);
    }
    let rivals_public = get(&app, "/api/rivals", None).await;
    assert_eq!(rivals_public.status, StatusCode::OK);
    assert_eq!(rivals_public.json["profile_id"], Value::Null);
    let rivals = get(&app, "/api/rivals", Some(&cookie)).await;
    assert_eq!(rivals.status, StatusCode::OK);
    let list = rivals.json["rivals"].as_array().expect("rivals");
    assert!(!list.is_empty() && list.len() <= 3);
    let firm_id = list[0]["firm_id"].as_str().expect("firm").to_string();
    let rival_profile = get(&app, &format!("/api/rivals/{firm_id}"), None).await;
    assert_eq!(rival_profile.status, StatusCode::OK);
    let challenges_list = get(&app, "/api/challenges", Some(&cookie)).await;
    assert_eq!(challenges_list.status, StatusCode::OK);

    let mut used_templates = BTreeSet::new();
    for challenge in challenges_list.json["items"]
        .as_array()
        .into_iter()
        .flatten()
    {
        if let Some(template) = challenge["template_id"].as_str() {
            used_templates.insert(template.to_string());
        }
        if challenge["status"] == "offered"
            && let Some(id) = challenge["id"].as_str()
        {
            let _ = post(
                &app,
                &format!("/api/challenges/{id}/decline"),
                Some(&cookie),
                json!({}),
            )
            .await;
        }
    }
    let templates = challenges_list.json["templates"]
        .as_array()
        .expect("templates");
    let template_id = templates
        .iter()
        .filter_map(|template| template["id"].as_str())
        .find(|id| !used_templates.contains(*id))
        .expect("free template")
        .to_string();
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
        .expect("challenge")
        .to_string();
    let accepted = post(
        &app,
        &format!("/api/challenges/{challenge_id}/accept"),
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(accepted.status, StatusCode::OK, "{:?}", accepted.json);
    let required = accepted.json["challenge"]["required_value"]
        .as_i64()
        .unwrap_or(1);
    {
        let mut world = state.world.lock().await;
        let event = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1)
            .with_realized(required.max(1) + 1000);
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

    // Events, newsroom, Gazette and wires.
    let events = helper(
        &app,
        "/api/test/events",
        json!({ "kinds": ["capsule_flood"] }),
    )
    .await;
    assert_eq!(events.json["kinds"], json!(["capsule_flood"]));
    let calendar = get(&app, "/api/calendar", None).await;
    assert_eq!(calendar.status, StatusCode::OK);
    let event_id = {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        let event = world
            .trigger_event_template("evt_capsule_flood", "journey", now)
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
    let news = get(&app, &format!("/api/news?event_id={event_id}"), None).await;
    assert_eq!(news.status, StatusCode::OK);
    let article_id = news.json["items"][0]["id"]
        .as_str()
        .expect("article")
        .to_string();
    let news_detail = get(&app, &format!("/api/news/{article_id}"), None).await;
    assert_eq!(news_detail.status, StatusCode::OK);
    let news_read = post(
        &app,
        &format!("/api/news/{article_id}/read"),
        Some(&cookie),
        json!({}),
    )
    .await;
    assert_eq!(news_read.status, StatusCode::OK);
    let wires = get(&app, "/api/wires?channel=market_wire", None).await;
    assert_eq!(wires.status, StatusCode::OK);
    let gazette = get(&app, "/api/gazette", None).await;
    assert_eq!(gazette.status, StatusCode::OK);
    let issue = get(&app, "/api/gazette/1", None).await;
    assert_eq!(issue.status, StatusCode::OK);
    {
        let mut world = state.world.lock().await;
        let next_week = world.world_time_ms + 7 * 86_400_000;
        world.world_time_ms = next_week;
        world.on_week_boundary(next_week);
    }
    let archive = get(&app, "/api/gazette", None).await;
    assert!(
        archive.json["items"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );

    // Analyst desk and sentiment.
    let sku = state.catalog.skus[0].id.clone();
    let consensus = get(&app, &format!("/api/analyst/consensus?sku={sku}"), None).await;
    assert_eq!(consensus.status, StatusCode::OK);
    assert_eq!(consensus.json["items"].as_array().map(Vec::len), Some(1));
    let sentiment = get(&app, "/api/analyst/sentiment", None).await;
    assert_eq!(sentiment.status, StatusCode::OK);
    assert_eq!(
        sentiment.json["bullish_bps"].as_i64().unwrap_or(0)
            + sentiment.json["bearish_bps"].as_i64().unwrap_or(0)
            + sentiment.json["neutral_bps"].as_i64().unwrap_or(0),
        10_000
    );

    // League join/view/leaderboard/leave and structured conflict.
    let league = get(&app, "/api/league", None).await;
    assert_eq!(league.status, StatusCode::OK);
    assert_eq!(league.json["joined"], false);
    let joined = post(&app, "/api/league/join", Some(&cookie), json!({})).await;
    assert_eq!(joined.status, StatusCode::OK, "{:?}", joined.json);
    assert_eq!(joined.json["joined"], true);
    let double_join = post(&app, "/api/league/join", Some(&cookie), json!({})).await;
    assert_eq!(double_join.status, StatusCode::CONFLICT);
    assert_eq!(double_join.json["error"]["code"], "already_in_league");
    let leaderboard = get(&app, "/api/leaderboard", None).await;
    assert_eq!(leaderboard.status, StatusCode::OK);
    assert!(leaderboard.json["items"].is_array());
    let leave = post(&app, "/api/league/leave", Some(&cookie), json!({})).await;
    assert_eq!(leave.status, StatusCode::OK);
    let leave_again = post(&app, "/api/league/leave", Some(&cookie), json!({})).await;
    assert_eq!(leave_again.status, StatusCode::CONFLICT);

    // Balances never negative after the full journey.
    let me = get(&app, "/api/me", Some(&cookie)).await;
    assert_eq!(me.status, StatusCode::OK);
    assert!(me.json["balances"]["market_cents"].as_i64().unwrap_or(-1) >= 0);
    assert!(me.json["balances"]["vault_cents"].as_i64().unwrap_or(-1) >= 0);
}
