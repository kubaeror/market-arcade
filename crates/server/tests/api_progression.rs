//! Task 8 progression HTTP integration tests: contacts, quests, choices,
//! paths, journal, armory and structured errors.

#![allow(clippy::too_many_lines)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use engine::progression::armory;
use engine::progression::events::ProgressEvent;
use engine::progression::state::QuestRecord;
use engine::progression::state::QuestStatus;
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

async fn post(app: &Router, uri: &str, cookie: &str, body: Value) -> TestResponse {
    send(app, Method::POST, uri, Some(cookie), Some(body)).await
}

#[tokio::test]
async fn contacts_are_public_directory_with_profile_trust_and_inbox() {
    let (app, state) = test_app(31).await;
    let public = get(&app, "/api/contacts").await;
    assert_eq!(public.status, StatusCode::OK);
    assert_eq!(public.json["total"], 12);
    assert!(
        public.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|contact| contact["unlocked"] == false)
    );
    let missing = get(&app, "/api/contacts/nobody").await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "contact_not_found");

    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let list = get_cookie(&app, "/api/contacts", &cookie).await;
    assert_eq!(list.status, StatusCode::OK);
    let mara = list.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|contact| contact["id"] == "mara_voss")
        .expect("mara");
    assert_eq!(mara["unlocked"], true);
    assert_eq!(mara["level"], 1);
    assert_eq!(mara["protected"], true);
    assert_eq!(mara["perks"].as_array().map(Vec::len), Some(5));
    let locked = list.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|contact| contact["id"] == "iris_chen")
        .expect("iris");
    assert_eq!(locked["unlocked"], false);

    let detail = get_cookie(&app, "/api/contacts/mara_voss", &cookie).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["name"], "Mara Voss");
    assert!(!detail.json["bio"].as_str().unwrap_or_default().is_empty());
    assert_eq!(detail.json["perks"][0]["unlocked"], true);
    assert!(
        detail.json["effective_perks"]
            .as_array()
            .is_some_and(|p| !p.is_empty())
    );
    assert!(
        detail.json["trust_thresholds"][1]["xp_required"]
            .as_i64()
            .unwrap_or(0)
            > 0
    );
    let filtered = get_cookie(&app, "/api/contacts?path=architect", &cookie).await;
    assert!(filtered.json["total"].as_u64().unwrap_or(0) >= 3);

    // Before any progression event Mina (chapter 1 condition) is still locked.
    let mina = get_cookie(&app, "/api/contacts/mina_park", &cookie).await;
    assert_eq!(mina.status, StatusCode::OK);
    assert_eq!(mina.json["unlocked"], false);
    assert_eq!(mina.json["messages"].as_array().map(Vec::len), Some(0));
    // Reading newsroom articles advances progress, unlocks chapter-1 contact
    // Mina through the content condition and creates her intro inbox message.
    {
        let mut world = state.world.lock().await;
        world.record_article_read(&alice, "newsroom_headlines", false);
        world.record_article_read(&alice, "newsroom_headlines", false);
    }
    let mina = get_cookie(&app, "/api/contacts/mina_park", &cookie).await;
    assert_eq!(mina.json["unlocked"], true);
    let messages = mina.json["messages"].as_array().expect("messages");
    assert!(!messages.is_empty());
    let message_id = messages[0]["id"].as_u64().expect("message id");
    let read = post(
        &app,
        &format!("/api/contacts/mina_park/messages/{message_id}/read"),
        &cookie,
        json!({}),
    )
    .await;
    assert_eq!(read.status, StatusCode::OK);
    assert_eq!(read.json["marked"], true);
    let bad_message_id = post(
        &app,
        "/api/contacts/mina_park/messages/not-a-number/read",
        &cookie,
        json!({}),
    )
    .await;
    assert_eq!(bad_message_id.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_message_id.json["error"]["code"], "invalid_request");
    let unauth = post(&app, "/api/armory/passes", "", json!({})).await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn quests_list_claim_choice_track_and_non_mutating_reads() {
    let (app, state) = test_app(32).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let unauth = get(&app, "/api/quests").await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);
    let list = get_cookie(&app, "/api/quests", &cookie).await;
    assert_eq!(list.status, StatusCode::OK);
    assert!(list.json["total"].as_u64().unwrap_or(0) >= 15);
    assert!(list.json["groups"]["campaign"].as_array().is_some());
    assert!(list.json["groups"]["contact"].as_array().is_some());
    let filtered = get_cookie(
        &app,
        "/api/quests?group=campaign&chapter=1&status=active",
        &cookie,
    )
    .await;
    assert_eq!(filtered.json["items"].as_array().map(Vec::len), Some(4));
    let detail = get_cookie(&app, "/api/quests/camp_1_1", &cookie).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["id"], "camp_1_1");
    let not_found = get_cookie(&app, "/api/quests/nope", &cookie).await;
    assert_eq!(not_found.status, StatusCode::NOT_FOUND);
    assert_eq!(not_found.json["error"]["code"], "quest_not_found");

    // Reads never mutate or bump the revision.
    let (revision_before, snapshot_before) = {
        let world = state.world.lock().await;
        (world.revision, world.to_snapshot_value().expect("snapshot"))
    };
    let _ = get_cookie(&app, "/api/quests", &cookie).await;
    let _ = get_cookie(&app, "/api/paths", &cookie).await;
    let _ = get_cookie(&app, "/api/journal", &cookie).await;
    let _ = get_cookie(&app, "/api/armory", &cookie).await;
    let _ = get_cookie(&app, "/api/contacts", &cookie).await;
    {
        let world = state.world.lock().await;
        assert_eq!(world.revision, revision_before);
        assert_eq!(
            world.to_snapshot_value().expect("snapshot"),
            snapshot_before
        );
    }

    // Complete camp_1_4 and claim via HTTP: rewards apply and revision changes.
    {
        let mut world = state.world.lock().await;
        world.record_article_read(&alice, "newsroom_headlines", false);
        world.record_article_read(&alice, "newsroom_headlines", false);
    }
    let claimed = post(&app, "/api/quests/camp_1_4/claim", &cookie, json!({})).await;
    assert_eq!(claimed.status, StatusCode::OK, "{:?}", claimed.json);
    assert_eq!(claimed.json["quest"]["status"], "claimed");
    assert!(
        claimed.json["rewards"]["loot"]
            .as_array()
            .is_some_and(|l| !l.is_empty())
    );
    assert_eq!(
        claimed.json["rewards"]["loot"][0]["sku"],
        "crate-4090_stack"
    );
    let quest_rewards = claimed.json["quest"]["rewards"]
        .as_array()
        .expect("quest rewards");
    let loot_reward = quest_rewards
        .iter()
        .find(|reward| reward["kind"] == "loot")
        .expect("loot reward view");
    assert_eq!(loot_reward["loot"]["sku"], "crate-4090_stack");
    let loot_name = loot_reward["loot"]["loot_name"]
        .as_str()
        .expect("additive loot_name");
    assert!(!loot_name.is_empty());
    assert_ne!(loot_name, "crate-4090_stack");
    assert_eq!(claimed.json["rewards"]["xp"], 120);
    assert!(claimed.json["revision"].as_u64().unwrap_or(0) > revision_before);
    let me = get_cookie(&app, "/api/me", &cookie).await;
    // Non-cash rewards do not count as external cash inflows (§5.6).
    assert_eq!(me.json["external_inflow_cents"], 70_000);

    // Accept/decline/track daily contracts and alias endpoints.
    let daily = get_cookie(&app, "/api/quests?group=daily", &cookie).await;
    let daily_items = daily.json["items"].as_array().expect("daily");
    assert_eq!(daily_items.len(), 2);
    let daily_id = daily_items[0]["id"].as_str().expect("id").to_string();
    let daily_second = daily_items[1]["id"].as_str().expect("id").to_string();
    let accepted = post(
        &app,
        &format!("/api/contracts/{daily_id}/accept"),
        &cookie,
        json!({}),
    )
    .await;
    assert_eq!(accepted.status, StatusCode::OK, "{:?}", accepted.json);
    assert_eq!(accepted.json["status"], "active");
    let declined = post(
        &app,
        &format!("/api/quests/{daily_second}/decline"),
        &cookie,
        json!({}),
    )
    .await;
    assert_eq!(declined.status, StatusCode::OK, "{:?}", declined.json);
    assert_eq!(declined.json["status"], "declined");
    let track = post(
        &app,
        "/api/quests/camp_1_1/track",
        &cookie,
        json!({ "tracked": true }),
    )
    .await;
    assert_eq!(track.status, StatusCode::OK);
    assert!(
        track.json["tracked"]
            .as_array()
            .is_some_and(|t| t.iter().any(|id| id == "camp_1_1"))
    );
    let untrack = post(
        &app,
        "/api/quests/camp_1_1/track",
        &cookie,
        json!({ "tracked": false }),
    )
    .await;
    assert_eq!(untrack.json["tracked"].as_array().map(Vec::len), Some(0));

    // Jobs alias and path gate.
    let declare = post(
        &app,
        "/api/paths/declare",
        &cookie,
        json!({ "path": "architect" }),
    )
    .await;
    assert_eq!(declare.status, StatusCode::FORBIDDEN);
    assert_eq!(declare.json["error"]["code"], "path_locked");
    let journal = get_cookie(&app, "/api/journal", &cookie).await;
    assert_eq!(journal.status, StatusCode::OK);
    assert_eq!(journal.json["campaign"]["current_chapter"], 1);
    assert!(journal.json["flags"].as_array().is_some());

    // Choice endpoint: prepare a choice_required quest via engine state.
    {
        let mut world = state.world.lock().await;
        engine::progression::contacts::unlock_contact(
            &mut world,
            &alice,
            domain::enums::ContactId::CipherNowak,
            "test",
            server::state::now_ms(),
        );
        engine::progression::contacts::unlock_contact(
            &mut world,
            &alice,
            domain::enums::ContactId::TheoGhost,
            "test",
            server::state::now_ms(),
        );
        let now_world = world.world_time_ms;
        let state = world.ensure_progression_mut(&alice).expect("state");
        let mut record = QuestRecord::new(QuestStatus::ChoiceRequired, None);
        record.accepted_at_ms = Some(now_world);
        record.objectives = vec![engine::progression::state::ObjectiveProgress::default()];
        state.quests.insert("camp_7_3".to_string(), record);
    }
    let bad_choice = post(
        &app,
        "/api/quests/camp_7_3/choose",
        &cookie,
        json!({ "choice": "nope" }),
    )
    .await;
    assert_eq!(bad_choice.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad_choice.json["error"]["code"], "invalid_choice");
    let chosen = post(
        &app,
        "/api/quests/camp_7_3/choose",
        &cookie,
        json!({ "choice_id": "camp_7_3_choice" }),
    )
    .await;
    assert_eq!(chosen.status, StatusCode::OK, "{:?}", chosen.json);
    assert_eq!(chosen.json["quest"]["status"], "completed");
    let claim_choice = post(&app, "/api/quests/camp_7_3/claim", &cookie, json!({})).await;
    assert_eq!(
        claim_choice.status,
        StatusCode::OK,
        "{:?}",
        claim_choice.json
    );
    let journal = get_cookie(&app, "/api/journal", &cookie).await;
    let flags = journal.json["flags"].as_array().expect("flags");
    assert!(
        flags
            .iter()
            .any(|flag| flag["id"] == "told_theo" && flag["set"] == true)
    );
}

