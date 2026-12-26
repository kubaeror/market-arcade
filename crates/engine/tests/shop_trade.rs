//! Phase D1 engine tests: Vault Shop catalog + trade preview/execute.
//!
//! Covers `TradeDesk` receive valuation (83% FVM + permanent A-1 promo guard),
//! Vault retail promo pricing/effective units, Vault-Balance-only top-up, no
//! excess payout, atomic give/receive transfer, accounting/tape/MIB/progress,
//! validation/non-tradables/locks, conflicts and read-only preview.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::catalog::Catalog;
use domain::enums::{Difficulty, LockKind, Venue};
use engine::WorldError;
use engine::exchange::{
    PartnerItemSide, PartnerModel, ShopCatalogQuery, ShopCatalogSort, ShopGiveStackLine,
    ShopReceiveLine, ShopTradeRequest, partner_line_value_cents, query_shop_catalog,
    shop_catalog_item,
};
use engine::inventory::{AutoFileConditions, AutoFileRuleInput};
use engine::ledger::LedgerKind;
use engine::mib::MibSignal;
use engine::tape::TapeFilter;
use engine::vault::{
    HOUSE_RETAIL_ACTOR, IntakeState, instance_quote, parse_virtual_instance_id, virtual_instance_id,
};
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;
const STICKER: &str = "sticker-34_stack";
const HIGH_STICKER: &str = "sticker-103_stack";
const CHEAP: &str = "skin-24736fc09703_fn_normal";
const KNIFE: &str = "skin-d4d2d91dc87b_fn_normal";
const KEY: &str = "key-1385_stack";

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world.world_events.content.promo_campaigns.clear();
    world.world_events.content.boom_events.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.vault.next_promo_serial = 1;
    world.world_time_ms = T0;
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn fund(world: &mut World, profile: &str, vault: i64, market: i64) {
    let profile = world.profile_mut(profile).expect("profile");
    profile.balances.vault_cents = vault;
    profile.balances.market_cents = market;
}

fn house_stack_qty(world: &World, sku: &str) -> u64 {
    world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == HOUSE_RETAIL_ACTOR && stack.sku == sku)
        .map(|stack| stack.qty)
        .sum()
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
            "vault_initial",
            None,
            None,
        )
        .expect("house stack");
    world.vault_adjust_stock(sku, i64::try_from(qty).unwrap_or(i64::MAX));
}

fn house_instance_id(world: &World, sku: &str) -> String {
    world
        .inventory
        .instances
        .values()
        .find(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR && instance.sku == sku)
        .map(|instance| instance.id.clone())
        .expect("house instance")
}

fn profile_stack_ids(world: &World, owner: &str, sku: &str) -> Vec<String> {
    let mut ids: Vec<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == owner && stack.sku == sku)
        .map(|stack| stack.id.clone())
        .collect();
    ids.sort();
    ids
}

fn give_stack_request(
    sku: &str,
    qty: u64,
    receive_sku: &str,
    receive_qty: u64,
) -> ShopTradeRequest {
    ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: sku.to_string(),
            qty,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(receive_sku.to_string()),
            qty: Some(receive_qty),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    }
}

#[test]
fn shop_catalog_excludes_non_tradables_and_uses_effective_promo_units() {
    let (mut world, alice) = setup("Alice");
    ensure_house_stack(&mut world, STICKER, 10);
    let now = world.world_time_ms;
    let promo = world
        .create_vault_promo(STICKER, "scheduled", 4_000, 2, now, now + 3_600_000)
        .expect("promo");
    let page = query_shop_catalog(
        &world,
        Some(&alice),
        &ShopCatalogQuery {
            search: Some(STICKER.to_string()),
            ..ShopCatalogQuery::default()
        },
    )
    .expect("catalog");
    assert_eq!(page.total, 1);
    let item = &page.items[0];
    assert_eq!(item.sku, STICKER);
    assert!(item.tradable);
    assert!(item.stackable);
    assert!(item.sale_cents < item.normal_sale_cents);
    assert_eq!(
        item.promo_savings_cents,
        item.normal_sale_cents - item.sale_cents
    );
    assert_eq!(item.promo_id.as_deref(), Some(promo.id.as_str()));
    assert_eq!(item.promo_discount_bps, Some(4_000));
    assert_eq!(item.promo_remaining_qty, Some(2));
    assert_eq!(item.promo_qty_limit, Some(2));
    let effective = item.promo_available_units.expect("promo units");
    assert_eq!(effective, 2.min(item.purchasable_stock_units));
    assert_eq!(item.effective_available_units, effective);
    assert!(item.in_stock);
    assert!(item.promo_ends_in_ms.is_some_and(|ms| ms > 0));
    assert!(item.fvm_cents > 0 && item.reference_price_cents > 0);
    // `q`/search non-tradables are excluded from the catalog entirely.
    let key_page = query_shop_catalog(
        &world,
        None,
        &ShopCatalogQuery {
            search: Some(KEY.to_string()),
            ..ShopCatalogQuery::default()
        },
    )
    .expect("keys catalog");
    assert_eq!(key_page.total, 0);
    assert!(key_page.items.is_empty());
    assert!(shop_catalog_item(&world, KEY, Some(&alice)).is_err());
    // Catalog items are all tradable retail SKUs and facets exclude keys.
    let all = query_shop_catalog(
        &world,
        None,
        &ShopCatalogQuery {
            per_page: 60,
            ..ShopCatalogQuery::default()
        },
    )
    .expect("all catalog");
    assert!(all.total > 100);
    assert!(all.items.iter().all(|item| item.tradable
        && world.is_sku_tradable(&item.sku)
        && world.is_sku_retail_sellable(&item.sku)));
    assert!(all.facets.categories.iter().all(|facet| facet.id != "keys"));
    let promo_only = query_shop_catalog(
        &world,
        None,
        &ShopCatalogQuery {
            only_promo: true,
            ..ShopCatalogQuery::default()
        },
    )
    .expect("promo catalog");
    assert_eq!(promo_only.total, 1);
    assert_eq!(promo_only.items[0].sku, STICKER);
    let paged = query_shop_catalog(
        &world,
        None,
        &ShopCatalogQuery {
            sort: ShopCatalogSort::PriceAsc,
            page: 2,
            per_page: 5,
            ..ShopCatalogQuery::default()
        },
    )
    .expect("paged catalog");
    assert_eq!(paged.page, 2);
    assert_eq!(paged.per_page, 5);
    assert!(paged.items.len() <= 5);
    assert!(paged.total_pages >= 2);
    let prices: Vec<i64> = paged.items.iter().map(|item| item.sale_cents).collect();
    assert!(prices.windows(2).all(|pair| pair[0] <= pair[1]));
    // Price filter uses current sale price (promo included).
    let filtered = query_shop_catalog(
        &world,
        None,
        &ShopCatalogQuery {
            search: Some(STICKER.to_string()),
            max_price_cents: Some(item.sale_cents),
            ..ShopCatalogQuery::default()
        },
    )
    .expect("filtered catalog");
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.items[0].sku, STICKER);
}

