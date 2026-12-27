//! Phase B2 server read-model contract tests: non-tradable filtering across
//! Market/Vault/Exchange/Quiet/Lots/Wanted, hidden-key 404s, key normal-price
//! visibility, DTO tradability flags, cache validators and legacy cleanup.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use axum::Router;
use axum::http::{Method, StatusCode};
use common::{TestResponse, create_profile, select_profile, send_json, test_app};
use domain::enums::ContactId;
use engine::exchange::ExchangeOfferRequest;
use engine::lots::CreateBundleRequest;
use engine::quiet::{QuietDealRequest, QuietIndication, QuietIndicationSide};
use engine::vault::{HOUSE_RETAIL_ACTOR, Promo};
use engine::venues::{PROFILE_PREFIX, StackLine, trade_desk_actor};
use engine::wanted::WantedStatus;
use serde_json::{Value, json};
use server::state::AppState;

const KEY: &str = "key-1385_stack";
const STICKER: &str = "sticker-34_stack";
const DAY: i64 = 86_400_000;

async fn get(app: &Router, uri: &str, cookie: Option<&str>) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, Method::GET, uri, &[("Cookie", cookie)], None).await,
        None => send_json(app, Method::GET, uri, &[], None).await,
    }
}

async fn post(app: &Router, uri: &str, cookie: Option<&str>, body: Value) -> TestResponse {
    match cookie {
        Some(cookie) => send_json(app, Method::POST, uri, &[("Cookie", cookie)], Some(body)).await,
        None => send_json(app, Method::POST, uri, &[], Some(body)).await,
    }
}

async fn get_conditional(app: &Router, uri: &str, etag: &str) -> TestResponse {
    send_json(app, Method::GET, uri, &[("If-None-Match", etag)], None).await
}

fn etag_of(response: &TestResponse) -> String {
    response
        .headers
        .get("etag")
        .and_then(|value| value.to_str().ok())
        .expect("etag header")
        .to_string()
}

async fn counts(state: &AppState) -> (usize, usize) {
    let world = state.world.lock().await;
    let tradable = state
        .catalog
        .skus
        .iter()
        .filter(|sku| world.is_sku_tradable(&sku.id))
        .count();
    let retail = state
        .catalog
        .skus
        .iter()
        .filter(|sku| world.is_sku_retail_sellable(&sku.id))
        .count();
    (tradable, retail)
}

fn keys_not_present(items: &[Value]) -> bool {
    items.iter().all(|item| {
        !item["sku"]
            .as_str()
            .is_some_and(|sku| sku.starts_with("key-"))
    })
}

async fn unlock(state: &AppState, profile: &str, contact: ContactId, level: u8) {
    let mut world = state.world.lock().await;
    let entry = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    entry.unlocked = true;
    entry.level = level;
}

