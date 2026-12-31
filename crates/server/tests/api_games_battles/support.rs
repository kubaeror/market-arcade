use std::fs;
use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::http::{HeaderMap, Method, Request, StatusCode};
use domain::enums::Wallet;
use engine::progression::time::week_index;
use engine::sim::bots::BotFirm;
use engine::world::World;
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::state::AppState;
use tower::ServiceExt;

use crate::common::{self, test_config_full};

pub(super) const CHEAP_CASE: &str = "gcase_0072";
pub(super) const STANDARD_CASE: &str = "gcase_0015";
pub(super) const TEST_BOT_FUNDS_CENTS: i64 = 100_000_000;
pub(super) const QUOTE_URI: &str = "/api/games/battles/quote";
pub(super) const EXECUTE_URI: &str = "/api/games/battles";

pub(super) struct RawResponse {
    pub(super) status: StatusCode,
    pub(super) headers: HeaderMap,
    pub(super) bytes: Vec<u8>,
}

impl RawResponse {
    pub(super) fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or(Value::Null)
    }

    pub(super) fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|value| value.to_str().ok())
    }
}

pub(super) async fn request_raw(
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

pub(super) async fn post_json_raw(
    app: &Router,
    uri: &str,
    headers: &[(&str, &str)],
    body: &Value,
) -> RawResponse {
    let text = body.to_string();
    request_raw(app, Method::POST, uri, headers, Some(&text)).await
}

pub(super) async fn full_app_with_store(
    seed: u64,
    store: Arc<MemoryWorldStore>,
) -> (Router, AppState) {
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

pub(super) fn temp_full_data_with_population_disabled() -> tempfile::TempDir {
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

pub(super) async fn world_snapshot(state: &AppState) -> Value {
    let world = state.world.lock().await;
    serde_json::to_value(&*world).expect("world snapshot")
}

pub(super) async fn set_vault_balance(state: &AppState, profile_id: &str, cents: i64) {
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
pub(super) async fn seed_test_bots(state: &AppState, now_ms: i64) {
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

pub(super) async fn install_single_budget_bot(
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

pub(super) async fn case_price(state: &AppState, case_id: &str) -> i64 {
    let world = state.world.lock().await;
    world
        .games_catalog
        .case(case_id)
        .unwrap_or_else(|| panic!("case {case_id} exists"))
        .price_cents
}

/// Returns `(available_seasonal_case, off_season_case, current_event_case)`.
pub(super) async fn seasonal_case_ids(state: &AppState) -> (String, String, String) {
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

pub(super) async fn clear_world_events(state: &AppState) {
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

pub(super) fn owned_item_count(world: &World, owner_id: &str) -> usize {
    world.owned_stacks(owner_id).len() + world.owned_instances(owner_id).len()
}

#[allow(clippy::type_complexity)]
pub(super) async fn battle_tracking(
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

pub(super) fn contains_key_recursive(value: &Value, predicate: &impl Fn(&str) -> bool) -> bool {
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

pub(super) fn assert_no_favorite_fields(value: &Value, context: &str) {
    let found = contains_key_recursive(value, &|key| {
        key.contains("favorite") || key == "preferences" || key == "instant_resolve"
    });
    assert!(
        !found,
        "{context} must not embed favorite/preference fields: {value}"
    );
}
