//! B1 tradability, Vault promo exclusion and A-1 promo-purchase guards.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::{ContactId, Difficulty};
use engine::WorldError;
use engine::auto_buy::AutoBuyRuleRequest;
use engine::credit::CreditCollateralRequest;
use engine::exchange::{ExchangeOfferRequest, OtcQuoteRequest, partner_inventory, resolve_partner};
use engine::exchange::{PartnerItemSide, partner_line_value_cents};
use engine::lots::{CreateAuctionRequest, CreateBundleRequest};
use engine::market::requests::{LadderRequest, OrderRequest};
use engine::quiet::{
    QuietDealRequest, QuietIndication, QuietIndicationRequest, QuietIndicationSide,
};
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR,
    Promo,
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
    let profile = world.profile_mut(profile).expect("profile");
    profile.balances.vault_cents = vault;
    profile.balances.market_cents = market;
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
    assert_eq!(err.to_string(), format!("item `{KEY}` is not tradable"));
    assert!(matches!(
        world.ensure_sku_tradable("missing-sku"),
        Err(WorldError::InvalidSku(_))
    ));
    assert!(world.is_sku_tradable(STICKER));
    assert!(world.is_sku_retail_sellable(STICKER));
    assert!(world.is_sku_promo_eligible(STICKER));
    // Pins and other collectible kinds remain tradable.
    let pin = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| {
            world
                .catalog
                .base(&meta.base_id)
                .is_some_and(|base| base.kind.as_deref() == Some("pin"))
        })
        .map(|(sku, _)| sku.clone())
        .expect("pin sku");
    assert!(world.is_sku_tradable(&pin));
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
        }],
    };
    assert!(matches!(
        world.preview_buyback(&alice, &buyback),
        Err(WorldError::ItemNotTradable { .. })
    ));
    let key_instance = world
        .mint_instance(&alice, KEY, 100_000, None, None, 100, "test", None, None)
        .expect("instance");
    let buyback_instance = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(key_instance),
            sku: None,
            qty: Some(1),
        }],
    };
    assert!(matches!(
        world.preview_buyback(&alice, &buyback_instance),
        Err(WorldError::ItemNotTradable { .. })
    ));

    // Hidden collectible kinds are not retail-sellable, not in Vault stock,
    // and rejected by checkout/promo creation.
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
    world.ensure_venue_account("bot:test_buyer");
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
    let (mut world, alice) = setup("Alice");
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
            KEY,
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
        .mint_instance(&alice, KEY, 100_000, None, None, 100, "test", None, None)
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
        .mint_instance(&bob, KEY, 100_000, None, None, 100, "test", None, None)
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
            KEY,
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
    world.ensure_venue_account("bot_wanted_test");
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
    world.ensure_venue_account(&bot);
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
fn five_collectible_kinds_cannot_be_acquired_by_armory_quests_or_seeds() {
    let mut hidden = hidden_collectible_world();
    let alice = hidden
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    // Armory rotation offers over many rotations never list the five kinds,
    // while keys remain allowed as Armory rewards.
    let mut saw_key_offer = false;
    for rotation in 0..64u32 {
        let offers = engine::progression::armory::armory_offers(&hidden, rotation);
        assert!(offers.len() >= 1);
        for offer in offers {
            assert_ne!(offer.sku, HIDDEN_SKU);
            assert!(
                hidden.is_sku_retail_sellable(&offer.sku),
                "armory offer {} must not be a hidden collectible kind",
                offer.sku
            );
            if offer.category == "keys" {
                saw_key_offer = true;
            }
        }
    }
    assert!(saw_key_offer, "keys may still appear in Armory rewards");
    // Non-Armory reward pools never grant keys or the five collectible kinds.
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
    for salt in 0..32u64 {
        let grant = engine::progression::quests::rewards::mint_loot(
            &mut hidden,
            &alice,
            &collectible_loot,
            "collectible_pool",
            salt,
            "quest_reward",
            T0,
        )
        .expect("eligible collectible loot");
        assert_ne!(grant.sku, HIDDEN_SKU);
        assert!(hidden.is_sku_tradable(&grant.sku));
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

    // Fresh hidden-world seeds (Vault, venues, bots, booms) never mint the
    // hidden collectible kind.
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
