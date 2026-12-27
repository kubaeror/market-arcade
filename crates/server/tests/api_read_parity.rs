//! Read-model parity tests: optimized list/movers/vault/intake/lookup routes
//! must match direct `World::quote`/Vault pricing scans across orders, ticks
//! and revisions, and the new bounded contracts must validate inputs.

mod common;

use std::collections::BTreeMap;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use domain::catalog::Catalog;
use engine::market::{MarketQuote, Order, OrderEscrow, OrderKind, OrderSide, OrderStatus};
use engine::vault::sku_quote;
use engine::world::World;
use serde_json::{Value, json};
use server::state::AppState;

async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await,
        None => send_json(app, Method::GET, uri, &[], None).await,
    }
}

fn insert_order(
    world: &mut World,
    serial: u64,
    sku: &str,
    side: OrderSide,
    price: i64,
    owner: &str,
) {
    let now = world.world_time_ms;
    let id = format!("ord_parity_{serial:08}");
    world.market.orders.insert(
        id.clone(),
        Order {
            id,
            owner_id: owner.to_string(),
            sku: sku.to_string(),
            side,
            kind: OrderKind::Limit,
            price_cents: Some(price),
            qty: 10,
            remaining_qty: 10,
            filled_qty: 0,
            filled_notional_cents: 0,
            status: OrderStatus::Open,
            created_at_ms: now.saturating_add(
                i64::try_from(serial)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(1_000),
            ),
            updated_at_ms: now,
            seq: serial,
            ladder_id: None,
            iceberg_id: None,
            escrow: OrderEscrow::default(),
            budget_charged_cents: 0,
            budget_week: 0,
        },
    );
    world.market.rebuild_book_index();
}

#[allow(clippy::too_many_lines)]
async fn seed_book(state: &AppState, alice: &str) {
    let mut world = state.world.lock().await;
    let skus: Vec<String> = state
        .catalog
        .skus
        .iter()
        .take(55)
        .map(|sku| sku.id.clone())
        .collect();
    let mut serial = 1u64;
    for (index, sku) in skus.iter().enumerate() {
        let seed = world.market.seed(sku).map_or(1_000, |s| s.seed_price_cents);
        insert_order(
            &mut world,
            serial,
            sku,
            OrderSide::Buy,
            seed.saturating_sub(3 + (i64::try_from(index).unwrap_or(0) % 5))
                .max(1),
            "bot_parity_a",
        );
        serial += 1;
        insert_order(
            &mut world,
            serial,
            sku,
            OrderSide::Sell,
            seed.saturating_add(2 + (i64::try_from(index).unwrap_or(0) % 7))
                .max(1),
            "bot_parity_b",
        );
        serial += 1;
        insert_order(
            &mut world,
            serial,
            sku,
            OrderSide::Sell,
            seed.saturating_add(20).max(1),
            "bot_parity_c",
        );
        serial += 1;
    }
    // Alice's own aggressive ask on the first SKU exercises viewer-excluded FVM.
    let sku = skus[0].clone();
    insert_order(&mut world, serial, &sku, OrderSide::Sell, 1, alice);
    serial += 1;
    // Terminal/market orders must not affect top-of-book.
    let terminal_id = format!("ord_parity_{serial:08}");
    let now_ms = world.world_time_ms;
    world.market.orders.insert(
        terminal_id.clone(),
        Order {
            id: terminal_id,
            owner_id: "bot_parity_filled".to_string(),
            sku: sku.clone(),
            side: OrderSide::Sell,
            kind: OrderKind::Limit,
            price_cents: Some(1),
            qty: 10,
            remaining_qty: 0,
            filled_qty: 10,
            filled_notional_cents: 10,
            status: OrderStatus::Filled,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            seq: serial,
            ladder_id: None,
            iceberg_id: None,
            escrow: OrderEscrow::default(),
            budget_charged_cents: 0,
            budget_week: 0,
        },
    );
    world.market.rebuild_book_index();
    serial += 1;
    let tick_ms = world.rules.tick_ms.max(1);
    let tick = u64::try_from(world.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
    let now_ms = world.world_time_ms;
    let movers: Vec<String> = state
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.stackable)
        .take(4)
        .map(|sku| sku.id.clone())
        .collect();
    let closes = [1_300_i64, 1_200, 700, 800];
    for (sku, close) in movers.iter().zip(closes) {
        let market = world.market.ensure_state(sku).expect("state");
        market.last_price_cents = Some(close);
        market.candles = vec![engine::market::Candle {
            tick,
            start_ms: now_ms,
            open_cents: 1_000,
            high_cents: 1_000.max(close),
            low_cents: 1_000.min(close),
            close_cents: close,
            volume_qty: 5 + u64::try_from(close % 7).unwrap_or(0),
            volume_gross_cents: close.saturating_mul(5),
            trades: 1,
        }];
    }
    let _ = serial;
}