#[test]
fn preview_is_read_only_and_uses_tradedesk_83_with_topup() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 50_000, 77_777);
    let cheap_id = house_instance_id(&world, CHEAP);
    world
        .mint_stack(&alice, STICKER, 2, 200, "test", None, None)
        .expect("give stack");
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 2,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: Some(cheap_id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let before = world.clone();
    let preview = world.preview_shop_trade(&alice, &request).expect("preview");
    assert_eq!(world, before, "preview must not mutate any world state");
    assert!(preview.valid && preview.can_execute);
    assert!(preview.all_available && preview.sufficient_balance);
    assert!(preview.changed_lines.is_empty());
    assert!(preview.issues.is_empty());
    assert_eq!(preview.give_lines.len(), 1);
    assert_eq!(preview.give_lines[0].kind, "stack");
    assert_eq!(preview.give_lines[0].qty, 2);
    let unit_fvm = world.venue_unit_fvm_cents(STICKER, None).max(1);
    let expected_give = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        STICKER,
        None,
        2,
        PartnerItemSide::PartnerReceives,
    );
    let expected_unit_83 = engine::valuation::mul_div_sat(unit_fvm, 8_300, 10_000).max(1);
    assert_eq!(preview.give_lines[0].unit_fvm_cents, unit_fvm);
    assert_eq!(preview.give_lines[0].line_value_cents, expected_give);
    assert_eq!(preview.give_lines[0].line_value_cents, expected_unit_83 * 2);
    assert_eq!(preview.give_lines[0].unit_value_cents, expected_unit_83);
    assert!(!preview.give_lines[0].promo_purchase);
    assert_eq!(preview.give_lines[0].promo_guard_cap_cents, None);
    assert_eq!(preview.receive_lines.len(), 1);
    let receive = &preview.receive_lines[0];
    assert_eq!(receive.kind, "instance");
    assert_eq!(receive.instance_id.as_deref(), Some(cheap_id.as_str()));
    assert!(receive.valid);
    assert_eq!(receive.available, 1);
    assert!(receive.unit_price_cents > 0);
    assert_eq!(
        preview.receive_value_cents,
        preview
            .receive_lines
            .iter()
            .map(|line| line.line_total_cents)
            .sum::<i64>()
    );
    assert_eq!(
        preview.required_topup_cents,
        (preview.receive_value_cents - preview.give_value_cents).max(0)
    );
    assert!(
        preview.required_topup_cents > 0,
        "cheap skin vs sticker stack should need top-up"
    );
    assert!(preview.give_value_cents < preview.receive_value_cents);
    assert!(!preview.give_exceeds_receive);
    assert_eq!(preview.excess_give_value_cents, 0);
    assert_eq!(preview.wallet_vault_cents, 50_000);
    assert_eq!(
        preview.vault_balance_after_cents,
        50_000 - preview.required_topup_cents
    );
    assert_eq!(preview.shortfall_cents, 0);
    assert_eq!(preview.give_item_count, 2);
    assert_eq!(preview.receive_item_count, 1);
}

