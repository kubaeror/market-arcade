//! Task T32/T33 public profile fields, narratives and legacy hall API routes.

#![allow(clippy::too_many_lines)]

mod common;

use axum::http::{Method, StatusCode};
use common::{TestResponse, send_json, test_app};
use domain::enums::Venue;
use engine::tape::TapePrintInput;

async fn get(app: &axum::Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

#[tokio::test]
async fn agent_profile_exposes_realism_metadata_and_narrative_routes_when_enabled() {
    let (app, state) = test_app(441).await;
    let (firm_id, actor_id, retired_id) = {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        world.ensure_bots_initialized(now);
        let generated = world.birth_agent("flipper", now).expect("generated firm");
        let actor = world
            .bots
            .bots
            .get(&generated)
            .expect("firm")
            .actor_id
            .clone();
        let retired = world.birth_agent("sniper", now).expect("retired firm");
        let retired_actor = world
            .bots
            .bots
            .get(&retired)
            .expect("firm")
            .actor_id
            .clone();
        let _ = world.record_tape_print(TapePrintInput {
            sku: "crate-4090_stack".to_string(),
            qty: 1,
            unit_price_cents: 5_000,
            gross_cents: 5_000,
            venue: Venue::Market,
            buyer_id: actor.clone(),
            seller_id: retired_actor,
            side: Some(engine::market::OrderSide::Buy),
            trade_id: None,
            order_id: None,
            maker_order_id: None,
            related_ids: Vec::new(),
            fee_cents: 0,
        });
        let _ = world.rebrand_agent(&generated, now + 100);
        assert!(world.retire_agent(&retired, now + 200));
        world.refresh_narratives(now + 300);
        (generated, actor, retired)
    };

    // Directory profile additive T32/T33 fields with stable id resolution.
    let profile = get(&app, &format!("/api/agents/{firm_id}")).await;
    assert_eq!(profile.status, StatusCode::OK);
    for field in [
        "strategy_style",
        "risk_tolerance_bps",
        "horizon_ticks",
        "career_tier",
        "promotions",
        "demotions",
        "reputation",
        "trust_bps",
        "aliases",
        "rebrand_history",
        "career_history",
        "npc_rivalries",
        "npc_challenges",
    ] {
        assert!(
            profile.json.get(field).is_some(),
            "profile missing additive field {field}"
        );
    }
    assert_eq!(profile.json["id"], firm_id);
    assert!(
        profile.json["aliases"]
            .as_array()
            .is_some_and(|aliases| !aliases.is_empty()),
        "rebrand alias published"
    );
    let raw = profile.json.to_string();
    assert!(!raw.contains(&actor_id), "raw actor id must not leak");

    // Narratives route returns bounded public faction metadata/stats.
    let narratives = get(&app, "/api/narratives").await;
    assert_eq!(narratives.status, StatusCode::OK);
    assert_eq!(narratives.json["enabled"], true);
    assert!(narratives.json["factions"].is_array());
    assert!(!narratives.json["factions"].as_array().unwrap().is_empty());
    assert!(narratives.json["inter_faction_flows"].is_array());
    assert!(narratives.json["arcs"].is_array());
    for faction in narratives.json["factions"].as_array().unwrap() {
        assert!(faction["id"].is_string());
        assert!(faction["member_ids"].is_array());
        assert!(faction["member_accounts"].is_number());
        assert!(
            faction.get("balance_cents").is_none(),
            "no shared faction wallet"
        );
    }

    // Legacy hall exposes archived former stats and old refs.
    let hall = get(&app, "/api/legacy-hall").await;
    assert_eq!(hall.status, StatusCode::OK);
    assert_eq!(hall.json["enabled"], true);
    let entries = hall.json["entries"].as_array().expect("entries");
    let entry = entries
        .iter()
        .find(|entry| entry["firm_id"] == retired_id)
        .expect("archived firm entry");
    assert!(
        entry["public_volume_cents"]
            .as_i64()
            .is_some_and(|v| v >= 5_000)
    );
    assert!(entry["public_prints"].as_u64().is_some_and(|v| v >= 1));
    assert!(hall.json["seasonal_arcs"].is_array());
    assert!(hall.json["obituaries"].is_array());
}

#[tokio::test]
async fn narrative_routes_are_clean_and_empty_when_disabled() {
    let (app, state) = test_app(442).await;
    let revision_clean;
    {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        world.ensure_bots_initialized(now);
        // Populate narrative state first, then disable at runtime.
        world.world_time_ms = now + 1_000;
        world.refresh_narratives(now + 1_000);
        assert!(world.narratives_view().enabled);
        assert!(!world.narratives_view().factions.is_empty());
        world.rules.simulation.narratives_enabled = false;
        world.refresh_narratives(now + 2_000);
        assert!(world.leagues.narratives.is_empty());
        revision_clean = world.revision;
        // Disabled refresh on already-clean state is mutation-free.
        world.refresh_narratives(now + 3_000);
        assert_eq!(world.revision, revision_clean);
        assert!(
            !world
                .to_snapshot_value()
                .expect("clean snapshot")
                .to_string()
                .contains("\"narratives\"")
        );
    }
    let narratives = get(&app, "/api/narratives").await;
    assert_eq!(narratives.status, StatusCode::OK);
    assert_eq!(narratives.json["enabled"], false);
    assert!(narratives.json["factions"].as_array().unwrap().is_empty());
    assert!(
        narratives.json["inter_faction_flows"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(narratives.json["arcs"].as_array().unwrap().is_empty());
    assert_eq!(narratives.json["revision"].as_u64(), Some(revision_clean));

    let hall = get(&app, "/api/legacy-hall").await;
    assert_eq!(hall.status, StatusCode::OK);
    assert_eq!(hall.json["enabled"], false);
    assert!(hall.json["entries"].as_array().unwrap().is_empty());
    assert!(hall.json["obituaries"].as_array().unwrap().is_empty());
    assert!(hall.json["seasonal_arcs"].as_array().unwrap().is_empty());
    assert_eq!(hall.json["revision"].as_u64(), Some(revision_clean));
    let narratives_again = get(&app, "/api/narratives").await;
    assert_eq!(
        narratives_again.json["revision"].as_u64(),
        Some(revision_clean),
        "disabled GET routes must not mutate revision"
    );
}
