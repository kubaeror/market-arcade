//! Read-only trade preview, value/funds guards and permanent promo purchase caps.

use domain::enums::Venue;
use engine::WorldError;
use engine::exchange::{
    PartnerItemSide, PartnerModel, ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest,
    partner_line_value_cents,
};
use engine::tape::TapeFilter;

use super::support::*;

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
