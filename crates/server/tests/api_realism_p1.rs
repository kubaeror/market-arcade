//! Task T56 public realism overview, analyst track records and profile
//! sponsorship DTO routes.

#![allow(clippy::assert_is_empty)]

mod common;

use axum::http::{Method, StatusCode};
use common::{TestResponse, send_json, test_app};

async fn get(app: &axum::Router, uri: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

#[tokio::test]
async fn realism_and_track_record_routes_are_disabled_clean_by_default() {
    let (app, state) = test_app(451).await;
    let revision;
    {
        let world = state.world.lock().await;
        assert!(!world.rules.simulation.realism.enabled);
        revision = world.revision;
    }
    let overview = get(&app, "/api/realism/overview").await;
    assert_eq!(overview.status, StatusCode::OK);
    assert_eq!(overview.json["enabled"], false);
    assert!(
        overview.json["sponsor_contracts"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        overview.json["sponsor_stories"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(overview.json["negotiations"].as_array().unwrap().is_empty());
    assert!(
        overview.json["auction_events"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(overview.json["revision"].as_u64(), Some(revision));
    let track = get(&app, "/api/analyst/track-records").await;
    assert_eq!(track.status, StatusCode::OK);
    assert_eq!(track.json["enabled"], false);
    assert!(track.json["records"].as_array().unwrap().is_empty());
    assert!(track.json["rumor_cycles"].as_array().unwrap().is_empty());
    assert_eq!(track.json["revision"].as_u64(), Some(revision));
    let again = get(&app, "/api/realism/overview").await;
    assert_eq!(again.json["revision"].as_u64(), Some(revision));
}

#[tokio::test]
async fn realism_overview_sponsorships_track_records_and_profile_fields_when_enabled() {
    let (app, state) = test_app(452).await;
    let (firm_id, firm_actor) = {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        world.ensure_bots_initialized(now);
        world.rules.simulation.realism.enabled = true;
        let firm = world
            .bots
            .bots
            .values()
            .find(|bot| bot.is_active() && bot.id.starts_with("firm_"))
            .cloned()
            .or_else(|| {
                world
                    .bots
                    .bots
                    .values()
                    .find(|bot| bot.is_active())
                    .cloned()
            })
            .expect("active firm");
        world
            .create_sponsor_contract(
                "external_sector",
                &firm.id,
                "sponsorship",
                12_500,
                1,
                1,
                now,
            )
            .expect("sponsor contract");
        let _ = world.record_analyst_forecast(&firm.id, "crate-4090_stack", now);
        (firm.id, firm.actor_id)
    };
    let overview = get(&app, "/api/realism/overview").await;
    assert_eq!(overview.status, StatusCode::OK);
    assert_eq!(overview.json["enabled"], true);
    let contracts = overview.json["sponsor_contracts"].as_array().unwrap();
    assert_eq!(contracts.len(), 1);
    assert_eq!(contracts[0]["amount_cents"], 12_500);
    assert_eq!(contracts[0]["status"], "completed");
    assert_eq!(contracts[0]["sponsor_label"], "External sector");
    assert!(
        contracts[0]["recipient_label"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    );
    let raw = overview.json.to_string();
    assert!(!raw.contains(&firm_actor), "raw actor id must not leak");
    assert!(overview.json["total_sponsor_paid_cents"].as_i64().unwrap() >= 12_500);
    assert!(
        overview.json["total_external_sponsor_cents"]
            .as_i64()
            .unwrap()
            >= 12_500
    );
    assert!(overview.json["track_records"]["metrics"]["total_issued"].is_number());

    let track = get(&app, "/api/analyst/track-records").await;
    assert_eq!(track.status, StatusCode::OK);
    assert_eq!(track.json["enabled"], true);
    assert_eq!(track.json["metrics"]["total_issued"], 1);
    assert!(track.json["records"].is_array());
    assert!(track.json["rumor_cycles"].is_array());

    let profile = get(&app, &format!("/api/agents/{firm_id}")).await;
    assert_eq!(profile.status, StatusCode::OK);
    let sponsorships = profile.json["sponsorships"]
        .as_array()
        .expect("sponsorships");
    assert_eq!(sponsorships.len(), 1);
    assert_eq!(sponsorships[0]["kind"], "sponsorship");
    assert_eq!(sponsorships[0]["amount_cents"], 12_500);
}