fn direct_quotes(world: &World, viewer: Option<&str>) -> BTreeMap<String, MarketQuote> {
    world
        .catalog
        .skus
        .keys()
        .map(|sku| (sku.clone(), world.quote(sku, viewer).expect("direct quote")))
        .collect()
}

fn quote_discount(quote: &MarketQuote) -> Option<i64> {
    quote.best_ask_cents.and_then(|ask| {
        if quote.reference_price_cents > 0 {
            Some(engine::valuation::mul_div_sat(
                quote.reference_price_cents.saturating_sub(ask),
                10_000,
                quote.reference_price_cents,
            ))
        } else {
            None
        }
    })
}

fn assert_market_item_matches_quote(item: &Value, quote: &MarketQuote, world: &World) {
    assert_eq!(item["sku"], quote.sku);
    assert_eq!(item["seed_price_cents"], quote.seed_price_cents);
    assert_eq!(item["reference_price_cents"], quote.reference_price_cents);
    assert_eq!(item["fvm_cents"], quote.fvm_cents);
    assert_eq!(item["confidence_bps"], quote.confidence_bps);
    assert_eq!(item["best_bid_cents"], json!(quote.best_bid_cents));
    assert_eq!(item["best_ask_cents"], json!(quote.best_ask_cents));
    assert_eq!(item["mid_cents"], json!(quote.mid_cents));
    assert_eq!(item["spread_bps"], json!(quote.spread_bps));
    assert_eq!(item["last_price_cents"], json!(quote.last_price_cents));
    assert_eq!(item["change_24h_bps"], json!(quote.change_24h_bps));
    assert_eq!(item["change_7d_bps"], json!(quote.change_7d_bps));
    assert_eq!(item["volume_24h_qty"], quote.volume_24h_qty);
    assert_eq!(item["volume_24h_gross_cents"], quote.volume_24h_gross_cents);
    assert_eq!(item["sparkline"], json!(quote.sparkline));
    assert_eq!(
        item["discount_vs_reference_bps"],
        json!(quote_discount(quote))
    );
    let demand_bps = world
        .vault
        .skus
        .get(&quote.sku)
        .map_or(10_000, |state| state.demand_bps);
    assert_eq!(item["demand"]["score_bps"], demand_bps);
}

#[allow(clippy::too_many_arguments)]
fn expected_market_order(
    catalog: &Catalog,
    quotes: &BTreeMap<String, MarketQuote>,
    newest: &BTreeMap<String, i64>,
    sort: &str,
    only_discounted: bool,
    only_with_orders: bool,
    min_price: Option<i64>,
    max_price: Option<i64>,
) -> Vec<String> {
    let index = engine::catalog_index::CatalogIndex::from_catalog(catalog);
    let mut rows: Vec<(String, i64, Option<i64>, Option<i64>)> = catalog
        .skus
        .iter()
        .filter(|sku| index.sku_is_tradable(&sku.id))
        .filter_map(|sku| {
            let quote = quotes.get(&sku.id)?;
            let effective = quote.best_ask_cents.unwrap_or(quote.reference_price_cents);
            if min_price.is_some_and(|min| effective < min)
                || max_price.is_some_and(|max| effective > max)
            {
                return None;
            }
            let discount = quote_discount(quote);
            if (only_discounted || matches!(sort, "biggest_discount" | "below_steam"))
                && discount.is_none_or(|value| value <= 0)
            {
                return None;
            }
            if only_with_orders && quote.best_bid_cents.is_none() && quote.best_ask_cents.is_none()
            {
                return None;
            }
            Some((
                sku.id.clone(),
                effective,
                discount,
                newest.get(&sku.id).copied(),
            ))
        })
        .collect();
    rows.sort_by(|a, b| {
        let (qa, qb) = (&quotes[&a.0], &quotes[&b.0]);
        let ordering = match sort {
            "best_price" | "price_asc" => a.1.cmp(&b.1),
            "price_desc" => b.1.cmp(&a.1),
            "biggest_discount" => b.2.unwrap_or(i64::MIN).cmp(&a.2.unwrap_or(i64::MIN)),
            "biggest_spread" => qb
                .spread_bps
                .unwrap_or(i64::MIN)
                .cmp(&qa.spread_bps.unwrap_or(i64::MIN)),
            "newly_listed" => b.3.unwrap_or(i64::MIN).cmp(&a.3.unwrap_or(i64::MIN)),
            "top_volume" => qb
                .volume_24h_gross_cents
                .cmp(&qa.volume_24h_gross_cents)
                .then_with(|| qb.volume_24h_qty.cmp(&qa.volume_24h_qty)),
            _ => std::cmp::Ordering::Equal,
        };
        ordering.then_with(|| a.0.cmp(&b.0))
    });
    rows.into_iter().map(|row| row.0).collect()
}

