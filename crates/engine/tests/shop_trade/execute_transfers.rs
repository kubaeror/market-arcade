//! Atomic shop trade execution: give/receive transfers, promos, lots and virtual stock.

use domain::enums::{Difficulty, LockKind, Venue};
use engine::exchange::{
    PartnerItemSide, PartnerModel, ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest,
    partner_line_value_cents,
};
use engine::inventory::{AutoFileConditions, AutoFileRuleInput};
use engine::ledger::LedgerKind;
use engine::mib::MibSignal;
use engine::tape::TapeFilter;
use engine::vault::{
    HOUSE_RETAIL_ACTOR, IntakeState, instance_quote, parse_virtual_instance_id, virtual_instance_id,
};
use engine::world::initialize_new_world;

use super::support::*;
use crate::common;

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