#[tokio::test]
async fn market_reads_facets_lookup_screener_and_cache_exclude_non_tradables() {
    let (app, state) = test_app(71).await;
    let (tradable_count, _) = counts(&state).await;

    let items = get(&app, "/api/market/items?per_page=100", None).await;
    assert_eq!(items.status, StatusCode::OK);
    assert_eq!(items.json["total"], tradable_count);
    assert!(keys_not_present(
        items.json["items"].as_array().expect("items")
    ));
    let search = get(&app, "/api/market/items?search=key-1385&per_page=100", None).await;
    assert_eq!(search.status, StatusCode::OK);
    assert_eq!(search.json["total"], 0);
    assert_eq!(search.json["items"], json!([]));

    let facets = get(&app, "/api/market/facets", None).await;
    assert_eq!(facets.status, StatusCode::OK);
    assert_eq!(facets.json["total_skus"], tradable_count);
    let keys_category = facets.json["categories"]
        .as_array()
        .expect("categories")
        .iter()
        .find(|category| category["id"] == "keys")
        .expect("keys category row");
    assert_eq!(keys_category["count"], 0);

    // Seed candles on the key and a tradable sticker; movers must omit the key.
    {
        let mut world = state.world.lock().await;
        let tick_ms = world.rules.tick_ms.max(1);
        let tick = u64::try_from(world.world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
        let now_ms = world.world_time_ms;
        for (sku, close) in [(KEY, 2_000_i64), (STICKER, 1_300_i64)] {
            let market = world.market.ensure_state(sku).expect("state");
            market.last_price_cents = Some(close);
            market.candles = vec![engine::market::Candle {
                tick,
                start_ms: now_ms,
                open_cents: 1_000,
                high_cents: 1_000.max(close),
                low_cents: 1_000.min(close),
                close_cents: close,
                volume_qty: 5,
                volume_gross_cents: close.saturating_mul(5),
                trades: 1,
            }];
        }
    }
    let movers = get(&app, "/api/market/movers?limit=20", None).await;
    assert_eq!(movers.status, StatusCode::OK);
    for side in ["gainers", "losers"] {
        let rows = movers.json[side].as_array().expect("movers");
        assert!(rows.iter().all(|row| row["sku"] != KEY));
    }
    assert!(
        movers.json["gainers"]
            .as_array()
            .expect("gainers")
            .iter()
            .any(|row| row["sku"] == STICKER)
    );

    for uri in [
        format!("/api/market/items/{KEY}"),
        format!("/api/market/items/{KEY}/book"),
        format!("/api/market/items/{KEY}/trades"),
        format!("/api/market/items/{KEY}/candles"),
    ] {
        let hidden = get(&app, &uri, None).await;
        assert_eq!(hidden.status, StatusCode::NOT_FOUND, "{uri}");
        assert_eq!(hidden.json["error"]["code"], "sku_not_found", "{uri}");
    }

    let lookup = get(
        &app,
        &format!("/api/catalog/lookup?skus={KEY},{STICKER}"),
        None,
    )
    .await;
    assert_eq!(lookup.status, StatusCode::OK);
    let lookup_items = lookup.json["items"].as_array().expect("lookup items");
    assert_eq!(lookup_items.len(), 1);
    assert_eq!(lookup_items[0]["sku"], STICKER);
    assert_eq!(lookup.json["missing"], json!([KEY]));

    let screener = get(&app, "/api/screener?per_page=5", None).await;
    assert_eq!(screener.status, StatusCode::OK);
    assert_eq!(screener.json["total"], tradable_count);
    assert_eq!(screener.json["market_count"], tradable_count);
    let screener_key = get(&app, "/api/screener?search=key-1385", None).await;
    assert_eq!(screener_key.status, StatusCode::OK);
    assert_eq!(screener_key.json["total"], 0);

    // Analyst consensus uses the same tradable-only read model.
    let consensus = get(&app, "/api/analyst/consensus?per_page=100", None).await;
    assert_eq!(consensus.status, StatusCode::OK);
    assert_eq!(consensus.json["total"], tradable_count);
    assert!(keys_not_present(
        consensus.json["items"].as_array().expect("consensus items")
    ));
    let consensus_key = get(&app, &format!("/api/analyst/consensus?sku={KEY}"), None).await;
    assert_eq!(consensus_key.status, StatusCode::NOT_FOUND);
    assert_eq!(consensus_key.json["error"]["code"], "sku_not_found");
    let consensus_keys_category = get(&app, "/api/analyst/consensus?category=keys", None).await;
    assert_eq!(consensus_keys_category.status, StatusCode::OK);
    assert_eq!(consensus_keys_category.json["total"], 0);

    // Conditional caching stays consistent on filtered market reads.
    let list_uri = "/api/market/items?category=stickers";
    let list = get(&app, list_uri, None).await;
    assert_eq!(list.status, StatusCode::OK);
    let etag = etag_of(&list);
    let cached = get_conditional(&app, list_uri, &etag).await;
    assert_eq!(cached.status, StatusCode::NOT_MODIFIED);
    assert!(cached.json.is_null());
    let facets_etag = etag_of(&facets);
    let facets_cached = get_conditional(&app, "/api/market/facets", &facets_etag).await;
    assert_eq!(facets_cached.status, StatusCode::NOT_MODIFIED);
}

#[tokio::test]
async fn vault_keys_are_visible_at_normal_price_without_promos_or_buyback_and_flags_inventory() {
    let (app, state) = test_app(72).await;
    let (tradable_count, retail_count) = counts(&state).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    {
        let mut world = state.world.lock().await;
        world
            .profile_mut(&alice)
            .expect("profile")
            .balances
            .vault_cents = 50_000_000;
        world
            .mint_stack(HOUSE_RETAIL_ACTOR, KEY, 20, 2_000, "test", None, None)
            .expect("house key stock");
        world.vault_adjust_stock(KEY, 20);
        let now = world.world_time_ms;
        let _ = world.refresh_vault_intake_sku(KEY, now);
        world
            .mint_stack(&alice, STICKER, 3, 300, "test", None, None)
            .expect("sticker");
        world
            .mint_stack(&alice, KEY, 1, 100, "test", None, None)
            .expect("key");
    }

    let list = get(&app, "/api/vault/items?per_page=100", None).await;
    assert_eq!(list.status, StatusCode::OK);
    assert_eq!(list.json["total"], retail_count);
    let key_row = get(
        &app,
        "/api/vault/items?search=key-1385_stack&per_page=10",
        None,
    )
    .await;
    assert_eq!(key_row.status, StatusCode::OK);
    let key_item = &key_row.json["items"][0];
    assert_eq!(key_item["sku"], KEY);
    assert_eq!(key_item["tradable"], false);
    assert_eq!(key_item["promo"], Value::Null);
    assert_eq!(key_item["buyback_available"], false);
    assert_eq!(key_item["buyback_cents"], Value::Null);
    assert_eq!(key_item["promo_purchase"], false);
    assert!(key_item["sale_cents"].as_i64().unwrap_or(0) > 0);
    let normal_key_sale = key_item["sale_cents"].as_i64().expect("key sale");
    let promo_only = get(&app, "/api/vault/items?only_promo=true&per_page=100", None).await;
    assert_eq!(promo_only.status, StatusCode::OK);
    assert!(
        promo_only.json["items"]
            .as_array()
            .expect("items")
            .iter()
            .all(|item| item["promo"].is_object() && item["sku"] != KEY)
    );

    let detail = get(&app, &format!("/api/vault/items/{KEY}"), None).await;
    assert_eq!(detail.status, StatusCode::OK);
    assert_eq!(detail.json["sku"], KEY);
    assert_eq!(detail.json["tradable"], false);
    assert_eq!(detail.json["sale_cents"], normal_key_sale);
    assert_eq!(detail.json["buyback_available"], false);
    assert_eq!(detail.json["buyback_cents"], Value::Null);
    assert_eq!(detail.json["promo"], Value::Null);
    assert_eq!(detail.json["quote"]["promo"], Value::Null);
    assert_eq!(detail.json["quote"]["buyback_cents"], Value::Null);
    assert!(detail.json["variants"].as_array().is_some_and(|rows| {
        !rows.is_empty()
            && rows
                .iter()
                .all(|row| row["buyback_cents"].is_null() && row["sku"].as_str().is_some())
    }));
    assert_eq!(detail.json["instances"], json!([]));
    let sticker_detail = get(&app, &format!("/api/vault/items/{STICKER}"), None).await;
    assert_eq!(sticker_detail.status, StatusCode::OK);
    assert_eq!(sticker_detail.json["tradable"], true);

    // Intake rows are tradable-only (keys are not tradable).
    let intake = get(&app, "/api/vault/intake?per_page=500", None).await;
    assert_eq!(intake.status, StatusCode::OK);
    assert_eq!(intake.json["total"], tradable_count);
    let intake_items = intake.json["items"].as_array().expect("intake items");
    assert!(keys_not_present(intake_items));

    // Legacy key promo is excluded from promo/campaign/deal reads.
    {
        let mut world = state.world.lock().await;
        let now = world.world_time_ms;
        world.vault.promos.push(Promo {
            id: "promo_legacy_key".into(),
            kind: "scheduled".into(),
            sku: KEY.into(),
            discount_bps: 5_000,
            qty_limit: 10,
            qty_sold: 0,
            start_at_ms: now,
            end_at_ms: now + DAY,
            created_at_ms: now,
            campaign_id: None,
            campaign_kind: None,
        });
    }
    for uri in [
        "/api/vault/promos",
        "/api/vault/promos?include_history=true",
    ] {
        let promos = get(&app, uri, None).await;
        assert_eq!(promos.status, StatusCode::OK);
        assert!(
            promos.json["items"]
                .as_array()
                .expect("promos")
                .iter()
                .all(|promo| promo["sku"] != KEY),
            "{uri}"
        );
    }
    let campaigns = get(&app, "/api/vault/campaigns", None).await;
    assert_eq!(campaigns.status, StatusCode::OK);
    let deals = get(&app, "/api/vault/deals?limit=10", None).await;
    assert_eq!(deals.status, StatusCode::OK);
    for value in [&campaigns.json, &deals.json] {
        let text = serde_json::to_string(value).expect("json text");
        assert!(!text.contains("key-1385_stack"), "key leaked: {text}");
    }

    // Checkout sells keys at normal price without promo metadata.
    let cart = json!({ "items": [{ "sku": KEY, "qty": 1 }] });
    let preview = post(
        &app,
        "/api/vault/checkout/preview",
        Some(&cookie),
        cart.clone(),
    )
    .await;
    assert_eq!(preview.status, StatusCode::OK);
    assert_eq!(preview.json["all_available"], true);
    assert_eq!(preview.json["lines"][0]["promo_id"], Value::Null);
    assert_eq!(preview.json["lines"][0]["promo_discount_bps"], Value::Null);
    let preview_unit = preview.json["lines"][0]["unit_price_cents"]
        .as_i64()
        .expect("preview unit price");
    assert!(preview_unit > 0);
    let purchased = post(
        &app,
        "/api/vault/checkout",
        Some(&cookie),
        json!({
            "items": [{ "sku": KEY, "qty": 1, "expected_unit_price_cents": preview_unit }],
            "expected_total_cents": preview_unit,
            "accept_changed": true
        }),
    )
    .await;
    assert_eq!(purchased.status, StatusCode::OK);
    assert_eq!(purchased.json["total_cents"], preview_unit);

    // Key buyback and promo creation are rejected with item_not_tradable.
    let buyback = post(
        &app,
        "/api/vault/buyback/preview",
        Some(&cookie),
        json!({ "items": [{ "sku": KEY, "qty": 1 }] }),
    )
    .await;
    assert_eq!(buyback.status, StatusCode::CONFLICT);
    assert_eq!(buyback.json["error"]["code"], "item_not_tradable");
    assert_eq!(buyback.json["error"]["sku"], KEY);
    let buyback_exec = post(
        &app,
        "/api/vault/buyback",
        Some(&cookie),
        json!({ "items": [{ "sku": KEY, "qty": 1 }] }),
    )
    .await;
    assert_eq!(buyback_exec.status, StatusCode::CONFLICT);
    assert_eq!(buyback_exec.json["error"]["code"], "item_not_tradable");

    // Inventory DTO exposes tradable flag and keeps legacy keys owned.
    let inventory = get(&app, "/api/inventory?per_page=100", Some(&cookie)).await;
    assert_eq!(inventory.status, StatusCode::OK);
    let rows = inventory.json["items"].as_array().expect("inventory items");
    let key_entry = rows
        .iter()
        .find(|row| row["sku"] == KEY)
        .expect("key entry present in inventory");
    assert_eq!(key_entry["tradable"], false);
    assert!(key_entry.get("sellable_to_vault").is_none());
    assert!(
        key_entry["buyback_cents"].is_null(),
        "non-tradable inventory entries expose no buyback quote"
    );
    let sticker_entry = rows
        .iter()
        .find(|row| row["sku"] == STICKER)
        .expect("sticker entry");
    assert_eq!(sticker_entry["tradable"], true);
    assert!(sticker_entry.get("sellable_to_vault").is_none());
    let expected_sticker_buyback = {
        let world = state.world.lock().await;
        engine::vault::sku_quote(&world, STICKER, Some(&alice))
            .expect("sticker quote")
            .buyback_cents
    };
    assert_eq!(
        sticker_entry["buyback_cents"].as_i64(),
        expected_sticker_buyback,
        "tradable inventory entries expose the effective server buyback quote"
    );

    // Vault ETag conditional behavior unchanged.
    let keys_list = get(&app, "/api/vault/items?category=keys&per_page=50", None).await;
    assert_eq!(keys_list.status, StatusCode::OK);
    let etag = etag_of(&keys_list);
    let cached = get_conditional(&app, "/api/vault/items?category=keys&per_page=50", &etag).await;
    assert_eq!(cached.status, StatusCode::NOT_MODIFIED);
}

#[tokio::test]
async fn market_order_ladder_and_auto_buy_reject_non_tradables_with_item_not_tradable() {
    let (app, state) = test_app(74).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    {
        let mut world = state.world.lock().await;
        let profile = world.profile_mut(&alice).expect("alice");
        profile.balances.market_cents = 50_000_000;
        profile.balances.vault_cents = 50_000_000;
    }
    let order_body = json!({
        "kind": "limit",
        "side": "buy",
        "sku": KEY,
        "price_cents": 100,
        "qty": 1
    });
    for uri in ["/api/market/orders/preview", "/api/market/orders"] {
        let response = post(&app, uri, Some(&cookie), order_body.clone()).await;
        assert_eq!(response.status, StatusCode::CONFLICT, "{uri}");
        assert_eq!(response.json["error"]["code"], "item_not_tradable", "{uri}");
        assert_eq!(response.json["error"]["sku"], KEY, "{uri}");
    }
    let ladder_body = json!({
        "side": "buy",
        "sku": KEY,
        "total_qty": 2,
        "start_price_cents": 100,
        "end_price_cents": 200,
        "steps": 2,
        "distribution": "equal"
    });
    for uri in ["/api/market/ladders/preview", "/api/market/ladders"] {
        let response = post(&app, uri, Some(&cookie), ladder_body.clone()).await;
        assert_eq!(response.status, StatusCode::CONFLICT, "{uri}");
        assert_eq!(response.json["error"]["code"], "item_not_tradable", "{uri}");
        assert_eq!(response.json["error"]["sku"], KEY, "{uri}");
    }
    let rule = post(
        &app,
        "/api/me/auto-buy-rules",
        Some(&cookie),
        json!({
            "label": "Key rule",
            "sku": KEY,
            "max_unit_price_cents": 100,
            "budget_cents": 1_000,
            "max_qty_per_fill": 1,
            "total_qty": 1
        }),
    )
    .await;
    assert_eq!(rule.status, StatusCode::CONFLICT);
    assert_eq!(rule.json["error"]["code"], "item_not_tradable");
    assert_eq!(rule.json["error"]["sku"], KEY);
}

#[tokio::test]
async fn trading_venue_reads_hide_non_tradables_and_reject_direct_reads() {
    let (app, state) = test_app(73).await;
    let alice = create_profile(&app, "Alice", "casual").await;
    let bob = create_profile(&app, "Bob", "casual").await;
    let (cookie, _) = select_profile(&app, &alice, false).await;
    let now = {
        let mut world = state.world.lock().await;
        world
            .profile_mut(&alice)
            .expect("alice")
            .balances
            .vault_cents = 50_000_000;
        world
            .profile_mut(&alice)
            .expect("alice")
            .balances
            .market_cents = 50_000_000;
        world
            .mint_stack(&alice, STICKER, 10, 500, "test", None, None)
            .expect("sticker");
        world
            .mint_stack(trade_desk_actor(), KEY, 2, 100, "test", None, None)
            .expect("desk key");
        world.world_time_ms
    };

    // Exchange partners / trade inventory / suggestions / budget / favorites.
    let partner = get(&app, "/api/exchange/partners/trade_desk", None).await;
    assert_eq!(partner.status, StatusCode::OK);
    let partner_inventory = partner.json["inventory"].as_array().expect("inventory");
    assert_eq!(
        partner.json["partner"]["inventory_positions"],
        partner_inventory.len()
    );
    assert!(keys_not_present(partner_inventory));
    let trade_items = get(
        &app,
        "/api/exchange/trade/items?partner=trade_desk&per_page=60",
        None,
    )
    .await;
    assert_eq!(trade_items.status, StatusCode::OK);
    assert!(keys_not_present(
        trade_items.json["items"].as_array().expect("trade items")
    ));
    let trade_key_search = get(
        &app,
        "/api/exchange/trade/items?partner=trade_desk&search=key-1385&per_page=60",
        None,
    )
    .await;
    assert_eq!(trade_key_search.status, StatusCode::OK);
    assert_eq!(trade_key_search.json["total"], 0);
    let suggest = post(
        &app,
        "/api/exchange/trade/suggest",
        Some(&cookie),
        json!({
            "partner": "trade_desk",
            "give_stacks": [{ "sku": STICKER, "qty": 1 }],
            "budget_cents": 100_000,
            "limit": 10
        }),
    )
    .await;
    assert_eq!(suggest.status, StatusCode::OK, "{:?}", suggest.json);
    let suggest_text = serde_json::to_string(&suggest.json).expect("suggest json");
    assert!(!suggest_text.contains(KEY), "suggestions leaked key");
    let budget = post(
        &app,
        "/api/exchange/trade/select-budget",
        Some(&cookie),
        json!({ "partner": "trade_desk", "side": "receive", "budget_cents": 100_000 }),
    )
    .await;
    assert_eq!(budget.status, StatusCode::OK);
    let budget_text = serde_json::to_string(&budget.json).expect("budget json");
    assert!(!budget_text.contains(KEY), "budget selection leaked key");
    {
        let mut world = state.world.lock().await;
        world
            .profile_mut(&alice)
            .expect("alice")
            .trade_favorites
            .insert(KEY.to_string());
        world
            .profile_mut(&alice)
            .expect("alice")
            .trade_favorites
            .insert(STICKER.to_string());
    }
    let favorites = get(&app, "/api/exchange/trade/favorites", Some(&cookie)).await;
    assert_eq!(favorites.status, StatusCode::OK);
    assert_eq!(favorites.json["items"], json!([STICKER]));
    let favorite_key = post(
        &app,
        "/api/exchange/trade/favorites",
        Some(&cookie),
        json!({ "sku": KEY, "favorite": true }),
    )
    .await;
    assert_eq!(favorite_key.status, StatusCode::CONFLICT);
    assert_eq!(favorite_key.json["error"]["code"], "item_not_tradable");

    // Pending Exchange offer containing a key is hidden from list/detail.
    let offer_id = {
        let mut world = state.world.lock().await;
        let offer = world
            .create_exchange_offer(
                &alice,
                &ExchangeOfferRequest {
                    partner_id: format!("{PROFILE_PREFIX}{bob}"),
                    give_stacks: vec![StackLine {
                        sku: STICKER.into(),
                        qty: 1,
                    }],
                    partner_topup_cents: 1_000,
                    ..ExchangeOfferRequest::default()
                },
                now,
            )
            .expect("offer");
        world
            .exchange
            .offers
            .get_mut(&offer.id)
            .expect("offer")
            .profile_gives_stacks[0]
            .sku = KEY.into();
        offer.id
    };
    let offers = get(&app, "/api/exchange/offers", Some(&cookie)).await;
    assert_eq!(offers.status, StatusCode::OK);
    assert!(
        offers.json["items"]
            .as_array()
            .expect("offers")
            .iter()
            .all(|offer| offer["id"] != offer_id)
    );
    let hidden_offer = get(
        &app,
        &format!("/api/exchange/offers/{offer_id}"),
        Some(&cookie),
    )
    .await;
    assert_eq!(hidden_offer.status, StatusCode::NOT_FOUND);
    assert_eq!(hidden_offer.json["error"]["code"], "offer_not_found");

    // Quiet Desk: key indications/counterparty inventory/deals hidden.
    unlock(&state, &alice, ContactId::CipherNowak, 1).await;
    let quiet_deal_id = {
        let mut world = state.world.lock().await;
        let _ = world.quiet_indications(&alice).expect("quiet books");
        let cp = world
            .quiet
            .counterparties
            .values()
            .next()
            .expect("counterparty")
            .clone();
        world
            .mint_stack(&cp.actor_id, KEY, 2, 100, "test", None, None)
            .expect("cp key");
        world.quiet.indications.insert(
            "qind_legacy_key".into(),
            QuietIndication {
                id: "qind_legacy_key".into(),
                counterparty_id: cp.id.clone(),
                label: cp.label.clone(),
                side: QuietIndicationSide::Bid,
                sku: KEY.into(),
                display_name: None,
                stackable: true,
                qty_total: 2,
                qty_remaining: 2,
                pct_bps: 10_000,
                created_at_ms: now,
                expires_at_ms: now + DAY,
            },
        );
        let deal = world
            .create_incoming_quiet_offer(
                &alice,
                &QuietDealRequest {
                    counterparty_id: Some(cp.id.clone()),
                    give_stacks: vec![StackLine {
                        sku: STICKER.into(),
                        qty: 1,
                    }],
                    counterparty_topup_cents: 1_000,
                    ..QuietDealRequest::default()
                },
                now,
            )
            .expect("quiet deal");
        world
            .quiet
            .deals
            .get_mut(&deal.id)
            .expect("deal")
            .give_stacks[0]
            .sku = KEY.into();
        deal.id
    };
    let indications = get(&app, "/api/quiet/indications", Some(&cookie)).await;
    assert_eq!(indications.status, StatusCode::OK);
    assert!(
        indications.json["items"]
            .as_array()
            .expect("indications")
            .iter()
            .all(|indication| indication["sku"] != KEY)
    );
    let counterparties = get(&app, "/api/quiet/counterparties", Some(&cookie)).await;
    assert_eq!(counterparties.status, StatusCode::OK);
    let counterparty_text = serde_json::to_string(&counterparties.json).expect("json");
    assert!(
        !counterparty_text.contains(KEY),
        "quiet counterparty leaked key"
    );
    let quiet_deals = get(&app, "/api/quiet/deals", Some(&cookie)).await;
    assert_eq!(quiet_deals.status, StatusCode::OK);
    assert!(
        quiet_deals.json["items"]
            .as_array()
            .expect("deals")
            .iter()
            .all(|deal| deal["id"] != quiet_deal_id)
    );
    let hidden_deal = get(
        &app,
        &format!("/api/quiet/deals/{quiet_deal_id}"),
        Some(&cookie),
    )
    .await;
    assert_eq!(hidden_deal.status, StatusCode::NOT_FOUND);
    assert_eq!(hidden_deal.json["error"]["code"], "quiet_deal_not_found");

    // Lots: live legacy lot containing a key hidden from list/detail/my.
    let bundle_id = {
        let mut world = state.world.lock().await;
        let lot = world
            .create_bundle_lot(
                &alice,
                &CreateBundleRequest {
                    stacks: vec![StackLine {
                        sku: STICKER.into(),
                        qty: 1,
                    }],
                    price_cents: 10_000,
                    duration_days: 7,
                    title: "Legacy key bundle".into(),
                    ..CreateBundleRequest::default()
                },
                now,
            )
            .expect("bundle");
        world.lots.lots.get_mut(&lot.id).expect("lot").items[0].sku = KEY.into();
        lot.id
    };
    let lots = get(&app, "/api/lots", None).await;
    assert_eq!(lots.status, StatusCode::OK);
    assert!(
        lots.json["items"]
            .as_array()
            .expect("lots")
            .iter()
            .all(|lot| lot["id"] != bundle_id)
    );
    let hidden_lot = get(&app, &format!("/api/lots/{bundle_id}"), None).await;
    assert_eq!(hidden_lot.status, StatusCode::NOT_FOUND);
    assert_eq!(hidden_lot.json["error"]["code"], "lot_not_found");
    let my_lots = get(&app, "/api/lots/my", Some(&cookie)).await;
    assert_eq!(my_lots.status, StatusCode::OK);
    assert!(
        my_lots.json["lots"]
            .as_array()
            .expect("my lots")
            .iter()
            .all(|lot| lot["id"] != bundle_id)
    );

    // Wanted: legacy ad targeting a key hidden from board/detail/matches.
    let ad_id = {
        let created = post(
            &app,
            "/api/wanted",
            Some(&cookie),
            json!({
                "criteria": { "sku": STICKER },
                "quantity": 2,
                "price_per_unit_cents": 100,
                "partial_fill": true,
                "duration_ms": DAY,
                "title": "Legacy key wanted"
            }),
        )
        .await;
        assert_eq!(created.status, StatusCode::OK);
        let id = created.json["id"].as_str().expect("ad id").to_string();
        let mut world = state.world.lock().await;
        world.wanted.ads.get_mut(&id).expect("ad").criteria.sku = Some(KEY.into());
        id
    };
    let wanted = get(&app, "/api/wanted", None).await;
    assert_eq!(wanted.status, StatusCode::OK);
    assert!(
        wanted.json["items"]
            .as_array()
            .expect("wanted")
            .iter()
            .all(|ad| ad["id"] != ad_id)
    );
    let hidden_ad = get(&app, &format!("/api/wanted/{ad_id}"), None).await;
    assert_eq!(hidden_ad.status, StatusCode::NOT_FOUND);
    assert_eq!(hidden_ad.json["error"]["code"], "wanted_ad_not_found");
    let hidden_matches = get(&app, &format!("/api/wanted/{ad_id}/matches"), Some(&cookie)).await;
    assert_eq!(hidden_matches.status, StatusCode::NOT_FOUND);
    assert_eq!(hidden_matches.json["error"]["code"], "wanted_ad_not_found");
    // Terminal wanted history stays visible after the legacy ad closes.
    {
        let mut world = state.world.lock().await;
        world.wanted.ads.get_mut(&ad_id).expect("ad").status = WantedStatus::Cancelled;
    }
    let terminal_ad = get(&app, &format!("/api/wanted/{ad_id}"), None).await;
    assert_eq!(terminal_ad.status, StatusCode::OK);
    assert_eq!(terminal_ad.json["ad"]["id"], ad_id);
    assert_eq!(terminal_ad.json["ad"]["status"], "cancelled");
    let cancelled_board = get(&app, "/api/wanted?status=cancelled", None).await;
    assert_eq!(cancelled_board.status, StatusCode::OK);
    assert!(
        cancelled_board.json["items"]
            .as_array()
            .expect("wanted")
            .iter()
            .any(|ad| ad["id"] == ad_id)
    );
    let terminal_matches = get(&app, &format!("/api/wanted/{ad_id}/matches"), Some(&cookie)).await;
    assert_eq!(terminal_matches.status, StatusCode::OK);

    // OTC quote on a key is rejected.
    unlock(&state, &alice, ContactId::MaraVoss, 3).await;
    let otc = post(
        &app,
        "/api/otc/quote",
        Some(&cookie),
        json!({
            "desk": "liquidity",
            "side": "sell",
            "sku": KEY,
            "qty": 1,
            "unit_price_cents": null
        }),
    )
    .await;
    assert_eq!(otc.status, StatusCode::CONFLICT);
    assert_eq!(otc.json["error"]["code"], "item_not_tradable");
    assert_eq!(otc.json["error"]["sku"], KEY);
}