#[tokio::test]
async fn paths_switching_armory_and_redeem_routes() {
    let (app, state) = test_app(33).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;

    // Armory public rotation and offers.
    let rotation = get(&app, "/api/armory/rotation").await;
    assert_eq!(rotation.status, StatusCode::OK);
    assert_eq!(rotation.json["rotation_weeks"], 4);
    let offers = get_cookie(&app, "/api/armory/offers", &cookie).await;
    assert_eq!(offers.status, StatusCode::OK);
    assert_eq!(offers.json["total"], 12);
    let offer_id = offers.json["items"][0]["id"]
        .as_str()
        .expect("offer id")
        .to_string();
    let unauth = send(
        &app,
        Method::POST,
        "/api/armory/passes",
        None,
        Some(json!({})),
    )
    .await;
    assert_eq!(unauth.status, StatusCode::UNAUTHORIZED);

    // Buy and activate a pass ($9.99 from Vault Balance).
    let bought = post(&app, "/api/armory/passes", &cookie, json!({})).await;
    assert_eq!(bought.status, StatusCode::OK, "{:?}", bought.json);
    assert_eq!(bought.json["pass"]["xp_credit_progress"], 0);
    assert_eq!(bought.json["passes"]["active_count"], 1);
    assert_eq!(bought.json["credits"], 0);
    let me = get_cookie(&app, "/api/me", &cookie).await;
    assert_eq!(me.json["balances"]["vault_cents"], 35_000 - 999);

    // Earn XP after activation via engine hook (5000 quest XP -> 40 credits, pass completed).
    {
        let mut world = state.world.lock().await;
        armory::earn_profile_xp(&mut world, &alice, "quest", 5_000, server::state::now_ms());
    }
    let status = get_cookie(&app, "/api/armory", &cookie).await;
    assert_eq!(status.status, StatusCode::OK);
    assert_eq!(status.json["credits"], 40);
    assert_eq!(status.json["passes"]["active_count"], 0);
    assert_eq!(status.json["passes"]["free_slots"], 5);
    let passes = get_cookie(&app, "/api/armory/passes", &cookie).await;
    assert_eq!(passes.json["passes"]["passes"][0]["completed"], true);
    assert_eq!(passes.json["passes"]["xp_target"], 4_000);

    // Redeem the first offer (cost <= 40 credits) and verify lock/history.
    let redeem = post(
        &app,
        &format!("/api/armory/offers/{offer_id}/redeem"),
        &cookie,
        json!({}),
    )
    .await;
    assert_eq!(redeem.status, StatusCode::OK, "{:?}", redeem.json);
    assert_eq!(redeem.json["redemption"]["offer_id"], offer_id);
    assert!(redeem.json["credits_after"].as_i64().unwrap_or(0) < 40);
    let missing = post(&app, "/api/armory/offers/nope/redeem", &cookie, json!({})).await;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(missing.json["error"]["code"], "armory_offer_not_found");
    let history = get_cookie(&app, "/api/armory/history", &cookie).await;
    assert_eq!(
        history.json["redemptions"].as_array().map(Vec::len),
        Some(1)
    );
    let challenges = get_cookie(&app, "/api/armory/challenges", &cookie).await;
    assert_eq!(challenges.json["items"].as_array().map(Vec::len), Some(6));

    // Mark campaign chapters 1-8 claimed, then declare/switch paths via HTTP.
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
        let progression = world.ensure_progression_mut(&alice).expect("state");
        for id in ids {
            let mut record = QuestRecord::new(QuestStatus::Claimed, None);
            record.completed_at_ms = Some(now_world);
            record.claimed_at_ms = Some(now_world);
            progression.quests.insert(id, record);
        }
    }
    let paths = get_cookie(&app, "/api/paths", &cookie).await;
    assert_eq!(paths.status, StatusCode::OK);
    assert_eq!(paths.json["items"].as_array().map(Vec::len), Some(4));
    let declared = post(
        &app,
        "/api/paths/declare",
        &cookie,
        json!({ "path": "architect" }),
    )
    .await;
    assert_eq!(declared.status, StatusCode::OK, "{:?}", declared.json);
    assert_eq!(declared.json["id"], "architect");
    assert_eq!(declared.json["active"], true);
    let switched = post(
        &app,
        "/api/paths/declare",
        &cookie,
        json!({ "path_id": "curator" }),
    )
    .await;
    assert_eq!(switched.status, StatusCode::OK, "{:?}", switched.json);
    assert_eq!(switched.json["id"], "curator");
    let paths_after = get_cookie(&app, "/api/paths", &cookie).await;
    assert_eq!(paths_after.json["active_path"], "curator");
    assert_eq!(paths_after.json["campaign"]["paths_unlocked"], true);
    let jobs = get_cookie(&app, "/api/quests?group=job", &cookie).await;
    assert_eq!(jobs.json["items"].as_array().map(Vec::len), Some(3));
    let job_id = jobs.json["items"][0]["id"]
        .as_str()
        .expect("job id")
        .to_string();
    let accepted_job = post(
        &app,
        &format!("/api/jobs/{job_id}/accept"),
        &cookie,
        json!({}),
    )
    .await;
    assert_eq!(
        accepted_job.status,
        StatusCode::OK,
        "{:?}",
        accepted_job.json
    );
    assert_eq!(accepted_job.json["status"], "active");

    // Unclaimed completed reward claim on fresh profile errors cleanly.
    let not_completed = post(&app, "/api/quests/camp_1_1/claim", &cookie, json!({})).await;
    assert_eq!(not_completed.status, StatusCode::CONFLICT);
    assert_eq!(not_completed.json["error"]["code"], "quest_not_available");
    let _ = (ProgressEvent::new(
        domain::enums::ObjectiveKind::TradeCount,
        1,
    ),);
}
