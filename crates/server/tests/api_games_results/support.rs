use std::sync::Arc;

use crate::common::{self, create_profile, send_json, test_app_full, test_config_full};
use axum::Router;
use axum::body::Body;
use axum::http::{Method, Request, StatusCode};
use domain::enums::{LockKind, Wallet};
use domain::rng::StreamRng;
use engine::games::BattleRequest;
use engine::progression::time::week_index;
use engine::vault::IntakeState;
use engine::world::World;
use http_body_util::BodyExt;
use persistence::MemoryWorldStore;
use serde_json::{Value, json};
use server::app::build_router;
use server::bootstrap::bootstrap_with_store;
use server::state::AppState;
use tower::ServiceExt;

pub(super) const STICKER: &str = "sticker-34_stack";
pub(super) const KEY: &str = "key-1385_stack";
pub(super) const UPGRADER_TARGET: &str = "keychain-5_stack";
pub(super) const BATTLE_CASE: &str = "gcase_0072";

pub(super) struct RawResponse {
    pub(super) status: StatusCode,
    pub(super) bytes: Vec<u8>,
}

impl RawResponse {
    pub(super) fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or(Value::Null)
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
    let bytes = response
        .into_body()
        .collect()
        .await
        .expect("body collects")
        .to_bytes()
        .to_vec();
    RawResponse { status, bytes }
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

pub(super) async fn funded_app(seed: u64) -> (Router, AppState, String, String) {
    let (app, state) = test_app_full(seed).await;
    let profile_id = create_profile(&app, "Result Tester", "standard").await;
    set_vault_balance(&state, &profile_id, 100_000_000).await;
    let (cookie, _) = common::select_profile(&app, &profile_id, false).await;
    (app, state, profile_id, cookie)
}

pub(super) async fn open_case(
    app: &Router,
    cookie: &str,
    key: &str,
    case_id: &str,
    qty: u64,
) -> Value {
    let response = send_json(
        app,
        Method::POST,
        &format!("/api/games/cases/{case_id}/open"),
        &[("Cookie", cookie), ("X-Idempotency-Key", key)],
        Some(json!({ "qty": qty })),
    )
    .await;
    assert_eq!(response.status, StatusCode::OK, "{:?}", response.json);
    response.json
}

pub(super) fn outcome_refs(outcomes: &[Value]) -> Vec<Value> {
    outcomes
        .iter()
        .map(|outcome| {
            json!({
                "kind": outcome["kind"],
                "item_id": outcome["item_id"],
            })
        })
        .collect()
}

pub(super) fn outcome_skus(outcomes: &[Value]) -> Vec<String> {
    let mut skus: Vec<String> = outcomes
        .iter()
        .filter_map(|outcome| outcome["sku"].as_str().map(str::to_string))
        .collect();
    skus.sort();
    skus.dedup();
    skus
}

pub(super) fn set_reference(world: &mut World, sku: &str, cents: i64) {
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), cents);
    if let Some(seed) = world.market.seeds.get_mut(sku) {
        seed.seed_price_cents = cents;
    }
    if let Some(state) = world.market.skus.get_mut(sku) {
        state.seed_price_cents = cents;
        state.reference_price_cents = cents;
        state.reference_anchor_cents = cents;
        state.fvm_cents = cents;
        state.fvm_tick_start_cents = cents;
    }
}

pub(super) fn reset_buyback_locked(world: &mut World, skus: &[String]) {
    for sku in skus {
        world.vault.stock_units.insert(sku.clone(), 0);
        if let Some(state) = world.vault.skus.get_mut(sku) {
            state.intake_state = IntakeState::Open;
            state.state_since_ms = world.world_time_ms;
        }
        let category = world
            .catalog
            .sku(sku)
            .map_or_else(String::new, |meta| meta.category.clone());
        let _ = world.refresh_vault_category_state(&category);
    }
    world.vault.house.treasury.reserve_cents = world
        .vault
        .house
        .treasury
        .reserve_cents
        .max(world.vault.house.treasury.target_cents.max(1));
}

