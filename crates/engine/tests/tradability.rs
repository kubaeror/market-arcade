//! B1 tradability, Vault promo exclusion and A-1 promo-purchase guards.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::{ContactId, Difficulty, Wallet};
use engine::WorldError;
use engine::auto_buy::AutoBuyRuleRequest;
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest};
use engine::exchange::{
    ExchangeOfferRequest, OfferStatus, OtcQuoteRequest, PartnerItemSide, PartnerModel,
    TradeSelectBudgetRequest, partner_inventory, partner_line_value_cents, resolve_partner,
    select_trade_within_budget,
};
use engine::lots::{CreateAuctionRequest, CreateBundleRequest, LotBidStatus, LotStatus};
use engine::market::requests::{LadderRequest, OrderRequest};
use engine::quiet::{QuietDealEscrow, QuietDealStatus};
use engine::quiet::{
    QuietDealRequest, QuietIndication, QuietIndicationRequest, QuietIndicationSide,
};
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR,
    Promo, PromoCampaign,
};
use engine::venues::StackLine;
use engine::wanted::{
    WantedAdRequest, WantedCriteria, WantedFulfillRequest, WantedStatus, instance_matches_criteria,
    sku_matches_criteria,
};
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;
const DAY: i64 = 86_400_000;
const KEY: &str = "key-1385_stack";
const KEY_BASE: &str = "key-1385";
const STICKER: &str = "sticker-34_stack";
const UNIQUE: &str = "skin-24736fc09703_fn_normal";
const HIDDEN_SKU: &str = "collectible-medal-test_stack";
const NON_TRADABLE_UNIQUE_SKU: &str = "collectible-coin-test";
const SOUVENIR_BASE: &str = "sticker-souvenir-test";
const SOUVENIR_SKU: &str = "sticker-souvenir-test_stack";

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn unlock(world: &mut World, profile: &str, contact: ContactId, level: u8) {
    let state = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    state.unlocked = true;
    state.level = level;
}

fn fund_profile(world: &mut World, profile: &str, vault: i64, market: i64) {
    let now = world.world_time_ms;
    let (current_vault, current_market) = {
        let balances = &world.profile(profile).expect("profile").balances;
        (balances.vault_cents, balances.market_cents)
    };
    for (wallet, target, current) in [
        (Wallet::Vault, vault, current_vault),
        (Wallet::Market, market, current_market),
    ] {
        if target > current {
            engine::economy::fund_external_contribution(
                world,
                profile,
                wallet,
                target - current,
                engine::economy::ExternalFundingKind::EntrantCapital,
                Some(format!("test_fund:{profile}:{wallet:?}")),
                "test funding",
                now,
            )
            .expect("fund profile");
        }
    }
}

/// World containing a non-stackable, non-tradable collectible SKU for unique
/// instance rejection tests without violating the supply ledger invariant
/// (unique instances must target non-stackable SKUs).
fn non_tradable_unique_world() -> (World, String) {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut catalog: Catalog = catalog;
    let mut base = catalog
        .base_item("collectible-874")
        .expect("collectible base")
        .clone();
    base.id = "collectible-coin-test".to_string();
    base.name = "Test Coin".to_string();
    base.kind = Some("coin".to_string());
    base.stackable = false;
    let mut sku = catalog
        .sku("collectible-874_stack")
        .expect("collectible sku")
        .clone();
    sku.id = NON_TRADABLE_UNIQUE_SKU.to_string();
    sku.base_id = "collectible-coin-test".to_string();
    sku.display_name = "Test Coin".to_string();
    sku.stackable = false;
    catalog.base_items.push(base);
    catalog.skus.push(sku);
    let mut world =
        initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world");
    let alice = world
        .create_profile("Alice", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, alice)
}

fn hidden_collectible_world() -> World {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut catalog: Catalog = catalog;
    let mut base = catalog
        .base_item("collectible-874")
        .expect("collectible base")
        .clone();
    base.id = "collectible-medal-test".to_string();
    base.name = "Service Medal Test".to_string();
    base.kind = Some("service_medal".to_string());
    let mut sku = catalog
        .sku("collectible-874_stack")
        .expect("collectible sku")
        .clone();
    sku.id = HIDDEN_SKU.to_string();
    sku.base_id = "collectible-medal-test".to_string();
    sku.display_name = "Service Medal Test".to_string();
    catalog.base_items.push(base);
    catalog.skus.push(sku);
    let content: ContentBundle = content;
    initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world")
}

fn souvenir_only_world() -> World {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut catalog: Catalog = catalog;
    let mut base = catalog
        .sku(STICKER)
        .and_then(|sku| catalog.base_item(&sku.base_id))
        .expect("sticker base")
        .clone();
    base.id = SOUVENIR_BASE.to_string();
    base.name = "Sticker | Souvenir Test".to_string();
    base.souvenir_only = true;
    let mut sku = catalog.sku(STICKER).expect("sticker sku").clone();
    sku.id = SOUVENIR_SKU.to_string();
    sku.base_id = SOUVENIR_BASE.to_string();
    sku.display_name = "Sticker | Souvenir Test".to_string();
    sku.tags.push("souvenir_only".to_string());
    catalog.base_items.push(base);
    catalog.skus.push(sku);
    let content: ContentBundle = content;
    initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world")
}

fn ensure_house_stack(world: &mut World, sku: &str, qty: u64) {
    let meta = world.catalog.sku(sku).expect("sku meta").clone();
    let price = meta.seed_price_cents.max(1);
    world
        .mint_stack(
            HOUSE_RETAIL_ACTOR,
            sku,
            qty,
            price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
            "test_house",
            None,
            None,
        )
        .expect("mint house stack");
    world.vault_adjust_stock(sku, i64::try_from(qty).unwrap_or(i64::MAX));
    let _ = world.refresh_vault_intake_sku(sku, world.world_time_ms);
}

fn buy_promo_stack(
    world: &mut World,
    profile: &str,
    sku: &str,
    qty: u64,
    days: i64,
) -> (Promo, i64, i64) {
    ensure_house_stack(world, sku, qty.max(1));
    let now = world.world_time_ms;
    let promo = world
        .create_vault_promo(
            sku,
            "scheduled",
            5_000,
            qty + 10,
            now,
            now + days.saturating_mul(DAY),
        )
        .expect("promo");
    let quote = engine::vault::pricing::sku_quote(world, sku, Some(profile)).expect("quote");
    let sale = quote.sale_cents;
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.to_string()),
            qty: Some(qty),
            expected_unit_price_cents: Some(sale),
        }],
        expected_total_cents: Some(sale.saturating_mul(i64::try_from(qty).unwrap_or(1))),
        accept_changed: true,
    };
    let result = world
        .execute_checkout(profile, &request, now)
        .expect("promo checkout");
    (promo, sale, result.total_cents)
}

fn guard_cap(world: &World, cost_basis_cents: i64) -> i64 {
    world.promo_purchase_guard_cap(cost_basis_cents)
}

fn mint_promo_instance(world: &mut World, owner: &str, sku: &str, basis: i64) -> String {
    let id = world
        .mint_instance(owner, sku, 100_000, None, None, basis, "test", None, None)
        .expect("instance");
    world
        .inventory
        .instances
        .get_mut(&id)
        .expect("instance")
        .promo_purchase = true;
    id
}

fn legacy_promo(sku: &str, now: i64) -> Promo {
    Promo {
        id: "promo_legacy_0001".to_string(),
        kind: "scheduled".to_string(),
        sku: sku.to_string(),
        discount_bps: 5_000,
        qty_limit: 10,
        qty_sold: 0,
        start_at_ms: now,
        end_at_ms: now + DAY,
        created_at_ms: now,
        campaign_id: None,
        campaign_kind: None,
    }
}

#[test]
fn helpers_classify_tradability_retail_and_promo_eligibility() {
    let (world, _) = setup("Alice");
    assert!(world.catalog.sku(KEY).is_some());
    assert!(!world.is_sku_tradable(KEY));
    assert!(!world.is_base_tradable(KEY_BASE));
    assert!(world.is_sku_retail_sellable(KEY));
    assert!(!world.is_sku_promo_eligible(KEY));
    let err = world.ensure_sku_tradable(KEY).expect_err("key rejected");
    assert!(matches!(err, WorldError::ItemNotTradable { ref sku } if sku == KEY));
    assert_eq!(err.code(), "item_not_tradable");
    assert_eq!(err.to_string(), "item is not tradable");
    assert!(matches!(
        world.ensure_sku_tradable("missing-sku"),
        Err(WorldError::InvalidSku(_))
    ));
    assert!(world.is_sku_tradable(STICKER));
    assert!(world.is_sku_retail_sellable(STICKER));
    assert!(world.is_sku_promo_eligible(STICKER));
    // Pins remain tradable; all collectibles and souvenir-only stickers are
    // non-tradable and hidden from Vault retail.
    for (sku, meta) in &world.catalog.skus {
        if meta.category == "collectibles" {
            assert!(
                !world.is_sku_tradable(sku),
                "collectible {sku} must be non-tradable"
            );
            assert!(
                !world.is_sku_retail_sellable(sku),
                "collectible {sku} must be hidden from Vault retail"
            );
            assert!(!world.is_sku_promo_eligible(sku));
        }
        if meta.category == "pins" {
            assert!(world.is_sku_tradable(sku), "pin {sku} must stay tradable");
            assert!(world.is_sku_retail_sellable(sku));
        }
    }
    let pin = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| meta.category == "pins")
        .map(|(sku, _)| sku.clone())
        .expect("pin sku");
    assert!(world.is_sku_tradable(&pin));
    assert!(world.is_sku_retail_sellable(&pin));
}