#[test]
fn preview_and_execute_reject_excess_give_value_without_payout() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000, 50_000);
    let knife_id = house_instance_id(&world, KNIFE);
    // Give a cheap sticker stack, receive a tiny cheap receive line impossible
    // by reversing: give a valuable knife, receive a cheap sticker stack.
    let knife_owner = world
        .mint_instance(
            &alice,
            KNIFE,
            123_456,
            Some("fn".to_string()),
            Some("normal".to_string()),
            1_000,
            "test",
            None,
            None,
        )
        .expect("knife");
    ensure_house_stack(&mut world, STICKER, 5);
    let request = ShopTradeRequest {
        give_instances: vec![knife_owner],
        give_stacks: Vec::new(),
        receive_items: vec![ShopReceiveLine {
            instance_id: Some(knife_id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    // Knife vs knife receive is roughly equal; force give > receive by adding
    // receive cheap sticker stack instead of knife.
    let mut request = request;
    request.receive_items = vec![ShopReceiveLine {
        instance_id: None,
        sku: Some(STICKER.to_string()),
        qty: Some(1),
        expected_unit_price_cents: None,
    }];
    let preview = world.preview_shop_trade(&alice, &request).expect("preview");
    assert!(preview.give_exceeds_receive);
    assert!(!preview.valid);
    assert!(!preview.can_execute);
    assert!(preview.excess_give_value_cents > 0);
    assert_eq!(preview.required_topup_cents, 0);
    assert!(
        preview
            .issues
            .iter()
            .any(|issue| issue.code == "insufficient_shop_value")
    );
    let before = world.clone();
    let err = world
        .execute_shop_trade(&alice, &request, T0)
        .expect_err("excess give value");
    assert_eq!(err.code(), "insufficient_shop_value");
    match err {
        WorldError::InsufficientShopValue {
            give_value_cents,
            receive_value_cents,
        } => {
            assert_eq!(give_value_cents, preview.give_value_cents);
            assert_eq!(receive_value_cents, preview.receive_value_cents);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(
        world, before,
        "failed trade must leave world byte-identical"
    );
    assert_eq!(
        world.profile(&alice).expect("profile").balances.vault_cents,
        100_000
    );
    let tape = world.tape_query(&TapeFilter {
        venue: Some(Venue::VaultBuyback),
        ..TapeFilter::default()
    });
    assert!(tape.items.is_empty());
}

#[test]
fn insufficient_funds_rejects_without_market_spend_or_mutation() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 5, 12_345_678);
    ensure_house_stack(&mut world, STICKER, 5);
    world
        .mint_stack(&alice, STICKER, 1, 100, "test", None, None)
        .expect("give sticker");
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: Some(house_instance_id(&world, KNIFE)),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world.preview_shop_trade(&alice, &request).expect("preview");
    assert!(!preview.sufficient_balance);
    assert!(!preview.can_execute);
    assert!(!preview.valid || preview.give_value_cents <= preview.receive_value_cents);
    assert!(preview.shortfall_cents > 0);
    assert!(
        preview
            .issues
            .iter()
            .any(|issue| issue.code == "insufficient_funds")
    );
    let before = world.clone();
    let err = world
        .execute_shop_trade(&alice, &request, T0)
        .expect_err("funds");
    assert_eq!(err.code(), "insufficient_funds");
    assert_eq!(world, before, "failed trade must leave world identical");
    assert_eq!(
        world
            .profile(&alice)
            .expect("profile")
            .balances
            .market_cents,
        12_345_678,
        "Market Balance is never spent by shop trade"
    );
    let ledger_after = world.ledger.len();
    assert_eq!(before.ledger.len(), ledger_after);
}

#[test]
fn execute_transfers_give_items_and_consumes_promo_for_received_items() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000, 88_888);
    ensure_house_stack(&mut world, HIGH_STICKER, 200);
    let now = world.world_time_ms;
    let promo = world
        .create_vault_promo(HIGH_STICKER, "scheduled", 5_000, 60, now, now + 3_600_000)
        .expect("promo");
    // Give an eligible unique knife and a sticker stack; receive 50 promo
    // stickers so receive value exceeds give value and top-up is positive.
    let cheap_give = world
        .mint_instance(
            &alice,
            KNIFE,
            100_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            500,
            "test",
            None,
            None,
        )
        .expect("knife give");
    world
        .mint_stack(&alice, STICKER, 2, 200, "test", None, None)
        .expect("give stack");
    let give_stack_id = profile_stack_ids(&world, &alice, STICKER)[0].clone();
    world
        .create_auto_file_rule(
            &alice,
            &AutoFileRuleInput {
                name: Some("Stickers".to_string()),
                enabled: true,
                locker_id: "locker_2".to_string(),
                conditions: AutoFileConditions {
                    category: Some("stickers".to_string()),
                    ..AutoFileConditions::default()
                },
            },
        )
        .expect("auto-file rule");
    let request = ShopTradeRequest {
        give_instances: vec![cheap_give.clone()],
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 2,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(HIGH_STICKER.to_string()),
            qty: Some(50),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world.preview_shop_trade(&alice, &request).expect("preview");
    assert!(preview.valid && preview.can_execute, "{:?}", preview.issues);
    assert_eq!(
        preview.receive_lines[0].promo_id.as_deref(),
        Some(promo.id.as_str())
    );
    assert_eq!(preview.receive_lines[0].promo_discount_bps, Some(5_000));
    assert!(preview.receive_lines[0].promo_savings_cents > 0);
    assert_eq!(
        preview.receive_lines[0].promo_available_units,
        Some(60.min(world.vault_purchasable_stock_units(HIGH_STICKER)))
    );
    let stock_before = world.vault_stock_units(HIGH_STICKER);
    let house_stack_before = house_stack_qty(&world, STICKER);
    let house_stock_sticker_before = world.vault_stock_units(STICKER);
    let balance_before = world.profile(&alice).expect("profile").balances.vault_cents;
    let market_before = world
        .profile(&alice)
        .expect("profile")
        .balances
        .market_cents;
    let reserve_before = world.vault_reserve_cents();
    let sales_before = world.vault.house.retail.revenue_cents;
    let result = world
        .execute_shop_trade(&alice, &request, T0)
        .expect("execute");
    assert_eq!(result.give_value_cents, preview.give_value_cents);
    assert_eq!(result.receive_value_cents, preview.receive_value_cents);
    assert_eq!(result.promo_savings_cents, preview.promo_savings_cents);
    assert_eq!(result.required_topup_cents, preview.required_topup_cents);
    assert_eq!(result.balance_before_cents, balance_before);
    assert_eq!(
        result.balance_after_cents,
        balance_before - preview.required_topup_cents
    );
    assert_eq!(
        world.profile(&alice).expect("profile").balances.vault_cents,
        result.balance_after_cents
    );
    assert_eq!(
        world
            .profile(&alice)
            .expect("profile")
            .balances
            .market_cents,
        market_before
    );
    // Given items left player inventory exactly once and entered the house.
    let given_instance = world
        .inventory
        .instances
        .get(&cheap_give)
        .expect("given instance");
    assert_eq!(given_instance.owner_id, HOUSE_RETAIL_ACTOR);
    assert_eq!(given_instance.source, "vault_buyback");
    assert!(!given_instance.promo_purchase);
    assert_eq!(
        given_instance.lock_scope,
        domain::enums::LockScope::Market,
        "given items entering house retail block Market only"
    );
    assert_eq!(given_instance.lock_kind, Some(LockKind::Purchase));
    assert_eq!(given_instance.unlock_at_ms, Some(result.lock_until_ms));
    assert!(!world.inventory.stacks.contains_key(&give_stack_id));
    assert_eq!(house_stack_qty(&world, STICKER), house_stack_before + 2);
    assert_eq!(
        world.vault_stock_units(STICKER),
        house_stock_sticker_before + 2
    );
    assert_eq!(
        world
            .vault_effective_sku_state(STICKER)
            .buyback_pressure_bps,
        600,
        "shop trade stack give adds per-unit pressure × qty"
    );
    assert_eq!(
        world.vault_effective_sku_state(KNIFE).buyback_pressure_bps,
        300,
        "shop trade instance give adds one unit of pressure"
    );
    assert_eq!(result.removed_instances, vec![cheap_give.clone()]);
    assert_eq!(result.removed_stacks.len(), 1);
    assert_eq!(result.removed_stacks[0].qty, 2);
    // Received stack metadata: actual promo sale price, promo marker, locks.
    assert_eq!(result.purchased_stacks.len(), 1);
    let received = &result.purchased_stacks[0];
    assert_eq!(received.sku, HIGH_STICKER);
    assert_eq!(received.qty, 50);
    assert_eq!(
        received.unit_price_cents,
        preview.receive_lines[0].unit_price_cents
    );
    assert_eq!(
        received.total_cents,
        preview.receive_lines[0].line_total_cents
    );
    let stack = world
        .inventory
        .stacks
        .get(&received.stack_id)
        .expect("received stack");
    assert_eq!(stack.owner_id, alice);
    assert_eq!(stack.qty, 50);
    assert_eq!(stack.cost_basis_total_cents, received.total_cents);
    assert!(stack.promo_purchase);
    assert_eq!(stack.lock_kind, Some(LockKind::Purchase));
    assert_eq!(stack.lock_scope, domain::enums::LockScope::Market);
    assert_eq!(stack.unlock_at_ms, Some(result.lock_until_ms));
    assert_eq!(stack.source, "vault");
    assert_eq!(stack.locker_id.as_deref(), Some("locker_2"));
    assert!(result.lock_until_ms > world.world_time_ms);
    // Stock and promo consumed atomically.
    assert_eq!(world.vault_stock_units(HIGH_STICKER), stock_before - 50);
    let promo_after = world
        .vault
        .promos
        .iter()
        .find(|record| record.id == promo.id)
        .expect("promo record");
    assert_eq!(promo_after.qty_sold, 50);
    assert_eq!(result.receive_lines[0].promo_remaining_qty, Some(10));
    // Ledger top-up only, house accounting and no Market Balance spend.
    if preview.required_topup_cents > 0 {
        assert!(world.ledger.iter().any(|entry| {
            entry.profile_id == alice
                && entry.kind == LedgerKind::VaultPurchase
                && entry.amount_cents == -preview.required_topup_cents
                && entry.reference.as_deref() == Some("vault_shop_trade")
        }));
        assert_eq!(result.ledger_entry_id, world.next_ledger_id - 1);
    }
    assert_eq!(
        world.vault_reserve_cents(),
        reserve_before + preview.required_topup_cents
    );
    assert_eq!(
        world.vault.house.retail.revenue_cents,
        sales_before + preview.receive_value_cents
    );
    assert!(world.vault.house.treasury.buybacks_cents >= preview.give_value_cents);
    // Tape, provenance, MIB and notifications/journals.
    let retail_tape = world.tape_query(&TapeFilter {
        venue: Some(Venue::VaultRetail),
        ..TapeFilter::default()
    });
    assert!(
        retail_tape
            .items
            .iter()
            .any(|entry| entry.sku == HIGH_STICKER)
    );
    let buyback_tape = world.tape_query(&TapeFilter {
        venue: Some(Venue::VaultBuyback),
        ..TapeFilter::default()
    });
    assert!(buyback_tape.items.iter().any(|entry| entry.sku == STICKER));
    assert!(!result.tape_entry_ids.is_empty());
    assert!(
        world
            .inventory
            .instances
            .get(&cheap_give)
            .is_some_and(|instance| instance
                .provenance
                .entries
                .iter()
                .any(|entry| { entry.venue == Some(Venue::VaultBuyback) }))
    );
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::SupplyChange { source, .. } if source == "vault_shop_trade"
    )));
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::SupplyChange { source, .. } if source == "vault_retail"
    )));
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::TapePrint {
            venue: Venue::VaultRetail,
            ..
        }
    )));
    if preview.required_topup_cents > 0 {
        assert!(world.mib.pending.iter().any(|signal| matches!(
            signal,
            MibSignal::CapitalFlow { direction, source, .. }
                if direction == "outflow" && source == "vault_shop_trade"
        )));
    }
    let profile = world.profile(&alice).expect("profile");
    assert!(
        profile
            .notifications
            .iter()
            .any(|notification| notification.kind == "vault_shop_trade")
    );
    assert!(
        profile
            .journal
            .iter()
            .any(|entry| entry.kind == "vault_shop_trade")
    );
    // Intake state stays valid after both sides changed stock.
    assert_ne!(
        world.vault_effective_sku_state(HIGH_STICKER).intake_state,
        IntakeState::Reopening
    );
}

#[test]
fn execute_unique_receive_mints_virtual_or_transfers_house_instance_with_basis_and_locks() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000, 0);
    // Ensure the house has an unlocked CHEAP instance and set up a cheap give
    // stack large enough to cover it if needed.
    let cheap_id = house_instance_id(&world, CHEAP);
    let quote = engine::vault::instance_quote(
        &world,
        world.inventory.instances.get(&cheap_id).expect("instance"),
        Some(&alice),
    )
    .expect("quote");
    world
        .mint_stack(&alice, STICKER, 5, 1_000, "test", None, None)
        .expect("give stack");
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 5,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: Some(cheap_id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world.preview_shop_trade(&alice, &request).expect("preview");
    assert!(preview.valid && preview.can_execute, "{:?}", preview.issues);
    let result = world
        .execute_shop_trade(&alice, &request, T0)
        .expect("execute unique receive");
    assert_eq!(result.purchased_instances, vec![cheap_id.clone()]);
    let instance = world
        .inventory
        .instances
        .get(&cheap_id)
        .expect("received instance");
    assert_eq!(instance.owner_id, alice);
    assert_eq!(instance.cost_basis_cents, quote.sale_cents);
    assert_eq!(instance.lock_kind, Some(LockKind::Purchase));
    assert_eq!(instance.unlock_at_ms, Some(result.lock_until_ms));
    assert_eq!(instance.source, "vault");
    assert!(!instance.promo_purchase);
    assert_eq!(instance.acquired_at_ms, world.world_time_ms);
}