fn newest_listed(world: &World) -> BTreeMap<String, i64> {
    let mut out: BTreeMap<String, i64> = BTreeMap::new();
    for order in world.market.orders.values() {
        if !order.status.is_open() || order.kind != OrderKind::Limit {
            continue;
        }
        let entry = out.entry(order.sku.clone()).or_insert(i64::MIN);
        *entry = (*entry).max(order.created_at_ms);
    }
    out
}

async fn fetch_with_cookie(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    get(app, uri, cookie).await
}

#[tokio::test]
#[allow(clippy::too_many_lines)]
async fn market_and_vault_reads_match_direct_scans_across_mutations_and_ticks() {
    let (app, state) = test_app(101).await;
    let alice = create_profile(&app, "Alice", "standard").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    seed_book(&state, &alice).await;

    // Anonymous market list: exact SKU order and per-row quote parity.
    let quotes_anon = {
        let world = state.world.lock().await;
        direct_quotes(&world, None)
    };
    let newest = {
        let world = state.world.lock().await;
        newest_listed(&world)
    };
    let expected_default = expected_market_order(
        &state.catalog,
        &quotes_anon,
        &newest,
        "best_price",
        false,
        false,
        None,
        None,
    );
    let response = fetch_with_cookie(&app, "/api/market/items?per_page=24", None).await;
    assert_eq!(response.status, StatusCode::OK);
    let items = response.json["items"].as_array().expect("items");
    assert_eq!(items.len(), 24);
    let returned: Vec<String> = items
        .iter()
        .map(|item| item["sku"].as_str().expect("sku").to_string())
        .collect();
    assert_eq!(returned, expected_default[..24], "default list order");
    {
        let world = state.world.lock().await;
        for item in items {
            let sku = item["sku"].as_str().expect("sku");
            assert_market_item_matches_quote(item, &quotes_anon[sku], &world);
        }
    }

    // Sort/filter parity across queries.
    let cases = [
        (
            "sort=price_desc&per_page=12",
            "price_desc",
            false,
            false,
            None,
            None,
        ),
        (
            "sort=biggest_discount&per_page=12",
            "biggest_discount",
            false,
            false,
            None,
            None,
        ),
        (
            "sort=biggest_spread&per_page=12",
            "biggest_spread",
            false,
            false,
            None,
            None,
        ),
        (
            "sort=top_volume&per_page=12",
            "top_volume",
            false,
            false,
            None,
            None,
        ),
        (
            "sort=newly_listed&per_page=12",
            "newly_listed",
            false,
            false,
            None,
            None,
        ),
        (
            "only_discounted=true&per_page=12",
            "best_price",
            true,
            false,
            None,
            None,
        ),
        (
            "only_with_orders=true&per_page=12",
            "best_price",
            false,
            true,
            None,
            None,
        ),
        (
            "price_min_cents=50&price_max_cents=500&per_page=12",
            "best_price",
            false,
            false,
            Some(50),
            Some(500),
        ),
    ];
    for (query, sort, only_discounted, only_with_orders, min_price, max_price) in cases {
        let expected = expected_market_order(
            &state.catalog,
            &quotes_anon,
            &newest,
            sort,
            only_discounted,
            only_with_orders,
            min_price,
            max_price,
        );
        let uri = format!("/api/market/items?{query}");
        let response = fetch_with_cookie(&app, &uri, None).await;
        assert_eq!(response.status, StatusCode::OK, "{uri}");
        let returned: Vec<String> = response.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|item| item["sku"].as_str().expect("sku").to_string())
            .collect();
        let take = expected.len().min(12);
        assert_eq!(returned, expected[..take], "list parity for {uri}");
        assert_eq!(response.json["total"], expected.len(), "total for {uri}");
    }
    let search_quotes = {
        let world = state.world.lock().await;
        let mut map = BTreeMap::new();
        for sku in &state.catalog.skus {
            if sku.category != "stickers" {
                continue;
            }
            let base = state.catalog.base_item(&sku.base_id);
            let base_name = base.map_or_else(|| sku.base_id.clone(), |b| b.name.clone());
            let haystack = format!(
                "{} {} {} {}",
                sku.id.to_lowercase(),
                sku.display_name.to_lowercase(),
                sku.base_id.to_lowercase(),
                base_name.to_lowercase()
            );
            if haystack.contains("banana") {
                map.insert(sku.id.clone(), world.quote(&sku.id, None).expect("quote"));
            }
        }
        map
    };
    let mut expected_search: Vec<String> = search_quotes.keys().cloned().collect();
    expected_search.sort_by(|a, b| {
        let qa = &search_quotes[a];
        let qb = &search_quotes[b];
        qa.best_ask_cents
            .unwrap_or(qa.reference_price_cents)
            .cmp(&qb.best_ask_cents.unwrap_or(qb.reference_price_cents))
            .then_with(|| a.cmp(b))
    });
    let search_response = fetch_with_cookie(
        &app,
        "/api/market/items?search=banana&category=stickers&sort=price_asc&per_page=5",
        None,
    )
    .await;
    let search_skus: Vec<String> = search_response.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .map(|item| item["sku"].as_str().expect("sku").to_string())
        .collect();
    assert_eq!(search_skus, expected_search[..expected_search.len().min(5)]);
    assert_eq!(search_response.json["total"], expected_search.len());

    // Viewer cookie excludes Alice's own quote from FVM while public best ask
    // still reflects the resting order (and differs from anonymous FVM).
    let alice_sku = state.catalog.skus[0].id.clone();
    let anon_quote = quotes_anon[&alice_sku].clone();
    let viewer_quote = {
        let world = state.world.lock().await;
        world.quote(&alice_sku, Some(&alice)).expect("viewer quote")
    };
    assert_ne!(anon_quote.fvm_cents, viewer_quote.fvm_cents);
    let viewer_response = fetch_with_cookie(
        &app,
        &format!("/api/market/items?search={alice_sku}&per_page=5"),
        Some(&cookie),
    )
    .await;
    let viewer_items = viewer_response.json["items"].as_array().expect("items");
    let alice_item = viewer_items
        .iter()
        .find(|item| item["sku"] == alice_sku.as_str())
        .expect("alice sku item");
    {
        let world = state.world.lock().await;
        assert_market_item_matches_quote(alice_item, &viewer_quote, &world);
    }

    // Movers parity (full row construction from direct quotes).
    let expected_movers = {
        let mut gainers = Vec::new();
        let mut losers = Vec::new();
        for sku in &state.catalog.skus {
            let tradable = {
                let world = state.world.lock().await;
                world.is_sku_tradable(&sku.id)
            };
            if !tradable {
                continue;
            }
            let quote = &quotes_anon[&sku.id];
            let Some(change) = quote.change_24h_bps else {
                continue;
            };
            let row = json!({
                "sku": sku.id,
                "name": sku.display_name,
                "category": sku.category,
                "rarity": sku.rarity,
                "image": sku.image,
                "price_cents": quote.last_price_cents.unwrap_or(quote.fvm_cents),
                "last_price_cents": quote.last_price_cents,
                "fvm_cents": quote.fvm_cents,
                "reference_price_cents": quote.reference_price_cents,
                "change_24h_bps": quote.change_24h_bps,
                "change_7d_bps": quote.change_7d_bps,
                "volume_24h_qty": quote.volume_24h_qty,
                "sparkline": quote.sparkline,
            });
            if change > 0 {
                gainers.push((change, sku.id.clone(), row));
            } else if change < 0 {
                losers.push((change, sku.id.clone(), row));
            }
        }
        gainers.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        losers.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        gainers.truncate(6);
        losers.truncate(6);
        (
            gainers.into_iter().map(|row| row.2).collect::<Vec<_>>(),
            losers.into_iter().map(|row| row.2).collect::<Vec<_>>(),
        )
    };
    let movers = fetch_with_cookie(&app, "/api/market/movers?limit=6", None).await;
    assert_eq!(movers.status, StatusCode::OK);
    assert_eq!(movers.json["gainers"], json!(expected_movers.0));
    assert_eq!(movers.json["losers"], json!(expected_movers.1));

    // Detail + variant quote parity.
    let detail_sku = state
        .catalog
        .skus
        .iter()
        .find(|sku| sku.base_id == state.catalog.skus[0].base_id)
        .expect("detail sku")
        .id
        .clone();
    let detail = fetch_with_cookie(&app, &format!("/api/market/items/{detail_sku}"), None).await;
    assert_eq!(detail.status, StatusCode::OK);
    {
        let world = state.world.lock().await;
        let quote = &quotes_anon[&detail_sku];
        assert_eq!(detail.json["stats"]["fvm_cents"], quote.fvm_cents);
        assert_market_item_matches_quote(&detail.json, quote, &world);
        for variant in detail.json["variants"].as_array().expect("variants") {
            let sku = variant["sku"].as_str().expect("variant sku");
            let expected = &quotes_anon[sku];
            assert_eq!(variant["fvm_cents"], expected.fvm_cents);
            assert_eq!(variant["best_bid_cents"], json!(expected.best_bid_cents));
            assert_eq!(variant["best_ask_cents"], json!(expected.best_ask_cents));
            assert_eq!(
                variant["reference_price_cents"],
                expected.reference_price_cents
            );
            assert_eq!(
                variant["last_price_cents"],
                json!(expected.last_price_cents)
            );
        }
    }

    // Vault list default/name and dynamic sorts/filters.
    let (vault_quotes, world_snapshot_quotes) = {
        let world = state.world.lock().await;
        let market = world
            .catalog
            .skus
            .keys()
            .map(|sku| (sku.clone(), world.quote(sku, None).expect("quote")))
            .collect::<BTreeMap<_, _>>();
        let vault = state
            .catalog
            .skus
            .iter()
            .map(|sku| {
                (
                    sku.id.clone(),
                    sku_quote(&world, &sku.id, None).expect("vault"),
                )
            })
            .collect::<BTreeMap<_, _>>();
        (vault, market)
    };
    for (query, sort_mode) in [
        ("per_page=24", "name"),
        ("sort=price_asc&per_page=24", "price"),
        ("sort=discount&per_page=24", "discount"),
        ("only_sale=true&sort=price_desc&per_page=24", "sale"),
    ] {
        let uri = format!("/api/vault/items?{query}");
        let response = fetch_with_cookie(&app, &uri, None).await;
        assert_eq!(response.status, StatusCode::OK, "{uri}");
        let names: BTreeMap<String, String> = state
            .catalog
            .skus
            .iter()
            .map(|sku| (sku.id.clone(), sku.display_name.clone()))
            .collect();
        let catalog_index = engine::catalog_index::CatalogIndex::from_catalog(&state.catalog);
        let mut expected: Vec<String> = state
            .catalog
            .skus
            .iter()
            .filter(|sku| catalog_index.sku_is_retail_sellable(&sku.id))
            .filter(|sku| {
                if sort_mode == "sale" {
                    vault_quotes[&sku.id].promo.is_some()
                } else if sort_mode == "discount" {
                    let reference = world_snapshot_quotes[&sku.id].reference_price_cents.max(1);
                    engine::valuation::mul_div_sat(
                        reference.saturating_sub(vault_quotes[&sku.id].sale_cents),
                        10_000,
                        reference,
                    ) > 0
                } else {
                    true
                }
            })
            .map(|sku| sku.id.clone())
            .collect();
        expected.sort_by(|a, b| {
            let va = &vault_quotes[a];
            let vb = &vault_quotes[b];
            let ordering = match sort_mode {
                "name" => names[a].cmp(&names[b]),
                "price" => va.sale_cents.cmp(&vb.sale_cents),
                "discount" => {
                    let da = engine::valuation::mul_div_sat(
                        world_snapshot_quotes[a]
                            .reference_price_cents
                            .max(1)
                            .saturating_sub(va.sale_cents),
                        10_000,
                        world_snapshot_quotes[a].reference_price_cents.max(1),
                    );
                    let db = engine::valuation::mul_div_sat(
                        world_snapshot_quotes[b]
                            .reference_price_cents
                            .max(1)
                            .saturating_sub(vb.sale_cents),
                        10_000,
                        world_snapshot_quotes[b].reference_price_cents.max(1),
                    );
                    db.cmp(&da)
                }
                _ => vb.sale_cents.cmp(&va.sale_cents),
            };
            ordering.then_with(|| a.cmp(b))
        });
        let returned: Vec<String> = response.json["items"]
            .as_array()
            .expect("vault items")
            .iter()
            .map(|item| item["sku"].as_str().expect("sku").to_string())
            .collect();
        assert_eq!(
            returned,
            expected[..expected.len().min(24)],
            "vault list order {uri}"
        );
        assert_eq!(response.json["total"], expected.len(), "vault total {uri}");
        for item in response.json["items"].as_array().expect("items") {
            let sku = item["sku"].as_str().expect("sku");
            let quote = &world_snapshot_quotes[sku];
            let vquote = &vault_quotes[sku];
            assert_eq!(item["reference_price_cents"], quote.reference_price_cents);
            assert_eq!(item["fvm_cents"], quote.fvm_cents);
            assert_eq!(item["sale_cents"], vquote.sale_cents);
            assert_eq!(item["buyback_cents"], json!(vquote.buyback_cents));
            assert_eq!(item["stock_units"], vquote.stock_units);
            assert_eq!(item["demand_score_bps"], vquote.demand_score_bps);
            let reference = quote.reference_price_cents.max(1);
            let discount = engine::valuation::mul_div_sat(
                reference.saturating_sub(vquote.sale_cents),
                10_000,
                reference,
            );
            assert_eq!(item["discount_vs_reference_bps"], discount);
        }
    }

    // Vault detail variants match direct pricing.
    let vault_detail =
        fetch_with_cookie(&app, &format!("/api/vault/items/{detail_sku}"), None).await;
    assert_eq!(vault_detail.status, StatusCode::OK);
    {
        let world = state.world.lock().await;
        let quote = sku_quote(&world, &detail_sku, None).expect("vault quote");
        assert_eq!(vault_detail.json["sale_cents"], quote.sale_cents);
        assert_eq!(
            vault_detail.json["buyback_cents"],
            json!(quote.buyback_cents)
        );
        assert_eq!(vault_detail.json["stock_units"], quote.stock_units);
        for variant in vault_detail.json["variants"].as_array().expect("variants") {
            let sku = variant["sku"].as_str().expect("variant");
            let expected = sku_quote(&world, sku, None).expect("variant quote");
            assert_eq!(variant["sale_cents"], expected.sale_cents);
            assert_eq!(variant["buyback_cents"], json!(expected.buyback_cents));
            assert_eq!(variant["stock_units"], expected.stock_units);
        }
    }

    // Intake pagination contract + parity with the old per-SKU calculation.
    let intake = fetch_with_cookie(&app, "/api/vault/intake", None).await;
    assert_eq!(intake.status, StatusCode::OK);
    assert_eq!(intake.json["total"], 4081);
    assert_eq!(intake.json["page"], 1);
    assert_eq!(intake.json["per_page"], 100);
    assert_eq!(intake.json["total_pages"], 41);
    let intake_items = intake.json["items"].as_array().expect("intake items");
    assert_eq!(intake_items.len(), 100);
    let catalog_index = engine::catalog_index::CatalogIndex::from_catalog(&state.catalog);
    let mut expected_skus: Vec<String> = state
        .catalog
        .skus
        .iter()
        .filter(|sku| catalog_index.sku_is_tradable(&sku.id))
        .map(|sku| sku.id.clone())
        .collect();
    expected_skus.sort();
    assert_eq!(intake_items[0]["sku"], expected_skus[0]);
    assert_eq!(intake_items[99]["sku"], expected_skus[99]);
    {
        let world = state.world.lock().await;
        let status_map = world.vault_all_category_statuses();
        for item in intake_items {
            let sku = item["sku"].as_str().expect("sku");
            let stock = world.vault_stock_units(sku);
            let mut state_clone = world.vault.skus.get(sku).cloned().unwrap_or_default();
            let days = world.vault_days_of_supply(sku, &mut state_clone);
            let meta = state
                .catalog
                .skus
                .iter()
                .find(|s| s.id == sku)
                .expect("sku");
            let category_state = status_map
                .get(&meta.category)
                .map_or(engine::vault::IntakeState::Open, |status| status.state);
            assert_eq!(item["stock_units"], stock);
            assert_eq!(
                item["target_units_micro"],
                world.vault_target_units_micro(sku)
            );
            assert_eq!(item["soft_cap_units"], world.vault_soft_cap_units(sku));
            assert_eq!(item["hard_cap_units"], world.vault_hard_cap_units(sku));
            assert_eq!(item["intake_state"], state_clone.intake_state.as_str());
            assert_eq!(item["category_state"], category_state.as_str());
            assert_eq!(item["demand_score_bps"], state_clone.demand_bps);
            assert_eq!(item["days_of_supply"], days);
        }
    }
    let intake_page2 = fetch_with_cookie(&app, "/api/vault/intake?page=2", None).await;
    assert_eq!(intake_page2.json["items"][0]["sku"], expected_skus[100]);
    let intake_big = fetch_with_cookie(&app, "/api/vault/intake?per_page=1000", None).await;
    assert_eq!(intake_big.json["per_page"], 500);
    assert_eq!(intake_big.json["items"].as_array().map(Vec::len), Some(500));
    assert_eq!(intake_big.json["total_pages"], 9);
    let intake_end = fetch_with_cookie(&app, "/api/vault/intake?page=999", None).await;
    assert_eq!(intake_end.json["items"], json!([]));
    assert_eq!(intake_end.json["total"], 4081);
    let intake_skus = fetch_with_cookie(
        &app,
        "/api/vault/intake?skus=sticker-34_stack,not-a-sku,sticker-34_stack",
        None,
    )
    .await;
    assert_eq!(intake_skus.status, StatusCode::OK);
    assert_eq!(intake_skus.json["total"], 1);
    assert_eq!(intake_skus.json["items"][0]["sku"], "sticker-34_stack");
    let sticker_total = state
        .catalog
        .skus
        .iter()
        .filter(|sku| sku.category == "stickers")
        .count();
    let intake_stickers =
        fetch_with_cookie(&app, "/api/vault/intake?category=stickers", None).await;
    assert_eq!(intake_stickers.json["total"], sticker_total);
    assert!(
        intake_stickers.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| item["category"] == "stickers")
    );
    for bad_uri in [
        "/api/vault/intake?skus=",
        "/api/vault/intake?skus=a,,b",
        "/api/vault/intake?per_page=abc",
    ] {
        let bad = fetch_with_cookie(&app, bad_uri, None).await;
        assert_eq!(bad.status, StatusCode::BAD_REQUEST, "{bad_uri}");
        assert_eq!(bad.json["error"]["code"], "invalid_request");
    }
    let too_many: Vec<String> = (0..101).map(|index| format!("sku-{index}")).collect();
    let bad = fetch_with_cookie(
        &app,
        &format!("/api/vault/intake?skus={}", too_many.join(",")),
        None,
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.json["error"]["code"], "invalid_request");

    // Catalog batch lookup returns summary cards in request order with
    // missing reporting, and matches detail summary fields.
    let lookup_uri = format!(
        "/api/catalog/lookup?skus={detail_sku},unknown-sku,{}",
        state.catalog.skus[1].id
    );
    let lookup = fetch_with_cookie(&app, &lookup_uri, None).await;
    assert_eq!(lookup.status, StatusCode::OK);
    assert_eq!(lookup.json["items"].as_array().map(Vec::len), Some(2));
    assert_eq!(lookup.json["items"][0]["sku"], detail_sku);
    assert_eq!(lookup.json["items"][1]["sku"], state.catalog.skus[1].id);
    assert_eq!(lookup.json["missing"], json!(["unknown-sku"]));
    let detail_json = detail.json.clone();
    for key in lookup.json["items"][0]
        .as_object()
        .expect("lookup item")
        .keys()
    {
        assert_eq!(
            &lookup.json["items"][0][key], &detail_json[key],
            "lookup field {key}"
        );
    }
    let lookup_viewer = fetch_with_cookie(
        &app,
        &format!("/api/catalog/lookup?skus={alice_sku}"),
        Some(&cookie),
    )
    .await;
    assert_eq!(lookup_viewer.status, StatusCode::OK);
    {
        let world = state.world.lock().await;
        let expected = world.quote(&alice_sku, Some(&alice)).expect("viewer quote");
        assert_eq!(
            lookup_viewer.json["items"][0]["fvm_cents"],
            expected.fvm_cents
        );
        assert_eq!(
            lookup_viewer.json["items"][0]["best_ask_cents"],
            json!(expected.best_ask_cents)
        );
    }
    for bad_uri in [
        "/api/catalog/lookup",
        "/api/catalog/lookup?skus=",
        "/api/catalog/lookup?skus=a,,b",
    ] {
        let bad = fetch_with_cookie(&app, bad_uri, None).await;
        assert_eq!(bad.status, StatusCode::BAD_REQUEST, "{bad_uri}");
        assert_eq!(bad.json["error"]["code"], "invalid_request");
    }
    let too_many_lookup: Vec<String> = (0..101).map(|index| format!("sku-{index}")).collect();
    let bad = fetch_with_cookie(
        &app,
        &format!("/api/catalog/lookup?skus={}", too_many_lookup.join(",")),
        None,
    )
    .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    assert_eq!(bad.json["error"]["code"], "invalid_request");
    let all_missing =
        fetch_with_cookie(&app, "/api/catalog/lookup?skus=unknown-a,unknown-b", None).await;
    assert_eq!(all_missing.status, StatusCode::OK);
    assert_eq!(all_missing.json["items"], json!([]));
    assert_eq!(
        all_missing.json["missing"],
        json!(["unknown-a", "unknown-b"])
    );

    // Facets ETag/304.
    let facets = fetch_with_cookie(&app, "/api/market/facets", None).await;
    assert_eq!(facets.status, StatusCode::OK);
    let etag = facets
        .headers
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .expect("facets etag")
        .to_string();
    for header in [
        etag.clone(),
        "*".to_string(),
        format!("W/{etag}"),
        format!("\"stale\", {etag}"),
    ] {
        let cached = send_json(
            &app,
            Method::GET,
            "/api/market/facets",
            &[("If-None-Match", header.as_str())],
            None,
        )
        .await;
        assert_eq!(
            cached.status,
            StatusCode::NOT_MODIFIED,
            "etag header {header}"
        );
        assert_eq!(cached.json, Value::Null);
    }
    let miss = send_json(
        &app,
        Method::GET,
        "/api/market/facets",
        &[("If-None-Match", "\"stale\"")],
        None,
    )
    .await;
    assert_eq!(miss.status, StatusCode::OK);
    assert_eq!(
        miss.headers
            .get("etag")
            .and_then(|value| value.to_str().ok()),
        Some(etag.as_str())
    );

    // Mutation + tick: new order and a tick must be reflected on the next
    // read, matching direct scan quotes (no stale snapshot survives).
    let revision_before_mutation = {
        let world = state.world.lock().await;
        world.revision
    };
    {
        let mut world = state.world.lock().await;
        let seed = world
            .market
            .seed(&alice_sku)
            .map_or(1_000, |s| s.seed_price_cents);
        insert_order(
            &mut world,
            9_999,
            &alice_sku,
            OrderSide::Sell,
            seed.saturating_sub(10).max(1),
            "bot_parity_new",
        );
        world.revision = world.revision.saturating_add(1);
    }
    let mutated_quotes = {
        let world = state.world.lock().await;
        direct_quotes(&world, None)
    };
    let mutated_list = fetch_with_cookie(
        &app,
        &format!("/api/market/items?search={alice_sku}&per_page=5"),
        None,
    )
    .await;
    assert_eq!(mutated_list.json["revision"], revision_before_mutation + 1);
    let mutated_item = mutated_list.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["sku"] == alice_sku.as_str())
        .expect("mutated item");
    {
        let world = state.world.lock().await;
        assert_market_item_matches_quote(mutated_item, &mutated_quotes[&alice_sku], &world);
    }
    {
        let mut world = state.world.lock().await;
        world.advance_ticks(1);
    }
    let tick_quotes = {
        let world = state.world.lock().await;
        direct_quotes(&world, None)
    };
    let tick_list = fetch_with_cookie(
        &app,
        &format!("/api/market/items?search={alice_sku}&per_page=5"),
        None,
    )
    .await;
    assert!(
        tick_list.json["revision"].as_u64().unwrap_or(0) > revision_before_mutation + 1,
        "tick must advance revision"
    );
    let tick_item = tick_list.json["items"]
        .as_array()
        .expect("items")
        .iter()
        .find(|item| item["sku"] == alice_sku.as_str())
        .expect("tick item");
    {
        let world = state.world.lock().await;
        assert_market_item_matches_quote(tick_item, &tick_quotes[&alice_sku], &world);
    }
    let tick_movers = fetch_with_cookie(&app, "/api/market/movers?limit=6", None).await;
    assert_eq!(tick_movers.status, StatusCode::OK);
    // Movers must be recalculated against the ticked world (compare gainers).
    let expected_gainers_after_tick = {
        let world = state.world.lock().await;
        let mut rows = Vec::new();
        for sku in &state.catalog.skus {
            let quote = world.quote(&sku.id, None).expect("quote");
            let Some(change) = quote.change_24h_bps else {
                continue;
            };
            if change > 0 {
                rows.push((
                    change,
                    sku.id.clone(),
                    json!({
                        "sku": sku.id,
                        "name": sku.display_name,
                        "category": sku.category,
                        "rarity": sku.rarity,
                        "image": sku.image,
                        "price_cents": quote.last_price_cents.unwrap_or(quote.fvm_cents),
                        "last_price_cents": quote.last_price_cents,
                        "fvm_cents": quote.fvm_cents,
                        "reference_price_cents": quote.reference_price_cents,
                        "change_24h_bps": quote.change_24h_bps,
                        "change_7d_bps": quote.change_7d_bps,
                        "volume_24h_qty": quote.volume_24h_qty,
                        "sparkline": quote.sparkline,
                    }),
                ));
            }
        }
        rows.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        rows.truncate(6);
        rows.into_iter().map(|row| row.2).collect::<Vec<_>>()
    };
    assert_eq!(
        tick_movers.json["gainers"],
        json!(expected_gainers_after_tick)
    );
}