#[test]
fn vault_retail_allows_keys_at_normal_price_and_rejects_hidden_collectibles() {
    let (mut world, alice) = setup("Alice");
    fund_profile(&mut world, &alice, 50_000_000, 1_000_000);
    // Legacy active promo record on a key must be ignored everywhere.
    world.vault.promos.push(legacy_promo(KEY, T0));
    assert!(!world.is_sku_promo_eligible(KEY));
    assert!(world.vault_active_promo(KEY).is_none());
    assert!(world.vault_active_promos().iter().all(|p| p.sku != KEY));
    assert!(
        world
            .vault_active_promo_views_at(T0 + 1)
            .iter()
            .all(|v| v.sku != KEY)
    );
    assert!(
        world
            .vault_all_promo_views_at(T0 + 1)
            .iter()
            .all(|v| v.sku != KEY)
    );
    assert!(!world.promo_affected_skus(T0 + 1).contains(&KEY.to_string()));
    let normal_sale = engine::vault::pricing::sku_normal_sale_cents(&world, KEY, Some(&alice))
        .expect("normal sale");
    let quote = engine::vault::pricing::sku_quote(&world, KEY, Some(&alice)).expect("quote");
    assert!(quote.promo.is_none());
    assert_eq!(quote.sale_cents, normal_sale);
    assert!(quote.buyback_cents.is_none(), "keys have no Vault buyback");
    assert!(matches!(
        world.create_vault_promo(KEY, "scheduled", 1_000, 1, T0, T0 + DAY),
        Err(WorldError::ItemNotTradable { .. })
    ));
    // Checkout still sells keys at normal price (no promo).
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(KEY.to_string()),
            qty: Some(1),
            expected_unit_price_cents: Some(normal_sale),
        }],
        expected_total_cents: Some(normal_sale),
        accept_changed: false,
    };
    let preview = world.preview_checkout(&alice, &request).expect("preview");
    assert!(preview.all_available);
    assert_eq!(preview.lines[0].promo_id, None);
    assert_eq!(preview.total_cents, normal_sale);
    world
        .execute_checkout(&alice, &request, T0)
        .expect("key checkout");
    // Buyback rejects keys as stack and as instance.
    let buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(KEY.to_string()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    assert!(matches!(
        world.preview_buyback(&alice, &buyback),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let (mut unique_world, unique_alice) = non_tradable_unique_world();
    let key_instance = unique_world
        .mint_instance(
            &unique_alice,
            NON_TRADABLE_UNIQUE_SKU,
            100_000,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("instance");
    let buyback_instance = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(key_instance),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    assert!(matches!(
        unique_world.preview_buyback(&unique_alice, &buyback_instance),
        Err(WorldError::ItemNotTradable { .. })
    ));

    // Collectibles are not retail-sellable, not in Vault stock, and rejected
    // by checkout/promo creation.
    let mut hidden = hidden_collectible_world();
    let hidden_profile = hidden
        .create_profile("Hidden", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    fund_profile(&mut hidden, &hidden_profile, 10_000_000, 100_000);
    assert!(!hidden.is_sku_tradable(HIDDEN_SKU));
    assert!(!hidden.is_sku_retail_sellable(HIDDEN_SKU));
    assert!(!hidden.is_sku_promo_eligible(HIDDEN_SKU));
    assert_eq!(hidden.vault_stock_units(HIDDEN_SKU), 0);
    let hidden_checkout = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(HIDDEN_SKU.to_string()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: true,
    };
    assert!(matches!(
        hidden.preview_checkout(&hidden_profile, &hidden_checkout),
        Err(WorldError::ItemNotTradable { .. })
    ));
    assert!(matches!(
        hidden.create_vault_promo(HIDDEN_SKU, "scheduled", 1_000, 1, T0, T0 + DAY),
        Err(WorldError::ItemNotTradable { .. })
    ));
}

#[test]
fn souvenir_only_stickers_are_hidden_from_trading_retail_and_inventory_flags() {
    let mut world = souvenir_only_world();
    let alice = world
        .create_profile("Alice", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    fund_profile(&mut world, &alice, 10_000_000, 1_000_000);
    assert!(world.catalog.sku(SOUVENIR_SKU).is_some());
    assert!(!world.is_base_tradable(SOUVENIR_BASE));
    assert!(!world.is_sku_tradable(SOUVENIR_SKU));
    assert!(!world.is_sku_retail_sellable(SOUVENIR_SKU));
    assert!(!world.is_sku_promo_eligible(SOUVENIR_SKU));
    assert_eq!(world.vault_stock_units(SOUVENIR_SKU), 0);
    assert!(world.vault_virtual_base_stock_for(SOUVENIR_SKU).is_none());
    assert!(matches!(
        world.create_vault_promo(SOUVENIR_SKU, "scheduled", 1_000, 1, T0, T0 + DAY),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let checkout = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(SOUVENIR_SKU.to_string()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: true,
    };
    assert!(matches!(
        world.preview_checkout(&alice, &checkout),
        Err(WorldError::ItemNotTradable { .. })
    ));
    world
        .mint_stack(&alice, SOUVENIR_SKU, 2, 100, "test", None, None)
        .expect("legacy souvenir stack");
    let buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(SOUVENIR_SKU.to_string()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    assert!(matches!(
        world.preview_buyback(&alice, &buyback),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let snapshot = world.inventory_snapshot(&alice);
    let stack = snapshot
        .stacks
        .iter()
        .find(|stack| stack.sku == SOUVENIR_SKU)
        .expect("souvenir stack view");
    assert!(!stack.tradable);
}

#[test]
fn category_cap_accounting_excludes_hidden_stock_but_counts_keys() {
    let mut world = hidden_collectible_world();
    world.vault.stock_units.insert(HIDDEN_SKU.to_string(), 50);
    let statuses = world.vault_all_category_statuses();
    let collectibles = &statuses["collectibles"];
    assert_eq!(collectibles.units, 0);
    assert_eq!(collectibles.fvm_cents, 0);
    assert_eq!(collectibles.state, engine::vault::IntakeState::Open);
    let collectible_cap = world.vault_category_cap_status("collectibles");
    assert_eq!(collectible_cap.units, 0);
    assert_eq!(collectible_cap.fvm_cents, 0);

    let key_before = statuses["keys"].units;
    let key_fvm_before = statuses["keys"].fvm_cents;
    let key_stock_before = world.vault_stock_units(KEY);
    world
        .vault
        .stock_units
        .insert(KEY.to_string(), key_stock_before.saturating_add(7));
    let after = world.vault_all_category_statuses();
    assert_eq!(after["keys"].units, key_before.saturating_add(7));
    assert!(after["keys"].fvm_cents > key_fvm_before);
    let keys_cap = world.vault_category_cap_status("keys");
    assert_eq!(keys_cap.units, key_before.saturating_add(7));

    let mut souvenir = souvenir_only_world();
    let before = souvenir.vault_all_category_statuses();
    let sticker_units_before = before["stickers"].units;
    let sticker_fvm_before = before["stickers"].fvm_cents;
    souvenir
        .vault
        .stock_units
        .insert(SOUVENIR_SKU.to_string(), 999);
    let after = souvenir.vault_all_category_statuses();
    assert_eq!(after["stickers"].units, sticker_units_before);
    assert_eq!(after["stickers"].fvm_cents, sticker_fvm_before);
    let stickers_cap = souvenir.vault_category_cap_status("stickers");
    assert_eq!(stickers_cap.units, sticker_units_before);
    assert_eq!(stickers_cap.fvm_cents, sticker_fvm_before);
}

#[test]
fn market_auto_buy_and_seed_reject_non_tradables_and_skip_bots_for_promo_sells() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    world.bots.initialized = true;
    world.bots.bots.clear();
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    fund_profile(&mut world, &bob, 50_000_000, 5_000_000);
    // Key market orders, ladders and auto-buy rules are rejected.
    let key_order = OrderRequest {
        kind: "limit".into(),
        side: "buy".into(),
        sku: KEY.into(),
        price_cents: Some(100),
        qty: 1,
        ..OrderRequest::default()
    };
    assert!(matches!(
        world.preview_order(&alice, &key_order),
        Err(WorldError::ItemNotTradable { .. })
    ));
    assert!(matches!(
        world.place_order(&alice, &key_order, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let ladder = LadderRequest {
        side: "buy".into(),
        sku: KEY.into(),
        total_qty: 2,
        steps: 2,
        start_price_cents: Some(10),
        end_price_cents: Some(20),
        ..LadderRequest::default()
    };
    assert!(matches!(
        world.preview_ladder(&alice, &ladder),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let mut rule = AutoBuyRuleRequest {
        label: "Key sniper".into(),
        enabled: true,
        sku: Some(KEY.into()),
        max_unit_price_cents: 100,
        budget_cents: 1_000,
        total_qty: 1,
        max_qty_per_fill: 1,
        ..AutoBuyRuleRequest::default()
    };
    assert!(matches!(
        world.create_auto_buy_rule(&bob, &rule),
        Err(WorldError::ItemNotTradable { .. })
    ));
    rule.sku = None;
    rule.base_id = Some(KEY_BASE.into());
    assert!(matches!(
        world.create_auto_buy_rule(&bob, &rule),
        Err(WorldError::ItemNotTradable { .. })
    ));
    // Dev liquidity seed never places key orders.
    let seeded = world.seed_deterministic_liquidity(50, 2, T0).expect("seed");
    assert!(seeded > 0);
    assert!(
        world
            .market
            .orders
            .values()
            .all(|order| !order.sku.starts_with("key-")),
        "seed must exclude non-tradable keys"
    );

    // Promo-purchased stack: automated buy liquidity is skipped in active,
    // expired and post-overhang phases; human-to-human trading still works.
    let (promo, _sale, _total) = buy_promo_stack(&mut world, &alice, STICKER, 3, 2);
    let unlock_at = world
        .inventory
        .stacks
        .values()
        .find(|stack| stack.owner_id == alice && stack.sku == STICKER)
        .and_then(|stack| stack.unlock_at_ms)
        .unwrap_or(T0);
    let overhang = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
    let phases = [
        unlock_at + 1,
        promo.end_at_ms + 1,
        promo.end_at_ms + overhang + 1,
    ];
    // Non-profile automated buyer account with a resting bid above cap.
    engine::economy::ensure_funded_venue_seed_account(&mut world, "bot:test_buyer", T0)
        .expect("explicit buyer funding");
    for phase in phases {
        world.world_time_ms = phase;
        let bot_bid = OrderRequest {
            kind: "limit".into(),
            side: "buy".into(),
            sku: STICKER.into(),
            price_cents: Some(100_000),
            qty: 1,
            ..OrderRequest::default()
        };
        world
            .place_order("bot:test_buyer", &bot_bid, phase)
            .expect("bot bid rests");
        let seller_sell = OrderRequest {
            kind: "market".into(),
            side: "sell".into(),
            sku: STICKER.into(),
            qty: 1,
            min_price_per_unit_cents: Some(1),
            ..OrderRequest::default()
        };
        let err = world
            .place_order(&alice, &seller_sell, phase)
            .expect_err("automated bid must be skipped");
        assert!(matches!(err, WorldError::NoLiquidity));
    }
    // Human bid at the same price fills: human-to-human stays allowed.
    world.world_time_ms = phases[2];
    let human_bid = OrderRequest {
        kind: "limit".into(),
        side: "buy".into(),
        sku: STICKER.into(),
        price_cents: Some(100_000),
        qty: 1,
        ..OrderRequest::default()
    };
    world
        .place_order(&bob, &human_bid, world.world_time_ms)
        .expect("human bid");
    let outcome = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "market".into(),
                side: "sell".into(),
                sku: STICKER.into(),
                qty: 1,
                min_price_per_unit_cents: Some(1),
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("human trade fills");
    assert_eq!(outcome.trades.len(), 1);
    assert_eq!(outcome.trades[0].buyer_id, bob);
}

#[test]
fn venues_reject_non_tradables_and_fix_partner_inventory_blank_rows() {
    let (mut world, alice) = non_tradable_unique_world();
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    fund_profile(&mut world, &bob, 50_000_000, 5_000_000);
    world
        .mint_stack(&alice, KEY, 2, 100, "test", None, None)
        .expect("key stack");
    world
        .mint_stack(&bob, KEY, 2, 100, "test", None, None)
        .expect("bob key stack");
    // Exchange: give key stack/instance + partner inventory excludes keys and
    // never emits blank rows.
    let give_key = ExchangeOfferRequest {
        partner_id: "trade_desk".into(),
        give_stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
        ..ExchangeOfferRequest::default()
    };
    assert!(matches!(
        world.preview_exchange_offer(&alice, &give_key),
        Err(WorldError::ItemNotTradable { .. })
    ));
    world
        .mint_stack(&partner.actor_id, KEY, 2, 100, "test", None, None)
        .expect("partner key");
    let receive_key = ExchangeOfferRequest {
        partner_id: "trade_desk".into(),
        receive_stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
        profile_topup_cents: 1_000,
        ..ExchangeOfferRequest::default()
    };
    assert!(matches!(
        world.preview_exchange_offer(&alice, &receive_key),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let inventory = partner_inventory(&world, &partner);
    assert!(inventory.iter().all(|item| !item.sku.starts_with("key-")));
    assert!(
        inventory
            .iter()
            .all(|item| !item.sku.is_empty() && !item.name.is_empty())
    );
    // Partner inventory skips a corrupted blank item instead of pushing blank.
    let partner_key_instance = world
        .mint_instance(
            &partner.actor_id,
            NON_TRADABLE_UNIQUE_SKU,
            100_000,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("instance");
    assert!(
        partner_inventory(&world, &partner)
            .iter()
            .all(|item| item.instance_id.as_deref() != Some(partner_key_instance.as_str()))
    );

    // Quiet Desk: give and receive non-tradables rejected.
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    let quiet_give = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        give_stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
        counterparty_topup_cents: 1_000,
        ..QuietDealRequest::default()
    };
    assert!(matches!(
        world.preview_quiet_deal(&alice, &quiet_give),
        Err(WorldError::ItemNotTradable { .. })
    ));
    world
        .mint_stack(&cp.actor_id, KEY, 2, 100, "test", None, None)
        .expect("cp key");
    let quiet_receive = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        receive_stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
        profile_topup_cents: 1_000,
        ..QuietDealRequest::default()
    };
    assert!(matches!(
        world.preview_quiet_deal(&alice, &quiet_receive),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let key_instance = world
        .mint_instance(
            &alice,
            NON_TRADABLE_UNIQUE_SKU,
            100_000,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("instance");
    let quiet_instance = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        give_instances: vec![key_instance.clone()],
        counterparty_topup_cents: 100,
        ..QuietDealRequest::default()
    };
    assert!(matches!(
        world.preview_quiet_deal(&alice, &quiet_instance),
        Err(WorldError::ItemNotTradable { .. })
    ));

    // OTC: quote and execute reject.
    unlock(&mut world, &alice, ContactId::MaraVoss, 3);
    let otc = OtcQuoteRequest {
        desk: "liquidity".into(),
        side: "sell".into(),
        sku: KEY.into(),
        qty: 1,
        unit_price_cents: None,
    };
    assert!(matches!(
        world.quote_otc(&alice, &otc),
        Err(WorldError::ItemNotTradable { .. })
    ));
    assert!(matches!(
        world.execute_otc(&alice, &otc, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));

    // Wanted: ad criteria and matchers reject non-tradables; fulfillment
    // rejects a non-tradable stack/instance.
    let key_ad = WantedAdRequest {
        criteria: WantedCriteria {
            sku: Some(KEY.into()),
            ..WantedCriteria::default()
        },
        quantity: 1,
        price_per_unit_cents: 100,
        partial_fill: false,
        duration_ms: Some(DAY),
        title: "Key wanted".into(),
    };
    assert!(matches!(
        world.create_wanted_ad(&alice, &key_ad, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let mut key_base_ad = key_ad.clone();
    key_base_ad.criteria = WantedCriteria {
        base_id: Some(KEY_BASE.into()),
        ..WantedCriteria::default()
    };
    assert!(matches!(
        world.create_wanted_ad(&alice, &key_base_ad, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let criteria = WantedCriteria {
        sku: Some(KEY.into()),
        ..WantedCriteria::default()
    };
    assert!(!sku_matches_criteria(&world, KEY, &criteria));
    let key_inst = world.inventory.instances.get(&key_instance).expect("inst");
    assert!(!instance_matches_criteria(&world, key_inst, &criteria));
    // Manually inserted legacy ad must still reject fulfillment.
    let mut legacy_ad = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(STICKER.into()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Legacy ad".into(),
            },
            T0,
        )
        .expect("ad");
    legacy_ad.criteria.sku = Some(KEY.into());
    world
        .wanted
        .ads
        .insert(legacy_ad.id.clone(), legacy_ad.clone());
    assert!(matches!(
        world.fulfill_wanted_ad(
            &bob,
            &legacy_ad.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: KEY.into(),
                    qty: 1,
                }],
            },
            T0,
        ),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let instance_ad = WantedAdRequest {
        criteria: WantedCriteria {
            sku: Some(KEY.into()),
            ..WantedCriteria::default()
        },
        quantity: 1,
        price_per_unit_cents: 100,
        partial_fill: false,
        duration_ms: Some(DAY),
        title: "Key instance ad".into(),
    };
    let mut legacy_instance_ad = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(STICKER.into()),
                    ..WantedCriteria::default()
                },
                ..instance_ad
            },
            T0,
        )
        .expect("ad");
    legacy_instance_ad.criteria.sku = Some(KEY.into());
    world
        .wanted
        .ads
        .insert(legacy_instance_ad.id.clone(), legacy_instance_ad.clone());
    let bob_key_instance = world
        .mint_instance(
            &bob,
            NON_TRADABLE_UNIQUE_SKU,
            100_000,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("instance");
    assert!(matches!(
        world.fulfill_wanted_ad(
            &bob,
            &legacy_instance_ad.id,
            &WantedFulfillRequest {
                instance_ids: vec![bob_key_instance],
                stacks: Vec::new(),
            },
            T0,
        ),
        Err(WorldError::ItemNotTradable { .. })
    ));

    // Lots: bundle preview/create reject non-tradable stacks/instances.
    let bundle = CreateBundleRequest {
        stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
        price_cents: 100,
        duration_days: 1,
        title: "Key bundle".into(),
        ..CreateBundleRequest::default()
    };
    assert!(matches!(
        world.preview_bundle_lot(&bundle),
        Err(WorldError::ItemNotTradable { .. })
    ));
    assert!(matches!(
        world.create_bundle_lot(&alice, &bundle, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let key_bundle_instance = CreateBundleRequest {
        instances: vec![key_instance.clone()],
        price_cents: 100,
        duration_days: 1,
        title: "Key instance bundle".into(),
        ..CreateBundleRequest::default()
    };
    assert!(matches!(
        world.preview_bundle_lot(&key_bundle_instance),
        Err(WorldError::ItemNotTradable { .. })
    ));
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    let duration = world
        .rules
        .lot_house
        .auction_durations_ms
        .first()
        .copied()
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or(21_600_000);
    let auction = CreateAuctionRequest {
        title: "Key auction".into(),
        stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
        start_price_cents: 100,
        duration_ms: duration,
        ..CreateAuctionRequest::default()
    };
    assert!(matches!(
        world.create_auction_lot(&alice, &auction, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));

    // Credit collateral rejects non-tradable stacks and instances.
    let credit_actor = world
        .create_profile("Credit", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    world
        .mint_stack(&credit_actor, KEY, 2, 100, "test", None, None)
        .expect("key stack");
    let collateral_stack = CreditCollateralRequest {
        instance_ids: Vec::new(),
        stacks: vec![StackLine {
            sku: KEY.into(),
            qty: 1,
        }],
    };
    assert!(matches!(
        world.add_credit_collateral(&credit_actor, &collateral_stack, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let credit_key_instance = world
        .mint_instance(
            &credit_actor,
            NON_TRADABLE_UNIQUE_SKU,
            100_000,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("instance");
    let collateral_instance = CreditCollateralRequest {
        instance_ids: vec![credit_key_instance],
        stacks: Vec::new(),
    };
    assert!(matches!(
        world.add_credit_collateral(&credit_actor, &collateral_instance, T0),
        Err(WorldError::ItemNotTradable { .. })
    ));
}

#[test]
fn vault_promo_clearance_campaigns_and_reads_exclude_non_tradables() {
    let (mut world, alice) = setup("Alice");
    fund_profile(&mut world, &alice, 50_000_000, 1_000_000);
    // Clearance scan never proposes keys.
    ensure_house_stack(&mut world, KEY, 100);
    let candidates = world.vault_clearance_candidates();
    assert!(candidates.iter().all(|c| !c.sku.starts_with("key-")));
    // Campaign template with key category yields no eligible candidates.
    let template = world
        .world_events
        .content
        .promo_campaigns
        .iter()
        .find(|t| t.id == "camp_case_opening_party")
        .cloned()
        .expect("case opening template");
    assert!(
        !template.categories.iter().any(|c| c == "keys"),
        "content template must not include keys"
    );
    let _ = &template;
    // Legacy key promo ignored by campaign stock/deals/views/quote.
    let legacy = legacy_promo(KEY, T0);
    world.vault.promos.push(legacy.clone());
    let campaign = engine::vault::state::PromoCampaign {
        id: "camp_legacy_key".into(),
        template_id: "legacy".into(),
        kind: "legacy".into(),
        title: "Legacy keys".into(),
        featured_skus: vec![KEY.to_string()],
        starts_at_ms: T0,
        ends_at_ms: T0 + DAY,
        ..engine::vault::state::PromoCampaign::default()
    };
    let (total, left) = world.vault_campaign_stock(&campaign);
    assert_eq!((total, left), (0, 0));
    let view = world
        .vault_campaign_view_at(&campaign, Some(&alice), T0 + 1)
        .expect("campaign view");
    assert_eq!(view.items.len(), 0);
    assert_eq!(view.featured_skus.len(), 0);
    let deals = world
        .vault_deal_sections_at(Some(&alice), 20, T0 + 1)
        .expect("deals");
    assert!(
        deals
            .iter()
            .flat_map(|section| section.items.iter())
            .all(|item| !item.sku.starts_with("key-"))
    );
    // Legacy key promo does not change key retail price or active reads.
    let quote = engine::vault::pricing::sku_quote(&world, KEY, Some(&alice)).expect("quote");
    assert!(quote.promo.is_none());
    assert_eq!(
        quote.sale_cents,
        engine::vault::pricing::sku_normal_sale_cents(&world, KEY, Some(&alice))
            .expect("normal sale")
    );
}

#[test]
fn a1_partner_channels_guard_promo_cost_basis_active_expired_and_post_overhang() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    fund_profile(&mut world, &bob, 50_000_000, 5_000_000);
    world.bots.initialized = true;
    world.bots.bots.clear();
    let (promo, sale, _total) = buy_promo_stack(&mut world, &alice, STICKER, 8, 2);
    let basis = sale;
    let cap = guard_cap(&world, basis);
    let unlock_at = world
        .inventory
        .stacks
        .values()
        .find(|stack| stack.owner_id == alice && stack.sku == STICKER)
        .and_then(|stack| stack.unlock_at_ms)
        .unwrap_or(T0);
    let overhang = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
    let phases = [
        ("active", unlock_at + 1),
        ("expired", promo.end_at_ms + 1),
        ("post_overhang", promo.end_at_ms + overhang + 1),
    ];
    unlock(&mut world, &alice, ContactId::MaraVoss, 3);
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    engine::economy::ensure_funded_venue_seed_account(&mut world, "bot_wanted_test", T0)
        .expect("explicit wanted bot funding");
    // Promo-purchased unique instance for instance-side coverage.
    let promo_instance = mint_promo_instance(&mut world, &alice, UNIQUE, 100_000);
    let instance_cap = guard_cap(&world, 100_000);

    for (phase_name, phase) in phases {
        world.world_time_ms = phase;
        // Exchange: stack and instance receive values are capped at cost basis.
        let exchange_stack = ExchangeOfferRequest {
            partner_id: "trade_desk".into(),
            give_stacks: vec![StackLine {
                sku: STICKER.into(),
                qty: 1,
            }],
            ..ExchangeOfferRequest::default()
        };
        let preview = world
            .preview_exchange_offer(&alice, &exchange_stack)
            .expect("exchange preview");
        let give_value = preview.give_lines[0].partner_value_cents;
        assert!(
            give_value <= cap,
            "{phase_name}: exchange promo stack value {give_value} > guard {cap}"
        );
        let exchange_instance = ExchangeOfferRequest {
            partner_id: "trade_desk".into(),
            give_instances: vec![promo_instance.clone()],
            ..ExchangeOfferRequest::default()
        };
        let preview = world
            .preview_exchange_offer(&alice, &exchange_instance)
            .expect("exchange instance preview");
        assert!(
            preview.give_lines[0].partner_value_cents <= instance_cap,
            "{phase_name}: exchange promo instance value above guard"
        );
        // Direct partner valuation helper also enforces the permanent guard.
        let direct_instance = partner_line_value_cents(
            &world,
            engine::exchange::PartnerModel::TradeDesk,
            UNIQUE,
            Some(&promo_instance),
            1,
            PartnerItemSide::PartnerReceives,
        );
        assert!(direct_instance <= instance_cap);

        // Quiet Desk Bid payout capped (plan/settle path).
        let quiet_id = "qind_a1_guard".to_string();
        world.quiet.indications.insert(
            quiet_id.clone(),
            QuietIndication {
                id: quiet_id.clone(),
                counterparty_id: cp.id.clone(),
                label: cp.label.clone(),
                side: QuietIndicationSide::Bid,
                sku: STICKER.to_string(),
                display_name: None,
                stackable: true,
                qty_total: 1,
                qty_remaining: 1,
                pct_bps: 20_000,
                created_at_ms: phase,
                expires_at_ms: phase + 10 * DAY,
            },
        );
        let quiet = world
            .preview_quiet_indication(
                &alice,
                &QuietIndicationRequest {
                    indication_id: quiet_id,
                    qty: 1,
                    give_instances: Vec::new(),
                    give_stacks: vec![StackLine {
                        sku: STICKER.into(),
                        qty: 1,
                    }],
                },
            )
            .expect("quiet preview");
        assert!(
            quiet.counterparty_topup_cents <= cap,
            "{phase_name}: quiet payout {} > guard {cap}",
            quiet.counterparty_topup_cents
        );

        // OTC desk sell quote and negotiated band max capped.
        let otc = OtcQuoteRequest {
            desk: "liquidity".into(),
            side: "sell".into(),
            sku: STICKER.into(),
            qty: 1,
            unit_price_cents: None,
        };
        let quote = world.quote_otc(&alice, &otc).expect("otc quote");
        assert!(
            quote.unit_price_cents <= cap,
            "{phase_name}: otc unit {} > guard {cap}",
            quote.unit_price_cents
        );
        assert!(
            quote.max_unit_price_cents <= cap,
            "{phase_name}: otc band max {} > guard {cap}",
            quote.max_unit_price_cents
        );

        // Wanted automated ads cap payout; human ads remain unaffected.
        let automated_ad = world
            .create_actor_wanted_ad(
                "bot_wanted_test",
                &WantedAdRequest {
                    criteria: WantedCriteria {
                        sku: Some(STICKER.into()),
                        ..WantedCriteria::default()
                    },
                    quantity: 1,
                    price_per_unit_cents: 50_000,
                    partial_fill: false,
                    duration_ms: Some(DAY),
                    title: "Bot buys promo".into(),
                },
                phase,
            )
            .expect("actor ad");
        let fill = world
            .fulfill_wanted_ad(
                &alice,
                &automated_ad.id,
                &WantedFulfillRequest {
                    instance_ids: Vec::new(),
                    stacks: vec![StackLine {
                        sku: STICKER.into(),
                        qty: 1,
                    }],
                },
                phase,
            )
            .expect("automated fill");
        assert_eq!(fill.status, WantedStatus::Filled);
        assert!(
            fill.payout_cents <= cap,
            "{phase_name}: wanted automated payout {} > guard {cap}",
            fill.payout_cents
        );
        let human_ad = world
            .create_wanted_ad(
                &bob,
                &WantedAdRequest {
                    criteria: WantedCriteria {
                        sku: Some(STICKER.into()),
                        ..WantedCriteria::default()
                    },
                    quantity: 1,
                    price_per_unit_cents: 50_000,
                    partial_fill: false,
                    duration_ms: Some(DAY),
                    title: "Human buys promo".into(),
                },
                phase,
            )
            .expect("human ad");
        let human_fill = world
            .fulfill_wanted_ad(
                &alice,
                &human_ad.id,
                &WantedFulfillRequest {
                    instance_ids: Vec::new(),
                    stacks: vec![StackLine {
                        sku: STICKER.into(),
                        qty: 1,
                    }],
                },
                phase,
            )
            .expect("human fill");
        assert_eq!(human_fill.payout_cents, 50_000, "human ad stays uncapped");
    }
}

#[test]
fn a1_lot_house_guard_caps_automated_bids_and_buy_now() {
    let (mut world, alice) = setup("Alice");
    let bot = "bot_lot_buyer".to_string();
    engine::economy::ensure_funded_venue_seed_account(&mut world, &bot, T0)
        .expect("explicit lot bot funding");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    let (promo, sale, _total) = buy_promo_stack(&mut world, &alice, STICKER, 6, 2);
    let cap = guard_cap(&world, sale);
    let unlock_at = world
        .inventory
        .stacks
        .values()
        .find(|stack| stack.owner_id == alice && stack.sku == STICKER)
        .and_then(|stack| stack.unlock_at_ms)
        .unwrap_or(T0);
    let overhang = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
    let phases = [
        ("active", unlock_at + 1),
        ("expired", promo.end_at_ms + 1),
        ("post_overhang", promo.end_at_ms + overhang + 1),
    ];
    let duration_ms = world
        .rules
        .lot_house
        .auction_durations_ms
        .first()
        .copied()
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or(21_600_000);
    for (phase_name, phase) in phases {
        world.world_time_ms = phase;
        // Bundle buy-now above the cost-basis guard is rejected for automated actors.
        let bundle = world
            .create_bundle_lot(
                &alice,
                &CreateBundleRequest {
                    stacks: vec![StackLine {
                        sku: STICKER.into(),
                        qty: 1,
                    }],
                    price_cents: cap + 1,
                    duration_days: 7,
                    title: "Promo bundle".into(),
                    ..CreateBundleRequest::default()
                },
                phase,
            )
            .expect("bundle");
        let err = world
            .buy_lot_now(&bot, &bundle.id, phase)
            .expect_err("automated buy above promo guard");
        assert!(
            matches!(err, WorldError::InvalidPrice(_)),
            "{phase_name}: bundle guard error {err:?}"
        );
        // Auction bid above the guard is rejected for automated actors.
        let auction = world
            .create_auction_lot(
                &alice,
                &CreateAuctionRequest {
                    title: "Promo auction".into(),
                    stacks: vec![StackLine {
                        sku: STICKER.into(),
                        qty: 1,
                    }],
                    start_price_cents: cap + 2,
                    duration_ms,
                    ..CreateAuctionRequest::default()
                },
                phase,
            )
            .expect("auction");
        let err = world
            .place_lot_bid(&bot, &auction.id, cap + 2, phase)
            .expect_err("automated bid above promo guard");
        assert!(
            matches!(err, WorldError::InvalidPrice(_)),
            "{phase_name}: auction bid guard error {err:?}"
        );
    }
}

#[test]
fn fresh_world_seeding_excludes_non_tradables_from_venue_books_and_promos() {
    let (mut world, alice) = setup("Alice");
    world.ensure_bots_initialized(T0);
    assert!(
        world.catalog.skus.keys().any(|sku| sku.starts_with("key-")),
        "curated world has keys to exercise filtering"
    );
    let house = HOUSE_RETAIL_ACTOR;
    // Seeded venue books (all non-profile actors except house retail) hold no keys.
    for owner in world.venue_accounts.accounts.keys() {
        if owner == house {
            continue;
        }
        assert!(
            !world
                .inventory
                .stacks
                .values()
                .any(|stack| stack.owner_id == *owner && stack.sku.starts_with("key-")),
            "venue {owner} must not be seeded with non-tradable keys"
        );
        assert!(
            !world.inventory.instances.values().any(|instance| {
                instance.owner_id == *owner && instance.sku.starts_with("key-")
            })
        );
    }
    // Partner/trade-desk inventories expose no keys.
    let partner = resolve_partner(&world, "trade_desk", None).expect("partner");
    assert!(
        partner_inventory(&world, &partner)
            .iter()
            .all(|item| !item.sku.starts_with("key-"))
    );
    // Quiet desk books/indications contain no keys.
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    let indications = world.quiet_indications(&alice).expect("quiet indications");
    assert!(indications.iter().all(|item| !item.sku.starts_with("key-")));
    for view in world
        .quiet_counterparty_inventories(&alice)
        .expect("quiet inventories")
    {
        assert!(view.items.iter().all(|item| !item.sku.starts_with("key-")));
    }
    // No active promos on keys after some tick progress and clearance scans.
    world.advance_ticks(4);
    assert!(
        world
            .vault_active_promos()
            .iter()
            .all(|promo| !promo.sku.starts_with("key-"))
    );
    assert!(
        world
            .vault_clearance_candidates()
            .iter()
            .all(|candidate| !candidate.sku.starts_with("key-"))
    );

    // Synthetic hidden kind is hidden from Vault seeding as well.
    let mut hidden = hidden_collectible_world();
    assert_eq!(hidden.vault_stock_units(HIDDEN_SKU), 0);
    assert!(!hidden.is_sku_retail_sellable(HIDDEN_SKU));
    let _ = hidden.advance_ticks(1);
}

#[test]
fn all_collectibles_cannot_be_acquired_by_armory_quests_or_seeds() {
    let mut hidden = hidden_collectible_world();
    let alice = hidden
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    // Armory rotation offers over many rotations never list collectibles,
    // while keys remain allowed as Armory rewards.
    let mut saw_key_offer = false;
    for rotation in 0..64u32 {
        let offers = engine::progression::armory::armory_offers(&hidden, rotation);
        assert!(!offers.is_empty());
        for offer in offers {
            assert_ne!(offer.sku, HIDDEN_SKU);
            assert!(
                hidden.is_sku_retail_sellable(&offer.sku),
                "armory offer {} must not be a hidden non-retail item",
                offer.sku
            );
            assert_ne!(offer.category, "collectibles");
            if offer.category == "keys" {
                saw_key_offer = true;
            }
        }
    }
    assert!(saw_key_offer, "keys may still appear in Armory rewards");
    // Non-Armory reward pools never grant keys, collectibles or souvenir-only
    // stickers.
    let hidden_loot = domain::content::LootSpec {
        sku: Some(HIDDEN_SKU.to_string()),
        quantity: 1,
        ..Default::default()
    };
    assert!(matches!(
        engine::progression::quests::rewards::mint_loot(
            &mut hidden,
            &alice,
            &hidden_loot,
            "bad_hidden",
            1,
            "quest_reward",
            T0,
        ),
        Err(WorldError::QuestNotAvailable(_))
    ));
    let key_loot = domain::content::LootSpec {
        sku: Some(KEY.to_string()),
        quantity: 1,
        ..Default::default()
    };
    assert!(matches!(
        engine::progression::quests::rewards::mint_loot(
            &mut hidden,
            &alice,
            &key_loot,
            "bad_key",
            1,
            "quest_reward",
            T0,
        ),
        Err(WorldError::QuestNotAvailable(_))
    ));
    let collectible_loot = domain::content::LootSpec {
        category: Some("collectibles".to_string()),
        quantity: 1,
        ..Default::default()
    };
    for salt in 0..8u64 {
        assert!(matches!(
            engine::progression::quests::rewards::mint_loot(
                &mut hidden,
                &alice,
                &collectible_loot,
                "collectible_pool",
                salt,
                "quest_reward",
                T0,
            ),
            Err(WorldError::QuestNotAvailable(_))
        ));
    }
    let tradable_loot = domain::content::LootSpec {
        sku: Some(STICKER.to_string()),
        quantity: 1,
        ..Default::default()
    };
    engine::progression::quests::rewards::mint_loot(
        &mut hidden,
        &alice,
        &tradable_loot,
        "good_loot",
        1,
        "quest_reward",
        T0,
    )
    .expect("tradable quest loot works");

    // Fresh hidden-world seeds (Vault, venues, bots, booms) never mint
    // collectibles.
    hidden.ensure_bots_initialized(T0);
    assert_eq!(hidden.vault_stock_units(HIDDEN_SKU), 0);
    assert!(hidden.vault_virtual_base_stock_for(HIDDEN_SKU).is_none());
    assert!(
        !hidden
            .inventory
            .stacks
            .values()
            .any(|stack| stack.sku == HIDDEN_SKU)
    );
    assert!(
        !hidden
            .inventory
            .instances
            .values()
            .any(|instance| instance.sku == HIDDEN_SKU)
    );
    let boom = hidden
        .trigger_boom_template("charm_agent_boom", "test", T0)
        .expect("boom");
    assert!(!boom.targets.iter().any(|target| target == HIDDEN_SKU));
    // No keys are seeded outside Vault retail either; keys are only
    // purchasable at Vault retail or granted as Armory rewards.
    let curated = setup("Fresh");
    let (mut fresh, _) = (curated.0, curated.1);
    fresh.ensure_bots_initialized(T0);
    for stack in fresh.inventory.stacks.values() {
        if stack.sku.starts_with("key-") {
            assert_eq!(
                stack.owner_id, HOUSE_RETAIL_ACTOR,
                "keys must only exist in Vault retail stock after fresh seeding"
            );
        }
    }
    for instance in fresh.inventory.instances.values() {
        if instance.sku.starts_with("key-") {
            assert_eq!(
                instance.owner_id, HOUSE_RETAIL_ACTOR,
                "keys must only exist in Vault retail stock after fresh seeding"
            );
        }
    }
}

const HIGH_UNIQUE: &str = "skin-6dbefc59c1b9_fn_stattrak";
const HIGH_STACK: &str = "sticker-103_stack";

fn mint_promo_stack(
    world: &mut World,
    owner: &str,
    sku: &str,
    qty: u64,
    total_basis_cents: i64,
) -> String {
    world
        .mint_stack_with_metadata(engine::StackMintSpec {
            owner_id: owner.to_string(),
            sku: sku.to_string(),
            qty,
            cost_basis_total_cents: total_basis_cents,
            source: "test".to_string(),
            origin_source: "test".to_string(),
            promo_purchase: true,
            ..engine::StackMintSpec::default()
        })
        .expect("mint promo stack")
}

fn unlock_otc_liquidity(world: &mut World, profile: &str) -> (String, Wallet, i64) {
    unlock(world, profile, ContactId::MaraVoss, 3);
    let desk = world
        .otc_desks(Some(profile))
        .into_iter()
        .find(|desk| desk.desk == "liquidity")
        .expect("liquidity desk");
    let wallet = if desk.wallet == "market" {
        Wallet::Market
    } else {
        Wallet::Vault
    };
    let now = world.world_time_ms;
    engine::economy::fund_external_contribution(
        world,
        &desk.actor_id,
        wallet,
        500_000_000,
        engine::economy::ExternalFundingKind::EntrantCapital,
        Some("test desk funding".to_string()),
        "test desk funding",
        now,
    )
    .expect("fund desk");
    (desk.actor_id, wallet, desk.min_ticket_cents)
}

#[test]
fn otc_unique_and_mixed_sell_guard_uses_exact_selected_instances_all_phases() {
    let overhang = {
        let (world, _) = setup("Probe");
        i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0)
    };
    assert!(overhang > 0);
    for (phase_name, phase_offset) in [
        ("active", 0i64),
        ("expired", DAY + 1),
        ("post_overhang", DAY + overhang + 1),
    ] {
        for qty in [1u64, 2u64] {
            let (mut world, alice) = setup("Alice");
            fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
            let (desk_actor, wallet, min_ticket) = unlock_otc_liquidity(&mut world, &alice);
            let basis = min_ticket.saturating_mul(2).max(40_000);
            let promo = world
                .create_vault_promo(HIGH_UNIQUE, "scheduled", 5_000, 10, T0, T0 + DAY)
                .expect("promo");
            world.world_time_ms = if phase_offset == 0 {
                T0
            } else {
                promo.end_at_ms.saturating_add(phase_offset - DAY)
            };
            let guard = world.promo_purchase_guard_cap(basis);
            // Promo instance gets the lowest id so OTC execution (sorted ids)
            // sells it; non-promo instance(s) are sold by plan_sell first,
            // which previously made the quote guard return None.
            let promo_instance = mint_promo_instance(&mut world, &alice, HIGH_UNIQUE, basis);
            let mut non_promo_ids = Vec::new();
            for _ in 0..qty {
                let id = world
                    .mint_instance(
                        &alice,
                        HIGH_UNIQUE,
                        100_000,
                        None,
                        None,
                        500_000,
                        "test",
                        None,
                        None,
                    )
                    .expect("non-promo instance");
                non_promo_ids.push(id);
            }
            assert!(
                promo_instance < non_promo_ids[0],
                "promo instance id must sort first"
            );
            let quote = world
                .quote_otc(
                    &alice,
                    &OtcQuoteRequest {
                        desk: "liquidity".into(),
                        side: "sell".into(),
                        sku: HIGH_UNIQUE.into(),
                        qty,
                        unit_price_cents: None,
                    },
                )
                .expect("otc quote");
            assert!(
                quote.unit_price_cents <= guard,
                "{phase_name} qty {qty}: OTC quote {} must be <= guard {guard}",
                quote.unit_price_cents
            );
            assert!(
                quote.max_unit_price_cents <= guard,
                "{phase_name} qty {qty}: negotiated max {} must be <= guard {guard}",
                quote.max_unit_price_cents
            );
            assert!(
                quote.executable,
                "{phase_name} qty {qty}: quote should execute at guarded price: {:?}",
                quote.reason
            );
            let balance_before = world.venue_balance(&alice, wallet);
            let execution = world
                .execute_otc(
                    &alice,
                    &OtcQuoteRequest {
                        desk: "liquidity".into(),
                        side: "sell".into(),
                        sku: HIGH_UNIQUE.into(),
                        qty,
                        unit_price_cents: None,
                    },
                    world.world_time_ms,
                )
                .expect("otc execute");
            let delta = world
                .venue_balance(&alice, wallet)
                .saturating_sub(balance_before);
            assert_eq!(
                delta,
                execution
                    .trade
                    .gross_cents
                    .saturating_sub(execution.trade.fee_cents)
            );
            assert!(
                delta <= guard.saturating_mul(i64::try_from(qty).unwrap_or(1)),
                "{phase_name} qty {qty}: payout {delta} exceeds guard {}",
                guard * i64::try_from(qty).unwrap_or(1)
            );
            assert_eq!(
                world
                    .inventory
                    .instances
                    .get(&promo_instance)
                    .expect("promo instance")
                    .owner_id,
                desk_actor,
                "{phase_name} qty {qty}: promo instance must be the one execution sold"
            );
        }
    }
}

#[test]
fn quiet_legacy_pending_deal_guard_caps_promo_payout_at_settlement() {
    for with_instance in [false, true] {
        let (mut world, alice) = setup("Alice");
        fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
        unlock(&mut world, &alice, ContactId::CipherNowak, 1);
        let _ = world.quiet_indications(&alice).expect("quiet books");
        let cp = world
            .quiet
            .counterparties
            .values()
            .next()
            .expect("counterparty")
            .clone();
        let (sku, guard_basis, give_instances, give_stacks) = if with_instance {
            world
                .mint_instance(
                    &alice,
                    HIGH_UNIQUE,
                    100_000,
                    None,
                    None,
                    30_000,
                    "test",
                    None,
                    None,
                )
                .expect("instance");
            let id = world
                .inventory
                .instances
                .values()
                .find(|instance| instance.owner_id == alice && instance.sku == HIGH_UNIQUE)
                .expect("promo instance")
                .id
                .clone();
            world
                .inventory
                .instances
                .get_mut(&id)
                .expect("instance")
                .promo_purchase = true;
            (HIGH_UNIQUE.to_string(), 30_000, vec![id], Vec::new())
        } else {
            let id = mint_promo_stack(&mut world, &alice, HIGH_STACK, 2, 2_000);
            let _ = id;
            let stack = world
                .owned_stacks(&alice)
                .into_iter()
                .find(|stack| stack.sku == HIGH_STACK)
                .expect("stack");
            let basis = stack.cost_basis_total_cents / i64::try_from(stack.qty).unwrap_or(1);
            (
                HIGH_STACK.to_string(),
                basis,
                Vec::new(),
                vec![StackLine {
                    sku: HIGH_STACK.to_string(),
                    qty: 1,
                }],
            )
        };
        let guard = world.promo_purchase_guard_cap(guard_basis);
        let fvm = if with_instance {
            world.venue_unit_fvm_cents(&sku, give_instances.first().map(String::as_str))
        } else {
            world.venue_unit_fvm_cents(&sku, None)
        }
        .max(1);
        let pct_bps = 20_000i64;
        let unguarded_value = engine::valuation::mul_div_sat(fvm, pct_bps, 10_000).max(1);
        let legacy_topup = unguarded_value.saturating_mul(2).max(guard + 1);
        let request = QuietDealRequest {
            counterparty_id: Some(cp.id.clone()),
            give_instances: give_instances.clone(),
            give_stacks: give_stacks.clone(),
            give_pct_bps: Some(pct_bps),
            counterparty_topup_cents: legacy_topup,
            ..QuietDealRequest::default()
        };
        let incoming = world
            .create_incoming_quiet_offer(&alice, &request, T0)
            .expect("incoming legacy-shaped deal");
        // Simulate a pre-B1 pending deal carrying the unguarded stored values.
        {
            let stored = world
                .quiet
                .deals
                .get_mut(&incoming.id)
                .expect("stored deal");
            stored.give_value_cents = unguarded_value;
            stored.counterparty_topup_cents = legacy_topup;
            // Stack case exercises the legacy firm-indication cap path; the
            // instance case exercises rejection of a general legacy deal whose
            // terms no longer satisfy the counterparty after guarding.
            if !with_instance {
                stored.indication_id = Some("legacy_indication".to_string());
            }
        }
        let profile_before = world.profile(&alice).expect("profile").balances.vault_cents;
        let result = world.accept_quiet_deal(&alice, &incoming.id, T0);
        if with_instance {
            assert!(
                matches!(result, Err(WorldError::QuietLimit(_))),
                "legacy general deal with promo instance must be rejected: {result:?}"
            );
            let after = world.profile(&alice).expect("profile").balances.vault_cents;
            assert_eq!(after, profile_before, "rejected legacy deal pays nothing");
        } else {
            let accepted = result.expect("legacy quiet indication settles guarded");
            assert_eq!(accepted.status, QuietDealStatus::Settled);
            let settlement = accepted.settlement.expect("settlement");
            assert!(
                settlement.give_value_cents <= guard,
                "stored unguarded give value must be capped at guard {guard}, got {}",
                settlement.give_value_cents
            );
            assert!(
                settlement.counterparty_topup_cents <= guard,
                "legacy counterparty topup {} must be capped at guard {guard}",
                settlement.counterparty_topup_cents
            );
            let delta = world
                .profile(&alice)
                .expect("profile")
                .balances
                .vault_cents
                .saturating_sub(profile_before);
            assert!(
                delta <= guard,
                "legacy Quiet payout {delta} must not exceed guard {guard}"
            );
        }
    }
}

#[test]
fn mixed_promo_and_normal_stack_lots_are_guarded_per_lot_not_whole_qty() {
    // Exchange
    let (mut world, alice) = setup("Alice");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world
        .mint_stack(&alice, HIGH_STACK, 2, 10_000, "test", None, None)
        .expect("normal stack");
    mint_promo_stack(&mut world, &alice, HIGH_STACK, 2, 200);
    let normal_unit = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        HIGH_STACK,
        None,
        1,
        PartnerItemSide::PartnerReceives,
    );
    let promo_take_cap = world.promo_purchase_guard_cap(100);
    let expected = normal_unit
        .saturating_mul(2)
        .saturating_add(normal_unit.min(promo_take_cap));
    let preview = world
        .preview_exchange_offer(
            &alice,
            &ExchangeOfferRequest {
                partner_id: "trade_desk".into(),
                give_stacks: vec![StackLine {
                    sku: HIGH_STACK.into(),
                    qty: 3,
                }],
                ..ExchangeOfferRequest::default()
            },
        )
        .expect("exchange preview");
    assert_eq!(
        preview.give_lines[0].partner_value_cents, expected,
        "normal lots keep normal value while promo lot alone is capped"
    );
    // Trade card/budget give-side value must use the owner-aware guard (M1).
    let budget = select_trade_within_budget(
        &world,
        Some(&alice),
        &TradeSelectBudgetRequest {
            partner: Some("trade_desk".into()),
            side: Some("give".into()),
            qty: Some(3),
            max_per_category: Some(10),
            budget_cents: Some(1_000_000),
            ..TradeSelectBudgetRequest::default()
        },
    )
    .expect("select budget");
    let stack_card = budget
        .selected_items
        .iter()
        .find(|item| item.kind == "stack" && item.sku == HIGH_STACK)
        .expect("stack card");
    assert_eq!(budget.selected_stacks[0].qty, 3);
    // Card/budget uses a conservative averaged unit value across the whole
    // owned stack (never above guarded value, and far below the old unguarded
    // normal-unit total).
    assert!(budget.total_value_cents <= expected);
    assert!(budget.total_value_cents < normal_unit.saturating_mul(3));
    assert!(stack_card.partner_value_cents <= expected / 3 + 1);
    assert!(stack_card.partner_value_cents < normal_unit);

    // Quiet
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    let quiet_id = "qind_mixed_stack".to_string();
    world.quiet.indications.insert(
        quiet_id.clone(),
        QuietIndication {
            id: quiet_id.clone(),
            counterparty_id: cp.id.clone(),
            label: cp.label.clone(),
            side: QuietIndicationSide::Bid,
            sku: HIGH_STACK.into(),
            display_name: None,
            stackable: true,
            qty_total: 3,
            qty_remaining: 3,
            pct_bps: 15_000,
            created_at_ms: world.world_time_ms,
            expires_at_ms: world.world_time_ms + 3 * DAY,
        },
    );
    let quiet = world
        .preview_quiet_indication(
            &alice,
            &QuietIndicationRequest {
                indication_id: quiet_id,
                qty: 3,
                give_instances: Vec::new(),
                give_stacks: vec![StackLine {
                    sku: HIGH_STACK.into(),
                    qty: 3,
                }],
            },
        )
        .expect("quiet mixed preview");
    let quiet_fvm = world.venue_unit_fvm_cents(HIGH_STACK, None).max(1);
    let quiet_desired = world.automated_max_buy_price(
        HIGH_STACK,
        engine::valuation::mul_div_sat(quiet_fvm, 15_000, 10_000).max(1),
    );
    let quiet_expected = quiet_desired
        .saturating_mul(2)
        .saturating_add(quiet_desired.min(promo_take_cap));
    assert!(
        quiet.counterparty_topup_cents >= quiet_expected.saturating_sub(2),
        "Quiet mixed payout {} must approximate {quiet_expected} (not whole-qty cap)",
        quiet.counterparty_topup_cents
    );

    // Wanted automated ad
    engine::economy::ensure_funded_venue_seed_account(&mut world, "bot_wanted_mixed", T0)
        .expect("explicit wanted bot funding");
    let ad = world
        .create_actor_wanted_ad(
            "bot_wanted_mixed",
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(HIGH_STACK.into()),
                    ..WantedCriteria::default()
                },
                quantity: 3,
                price_per_unit_cents: 2_000,
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Mixed stack bot bid".into(),
            },
            world.world_time_ms,
        )
        .expect("wanted ad");
    let fill = world
        .fulfill_wanted_ad(
            &alice,
            &ad.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: HIGH_STACK.into(),
                    qty: 3,
                }],
            },
            world.world_time_ms,
        )
        .expect("mixed stack fill");
    let wanted_expected = 2_000i64
        .saturating_mul(2)
        .saturating_add(2_000.min(promo_take_cap));
    assert_eq!(
        fill.payout_cents, wanted_expected,
        "Wanted bot ad pays normal lots normally and caps only the promo lot"
    );
}

#[test]
fn legacy_snapshot_auto_buy_rules_on_non_tradables_are_pruned_on_hydration() {
    let (mut world, alice) = setup("Alice");
    world.bots.initialized = true;
    world.bots.bots.clear();
    let buy_rule = |sku: Option<&str>, base: Option<&str>| AutoBuyRuleRequest {
        label: "Legacy rule".into(),
        enabled: true,
        sku: sku.map(str::to_string),
        base_id: base.map(str::to_string),
        max_unit_price_cents: 100,
        budget_cents: 10_000,
        total_qty: 1,
        max_qty_per_fill: 1,
        ..AutoBuyRuleRequest::default()
    };
    let rule1 = world
        .create_auto_buy_rule(&alice, &buy_rule(Some(STICKER), None))
        .expect("rule1");
    let rule2 = world
        .create_auto_buy_rule(&alice, &buy_rule(Some(STICKER), None))
        .expect("rule2");
    // Fresh create on non-tradable still rejects (already covered elsewhere).
    assert!(matches!(
        world.create_auto_buy_rule(&alice, &buy_rule(Some(KEY), None)),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let mut snapshot = world.to_snapshot_value().expect("snapshot");
    {
        let rule = &mut snapshot["auto_buy"]["profiles"][&alice][&rule1.rule.id];
        rule["sku"] = serde_json::json!(KEY);
        rule["base_id"] = serde_json::Value::Null;
    }
    {
        let rule = &mut snapshot["auto_buy"]["profiles"][&alice][&rule2.rule.id];
        rule["sku"] = serde_json::Value::Null;
        rule["base_id"] = serde_json::json!(KEY_BASE);
    }
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut decoded = World::from_snapshot_value(snapshot).expect("legacy snapshot decodes");
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("legacy snapshot hydrates");
    decoded
        .validate_against_catalog(&catalog)
        .expect("legacy non-tradable auto-buy rules must validate without failing load");
    assert!(
        decoded.auto_buy_rules(&alice).expect("rules").is_empty(),
        "legacy non-tradable auto-buy rules are pruned on hydration"
    );
    // Idempotent second hydration pass keeps the world clean.
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("second hydration");
    assert_eq!(decoded.auto_buy_rules(&alice).expect("rules").len(), 0);
    assert!(!decoded.auto_buy.has_rules());
}

#[test]
#[allow(clippy::too_many_lines)]
fn hydration_cleanup_cancels_legacy_non_tradable_state_with_refunds_and_is_idempotent() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    fund_profile(&mut world, &alice, 50_000_000, 50_000_000);
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    world
        .mint_stack(&alice, STICKER, 100, 1_000, "test", None, None)
        .expect("stack");

    // Open buy order (cash escrow) moved onto a non-tradable SKU.
    let buy = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".into(),
                side: "buy".into(),
                sku: STICKER.into(),
                price_cents: Some(1),
                qty: 1,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("buy order");
    let buy_id = buy.order.id.clone();
    world.market.orders.get_mut(&buy_id).expect("order").sku = KEY.into();
    world.market.rebuild_book_index();

    // Open sell order (stack escrow) on a non-tradable SKU.
    let sell = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".into(),
                side: "sell".into(),
                sku: STICKER.into(),
                price_cents: Some(10_000_000),
                qty: 2,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("sell order");
    let sell_id = sell.order.id.clone();
    {
        let order = world.market.orders.get_mut(&sell_id).expect("order");
        order.sku = KEY.into();
        for lot in &mut order.escrow.stack_lots {
            lot.sku = KEY.into();
        }
    }
    world.market.rebuild_book_index();

    // Open iceberg (hidden reserve escrow) on a non-tradable SKU.
    let ice = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "iceberg".into(),
                side: "sell".into(),
                sku: STICKER.into(),
                price_cents: Some(20_000_000),
                qty: 4,
                tip_qty: Some(1),
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("iceberg");
    let iceberg_id = ice.iceberg.as_ref().expect("iceberg group").id.clone();
    let tip_id = ice.order.id.clone();
    {
        let group = world
            .market
            .icebergs
            .get_mut(&iceberg_id)
            .expect("iceberg group");
        group.sku = KEY.into();
        for lot in &mut group.hidden_escrow.stack_lots {
            lot.sku = KEY.into();
        }
        let order = world.market.orders.get_mut(&tip_id).expect("tip order");
        order.sku = KEY.into();
        for lot in &mut order.escrow.stack_lots {
            lot.sku = KEY.into();
        }
    }
    world.market.rebuild_book_index();

    // Ladder buy with cash escrow moved onto a non-tradable SKU.
    let ladder = world
        .create_ladder(
            &alice,
            &LadderRequest {
                side: "buy".into(),
                sku: STICKER.into(),
                total_qty: 2,
                start_price_cents: Some(1),
                end_price_cents: Some(2),
                steps: 2,
                distribution: "equal".into(),
                ..LadderRequest::default()
            },
            T0,
        )
        .expect("ladder");
    let ladder_id = ladder.ladder.id.clone();
    {
        let stored = world.market.ladders.get_mut(&ladder_id).expect("ladder");
        stored.sku = KEY.into();
        let child_ids = stored.child_order_ids.clone();
        for id in child_ids {
            world.market.orders.get_mut(&id).expect("child").sku = KEY.into();
        }
    }
    world.market.rebuild_book_index();

    // Auto-buy rules targeting non-tradables.
    let buy_rule = |sku: Option<&str>, base: Option<&str>| AutoBuyRuleRequest {
        label: "Legacy rule".into(),
        enabled: true,
        sku: sku.map(str::to_string),
        base_id: base.map(str::to_string),
        max_unit_price_cents: 100,
        budget_cents: 10_000,
        total_qty: 1,
        max_qty_per_fill: 1,
        ..AutoBuyRuleRequest::default()
    };
    let r1 = world
        .create_auto_buy_rule(&alice, &buy_rule(Some(STICKER), None))
        .expect("rule1");
    let r2 = world
        .create_auto_buy_rule(&alice, &buy_rule(Some(STICKER), None))
        .expect("rule2");
    {
        let rules = world.auto_buy.profiles.get_mut(&alice).expect("rules map");
        rules.get_mut(&r1.rule.id).expect("r1").sku = Some(KEY.into());
        let rule2 = rules.get_mut(&r2.rule.id).expect("r2");
        rule2.sku = None;
        rule2.base_id = Some(KEY_BASE.into());
    }

    // Legacy promos, overhang, and campaigns.
    world.vault.promos.push(legacy_promo(KEY, T0));
    let mut keep_promo = legacy_promo(STICKER, T0);
    keep_promo.id = "promo_keep_sticker".into();
    world.vault.promos.push(keep_promo);
    world.vault.promo_campaigns.push(PromoCampaign {
        id: "camp_legacy_mixed".into(),
        featured_skus: vec![KEY.into(), STICKER.into()],
        ..PromoCampaign::default()
    });
    world.vault.promo_campaigns.push(PromoCampaign {
        id: "camp_legacy_drop".into(),
        featured_skus: vec![KEY.into()],
        ..PromoCampaign::default()
    });

    // Pending Exchange offer with a non-tradable give stack.
    let offer = world
        .create_exchange_offer(
            &alice,
            &ExchangeOfferRequest {
                partner_id: format!("{}{}", engine::venues::PROFILE_PREFIX, bob),
                give_stacks: vec![StackLine {
                    sku: STICKER.into(),
                    qty: 1,
                }],
                partner_topup_cents: 1_000,
                ..ExchangeOfferRequest::default()
            },
            T0,
        )
        .expect("exchange offer");
    assert_eq!(
        world.exchange.offers[&offer.id].status,
        OfferStatus::Pending
    );
    world
        .exchange
        .offers
        .get_mut(&offer.id)
        .expect("offer")
        .profile_gives_stacks[0]
        .sku = KEY.into();

    // Quiet indication + open Quiet deal with escrowed cash.
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let (catalog, _content) = common::load_catalog_and_content(&common::curated_data_dir());
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("quiet counterparty")
        .clone();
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
            created_at_ms: T0,
            expires_at_ms: T0 + DAY,
        },
    );
    let incoming = world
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
            T0,
        )
        .expect("quiet deal");
    let quiet_cash = 500i64;
    world
        .lock_profile_vault_escrow(
            &alice,
            quiet_cash,
            engine::ledger::LedgerKind::QuietSettlement,
            Some(incoming.id.clone()),
            "legacy quiet escrow",
            T0,
        )
        .expect("lock quiet escrow");
    {
        let stored = world.quiet.deals.get_mut(&incoming.id).expect("deal");
        stored.escrow = Some(QuietDealEscrow {
            instance_ids: Vec::new(),
            stack_lots: Vec::new(),
            locked_cash_cents: quiet_cash,
        });
        stored.give_stacks[0].sku = KEY.into();
    }

    // Open Wanted ad targeting a non-tradable (escrowed Vault Balance).
    let wanted = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(STICKER.into()),
                    ..WantedCriteria::default()
                },
                quantity: 2,
                price_per_unit_cents: 100,
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Legacy wanted".into(),
            },
            T0,
        )
        .expect("wanted ad");
    world
        .wanted
        .ads
        .get_mut(&wanted.id)
        .expect("ad")
        .criteria
        .sku = Some(KEY.into());
    assert!(
        matches!(
            world.wanted_ad(Some(&alice), &wanted.id),
            Err(WorldError::WantedAdNotFound)
        ),
        "open legacy non-tradable Wanted ad is hidden"
    );

    // Live bundle lot escrowing one unit whose recorded SKU becomes a key.
    let bundle = world
        .create_bundle_lot(
            &alice,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: STICKER.into(),
                    qty: 1,
                }],
                price_cents: 10_000,
                duration_days: 7,
                title: "Legacy bundle".into(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle lot");
    world.lots.lots.get_mut(&bundle.id).expect("lot").items[0].sku = KEY.into();

    let revision_before = world.revision;
    let (market_before, market_escrow_before, vault_before, vault_escrow_before) = {
        let profile = world.profile(&alice).expect("profile");
        (
            profile.balances.market_cents,
            profile.escrow.market_cents,
            profile.balances.vault_cents,
            profile.escrow.vault_cents,
        )
    };
    assert!(market_escrow_before > 0, "legacy cash escrow seeded");
    assert!(vault_escrow_before >= quiet_cash + 200);

    let stats = world.sanitize_non_tradable_state();
    assert_eq!(
        world.revision, revision_before,
        "cleanup is revision-neutral"
    );
    assert_eq!(stats.cancelled_icebergs, 1);
    assert_eq!(stats.cancelled_ladders, 1);
    assert_eq!(stats.cancelled_orders, 2);
    assert_eq!(stats.removed_auto_buy_rules, 2);
    assert!(stats.removed_promos >= 1);
    assert_eq!(stats.pruned_campaign_skus, 2);
    assert_eq!(stats.dropped_campaigns, 1);
    assert_eq!(stats.cancelled_exchange_offers, 1);
    assert_eq!(stats.removed_quiet_indications, 1);
    assert_eq!(stats.cancelled_quiet_deals, 1);
    assert_eq!(stats.cancelled_wanted_ads, 1);
    assert_eq!(stats.cancelled_lots, 1);
    assert_eq!(stats.failed_market_cancels, 0);

    // Escrow refunds and item returns.
    let profile = world.profile(&alice).expect("profile");
    assert_eq!(profile.escrow.market_cents, 0);
    assert_eq!(profile.escrow.vault_cents, 0);
    assert_eq!(
        profile.balances.market_cents,
        market_before + market_escrow_before
    );
    assert_eq!(
        profile.balances.vault_cents,
        vault_before + vault_escrow_before
    );
    let key_units: u64 = world
        .owned_stacks(&alice)
        .into_iter()
        .filter(|stack| stack.sku == KEY)
        .map(|stack| stack.qty)
        .sum();
    assert_eq!(key_units, 2 + 4 + 1, "returned sell/iceberg/lot units");

    // State cleaned and history preserved.
    assert_eq!(
        world.market.orders[&buy_id].status,
        engine::market::OrderStatus::Cancelled
    );
    assert_eq!(
        world.market.orders[&sell_id].status,
        engine::market::OrderStatus::Cancelled
    );
    assert_eq!(
        world.market.icebergs[&iceberg_id].status,
        engine::market::IcebergStatus::Cancelled
    );
    assert!(world.market.ladders[&ladder_id].cancelled);
    assert_eq!(world.auto_buy_rules(&alice).expect("rules").len(), 0);
    assert!(!world.vault.promos.iter().any(|promo| promo.sku == KEY));
    assert!(
        world
            .vault
            .promos
            .iter()
            .any(|promo| promo.id == "promo_keep_sticker")
    );
    let mixed = world
        .vault
        .promo_campaigns
        .iter()
        .find(|campaign| campaign.id == "camp_legacy_mixed")
        .expect("mixed campaign kept");
    assert_eq!(mixed.featured_skus, vec![STICKER.to_string()]);
    assert!(
        !world
            .vault
            .promo_campaigns
            .iter()
            .any(|campaign| campaign.id == "camp_legacy_drop")
    );
    assert_eq!(
        world.exchange.offers[&offer.id].status,
        OfferStatus::Cancelled
    );
    assert!(!world.quiet.indications.contains_key("qind_legacy_key"));
    let deal = &world.quiet.deals[&incoming.id];
    assert_eq!(deal.status, QuietDealStatus::Cancelled);
    assert!(deal.escrow.is_none());
    assert_eq!(world.wanted.ads[&wanted.id].status, WantedStatus::Cancelled);
    assert_eq!(world.wanted.ads[&wanted.id].escrow_remaining_cents, 0);
    assert_eq!(world.lots.lots[&bundle.id].status, LotStatus::Cancelled);

    // Open legacy Wanted ads hide; terminal cancelled history stays visible.
    let visible_wanted = world
        .wanted_ad(Some(&alice), &wanted.id)
        .expect("terminal Wanted history visible");
    assert_eq!(visible_wanted.ad.status, WantedStatus::Cancelled);
    assert!(world.profile(&alice).is_some());
    assert!(
        world
            .inventory
            .stacks
            .values()
            .any(|stack| stack.owner_id == alice && stack.sku == KEY)
    );

    // Idempotent second pass mutates nothing.
    let snapshot_once = world.to_snapshot_value().expect("snapshot");
    let second = world.sanitize_non_tradable_state();
    assert_eq!(second, engine::world::NonTradableCleanup::default());
    assert_eq!(
        world.to_snapshot_value().expect("snapshot"),
        snapshot_once,
        "second cleanup pass is a no-op"
    );
    world
        .validate_against_catalog(&catalog)
        .expect("cleaned world validates");
}

#[test]
fn cleanup_noop_preserves_empty_campaign_and_auto_buy_cursor() {
    let (mut world, _alice) = setup("Clean");
    world.auto_buy.last_tick_index = Some(77);
    world.vault.promo_campaigns.push(PromoCampaign {
        id: "camp_empty_existing".into(),
        featured_skus: Vec::new(),
        ..PromoCampaign::default()
    });
    let before = world.to_snapshot_value().expect("snapshot before");
    let stats = world.sanitize_non_tradable_state();
    assert_eq!(stats, engine::world::NonTradableCleanup::default());
    assert_eq!(
        world.to_snapshot_value().expect("snapshot after"),
        before,
        "clean world with pre-existing empty campaign/cursor is byte-identical"
    );
    assert_eq!(world.auto_buy.last_tick_index, Some(77));
    assert!(
        world
            .vault
            .promo_campaigns
            .iter()
            .any(|campaign| campaign.id == "camp_empty_existing")
    );
}

#[test]
fn cleanup_returns_unique_order_escrow_quiet_stack_and_auction_bid() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    fund_profile(&mut world, &alice, 50_000_000, 50_000_000);
    fund_profile(&mut world, &bob, 50_000_000, 50_000_000);
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    world
        .mint_stack(&alice, STICKER, 5, 500, "test", None, None)
        .expect("sticker stack");
    let unique_id = world
        .mint_instance(
            &alice, UNIQUE, 100_000, None, None, 1_000, "test", None, None,
        )
        .expect("unique instance");

    // Unique-instance sell order escrow moved onto a non-tradable order SKU.
    let sell = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".into(),
                side: "sell".into(),
                sku: UNIQUE.into(),
                price_cents: Some(10_000_000),
                qty: 1,
                instance_ids: Some(vec![unique_id.clone()]),
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("unique sell order");
    let sell_id = sell.order.id.clone();
    assert_eq!(
        world.inventory.instances[&unique_id]
            .escrow_order_id
            .as_deref(),
        Some(sell_id.as_str())
    );
    world.market.orders.get_mut(&sell_id).expect("order").sku = KEY.into();
    world.market.rebuild_book_index();

    // Profile-initiated Quiet deal escrowing a stack, with give side moved to
    // a non-tradable SKU so cleanup must release the real escrow.
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("quiet counterparty")
        .clone();
    let give_fvm = world.venue_unit_fvm_cents(STICKER, None).max(1);
    let quiet_deal = world
        .create_quiet_deal(
            &alice,
            &QuietDealRequest {
                counterparty_id: Some(cp.id.clone()),
                give_stacks: vec![StackLine {
                    sku: STICKER.into(),
                    qty: 1,
                }],
                give_pct_bps: Some(10_000),
                counterparty_topup_cents: give_fvm,
                ..QuietDealRequest::default()
            },
            T0,
        )
        .expect("quiet deal");
    assert!(quiet_deal.status.is_open(), "{:?}", quiet_deal.status);
    assert!(
        quiet_deal
            .escrow
            .as_ref()
            .is_some_and(|escrow| !escrow.stack_lots.is_empty()),
        "quiet stack escrow expected"
    );
    world
        .quiet
        .deals
        .get_mut(&quiet_deal.id)
        .expect("deal")
        .give_stacks[0]
        .sku = KEY.into();

    // Live auction with a standing highest bid that must be refunded.
    let duration_ms = world
        .rules
        .lot_house
        .auction_durations_ms
        .first()
        .copied()
        .and_then(|value| i64::try_from(value).ok())
        .unwrap_or(21_600_000);
    let auction = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Legacy key auction".into(),
                stacks: vec![StackLine {
                    sku: STICKER.into(),
                    qty: 1,
                }],
                start_price_cents: 100,
                duration_ms,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("auction");
    let bob_vault_before = world.profile(&bob).expect("bob").balances.vault_cents;
    let bid = world
        .place_lot_bid(&bob, &auction.id, 100, T0)
        .expect("bid");
    assert_eq!(bid.highest_bid_cents, Some(100));
    assert!(
        world.profile(&bob).expect("bob").escrow.vault_cents > 0,
        "bid escrow expected"
    );
    world
        .lots
        .lots
        .get_mut(&auction.id)
        .expect("auction lot")
        .items[0]
        .sku = KEY.into();

    let stats = world.sanitize_non_tradable_state();
    assert_eq!(stats.cancelled_orders, 1);
    assert_eq!(stats.cancelled_quiet_deals, 1);
    assert_eq!(stats.cancelled_lots, 1);
    assert_eq!(stats.failed_market_cancels, 0);

    // Unique instance escrow released and still owned.
    assert_eq!(
        world.market.orders[&sell_id].status,
        engine::market::OrderStatus::Cancelled
    );
    let instance = &world.inventory.instances[&unique_id];
    assert_eq!(instance.owner_id, alice);
    assert!(instance.escrow_order_id.is_none());

    // Quiet escrow returned stack lots; terminal deal history remains.
    let deal = &world.quiet.deals[&quiet_deal.id];
    assert_eq!(deal.status, QuietDealStatus::Cancelled);
    assert!(deal.escrow.is_none());

    // Auction bid refunded and items returned to owner.
    let lot = &world.lots.lots[&auction.id];
    assert_eq!(lot.status, LotStatus::Cancelled);
    assert_eq!(lot.highest_bid_cents, None);
    assert_eq!(
        lot.bids.first().map(|bid| bid.status),
        Some(LotBidStatus::Refunded)
    );
    let bob_after = world.profile(&bob).expect("bob");
    assert_eq!(bob_after.balances.vault_cents, bob_vault_before);
    assert_eq!(bob_after.escrow.vault_cents, 0);
    let alice_sticker_units: u64 = world
        .owned_stacks(&alice)
        .into_iter()
        .filter(|stack| stack.sku == STICKER)
        .map(|stack| stack.qty)
        .sum();
    let alice_key_units: u64 = world
        .owned_stacks(&alice)
        .into_iter()
        .filter(|stack| stack.sku == KEY)
        .map(|stack| stack.qty)
        .sum();
    assert_eq!(alice_sticker_units, 4, "quiet escrow returned one sticker");
    assert_eq!(alice_key_units, 1, "auction returned recorded key item");
}

#[test]
fn inventory_flags_mark_hidden_collectible_non_tradable() {
    let mut world = hidden_collectible_world();
    let alice = world
        .create_profile("Alice", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    world
        .mint_stack(&alice, HIDDEN_SKU, 2, 100, "test", None, None)
        .expect("hidden stack");
    world
        .mint_stack(&alice, STICKER, 1, 10, "test", None, None)
        .expect("sticker stack");
    let snapshot = world.inventory_snapshot(&alice);
    let hidden = snapshot
        .stacks
        .iter()
        .find(|stack| stack.sku == HIDDEN_SKU)
        .expect("hidden stack view");
    assert!(!hidden.tradable);
    let sticker = snapshot
        .stacks
        .iter()
        .find(|stack| stack.sku == STICKER)
        .expect("sticker view");
    assert!(sticker.tradable);
}

#[test]
fn hydration_preserves_persisted_category_states_on_clean_world() {
    let (world, _alice) = setup("Clean");
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(snapshot).expect("decoded snapshot");
    let persisted_states = decoded.vault.category_states.clone();
    assert!(
        !persisted_states.is_empty(),
        "clean world seeds category states"
    );
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("snapshot hydrates");
    assert_eq!(
        decoded.vault.category_states, persisted_states,
        "snapshot hydration must preserve persisted category states"
    );
}

#[test]
fn hydration_cleans_legacy_non_tradable_state_roundtrip_and_validation() {
    let (mut world, alice) = setup("Alice");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    world
        .mint_stack(&alice, STICKER, 10, 100, "test", None, None)
        .expect("stack");
    let buy = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".into(),
                side: "buy".into(),
                sku: STICKER.into(),
                price_cents: Some(1),
                qty: 2,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("buy order");
    let order_id = buy.order.id.clone();
    world.vault.promos.push(legacy_promo(KEY, T0));
    let mut snapshot = world.to_snapshot_value().expect("snapshot");
    snapshot["market"]["orders"][&order_id]["sku"] = serde_json::json!(KEY);
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut decoded = World::from_snapshot_value(snapshot).expect("decode legacy snapshot");
    let revision_before = decoded.revision;
    let balance_before = decoded
        .profile(&alice)
        .expect("profile")
        .balances
        .market_cents;
    let escrow_before = decoded
        .profile(&alice)
        .expect("profile")
        .escrow
        .market_cents;
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate legacy snapshot");
    assert_eq!(decoded.revision, revision_before);
    assert_eq!(
        decoded.market.orders[&order_id].status,
        engine::market::OrderStatus::Cancelled
    );
    assert!(!decoded.vault.promos.iter().any(|promo| promo.sku == KEY));
    let profile = decoded.profile(&alice).expect("profile");
    assert_eq!(profile.escrow.market_cents, 0);
    assert_eq!(
        profile.balances.market_cents,
        balance_before + escrow_before
    );
    decoded
        .validate_against_catalog(&catalog)
        .expect("hydrated world validates");
    let once = decoded.to_snapshot_value().expect("snapshot");
    let roundtripped = World::from_snapshot_value(once.clone()).expect("roundtrip decode");
    roundtripped
        .validate_invariants()
        .expect("roundtrip validates");
    let mut hydrated_again = decoded.clone();
    hydrated_again
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("second hydration idempotent");
    assert_eq!(hydrated_again, decoded);
}

#[test]
fn promo_credit_collateral_valuation_uses_guarded_market_value() {
    let (mut world, alice) = setup("Alice");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    let promo_instance = mint_promo_instance(&mut world, &alice, HIGH_UNIQUE, 1_000);
    world
        .mint_stack(&alice, HIGH_STACK, 1, 10_000, "test", None, None)
        .expect("normal stack");
    mint_promo_stack(&mut world, &alice, HIGH_STACK, 2, 200);
    let stack_unit = engine::vault::stack_unit_value_cents(&world, HIGH_STACK).max(1);
    let instance_guard = world.promo_purchase_guard_cap(1_000);
    let promo_stack_guard = world.promo_purchase_guard_cap(200);
    let request = CreditCollateralRequest {
        instance_ids: vec![promo_instance],
        stacks: vec![StackLine {
            sku: HIGH_STACK.into(),
            qty: 3,
        }],
    };
    let result = world
        .add_credit_collateral(&alice, &request, T0)
        .expect("add promos as collateral");
    let max_expected = instance_guard
        .saturating_add(stack_unit)
        .saturating_add(promo_stack_guard);
    assert!(
        result.collateral_market_value_cents <= max_expected,
        "promo collateral market {} must be guarded <= {max_expected}",
        result.collateral_market_value_cents
    );
    assert!(
        result.collateral_market_value_cents >= stack_unit,
        "normal stack unit keeps normal market value"
    );
    assert!(result.collateral_value_cents <= result.collateral_market_value_cents);
    let (coll, market) = world.credit_account_collateral_values(&alice);
    assert_eq!(coll, result.collateral_value_cents);
    assert_eq!(market, result.collateral_market_value_cents);
    let credit_limit = world.credit_summary(&alice).credit_limit_cents;
    let preview = world
        .preview_credit_borrow(
            &alice,
            &CreditBorrowRequest {
                principal_cents: credit_limit.saturating_add(1),
                ..CreditBorrowRequest::default()
            },
        )
        .expect("preview returns structured reason");
    assert!(!preview.executable);
    assert!(
        preview
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("LTV")),
        "borrow above guarded collateral LTV must be rejected: {:?}",
        preview.reason
    );
}

#[test]
fn legacy_lots_without_promo_metadata_stay_guarded_for_automated_buyers() {
    let (mut world, alice) = setup("Alice");
    let bot = "bot_legacy_lot_buyer".to_string();
    engine::economy::ensure_funded_venue_seed_account(&mut world, &bot, T0)
        .expect("explicit lot bot funding");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    // Instance legacy lot: inventory instance still carries promo flag/basis.
    let promo_instance = mint_promo_instance(&mut world, &alice, HIGH_UNIQUE, 1_000);
    let guard = world.promo_purchase_guard_cap(1_000);
    let duration_ms = world
        .rules
        .lot_house
        .auction_durations_ms
        .first()
        .copied()
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or(21_600_000);
    let auction = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Legacy promo auction".into(),
                instances: vec![promo_instance],
                start_price_cents: guard + 100,
                duration_ms,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("auction");
    {
        let stored = world.lots.lots.get_mut(&auction.id).expect("lot");
        stored.items[0].promo_purchase = false;
        stored.items[0].cost_basis_cents = 0;
    }
    let err = world
        .place_lot_bid(&bot, &auction.id, guard + 100, T0)
        .expect_err("legacy promo instance lot bid above guard rejected");
    assert!(matches!(err, WorldError::InvalidPrice(_)), "{err:?}");

    // Legacy stack bundle without metadata: conservative FVM component fallback.
    mint_promo_stack(&mut world, &alice, HIGH_STACK, 1, 200);
    let stack_fvm = world.venue_unit_fvm_cents(HIGH_STACK, None).max(1);
    let fallback_guard = world.promo_purchase_guard_cap(stack_fvm);
    let bundle = world
        .create_bundle_lot(
            &alice,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: HIGH_STACK.into(),
                    qty: 1,
                }],
                price_cents: fallback_guard + 1,
                duration_days: 7,
                title: "Legacy promo bundle".into(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle");
    {
        let stored = world.lots.lots.get_mut(&bundle.id).expect("lot");
        stored.items[0].promo_purchase = false;
        stored.items[0].cost_basis_cents = 0;
    }
    let err = world
        .buy_lot_now(&bot, &bundle.id, T0)
        .expect_err("legacy promo stack bundle buy-now above fallback guard rejected");
    assert!(matches!(err, WorldError::InvalidPrice(_)), "{err:?}");

    // Legacy lot containing a now-non-tradable item is rejected at settlement.
    let _ = mint_promo_stack(&mut world, &alice, HIGH_STACK, 1, 200);
    let key_bundle = world
        .create_bundle_lot(
            &alice,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: HIGH_STACK.into(),
                    qty: 1,
                }],
                price_cents: 100,
                duration_days: 7,
                title: "Legacy key bundle".into(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle");
    {
        let stored = world.lots.lots.get_mut(&key_bundle.id).expect("lot");
        stored.items[0].sku = KEY.to_string();
    }
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    fund_profile(&mut world, &bob, 10_000_000, 1_000_000);
    let err = world
        .buy_lot_now(&bob, &key_bundle.id, T0)
        .expect_err("legacy non-tradable lot rejected");
    assert!(matches!(err, WorldError::ItemNotTradable { .. }), "{err:?}");
}

#[test]
fn legacy_non_tradable_promos_do_not_consume_live_promo_capacity() {
    let (mut world, _alice) = setup("Alice");
    let before_live = world.vault_live_promo_count(T0 + 1);
    let before_active = world.vault_active_promo_count(T0 + 1);
    world.vault.promos.push(legacy_promo(KEY, T0));
    assert_eq!(world.vault_live_promo_count(T0 + 1), before_live);
    assert_eq!(world.vault_active_promo_count(T0 + 1), before_active);
}

#[test]
fn exchange_promo_stack_settlement_respects_guard() {
    let (mut world, alice) = setup("Alice");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    world.bots.initialized = true;
    world.bots.bots.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    mint_promo_stack(&mut world, &alice, HIGH_STACK, 1, 200);
    let guard = world.promo_purchase_guard_cap(200);
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let request = ExchangeOfferRequest {
        partner_id: "trade_desk".into(),
        give_stacks: vec![StackLine {
            sku: HIGH_STACK.into(),
            qty: 1,
        }],
        partner_topup_cents: 10,
        ..ExchangeOfferRequest::default()
    };
    let preview = world
        .preview_exchange_offer(&alice, &request)
        .expect("preview");
    assert_eq!(preview.partner, partner);
    assert_eq!(preview.decision, engine::exchange::PartnerDecision::Accept);
    assert!(preview.profile_gives_value_cents <= guard);
    let offer = world
        .create_exchange_offer(&alice, &request, T0)
        .expect("accepted exchange offer");
    assert_eq!(offer.status, engine::exchange::OfferStatus::Accepted);
    let settlement = offer.settlement.clone().expect("settlement");
    assert!(settlement.given_value_cents <= guard);
    let promo_print = world
        .tape
        .entries
        .iter()
        .find(|entry| entry.venue == domain::enums::Venue::Exchange && entry.sku == HIGH_STACK)
        .expect("exchange tape print");
    assert!(
        promo_print.gross_cents <= guard,
        "exchange settlement print {} must be <= guard {guard}",
        promo_print.gross_cents
    );
}

#[test]
fn credit_liquidation_of_promo_collateral_never_exceeds_cost_basis_guard() {
    let (mut world, alice) = setup("Alice");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    world.rules.credit.liquidation_ltv_bps = 1;
    let promo_instance = mint_promo_instance(&mut world, &alice, HIGH_UNIQUE, 1_000);
    let guard = world.promo_purchase_guard_cap(1_000);
    world
        .add_credit_collateral(
            &alice,
            &CreditCollateralRequest {
                instance_ids: vec![promo_instance],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("collateral");
    let summary = world.credit_summary(&alice);
    let principal = summary.credit_limit_cents.max(1);
    world
        .borrow_credit(
            &alice,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..CreditBorrowRequest::default()
            },
            T0,
        )
        .expect("borrow");
    let tape_before = world.tape.entries.len();
    world.on_credit_tick(T0 + 300_000);
    assert!(world.credit_summary(&alice).loan.is_none());
    assert!(world.credit.total_liquidations >= 1);
    let prints: Vec<_> = world
        .tape
        .entries
        .iter()
        .skip(tape_before)
        .filter(|entry| entry.venue == domain::enums::Venue::Liquidation)
        .collect();
    assert!(!prints.is_empty(), "liquidation print expected");
    for entry in prints {
        assert!(
            entry.unit_price_cents <= guard,
            "liquidation price {} must be <= promo guard {guard}",
            entry.unit_price_cents
        );
    }
}