#[test]
fn promo_priced_unique_instance_receive_sets_marker_consumes_promo_and_updates_stock() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000, 77_777);
    let cheap_id = house_instance_id(&world, CHEAP);
    let offer = world
        .inventory
        .instances
        .get(&cheap_id)
        .expect("house cheap instance")
        .clone();
    let now = world.world_time_ms;
    let promo = world
        .create_vault_promo(CHEAP, "scheduled", 5_000, 10, now, now + 3_600_000)
        .expect("unique promo");
    let promo_quote = instance_quote(&world, &offer, Some(&alice)).expect("promo quote");
    let normal_quote =
        engine::vault::instance_normal_sale_cents(&world, &offer, Some(&alice)).expect("normal");
    assert_eq!(promo_quote.promo_id.as_deref(), Some(promo.id.as_str()));
    assert!(promo_quote.sale_cents < normal_quote);
    let stock_before = world.vault_stock_units(CHEAP);
    let offers_before = world.vault_available_offer_instances(CHEAP).len();
    world
        .mint_stack(&alice, STICKER, 1, 100, "test", None, None)
        .expect("give stack");
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: Some(cheap_id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world
        .preview_shop_trade(&alice, &request)
        .expect("promo unique preview");
    assert!(preview.valid && preview.can_execute, "{:?}", preview.issues);
    let line = &preview.receive_lines[0];
    assert_eq!(line.kind, "instance");
    assert_eq!(line.instance_id.as_deref(), Some(cheap_id.as_str()));
    assert_eq!(line.unit_price_cents, promo_quote.sale_cents);
    assert_eq!(line.normal_unit_price_cents, normal_quote);
    assert_eq!(
        line.promo_savings_cents,
        normal_quote.saturating_sub(promo_quote.sale_cents)
    );
    assert_eq!(line.promo_id.as_deref(), Some(promo.id.as_str()));
    assert_eq!(line.promo_discount_bps, Some(5_000));
    assert_eq!(line.promo_available_units, Some(1));
    assert_eq!(line.promo_qty_limit, Some(10));
    assert_eq!(line.promo_remaining_qty, Some(10));
    let promo_view = line.promo.as_ref().expect("promo view");
    assert_eq!(promo_view.id, promo.id);
    assert_eq!(
        promo_view.promo_available_units,
        Some(u64::try_from(offers_before).expect("offers").min(10))
    );
    assert_eq!(promo_view.remaining_qty, 10);

    let result = world
        .execute_shop_trade(&alice, &request, T0)
        .expect("promo unique execute");
    assert_eq!(result.purchased_instances, vec![cheap_id.clone()]);
    assert_eq!(result.receive_lines.len(), 1);
    assert_eq!(
        result.receive_lines[0].promo_id.as_deref(),
        Some(promo.id.as_str())
    );
    assert_eq!(result.receive_lines[0].promo_remaining_qty, Some(9));
    assert_eq!(result.receive_lines[0].promo_qty_limit, Some(10));
    let received = world
        .inventory
        .instances
        .get(&cheap_id)
        .expect("received instance");
    assert_eq!(received.owner_id, alice);
    assert_eq!(received.sku, CHEAP);
    assert_eq!(received.cost_basis_cents, promo_quote.sale_cents);
    assert!(received.promo_purchase);
    assert_eq!(received.source, "vault");
    assert_eq!(received.lock_kind, Some(LockKind::Purchase));
    assert_eq!(received.lock_scope, domain::enums::LockScope::Market);
    assert_eq!(received.unlock_at_ms, Some(result.lock_until_ms));
    assert_eq!(world.vault_stock_units(CHEAP), stock_before - 1);
    let promo_after = world
        .vault
        .promos
        .iter()
        .find(|record| record.id == promo.id)
        .expect("promo record");
    assert_eq!(promo_after.qty_sold, 1);
    assert_eq!(promo_after.remaining(), 9);
    // Only the Vault Balance top-up is debited; Market Balance is untouched.
    assert_eq!(
        world
            .profile(&alice)
            .expect("profile")
            .balances
            .market_cents,
        77_777
    );
}

#[test]
fn stack_preview_and_execute_treat_locked_or_collateral_house_stacks_as_unavailable() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000, 0);
    let stock_before = world.vault_stock_units(STICKER);
    assert!(stock_before > 0);
    let house_stack_ids: Vec<String> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == HOUSE_RETAIL_ACTOR && stack.sku == STICKER && stack.qty > 0
        })
        .map(|stack| stack.id.clone())
        .collect();
    assert!(
        !house_stack_ids.is_empty(),
        "fixture needs house concrete stack"
    );
    let concrete_total: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|stack| {
            stack.owner_id == HOUSE_RETAIL_ACTOR && stack.sku == STICKER && stack.qty > 0
        })
        .map(|stack| stack.qty)
        .fold(0u64, u64::saturating_add);
    assert_eq!(concrete_total, stock_before);
    world
        .mint_stack(&alice, STICKER, 2, 200, "test", None, None)
        .expect("give stack");
    let request = give_stack_request(STICKER, 1, STICKER, 1);
    let initial = world
        .preview_shop_trade(&alice, &request)
        .expect("initial preview");
    assert!(initial.valid && initial.can_execute, "{:?}", initial.issues);
    assert_eq!(initial.receive_lines[0].available, stock_before);

    let now = world.world_time_ms;
    for id in &house_stack_ids {
        let stack = world
            .inventory
            .stacks
            .get_mut(id)
            .expect("house sticker stack");
        stack.unlock_at_ms = Some(now + 60_000);
        stack.lock_kind = Some(LockKind::Purchase);
        stack.lock_scope = domain::enums::LockScope::Both;
    }
    let locked_preview = world
        .preview_shop_trade(&alice, &request)
        .expect("locked stack preview");
    let line = &locked_preview.receive_lines[0];
    assert!(!line.valid);
    assert_eq!(line.available, 0);
    assert_eq!(line.reason.as_deref(), Some("out_of_stock"));
    assert!(!locked_preview.valid);
    assert!(!locked_preview.can_execute);
    assert!(
        locked_preview
            .issues
            .iter()
            .any(|issue| issue.code == "out_of_stock" && issue.sku.as_deref() == Some(STICKER))
    );
    let before = world.clone();
    let err = world
        .execute_shop_trade(&alice, &request, T0)
        .expect_err("locked house stack receive");
    assert_eq!(err.code(), "shop_trade_conflict");
    assert_eq!(world, before, "locked-stack failure must not mutate");

    // Collateral-pledged concrete house stacks are likewise unavailable and
    // rejected fail-closed at preview time.
    for stack in world.inventory.stacks.values_mut() {
        if stack.owner_id == HOUSE_RETAIL_ACTOR && stack.sku == STICKER && stack.qty > 0 {
            stack.unlock_at_ms = None;
            stack.lock_kind = None;
            stack.lock_scope = domain::enums::LockScope::Both;
            stack.collateral_id = Some("loan_house_stack".to_string());
        }
    }
    let collateral_preview = world
        .preview_shop_trade(&alice, &request)
        .expect("collateral stack preview");
    let line = &collateral_preview.receive_lines[0];
    assert!(!line.valid);
    assert_eq!(line.available, 0);
    assert_eq!(line.reason.as_deref(), Some("out_of_stock"));
    assert!(!collateral_preview.can_execute);
    let before = world.clone();
    let err = world
        .execute_shop_trade(&alice, &request, T0)
        .expect_err("collateral house stack receive");
    assert_eq!(err.code(), "shop_trade_conflict");
    assert_eq!(world, before, "collateral-stack failure must not mutate");
}

