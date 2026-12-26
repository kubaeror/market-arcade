//! Task T29: generated-agent directory/profile APIs and bounded public lists.

#![allow(clippy::too_many_lines, clippy::assert_is_empty)]

mod common;

use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, send_json, test_app};
use domain::enums::Venue;
use engine::tape::TapePrintInput;

async fn get(app: &axum::Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

async fn init_agents(state: &server::state::AppState) -> (String, String) {
    let mut world = state.world.lock().await;
    let now = world.world_time_ms;
    world.ensure_bots_initialized(now);
    let generated = world.birth_agent("flipper", now).expect("generated agent");
    let retired = world
        .birth_agent("sniper", now)
        .expect("generated agent to retire");
    let actor = world
        .bots
        .bots
        .get(&retired)
        .expect("retired candidate")
        .actor_id
        .clone();
    let _ = world.record_tape_print(TapePrintInput {
        sku: "crate-4090_stack".to_string(),
        qty: 1,
        unit_price_cents: 5_000,
        gross_cents: 5_000,
        venue: Venue::Market,
        buyer_id: actor.clone(),
        seller_id: "vault_retail".to_string(),
        side: Some(engine::market::OrderSide::Buy),
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    });
    assert!(world.retire_agent(&retired, now + 1_000));
    (generated, retired)
}

#[tokio::test]
async fn agents_directory_filters_pagination_and_public_profile_contract() {
    let (app, state) = test_app(301).await;
    let (generated, retired) = init_agents(&state).await;
    let retired_name = {
        let world = state.world.lock().await;
        world.former_agent(&retired).expect("archived").name.clone()
    };

    // Unauthenticated bounded first page.
    let first = get(&app, "/api/agents").await;
    assert_eq!(first.status, StatusCode::OK);
    let items = first.json["items"].as_array().expect("items");
    assert!(!items.is_empty());
    assert!(items.len() <= 20, "default page limit bounded");
    assert_eq!(
        first.json["total"].as_u64(),
        Some({
            let world = state.world.lock().await;
            world.active_agent_count() + world.former_agent_count()
        } as u64)
    );
    assert!(first.json["next_cursor"].as_str().is_some());
    for item in items {
        assert!(item["id"].is_string());
        assert!(item["name"].is_string());
        assert!(item["archetype"].is_string());
        assert!(
            matches!(
                item["status"].as_str(),
                Some("active" | "former" | "bankrupt" | "retired")
            ),
            "valid status label"
        );
        assert_eq!(item["is_former"], item["status"] != "active");
        assert!(item["actor_id"].is_null(), "raw actor id must not leak");
    }
    let ids: Vec<&str> = items
        .iter()
        .map(|item| item["id"].as_str().expect("id"))
        .collect();
    assert!(ids.windows(2).all(|pair| pair[0] <= pair[1]));

    // Cursor pagination is stable and non-overlapping.
    let cursor = first.json["next_cursor"].as_str().expect("cursor");
    let second = get(&app, &format!("/api/agents?limit=5&cursor={cursor}")).await;
    assert_eq!(second.status, StatusCode::OK);
    let second_items = second.json["items"].as_array().expect("second items");
    assert!(second_items.len() <= 5);
    let second_ids: Vec<&str> = second_items
        .iter()
        .map(|item| item["id"].as_str().expect("id"))
        .collect();
    assert!(second_ids.windows(2).all(|pair| pair[0] <= pair[1]));
    assert!(
        second_ids.iter().all(|id| !ids.contains(id)),
        "cursor pages must not overlap"
    );
    assert!(
        second_ids.iter().all(|id| *id > cursor),
        "stable id tie-break cursor"
    );

    // Filters: archetype, generation query and status.
    let filtered = get(&app, "/api/agents?archetype=flipper&status=active&limit=10").await;
    assert_eq!(filtered.status, StatusCode::OK);
    for item in filtered.json["items"].as_array().expect("filtered items") {
        assert_eq!(item["archetype"], "flipper");
        assert_eq!(item["status"], "active");
    }
    let searched = get(
        &app,
        &format!(
            "/api/agents?query={}&status=retired&limit=10",
            retired_name.replace(' ', "%20")
        ),
    )
    .await;
    assert_eq!(searched.status, StatusCode::OK);
    let searched_items = searched.json["items"].as_array().expect("search items");
    assert_eq!(searched_items.len(), 1);
    assert_eq!(searched_items[0]["id"], retired);
    assert_eq!(searched_items[0]["status"], "retired");
    assert_eq!(searched_items[0]["is_former"], true);

    // Former wildcard matches retired/bankrupt archives.
    let formers = get(&app, "/api/agents?status=former&limit=100").await;
    assert_eq!(formers.status, StatusCode::OK);
    assert!(
        formers.json["items"]
            .as_array()
            .expect("former items")
            .iter()
            .any(|item| item["id"] == retired)
    );

    // Generated active agent profile fields.
    let profile = get(&app, &format!("/api/agents/{generated}")).await;
    assert_eq!(profile.status, StatusCode::OK);
    let data = &profile.json;
    assert_eq!(data["id"], generated);
    assert_eq!(data["status"], "active");
    assert_eq!(data["is_former"], false);
    assert!(data["name"].as_str().is_some_and(|v| !v.is_empty()));
    assert!(data["slug"].as_str().is_some_and(|v| !v.is_empty()));
    assert!(data["bio"].as_str().is_some_and(|v| !v.is_empty()));
    assert!(data["tagline"].as_str().is_some_and(|v| !v.is_empty()));
    assert!(
        data["strategy_traits"]
            .as_array()
            .is_some_and(|traits| !traits.is_empty())
    );
    assert!(
        data["home_categories"]
            .as_array()
            .is_some_and(|cats| !cats.is_empty())
    );
    assert!(data["archetype_label"].is_string());
    assert!(data["joined_at_ms"].is_number());
    assert!(data["tenure_ms"].is_number());
    assert!(data["public_stats"].is_object());
    assert!(data["recent_prints"].is_array());
    for forbidden in [
        "actor_id",
        "balances",
        "market_cents",
        "vault_cents",
        "orders",
        "flex_skus",
    ] {
        assert!(data.get(forbidden).is_none(), "private field {forbidden}");
    }
    let profile_text = profile.json.to_string();
    assert!(
        !profile_text.contains("bot_firm_"),
        "no raw actor id in body"
    );
    assert!(
        !profile_text.contains("bot_sniper"),
        "no raw actor id in body"
    );

    // Retired profile remains resolvable and shows archived public stats.
    let former = get(&app, &format!("/api/agents/{retired}")).await;
    assert_eq!(former.status, StatusCode::OK);
    assert_eq!(former.json["status"], "retired");
    assert_eq!(former.json["is_former"], true);
    assert!(former.json["became_former_at_ms"].as_i64().is_some());
    assert!(
        former.json["public_stats"]["prints"]
            .as_u64()
            .is_some_and(|prints| prints >= 1)
    );
    let recent = former.json["recent_prints"]
        .as_array()
        .expect("recent prints");
    assert!(!recent.is_empty());
    assert_eq!(recent[0]["role"], "buyer");
    assert_eq!(recent[0]["counterparty_name"], "VAULT730 Store");
    assert!(recent[0].get("buyer_id").is_none());
    assert!(recent[0].get("seller_id").is_none());

    // Validation and not-found errors.
    let unknown = get(&app, "/api/agents/does_not_exist").await;
    assert_eq!(unknown.status, StatusCode::NOT_FOUND);
    assert_eq!(unknown.json["error"]["code"], "agent_not_found");
    for uri in [
        "/api/agents?status=bogus",
        "/api/agents?archetype=bogus",
        "/api/agents?limit=0",
        "/api/agents?limit=abc",
    ] {
        let bad = get(&app, uri).await;
        assert_eq!(bad.status, StatusCode::BAD_REQUEST, "{uri}");
        assert_eq!(bad.json["error"]["code"], "invalid_request", "{uri}");
    }
    let capped = get(&app, "/api/agents?limit=9999").await;
    assert_eq!(capped.status, StatusCode::OK);
    assert_eq!(capped.json["limit"].as_u64(), Some(100));
    assert!(capped.json["items"].as_array().unwrap().len() <= 100);
}

#[tokio::test]
async fn actors_and_exchange_partners_are_bounded_searched_and_include_generated_agents() {
    let (app, state) = test_app(302).await;
    let (generated, retired) = init_agents(&state).await;
    let (generated_name, retired_name) = {
        let world = state.world.lock().await;
        (
            world.firm_display_name(&generated),
            world.firm_display_name(&retired),
        )
    };
    let _alice = create_profile(&app, "Directory Alice", "standard").await;

    // /api/actors keeps legacy shape, includes archived former agents and is
    // bounded/paginated by stable id cursor.
    let actors = get(&app, "/api/actors?limit=3").await;
    assert_eq!(actors.status, StatusCode::OK);
    let items = actors.json["items"].as_array().expect("actors");
    assert_eq!(items.len(), 3);
    assert!(actors.json["total"].as_u64().unwrap() > 3);
    assert_eq!(actors.json["limit"].as_u64(), Some(3));
    let cursor = actors.json["next_cursor"].as_str().expect("actors cursor");
    let next = get(&app, &format!("/api/actors?limit=3&cursor={cursor}")).await;
    assert_eq!(next.status, StatusCode::OK);
    let next_items = next.json["items"].as_array().expect("next actors");
    assert_eq!(next_items.len(), 3);
    assert!(next_items[0]["id"].as_str().unwrap() > cursor);
    for item in items.iter().chain(next_items.iter()) {
        let object = item.as_object().expect("actor object");
        assert_eq!(object.len(), 3);
    }
    let all = get(&app, "/api/actors?limit=200").await;
    assert_eq!(all.status, StatusCode::OK);
    let actor_items = all.json["items"].as_array().expect("all actors");
    let former_entry = actor_items
        .iter()
        .find(|entry| entry["kind"] == "bot" && entry["name"] == retired_name.as_str())
        .expect("archived former agent listed in actor directory");
    assert!(former_entry["id"].is_string());
    assert!(former_entry["id"].as_str().unwrap().starts_with("bot_"));
    let bad = get(&app, "/api/actors?limit=0").await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    // Exchange partners: bounded pagination, search finds generated agents by
    // public name/id, inactive archived agents are excluded.
    let partners = get(&app, "/api/exchange/partners?limit=3").await;
    assert_eq!(partners.status, StatusCode::OK);
    let p_items = partners.json["items"].as_array().expect("partners");
    assert_eq!(p_items.len(), 3);
    assert!(partners.json["total"].as_u64().unwrap() > 3);
    assert_eq!(partners.json["limit"].as_u64(), Some(3));
    let p_cursor = partners.json["next_cursor"]
        .as_str()
        .expect("partner cursor");
    let p_next = get(
        &app,
        &format!("/api/exchange/partners?limit=3&cursor={p_cursor}"),
    )
    .await;
    assert_eq!(p_next.status, StatusCode::OK);
    assert_eq!(p_next.json["items"].as_array().unwrap().len(), 3);
    let first_ids: Vec<&str> = p_items
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    let next_ids: Vec<&str> = p_next.json["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert!(first_ids.iter().all(|id| !next_ids.contains(id)));

    let search = get(
        &app,
        &format!(
            "/api/exchange/partners?query={}&limit=20",
            generated_name.replace(' ', "%20")
        ),
    )
    .await;
    assert_eq!(search.status, StatusCode::OK);
    let found = search.json["items"].as_array().expect("search partners");
    assert_eq!(found.len(), 1);
    assert!(
        found[0]["name"] == generated_name
            || found[0]["id"]
                .as_str()
                .is_some_and(|id| id.contains(&generated))
    );
    let retired_search = get(
        &app,
        &format!(
            "/api/exchange/partners?query={}&limit=20",
            retired_name.replace(' ', "%20")
        ),
    )
    .await;
    assert_eq!(retired_search.status, StatusCode::OK);
    assert!(retired_search.json["items"].as_array().unwrap().is_empty());
    let capped = get(&app, "/api/exchange/partners?limit=9999").await;
    assert_eq!(capped.status, StatusCode::OK);
    assert_eq!(capped.json["limit"].as_u64(), Some(200));

    // Existing partner detail endpoint remains intact and inventory is bounded.
    let detail = get(&app, "/api/exchange/partners/trade_desk").await;
    assert_eq!(detail.status, StatusCode::OK);
    assert!(detail.json["inventory"].is_array());
}

#[test]
fn agent_directory_query_defaults_are_bounded_for_t31_consumers() {
    let query = engine::sim::bots::AgentDirectoryQuery::default();
    assert_eq!(query.limit, 20);
    assert!(query.query.is_none());
    assert!(query.cursor.is_none());
}
