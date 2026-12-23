//! Public API exposure of the bounded backed Market Maker venue in a full
//! production catalog world.

mod common;

use std::sync::Arc;

use axum::http::{Method, StatusCode};
use common::{send_json, test_config};
use domain::pricebook::{Availability, PriceBookCoverage};
use persistence::MemoryWorldStore;
use serde_json::Value;
use server::app::build_router;
use server::bootstrap::{bootstrap_with_store, default_data_dir};

async fn get(app: &axum::Router, uri: &str) -> common::TestResponse {
    send_json(app, Method::GET, uri, &[], None).await
}

fn mm_inventory_marks(world: &engine::world::World) -> (Vec<String>, Vec<(String, u64)>, i64) {
    let mut instances: Vec<String> = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == engine::market::MARKET_MAKER_ACTOR_ID)
        .map(|instance| instance.id.clone())
        .collect();
    instances.sort();
    let mut stacks: Vec<(String, u64)> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == engine::market::MARKET_MAKER_ACTOR_ID)
        .map(|stack| (stack.sku.clone(), stack.qty))
        .collect();
    stacks.sort();
    let basis = world.market_maker_summary().inventory_basis_cents;
    (instances, stacks, basis)
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn full_world_status_and_book_expose_backed_mm_summary_and_executable_quotes() {
    let mut config = test_config(41);
    config.data_dir = default_data_dir();
    let state = bootstrap_with_store(config, Arc::new(MemoryWorldStore::new()))
        .await
        .expect("full production world boots");
    let (active_sku, expected_orders) = {
        let mut world = state.world.lock().await;
        let summary = world.market_maker_summary();
        assert!(summary.enabled);
        assert!(summary.seeded);
        assert_eq!(summary.active_skus, 32);
        assert!(summary.open_orders > 0);
        assert!(summary.cash_cents > 0);
        assert_eq!(summary.reserve_cents, 5_000_000);
        assert!(summary.cash_cents >= summary.reserve_cents);
        assert!(summary.inventory_value_cents > 0);
        assert_eq!(summary.actor_id.as_deref(), Some("market_maker_core"));
        // Fresh full bootstrap applies PriceBook before MM seeding, so every
        // active SKU is selected from live-reference liquid candidates.
        assert_eq!(world.market_maker.active_skus.len(), 32);
        for sku in &world.market_maker.active_skus {
            assert!(
                world.market.pricebook_references.contains_key(sku),
                "active MM SKU `{sku}` must be a live PriceBook reference"
            );
            let seed = world.market.seeds.get(sku).expect("seed");
            assert_eq!(seed.liquidity_tier, "high", "liquid active MM SKU");
        }
        world.validate_invariants().expect("invariants");
        let sku = world
            .market_maker
            .active_skus
            .first()
            .cloned()
            .expect("active sku");
        let before_inventory = mm_inventory_marks(&world);
        let before_active = world.market_maker.active_skus.clone();
        let before_ids = world.market_maker.quote_order_ids.clone();
        let before_total_cash = summary.cash_cents + summary.escrow_cash_cents;

        // Rotate the PriceBook with a changed live reference/tier for one
        // active SKU and a new artifact hash: quotes reconcile without
        // re-minting inventory or changing venue cash, and restart survives.
        let loaded = state.pricebook.as_ref().expect("pricebook loaded");
        let mut rotated = loaded.book.clone();
        let meta = state.catalog.sku(&sku).expect("catalog sku").clone();
        let name = meta.market_hash_name.clone().expect("market hash name");
        let version = meta.phase.clone();
        let entry = rotated
            .entries
            .iter_mut()
            .find(|entry| entry.market_hash_name == name && entry.version == version)
            .expect("pricebook entry for active sku");
        let old_median = entry
            .median_price_cents
            .unwrap_or(entry.min_price_cents.unwrap_or(100).max(1));
        let new_median = old_median
            .saturating_mul(2)
            .clamp(1, domain::pricebook::MAX_PRICE_CENTS);
        entry.quantity = 1;
        entry.availability = Availability::LiveListing;
        entry.suggested_price_cents = Some((new_median / 2).max(1));
        entry.min_price_cents = Some(new_median);
        entry.median_price_cents = Some(new_median);
        entry.mean_price_cents = Some(new_median);
        entry.max_price_cents = Some(new_median);
        rotated.coverage = PriceBookCoverage::compute(&rotated.entries);
        let rotated_sha = "e".repeat(64);
        let outcome = world
            .apply_pricebook(&rotated, &rotated_sha)
            .expect("rotated pricebook applies");
        assert!(outcome.is_applied());
        assert_eq!(world.market_maker.active_skus, before_active);
        assert_eq!(mm_inventory_marks(&world), before_inventory);
        assert_eq!(
            world.market_maker_summary().cash_cents
                + world.market_maker_summary().escrow_cash_cents,
            before_total_cash
        );
        assert_ne!(world.market_maker.quote_order_ids, before_ids);
        for old_id in &before_ids {
            assert!(
                world
                    .market
                    .orders
                    .get(old_id)
                    .expect("old quote")
                    .status
                    .is_terminal()
            );
        }
        assert_eq!(
            world.market.seeds.get(&sku).expect("seed").seed_price_cents,
            new_median
        );
        world
            .validate_invariants()
            .expect("invariants after rotation");

        let snapshot = world.to_snapshot_value().expect("snapshot");
        let mut loaded_world =
            engine::world::World::from_snapshot_value(snapshot).expect("decode rotated snapshot");
        loaded_world
            .hydrate_loaded_snapshot(&state.catalog, &state.content)
            .expect("hydrate rotated snapshot");
        assert_eq!(loaded_world.market_maker.active_skus, before_active);
        assert_eq!(mm_inventory_marks(&loaded_world), before_inventory);
        loaded_world
            .validate_invariants()
            .expect("restart invariants");
        // Restore the initial stored snapshot's state is covered by the
        // engine snapshot roundtrip; keep the live world at initial refs for
        // the API assertions below by re-applying the original artifact.
        let restored = world
            .apply_pricebook(&loaded.book, &"a".repeat(64))
            .expect("restore original pricebook");
        assert!(restored.is_applied());
        (sku, world.market_maker_summary().open_orders)
    };
    let app = build_router(state);

    let status = get(&app, "/api/market-data/status").await;
    assert_eq!(status.status, StatusCode::OK);
    let mm = &status.json["market_maker"];
    assert_eq!(mm["enabled"], true);
    assert_eq!(mm["executable"], false);
    let backed = &mm["backed"];
    assert_eq!(backed["enabled"], true);
    assert_eq!(backed["seeded"], true);
    assert_eq!(backed["source"], "backed_market_maker");
    assert_eq!(backed["actor_id"], "market_maker_core");
    assert_eq!(backed["status"], "active");
    assert_eq!(backed["active_skus"], 32);
    assert_eq!(backed["open_orders"], expected_orders);
    assert!(backed["cash_cents"].as_i64().unwrap_or(0) >= 5_000_000);
    assert!(backed["escrow_cash_cents"].as_i64().unwrap_or(-1) >= 0);
    assert!(backed["inventory_value_cents"].as_i64().unwrap_or(0) > 0);
    assert!(backed["exposure_cents"].as_i64().unwrap_or(0) > 0);
    assert!(backed["drawdown_bps"].as_i64().unwrap_or(-1) >= 0);
    assert_eq!(backed["requote_interval_ticks"], 1);
    assert_eq!(backed["quote_ttl_ticks"], 5);
    assert_eq!(backed["initial_capital_cents"], 50_000_000);
    // No secret-like keys are exposed in the status payload.
    let text = serde_json::to_string(&status.json).expect("status json");
    assert!(!text.contains("token"));
    assert!(!text.contains("secret"));
    assert!(!text.contains("password"));

    let book = get(&app, &format!("/api/market/items/{active_sku}/book")).await;
    assert_eq!(book.status, StatusCode::OK);
    let mm_levels = book.json["bids"]
        .as_array()
        .into_iter()
        .chain(book.json["asks"].as_array())
        .flatten()
        .filter(|level| level["market_maker_qty"].as_u64().unwrap_or(0) > 0)
        .count();
    assert!(
        mm_levels > 0,
        "backed MM quotes visible in public book levels"
    );
    let first_mm = book.json["bids"]
        .as_array()
        .into_iter()
        .chain(book.json["asks"].as_array())
        .flatten()
        .find(|level| level["market_maker_qty"].as_u64().unwrap_or(0) > 0)
        .expect("MM level");
    assert!(first_mm["market_maker_order_count"].as_u64().unwrap_or(0) >= 1);
    assert!(
        first_mm["qty"].as_u64().unwrap_or(0) >= first_mm["market_maker_qty"].as_u64().unwrap_or(0)
    );
    assert_eq!(book.json["indicative_book"]["executable"], false);

    // Detail response includes the same display-only indicative depth while
    // real MM orders remain part of normal book stats.
    let detail = get(&app, &format!("/api/market/items/{active_sku}")).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["indicative_book"]["executable"], false);
    let quote_stats: &Value = &detail.json["stats"];
    assert!(quote_stats["best_bid_cents"].as_i64().unwrap_or(0) > 0);
    assert!(quote_stats["best_ask_cents"].as_i64().unwrap_or(0) > 0);
}