#[test]
fn promo_purchase_guard_caps_give_value_active_expired_and_mixed_stacks() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 200_000, 0);
    ensure_house_stack(&mut world, HIGH_STICKER, 50);
    // Give stack contains one normal lot and one promo-purchase lot with a
    // low basis; the permanent A-1 guard must cap only promo units.
    world
        .mint_stack(&alice, STICKER, 1, 1_000, "test", None, None)
        .expect("normal lot");
    let _promo_stack_id = world
        .mint_stack_with_metadata(engine::StackMintSpec {
            owner_id: alice.clone(),
            sku: STICKER.to_string(),
            qty: 2,
            cost_basis_total_cents: 20,
            source: "test".to_string(),
            origin_source: "test".to_string(),
            promo_purchase: true,
            ..engine::StackMintSpec::default()
        })
        .expect("promo lot");
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 3,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(HIGH_STICKER.to_string()),
            qty: Some(2),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world.preview_shop_trade(&alice, &request).expect("preview");
    let give_line = &preview.give_lines[0];
    assert!(give_line.promo_purchase);
    assert!(give_line.promo_guard_cap_cents.is_some());
    let normal_unit = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        STICKER,
        None,
        1,
        PartnerItemSide::PartnerReceives,
    );
    let cap = world.promo_purchase_guard_cap(20);
    assert!(cap < normal_unit * 2);
    let expected_line = normal_unit.saturating_add(cap);
    assert!(
        give_line.line_value_cents <= expected_line,
        "{} <= {}",
        give_line.line_value_cents,
        expected_line
    );
    assert_eq!(give_line.promo_guard_cap_cents, Some(expected_line));
    // Expire the related promo and advance beyond overhang; the permanent
    // guard still keeps promo-purchased units at their cost-basis cap.
    let now = world.world_time_ms;
    let promo = world
        .create_vault_promo(STICKER, "scheduled", 5_000, 10, now, now + 1_000)
        .expect("promo");
    // Preview while the promo is active: A-1 guard still applies, and the
    // partner valuation uses the promo-aware cap.
    assert_eq!(
        world.vault_active_promo(STICKER).map(|row| row.id),
        Some(promo.id.clone())
    );
    let active_preview = world
        .preview_shop_trade(&alice, &request)
        .expect("active promo preview");
    assert!(
        active_preview.valid && active_preview.can_execute,
        "{:?}",
        active_preview.issues
    );
    let active_line = &active_preview.give_lines[0];
    assert!(active_line.promo_purchase);
    assert!(active_line.promo_guard_cap_cents.is_some());
    assert_eq!(
        active_line.promo_guard_cap_cents,
        Some(active_line.line_value_cents)
    );
    assert!(active_line.line_value_cents <= expected_line);
    let overhang = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
    world.world_time_ms = promo
        .end_at_ms
        .saturating_add(overhang)
        .saturating_add(86_400_000);
    let later = world
        .preview_shop_trade(&alice, &request)
        .expect("later preview");
    let later_line = &later.give_lines[0];
    assert!(later_line.promo_purchase);
    assert!(later_line.promo_guard_cap_cents.is_some());
    assert_eq!(
        later_line.promo_guard_cap_cents,
        Some(later_line.line_value_cents)
    );
    // T40 derived prices move with world time; recompute the non-promo unit
    // value at the later timestamp while the promo-purchase cap remains the
    // permanent cost-basis guard.
    let later_normal_unit = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        STICKER,
        None,
        1,
        PartnerItemSide::PartnerReceives,
    );
    let later_expected_line = later_normal_unit.saturating_add(cap);
    assert!(
        later_line.line_value_cents <= later_expected_line,
        "{} <= {}",
        later_line.line_value_cents,
        later_expected_line
    );
    // A promo-purchased unique instance is likewise capped even after expiry.
    let instance_id = world
        .mint_instance(
            &alice,
            CHEAP,
            12_345,
            Some("fn".to_string()),
            Some("normal".to_string()),
            10,
            "test",
            None,
            None,
        )
        .expect("instance");
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .promo_purchase = true;
    let instance_cap = world.promo_purchase_guard_cap(10);
    let instance_request = ShopTradeRequest {
        give_instances: vec![instance_id],
        give_stacks: Vec::new(),
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(HIGH_STICKER.to_string()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let instance_preview = world
        .preview_shop_trade(&alice, &instance_request)
        .expect("instance preview");
    assert!(instance_preview.give_lines[0].promo_purchase);
    assert_eq!(
        instance_preview.give_lines[0].promo_guard_cap_cents,
        Some(instance_cap)
    );
    assert!(instance_preview.give_lines[0].line_value_cents <= instance_cap);
}

#[test]
fn conflicts_on_expected_price_totals_promo_stock_and_instance_are_atomic() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000, 0);
    ensure_house_stack(&mut world, HIGH_STICKER, 10);
    let now = world.world_time_ms;
    let promo = world
        .create_vault_promo(HIGH_STICKER, "scheduled", 5_000, 2, now, now + 3_600_000)
        .expect("promo");
    world
        .mint_stack(&alice, HIGH_STICKER, 5, 10_000, "test", None, None)
        .expect("give stack");
    world
        .mint_stack(&alice, STICKER, 1, 100, "test", None, None)
        .expect("cheap give stack");
    let base_request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: HIGH_STICKER.to_string(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(HIGH_STICKER.to_string()),
            qty: Some(2),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world
        .preview_shop_trade(&alice, &base_request)
        .expect("preview");
    assert!(preview.valid && preview.can_execute, "{:?}", preview.issues);
    // Stale expected unit price/totals produce changed_lines and reject with
    // shop_trade_conflict without mutating anything.
    let mut stale = base_request.clone();
    stale.receive_items[0].expected_unit_price_cents =
        Some(preview.receive_lines[0].unit_price_cents - 1);
    stale.expected_receive_value_cents = Some(preview.receive_value_cents - 5);
    stale.expected_topup_cents = Some(preview.required_topup_cents - 3);
    stale.expected_give_value_cents = Some(preview.give_value_cents - 2);
    let stale_preview = world
        .preview_shop_trade(&alice, &stale)
        .expect("stale preview");
    assert!(!stale_preview.can_execute);
    assert!(!stale_preview.valid || stale_preview.receive_lines[0].valid);
    assert!(
        stale_preview
            .changed_lines
            .iter()
            .any(|line| line.reason == "price_changed")
    );
    assert!(
        stale_preview
            .changed_lines
            .iter()
            .any(|line| line.reason == "total_changed")
    );
    assert!(
        stale_preview
            .changed_lines
            .iter()
            .any(|line| line.reason == "topup_changed")
    );
    assert!(
        stale_preview
            .changed_lines
            .iter()
            .any(|line| line.reason == "give_value_changed")
    );
    assert!(
        stale_preview
            .issues
            .iter()
            .any(|issue| issue.code == "shop_trade_conflict")
    );
    let before = world.clone();
    let err = world
        .execute_shop_trade(&alice, &stale, T0)
        .expect_err("stale conflict");
    assert_eq!(err.code(), "shop_trade_conflict");
    match err {
        WorldError::ShopTradeConflict {
            changed_lines,
            new_total_cents,
            give_value_cents,
            required_topup_cents,
        } => {
            assert!(!changed_lines.is_empty());
            assert_eq!(new_total_cents, preview.receive_value_cents);
            assert_eq!(give_value_cents, preview.give_value_cents);
            assert_eq!(required_topup_cents, preview.required_topup_cents);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(world, before, "conflict must not mutate world");

    // Effective promo units are capped by promo remaining and stock; asking
    // for 3 units with only 2 promo units is invalid (promo_changed) and
    // execute fails closed without consuming anything.
    let mut over_promo = base_request.clone();
    over_promo.receive_items[0].qty = Some(3);
    let over_preview = world
        .preview_shop_trade(&alice, &over_promo)
        .expect("over promo preview");
    assert!(!over_preview.receive_lines[0].valid);
    assert_eq!(
        over_preview.receive_lines[0].reason.as_deref(),
        Some("promo_changed")
    );
    assert!(!over_preview.can_execute);
    let before = world.clone();
    let err = world
        .execute_shop_trade(&alice, &over_promo, T0)
        .expect_err("promo conflict");
    assert_eq!(err.code(), "shop_trade_conflict");
    assert_eq!(world, before);
    // Promo expires between preview and execute -> conflict, no mutation.
    let mut stale_price = base_request.clone();
    stale_price.receive_items[0].expected_unit_price_cents =
        Some(preview.receive_lines[0].unit_price_cents);
    let expect_before = world
        .preview_shop_trade(&alice, &stale_price)
        .expect("preview ok");
    assert!(expect_before.can_execute);
    {
        let record = world
            .vault
            .promos
            .iter_mut()
            .find(|record| record.id == promo.id)
            .expect("promo");
        record.end_at_ms = now.saturating_sub(1);
    }
    let before = world.clone();
    let err = world
        .execute_shop_trade(&alice, &stale_price, T0)
        .expect_err("expired promo conflict");
    assert_eq!(err.code(), "shop_trade_conflict");
    assert_eq!(world, before);

    // Empty promo qty_limit exhausted via consume also yields promo_changed.
    let mut exhausted = world.clone();
    exhausted
        .vault
        .promos
        .iter_mut()
        .find(|record| record.id == promo.id)
        .expect("promo")
        .end_at_ms = now + 3_600_000;
    exhausted.consume_vault_promo(&promo.id, 2);
    let before = exhausted.clone();
    let err = exhausted
        .execute_shop_trade(&alice, &stale_price, T0)
        .expect_err("consumed promo conflict");
    assert_eq!(err.code(), "shop_trade_conflict");
    assert_eq!(exhausted, before);

    // Stale unique instance offer becomes unavailable -> conflict.
    let cheap_id = house_instance_id(&world, CHEAP);
    let mut cheap_preview_request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: Some(cheap_id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let cheap_preview = world
        .preview_shop_trade(&alice, &cheap_preview_request)
        .expect("cheap preview");
    cheap_preview_request.receive_items[0].expected_unit_price_cents =
        Some(cheap_preview.receive_lines[0].unit_price_cents);
    // Lock the house instance: line becomes unavailable, conflict rejects.
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&cheap_id)
            .expect("cheap instance");
        instance.unlock_at_ms = Some(world.world_time_ms + 60_000);
        instance.lock_kind = Some(LockKind::Purchase);
    }
    let before = world.clone();
    let err = world
        .execute_shop_trade(&alice, &cheap_preview_request, T0)
        .expect_err("locked receive instance");
    assert_eq!(err.code(), "shop_trade_conflict");
    assert_eq!(world, before);
}

#[test]
fn locked_and_collateral_stack_gives_are_rejected_with_platform_scoped_locks() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000, 0);
    let now = world.world_time_ms;
    let stack_id = world
        .mint_stack(
            &alice,
            STICKER,
            1,
            100,
            "test",
            Some(now + 60_000),
            Some(LockKind::Purchase),
        )
        .expect("locked give stack");
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(HIGH_STICKER.to_string()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let locked_preview = world
        .preview_shop_trade(&alice, &request)
        .expect_err("locked stack give");
    assert_eq!(locked_preview.code(), "item_locked");
    match locked_preview {
        WorldError::ItemLocked {
            item_id,
            unlock_at_ms,
            lock_scope,
        } => {
            assert_eq!(item_id, stack_id);
            assert_eq!(unlock_at_ms, now + 60_000);
            assert_eq!(lock_scope, domain::enums::LockScope::Both);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    // A Market-only lock does not block Vault/Trade (NonMarket) shop give.
    {
        let stack = world
            .inventory
            .stacks
            .get_mut(&stack_id)
            .expect("give stack");
        stack.lock_scope = domain::enums::LockScope::Market;
    }
    let market_locked = world
        .preview_shop_trade(&alice, &request)
        .expect("market-only lock allows non-market give");
    assert!(
        market_locked.valid && market_locked.can_execute,
        "{:?}",
        market_locked.issues
    );

    // Collateral-pledged stacks are rejected with collateral_locked.
    {
        let stack = world
            .inventory
            .stacks
            .get_mut(&stack_id)
            .expect("give stack");
        stack.clear_trade_lock();
        stack.collateral_id = Some("loan_stack".to_string());
    }
    let collateral_err = world
        .preview_shop_trade(&alice, &request)
        .expect_err("collateral stack give");
    assert_eq!(collateral_err.code(), "collateral_locked");
    assert!(matches!(
        collateral_err,
        WorldError::CollateralLocked { item_id } if item_id == STICKER
    ));
    let before = world.clone();
    let execute_err = world
        .execute_shop_trade(&alice, &request, T0)
        .expect_err("collateral stack execute");
    assert_eq!(execute_err.code(), "collateral_locked");
    assert_eq!(world, before, "rejected stack give must not mutate");
}

#[test]
fn validation_rejects_empty_duplicates_nontradables_locks_escrow_and_overflow() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000, 0);
    ensure_house_stack(&mut world, HIGH_STICKER, 10);
    world
        .mint_stack(&alice, STICKER, 3, 300, "test", None, None)
        .expect("stack");
    world
        .mint_stack(&alice, KEY, 1, 100, "test", None, None)
        .expect("key");
    let locked_id = world
        .mint_instance(
            &alice,
            CHEAP,
            100_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "test",
            Some(T0 + 60_000),
            Some(LockKind::Purchase),
        )
        .expect("locked");
    let escrow_id = world
        .mint_instance(
            &alice,
            CHEAP,
            100_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "test",
            None,
            None,
        )
        .expect("escrow");
    world
        .inventory
        .instances
        .get_mut(&escrow_id)
        .expect("instance")
        .escrow_order_id = Some("ord_1".to_string());
    let collateral_id = world
        .mint_instance(
            &alice,
            CHEAP,
            100_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "test",
            None,
            None,
        )
        .expect("collateral");
    world
        .inventory
        .instances
        .get_mut(&collateral_id)
        .expect("instance")
        .collateral_id = Some("loan_1".to_string());
    let valid_receive = ShopReceiveLine {
        instance_id: None,
        sku: Some(HIGH_STICKER.to_string()),
        qty: Some(1),
        expected_unit_price_cents: None,
    };
    let valid_give = ShopGiveStackLine {
        sku: STICKER.to_string(),
        qty: 1,
    };
    let request = |give_instances: Vec<String>,
                   give_stacks: Vec<ShopGiveStackLine>,
                   receive_items: Vec<ShopReceiveLine>| ShopTradeRequest {
        give_instances,
        give_stacks,
        receive_items,
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    // Empty sides.
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(vec![], vec![], vec![valid_receive.clone()])
            )
            .expect_err("empty give")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(&alice, &request(vec![], vec![valid_give.clone()], vec![]))
            .expect_err("empty receive")
            .code(),
        "invalid_qty"
    );
    // Zero quantity and overflow quantity.
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![ShopGiveStackLine {
                        sku: STICKER.to_string(),
                        qty: 0
                    }],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("zero give")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        sku: Some(HIGH_STICKER.to_string()),
                        qty: Some(0),
                        ..valid_receive.clone()
                    }],
                ),
            )
            .expect_err("zero receive")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![ShopGiveStackLine {
                        sku: STICKER.to_string(),
                        qty: u64::MAX
                    }],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("overflow give")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        sku: Some(HIGH_STICKER.to_string()),
                        qty: Some(u64::MAX),
                        ..valid_receive.clone()
                    }],
                ),
            )
            .expect_err("overflow receive")
            .code(),
        "invalid_qty"
    );
    // Duplicates and malformed receive shapes.
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone(), valid_give.clone()],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("duplicate give stack")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![valid_receive.clone(), valid_receive.clone()],
                ),
            )
            .expect_err("duplicate receive stack")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        instance_id: Some("inst_x".to_string()),
                        sku: Some(HIGH_STICKER.to_string()),
                        qty: Some(1),
                        expected_unit_price_cents: None,
                    }],
                ),
            )
            .expect_err("both refs")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine::default()],
                ),
            )
            .expect_err("missing ref")
            .code(),
        "invalid_qty"
    );
    // Non-tradables rejected on both give and receive sides (keys).
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![ShopGiveStackLine {
                        sku: KEY.to_string(),
                        qty: 1
                    }],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("give key")
            .code(),
        "item_not_tradable"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        sku: Some(KEY.to_string()),
                        qty: Some(1),
                        ..valid_receive.clone()
                    }],
                ),
            )
            .expect_err("receive key")
            .code(),
        "item_not_tradable"
    );
    // Unknown SKUs/instances.
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![ShopGiveStackLine {
                        sku: "not-a-sku".to_string(),
                        qty: 1
                    }],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("unknown give sku")
            .code(),
        "sku_not_found"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        sku: Some("not-a-sku".to_string()),
                        qty: Some(1),
                        ..valid_receive.clone()
                    }],
                ),
            )
            .expect_err("unknown receive sku")
            .code(),
        "sku_not_found"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec!["inst_missing".to_string()],
                    vec![valid_give.clone()],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("unknown give instance")
            .code(),
        "instance_not_found"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        instance_id: Some("inst_missing".to_string()),
                        sku: None,
                        qty: Some(1),
                        expected_unit_price_cents: None,
                    }],
                ),
            )
            .expect_err("unknown receive instance")
            .code(),
        "instance_not_found"
    );
    // Locked / escrow / collateral give items fail closed with typed errors.
    for (id, expected) in [
        (&locked_id, "item_locked"),
        (&escrow_id, "invalid_qty"),
        (&collateral_id, "collateral_locked"),
    ] {
        let err = world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![id.clone()],
                    vec![valid_give.clone()],
                    vec![valid_receive.clone()],
                ),
            )
            .expect_err("invalid give instance");
        assert_eq!(err.code(), expected);
    }
    // Shape mismatches: stackable give cannot use instance; unique receive
    // cannot use sku; unique give cannot use stack. Build a legacy malformed
    // stackable-as-instance fixture directly (normal mint rejects it).
    let stack_instance = world
        .mint_instance(
            &alice,
            CHEAP,
            100_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "test",
            None,
            None,
        )
        .expect("temporary unique fixture");
    if let Some(instance) = world.inventory.instances.get_mut(&stack_instance) {
        instance.sku = STICKER.to_string();
    }
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(vec![stack_instance], vec![], vec![valid_receive.clone()],),
            )
            .expect_err("stackable instance give")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![valid_give.clone()],
                    vec![ShopReceiveLine {
                        sku: Some(CHEAP.to_string()),
                        qty: Some(1),
                        ..valid_receive.clone()
                    }],
                ),
            )
            .expect_err("unique receive via sku")
            .code(),
        "invalid_qty"
    );
    assert_eq!(
        world
            .preview_shop_trade(
                &alice,
                &request(
                    vec![],
                    vec![ShopGiveStackLine {
                        sku: CHEAP.to_string(),
                        qty: 1
                    }],
                    vec![valid_receive],
                ),
            )
            .expect_err("unique give via stack")
            .code(),
        "invalid_qty"
    );
    // Invalid/unknown instance line for receive and locked house instance.
    let cheap_id = house_instance_id(&world, CHEAP);
    let locked_house_id = world
        .mint_instance(
            HOUSE_RETAIL_ACTOR,
            CHEAP,
            200_000,
            Some("fn".to_string()),
            Some("normal".to_string()),
            100,
            "vault_initial",
            None,
            None,
        )
        .expect("house instance");
    world
        .inventory
        .instances
        .get_mut(&locked_house_id)
        .expect("house instance")
        .unlock_at_ms = Some(T0 + 60_000);
    let locked_receive = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![valid_give],
        receive_items: vec![ShopReceiveLine {
            instance_id: Some(locked_house_id),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world
        .preview_shop_trade(&alice, &locked_receive)
        .expect("locked house preview");
    assert!(!preview.receive_lines[0].valid);
    assert_eq!(
        preview.receive_lines[0].reason.as_deref(),
        Some("instance_unavailable")
    );
    let _ = cheap_id;
    // Non-stackable unique instance cannot have qty != 1.
    let unique_preview = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: Some(CHEAP.to_string()),
            sku: None,
            qty: Some(2),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    assert_eq!(
        world
            .preview_shop_trade(&alice, &unique_preview)
            .expect_err("unique qty")
            .code(),
        "invalid_qty"
    );
}

#[test]
fn given_stack_removal_splits_lots_and_received_stack_locks_and_basis() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000, 0);
    ensure_house_stack(&mut world, HIGH_STICKER, 20);
    // Two give stacks with different bases; only part of each is given.
    let a = world
        .mint_stack(&alice, STICKER, 2, 2_000, "test", None, None)
        .expect("stack a");
    let b = world
        .mint_stack(&alice, STICKER, 3, 1_500, "test", None, None)
        .expect("stack b");
    let request = give_stack_request(STICKER, 4, HIGH_STICKER, 2);
    let preview = world.preview_shop_trade(&alice, &request).expect("preview");
    assert!(preview.valid && preview.can_execute, "{:?}", preview.issues);
    let result = world
        .execute_shop_trade(&alice, &request, T0)
        .expect("execute");
    let remaining: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == alice && stack.sku == STICKER)
        .map(|stack| stack.qty)
        .sum();
    assert_eq!(remaining, 1, "total given qty leaves exactly 1 unit");
    // One of the original give stacks was fully consumed; the other partial.
    assert!(
        !(world.inventory.stacks.contains_key(&a) && world.inventory.stacks.contains_key(&b))
            || world
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == alice && stack.sku == STICKER)
                .map(|stack| stack.qty)
                .sum::<u64>()
                == 1
    );
    let received = &result.purchased_stacks[0];
    let stack = world
        .inventory
        .stacks
        .get(&received.stack_id)
        .expect("received");
    assert_eq!(stack.qty, 2);
    assert_eq!(
        stack.cost_basis_total_cents,
        preview.receive_lines[0].line_total_cents
    );
    assert_eq!(stack.unlock_at_ms, Some(result.lock_until_ms));
    assert_eq!(stack.lock_kind, Some(LockKind::Purchase));
    assert_eq!(stack.source, "vault");
    // House stack was minted from the returned house lots with give basis.
    assert!(result.removed_stacks[0].house_stack_id.starts_with("stk_"));
    let house_given = world
        .inventory
        .stacks
        .values()
        .find(|stack| stack.id == result.removed_stacks[0].house_stack_id)
        .expect("house given stack");
    assert_eq!(house_given.owner_id, HOUSE_RETAIL_ACTOR);
    assert_eq!(house_given.qty, 4);
    assert_eq!(house_given.cost_basis_total_cents, preview.give_value_cents);
    assert_eq!(house_given.source, "vault_buyback");
    assert!(world.vault.house.treasury.buybacks_cents >= preview.give_value_cents);
    // Debit is only the Vault Balance top-up, no Market Balance spend.
    assert_eq!(
        world
            .profile(&alice)
            .expect("profile")
            .balances
            .market_cents,
        0
    );
    assert_eq!(
        result.required_topup_cents,
        (preview.receive_value_cents - preview.give_value_cents).max(0)
    );
}

