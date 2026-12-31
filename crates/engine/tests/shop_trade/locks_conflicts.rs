//! Shop trade lock/collateral rejection and atomic conflict handling.

use domain::enums::LockKind;
use engine::WorldError;
use engine::exchange::{ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest};
use engine::vault::HOUSE_RETAIL_ACTOR;

use super::support::*;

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
