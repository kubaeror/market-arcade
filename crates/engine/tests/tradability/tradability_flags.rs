//! Tradability classification, Vault retail/promo exclusion, category caps,
//! market auto-buy/seed filtering, fresh-world seeding and inventory flags.

use domain::enums::{ContactId, Difficulty};
use engine::WorldError;
use engine::auto_buy::AutoBuyRuleRequest;
use engine::exchange::{partner_inventory, resolve_partner};
use engine::market::requests::{LadderRequest, OrderRequest};
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR,
};

use super::support::*;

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