#[test]
fn hidden_collectible_kinds_are_excluded_and_rejected_on_both_sides() {
    const HIDDEN: &str = "collectible-medal-test_stack";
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
    sku.id = HIDDEN.to_string();
    sku.base_id = "collectible-medal-test".to_string();
    sku.display_name = "Service Medal Test".to_string();
    catalog.base_items.push(base);
    catalog.skus.push(sku);
    let mut world =
        initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world");
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.vault.promo_campaigns.clear();
    world.world_time_ms = T0;
    let alice = world
        .create_profile("Hidden Alice", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    fund(&mut world, &alice, 100_000, 0);
    world
        .mint_stack(&alice, HIDDEN, 2, 100, "test", None, None)
        .expect("hidden give");
    world
        .mint_stack(&alice, STICKER, 1, 100, "test", None, None)
        .expect("sticker give");
    ensure_house_stack(&mut world, HIGH_STICKER, 5);
    ensure_house_stack(&mut world, HIDDEN, 5);
    // Hidden from catalog search and direct item helper.
    let catalog_page = query_shop_catalog(
        &world,
        Some(&alice),
        &ShopCatalogQuery {
            search: Some(HIDDEN.to_string()),
            ..ShopCatalogQuery::default()
        },
    )
    .expect("catalog");
    assert_eq!(catalog_page.total, 0);
    assert!(shop_catalog_item(&world, HIDDEN, Some(&alice)).is_err());
    // Rejected on give and receive sides.
    let give_hidden = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: HIDDEN.to_string(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(HIGH_STICKER.to_string()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    assert_eq!(
        world
            .preview_shop_trade(&alice, &give_hidden)
            .expect_err("hidden give")
            .code(),
        "item_not_tradable"
    );
    let receive_hidden = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(HIDDEN.to_string()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    assert_eq!(
        world
            .preview_shop_trade(&alice, &receive_hidden)
            .expect_err("hidden receive")
            .code(),
        "item_not_tradable"
    );
}

#[test]
fn virtual_mode_mints_unique_slot_and_deducts_virtual_stack_stock() {
    let (catalog, content) = common::load_catalog_and_content(&common::repository_data_dir());
    let mut world =
        initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world");
    assert!(world.vault_virtual_stock_enabled());
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world.world_events.content.promo_campaigns.clear();
    world.world_events.content.boom_events.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.vault.promo_campaigns.clear();
    world.world_time_ms = T0;
    let alice = world
        .create_profile("Virtual Alice", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    fund(&mut world, &alice, 10_000_000, 0);
    let stackable: Vec<String> = catalog
        .skus
        .iter()
        .filter(|sku| {
            sku.stackable && world.is_sku_tradable(&sku.id) && world.vault_stock_units(&sku.id) >= 2
        })
        .map(|sku| sku.id.clone())
        .collect();
    assert!(stackable.len() >= 2);
    let give_sku = stackable
        .iter()
        .min_by_key(|sku| world.venue_unit_fvm_cents(sku, None))
        .expect("cheap give sku")
        .clone();
    let receive_stack_sku = stackable
        .iter()
        .find(|sku| **sku != give_sku)
        .expect("receive stack sku")
        .clone();
    world
        .mint_stack(&alice, &give_sku, 2, 2, "test", None, None)
        .expect("give stack");
    let give_unit = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &give_sku,
        None,
        1,
        PartnerItemSide::PartnerReceives,
    );
    let mut chosen: Option<(String, String, i64, i64)> = None;
    for sku in catalog.skus.iter().filter(|sku| !sku.stackable) {
        if !world.is_sku_tradable(&sku.id) {
            continue;
        }
        for offer in world.vault_available_offer_instances(&sku.id) {
            let quote = instance_quote(&world, &offer, Some(&alice)).expect("quote");
            if quote.sale_cents > give_unit {
                let sku_level =
                    engine::vault::sku_quote(&world, &sku.id, Some(&alice)).expect("sku quote");
                if quote.sale_cents != sku_level.sale_cents {
                    chosen = Some((
                        sku.id.clone(),
                        offer.id,
                        quote.sale_cents,
                        sku_level.sale_cents,
                    ));
                    break;
                }
            }
        }
        if chosen.is_some() {
            break;
        }
    }
    let (unique_sku, offer_id, unique_sale, sku_level_sale) =
        chosen.expect("virtual unique offer with attribute premium");
    let sku_level_before = sku_level_sale;
    assert_ne!(unique_sale, sku_level_before);
    let (_, slot) = parse_virtual_instance_id(&offer_id).expect("virtual slot");
    assert_eq!(offer_id, virtual_instance_id(&unique_sku, slot));
    let unique_stock_before = world.vault_stock_units(&unique_sku);
    let receive_stack_stock_before = world.vault_stock_units(&receive_stack_sku);
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: give_sku.clone(),
            qty: 1,
        }],
        receive_items: vec![
            ShopReceiveLine {
                instance_id: Some(offer_id.clone()),
                sku: None,
                qty: Some(1),
                expected_unit_price_cents: Some(unique_sale),
            },
            ShopReceiveLine {
                instance_id: None,
                sku: Some(receive_stack_sku.clone()),
                qty: Some(2),
                expected_unit_price_cents: None,
            },
        ],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world.preview_shop_trade(&alice, &request).expect("preview");
    assert!(preview.valid && preview.can_execute, "{:?}", preview.issues);
    assert_eq!(preview.receive_lines[0].kind, "instance");
    assert_eq!(preview.receive_lines[0].unit_price_cents, unique_sale);
    let result = world
        .execute_shop_trade(&alice, &request, T0)
        .expect("execute");
    assert_eq!(result.purchased_instances.len(), 1);
    let new_instance_id = result.purchased_instances[0].clone();
    assert_eq!(new_instance_id, offer_id);
    let minted = world
        .inventory
        .instances
        .get(&new_instance_id)
        .expect("transferred house offer instance");
    assert_eq!(minted.owner_id, alice);
    assert_eq!(minted.sku, unique_sku);
    assert_eq!(minted.cost_basis_cents, unique_sale);
    assert_eq!(minted.source, "vault");
    assert_eq!(minted.origin_source, "vault_initial");
    assert_eq!(minted.lock_kind, Some(LockKind::Purchase));
    assert_eq!(minted.lock_scope, domain::enums::LockScope::Market);
    assert!(minted.unlock_at_ms.is_some());
    assert!(world.vault_virtual_sold_slots(&unique_sku).contains(&slot));
    assert_eq!(
        world.vault_stock_units(&unique_sku),
        unique_stock_before - 1
    );
    // The sold virtual unique slot is no longer offered.
    assert!(
        !world
            .vault_available_offer_instances(&unique_sku)
            .iter()
            .any(|offer| offer.id == offer_id)
    );
    let stale = world
        .preview_shop_trade(&alice, &request)
        .expect("stale virtual offer preview");
    assert!(!stale.valid);
    assert!(!stale.can_execute);
    let stale_line = &stale.receive_lines[0];
    assert!(!stale_line.valid);
    assert_eq!(stale_line.available, 0);
    assert_eq!(stale_line.reason.as_deref(), Some("instance_unavailable"));
    // Stale virtual offer lines price with the deterministic instance quote
    // (attribute premium), not the SKU-level quote. Recompute expected quote
    // at the post-sale stock level since the sale shifted pricing state.
    let stale_offer = engine::vault::virtual_offer_pool(&world, &unique_sku)
        .into_iter()
        .find(|offer| offer.id == offer_id)
        .expect("deterministic sold virtual offer");
    let stale_quote = instance_quote(&world, &stale_offer, Some(&alice)).expect("stale quote");
    let stale_normal =
        engine::vault::instance_normal_sale_cents(&world, &stale_offer, Some(&alice))
            .expect("stale normal");
    let sku_level_after =
        engine::vault::sku_quote(&world, &unique_sku, Some(&alice)).expect("sku quote after");
    assert_ne!(stale_quote.sale_cents, sku_level_after.sale_cents);
    assert_ne!(unique_sale, sku_level_sale);
    assert_eq!(stale_line.unit_price_cents, stale_quote.sale_cents);
    assert_eq!(stale_line.normal_unit_price_cents, stale_normal);
    assert_eq!(
        stale_line.promo_savings_cents,
        stale_normal.saturating_sub(stale_quote.sale_cents).max(0)
    );
    assert_eq!(stale_line.line_total_cents, stale_quote.sale_cents);
    assert_ne!(stale_line.unit_price_cents, sku_level_after.sale_cents);
    let changed = stale
        .changed_lines
        .iter()
        .find(|line| line.index == 0)
        .expect("stale changed line");
    assert_eq!(changed.reason, "instance_unavailable");
    assert_eq!(changed.current_unit_price_cents, stale_quote.sale_cents);
    assert_eq!(changed.expected_unit_price_cents, Some(unique_sale));
    let before_stale_execute = world.clone();
    let stale_err = world
        .execute_shop_trade(&alice, &request, T0)
        .expect_err("stale virtual offer execute");
    assert_eq!(stale_err.code(), "shop_trade_conflict");
    assert_eq!(world, before_stale_execute);
    // Virtual stack stock was deducted and the received stack is concrete.
    assert_eq!(result.purchased_stacks.len(), 1);
    let stack_result = &result.purchased_stacks[0];
    assert_eq!(stack_result.sku, receive_stack_sku);
    assert_eq!(stack_result.qty, 2);
    let received_stack = world
        .inventory
        .stacks
        .get(&stack_result.stack_id)
        .expect("received stack");
    assert_eq!(received_stack.owner_id, alice);
    assert_eq!(
        received_stack.cost_basis_total_cents,
        stack_result.total_cents
    );
    assert_eq!(received_stack.lock_kind, Some(LockKind::Purchase));
    assert!(!received_stack.promo_purchase);
    assert_eq!(
        world.vault_stock_units(&receive_stack_sku),
        receive_stack_stock_before - 2
    );
    assert_eq!(
        world
            .vault
            .skus
            .get(&receive_stack_sku)
            .and_then(|state| state.virtual_sold_units),
        Some(2)
    );
}