pub(super) async fn reset_buyback(state: &AppState, skus: &[String]) {
    let mut world = state.world.lock().await;
    reset_buyback_locked(&mut world, skus);
}

pub(super) fn mint_stack(
    world: &mut World,
    profile: &str,
    sku: &str,
    qty: u64,
    basis: i64,
    source: &str,
    unlock_at_ms: Option<i64>,
) -> String {
    world
        .mint_stack_with_origin(
            profile,
            sku,
            qty,
            basis,
            source,
            source,
            unlock_at_ms,
            unlock_at_ms.map(|_| LockKind::Reward),
        )
        .expect("mint stack")
}

pub(super) async fn wallet_balance(state: &AppState, profile: &str) -> i64 {
    let world = state.world.lock().await;
    world.venue_balance(profile, Wallet::Vault)
}

pub(super) async fn world_snapshot(state: &AppState) -> Value {
    let world = state.world.lock().await;
    serde_json::to_value(&*world).expect("world snapshot")
}

pub(super) fn find_upgrade_seed(serial: u64, chance_bps: i64, want_win: bool) -> u64 {
    for seed in 0..=2_000_000_u64 {
        let mut rng = StreamRng::derive(seed, "games_upgrade", serial);
        let roll = i64::try_from(rng.below(10_000)).expect("roll fits i64");
        if (roll < chance_bps) == want_win {
            return seed;
        }
    }
    panic!("no upgrade seed found for requested win/loss");
}

pub(super) fn reset_case_buyback_locked(world: &mut World, case_id: &str) {
    let skus: Vec<String> = world
        .games_catalog
        .case(case_id)
        .unwrap_or_else(|| panic!("case {case_id} exists"))
        .drop_table
        .iter()
        .map(|entry| entry.sku.clone())
        .collect();
    reset_buyback_locked(world, &skus);
    world.vault.house.treasury.reserve_cents =
        world.vault.house.treasury.reserve_cents.max(100_000_000);
}

pub(super) async fn seed_battle_bots(state: &AppState) {
    state
        .commit_mutation(|world| {
            world.ensure_bots_initialized(world.world_time_ms);
            let week = week_index(world.world_time_ms);
            let actors: Vec<(String, String)> = world
                .bots
                .bots
                .values()
                .filter(|bot| bot.is_active() && !bot.is_analyst)
                .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
                .collect();
            for (firm_id, actor_id) in actors {
                if let Some(bot) = world.bots.bots.get_mut(&firm_id) {
                    bot.weekly_budget_cents = 100_000_000;
                    bot.weekly_budget_overridden = true;
                    bot.weekly_spent_cents = 0;
                    bot.week_index = week;
                    bot.status = "active".to_string();
                }
                world
                    .venue_accounts
                    .accounts
                    .entry(actor_id)
                    .or_default()
                    .vault_cents = 100_000_000;
            }
            Ok(())
        })
        .await
        .expect("seed battle bots");
}

pub(super) async fn find_battle_seed(
    state: &AppState,
    profile_id: &str,
    request: &BattleRequest,
    want_player_win: bool,
) -> u64 {
    let world = state.world.lock().await;
    let now_ms = world.world_time_ms;
    for attempt in 0..=256_u64 {
        let mut probe = world.clone();
        probe.seed = world.seed.wrapping_add(attempt);
        let result = probe
            .execute_case_battle(profile_id, request, now_ms)
            .expect("probe battle executes");
        if (result.winner_seat == 0) == want_player_win {
            return probe.seed;
        }
    }
    panic!("no battle seed found for requested winner");
}

pub(super) fn line_for<'a>(lines: &'a [Value], item_id: &str) -> &'a Value {
    lines
        .iter()
        .find(|line| line["item_id"].as_str() == Some(item_id))
        .unwrap_or_else(|| panic!("missing preview line for {item_id}"))
}
