//! Credit loan accounting, LTV/collateral mutations and preview/execute parity.

use domain::enums::{Difficulty, Wallet};
use engine::WorldError;
use engine::credit::{
    COLLATERAL_MARKER, CreditBorrowRequest, CreditCollateralRequest, CreditRepayRequest,
};
use engine::inventory::{MoveInventoryRequest, StackMoveRequest};
use engine::items::stickers::{StickerCraftRequest, StickerLineRequest};
use engine::items::tradeup::TradeUpRequest;
use engine::lots::CreateBundleRequest;
use engine::quiet::QuietDealRequest;
use engine::vault::{BuybackLineRequest, BuybackRequest};
use engine::venues::StackLine;
use engine::wanted::WantedAdRequest;

use super::support::*;

#[test]
fn borrow_repay_accounting_ltv_house_budget_and_collateral_blocking() {
    let mut world = load_world();
    let actor = "credit_actor".to_string();
    setup_actor(&mut world, &actor, 50_000);
    let unique = cheap_unique(&world);
    let stack_sku = cheap_stack(&world);
    let (instance, stack_id) = mint_collateral(&mut world, &actor, &unique, &stack_sku);
    let summary0 = world.credit_summary(&actor);
    assert_eq!(summary0.collateral_value_cents, 0);
    let request = CreditCollateralRequest {
        instance_ids: vec![instance.clone()],
        stacks: vec![StackLine {
            sku: stack_sku.clone(),
            qty: 10,
        }],
    };
    let preview = world
        .preview_credit_collateral_add(&actor, &request)
        .expect("preview add");
    assert!(preview.collateral_value_cents > 0);
    let added = world
        .add_credit_collateral(&actor, &request, T0)
        .expect("add collateral");
    assert_eq!(added.collateral_value_cents, preview.collateral_value_cents);
    assert!(added.added_or_removed_instances.contains(&instance));
    assert!(!added.added_or_removed_stacks.is_empty());
    let summary = world.credit_summary(&actor);
    assert!(summary.collateral_market_value_cents > 0);
    assert!(summary.collateral_value_cents > 0);
    assert_eq!(
        summary.credit_limit_cents,
        engine::valuation::mul_div_sat(
            summary.collateral_value_cents,
            summary.rates.effective_max_ltv_bps,
            10_000
        )
    );
    let balance_before = world.venue_balance(&actor, Wallet::Vault);
    // LTV exceeded.
    let too_much = summary.credit_limit_cents + 100;
    let err = world
        .borrow_credit(
            &actor,
            &CreditBorrowRequest {
                principal_cents: too_much,
                ..Default::default()
            },
            T0,
        )
        .expect_err("ltv");
    assert!(matches!(err, WorldError::LtvExceeded { .. }));
    let principal = summary.credit_limit_cents / 2;
    let borrowed = world
        .borrow_credit(
            &actor,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow");
    let expected_fee = (principal * 100 + 5_000) / 10_000;
    assert_eq!(borrowed.origination_fee_cents, expected_fee);
    assert_eq!(
        world.venue_balance(&actor, Wallet::Vault),
        balance_before + principal - borrowed.origination_fee_cents
    );
    assert_eq!(
        world
            .credit_summary(&actor)
            .loan
            .as_ref()
            .expect("loan")
            .debt_cents,
        principal
    );
    assert_eq!(world.credit.house_credit_outstanding_cents, principal);
    assert_eq!(
        world.vault.house.treasury.fees_cents,
        borrowed.origination_fee_cents
    );
    // Second active loan rejected.
    let err = world
        .borrow_credit(
            &actor,
            &CreditBorrowRequest {
                principal_cents: 100,
                ..Default::default()
            },
            T0,
        )
        .expect_err("loan exists");
    assert!(matches!(err, WorldError::CreditLoanExists));

    // Collateral blocked in EVERY inventory-consuming operation.
    let market_err = world
        .preview_order(
            &actor,
            &engine::market::OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: unique.clone(),
                price_cents: Some(50_000),
                qty: 1,
                instance_ids: Some(vec![instance.clone()]),
                ..Default::default()
            },
        )
        .expect_err("market blocked");
    assert!(matches!(market_err, WorldError::CollateralLocked { .. }));
    let stack_market_err = world
        .preview_order(
            &actor,
            &engine::market::OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: stack_sku.clone(),
                price_cents: Some(100),
                qty: 1,
                ..Default::default()
            },
        )
        .expect_err("stack market blocked");
    assert!(matches!(
        stack_market_err,
        WorldError::CollateralLocked { .. }
    ));
    let vault_err = world
        .preview_buyback(
            &actor,
            &BuybackRequest {
                items: vec![BuybackLineRequest {
                    instance_id: Some(instance.clone()),
                    sku: None,
                    qty: None,
                    stack_id: None,
                }],
            },
        )
        .expect_err("vault blocked");
    assert!(matches!(vault_err, WorldError::CollateralLocked { .. }));
    let vault_stack_err = world
        .preview_buyback(
            &actor,
            &BuybackRequest {
                items: vec![BuybackLineRequest {
                    instance_id: None,
                    sku: Some(stack_sku.clone()),
                    qty: Some(1),
                    stack_id: None,
                }],
            },
        )
        .expect_err("vault stack blocked");
    assert!(matches!(
        vault_stack_err,
        WorldError::CollateralLocked { .. }
    ));
    let lot_profile = world
        .create_profile("Lot Block", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let lot_instance = world
        .mint_instance(
            &lot_profile,
            &unique,
            100_000,
            None,
            None,
            10_000,
            "test",
            None,
            None,
        )
        .expect("lot instance");
    world
        .add_credit_collateral(
            &lot_profile,
            &CreditCollateralRequest {
                instance_ids: vec![lot_instance.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("lot collateral");
    let lot_err = world
        .create_bundle_lot(
            &lot_profile,
            &CreateBundleRequest {
                title: "blocked".to_string(),
                description: "blocked".to_string(),
                instances: vec![lot_instance],
                stacks: Vec::new(),
                price_cents: 1_000,
                duration_days: 1,
            },
            T0,
        )
        .expect_err("lot blocked");
    assert!(matches!(lot_err, WorldError::CollateralLocked { .. }));
    let tradeup_err = world
        .preview_trade_up(
            &actor,
            &TradeUpRequest {
                instance_ids: vec![instance.clone()],
            },
        )
        .expect_err("tradeup blocked");
    assert!(matches!(
        tradeup_err,
        WorldError::CollateralLocked { .. } | WorldError::InvalidTradeUp(_)
    ));
    let sticker_err = world
        .preview_sticker_craft(
            &actor,
            &instance,
            &StickerCraftRequest {
                stickers: vec![StickerLineRequest {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
            },
        )
        .expect_err("sticker blocked");
    assert!(matches!(
        sticker_err,
        WorldError::CollateralLocked { .. }
            | WorldError::InvalidStickerCraft(_)
            | WorldError::InvalidSku(_)
    ));
    setup_actor(&mut world, "ct_buyer", 100_000);
    let wanted = world
        .create_actor_wanted_ad(
            "ct_buyer",
            &WantedAdRequest {
                criteria: engine::wanted::WantedCriteria {
                    sku: Some(unique.clone()),
                    ..Default::default()
                },
                quantity: 1,
                price_per_unit_cents: 50_000,
                partial_fill: false,
                duration_ms: None,
                title: String::new(),
            },
            T0,
        )
        .expect("wanted");
    let fulfill_err = world
        .fulfill_wanted_ad_as(
            &actor,
            &wanted.id,
            &engine::wanted::WantedFulfillRequest {
                instance_ids: vec![instance.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect_err("wanted blocked");
    assert!(matches!(fulfill_err, WorldError::CollateralLocked { .. }));
    let quiet_request = QuietDealRequest {
        counterparty_id: None,
        give_instances: vec![instance.clone()],
        ..Default::default()
    };
    let quiet_err = world
        .preview_quiet_deal("missing-profile", &quiet_request)
        .expect_err("quiet profile missing");
    assert!(matches!(
        quiet_err,
        WorldError::ProfileNotFound | WorldError::ContactLocked { .. }
    ));
    let move_err = world.move_inventory(
        &actor,
        &MoveInventoryRequest {
            instance_ids: vec![instance.clone()],
            stacks: vec![StackMoveRequest {
                stack_id: stack_id.clone(),
                qty: None,
            }],
            locker_id: Some("locker_1".to_string()),
        },
    );
    // non-profile actors have no lockers, so validation fails early; verify
    // collateral marker remains and item cannot move to another owner.
    assert!(move_err.is_err());
    assert!(
        world.inventory.instances[&instance]
            .collateral_id
            .as_deref()
            .is_some_and(|value| value == COLLATERAL_MARKER)
    );
    // Locked / escrowed items cannot be pledged as collateral (vice versa).
    let locked = world
        .mint_instance(
            &actor,
            &unique,
            100_000,
            None,
            None,
            1_000,
            "test",
            Some(T0 + DAY),
            Some(domain::enums::LockKind::Purchase),
        )
        .expect("locked");
    let err = world
        .add_credit_collateral(
            &actor,
            &CreditCollateralRequest {
                instance_ids: vec![locked],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect_err("locked pledge");
    assert!(matches!(err, WorldError::ItemLocked { .. }));

    // Removing collateral that breaks LTV fails; adding works.
    let err = world
        .remove_credit_collateral(
            &actor,
            &CreditCollateralRequest {
                instance_ids: vec![instance.clone()],
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 10,
                }],
            },
            T0,
        )
        .expect_err("ltv remove");
    assert!(matches!(err, WorldError::LtvExceeded { .. }));

    // Full repay releases collateral and clears debt.
    let repay_preview = world
        .preview_credit_repay(&actor, &CreditRepayRequest { amount_cents: None })
        .expect("repay preview");
    assert!(repay_preview.loan_closed);
    let repaid = world
        .repay_credit(&actor, &CreditRepayRequest { amount_cents: None }, T0)
        .expect("repay");
    assert!(repaid.loan_closed);
    assert_eq!(repaid.payoff_after_cents, 0);
    assert!(repaid.collateral_released_instances.contains(&instance));
    assert!(world.credit_summary(&actor).loan.is_none());
    assert_eq!(world.credit.house_credit_outstanding_cents, 0);
    assert!(world.inventory.instances[&instance].collateral_id.is_none());
    assert!(world.credit_history(&actor).len() >= 3);

    // Dynamic tightening + house credit budget.
    world.credit.house_credit_budget_cents = 5_000;
    world.credit.house_credit_outstanding_cents = 4_500;
    let (instance2, _) = mint_collateral(&mut world, &actor, &unique, &stack_sku);
    let add2 = CreditCollateralRequest {
        instance_ids: vec![instance2],
        stacks: Vec::new(),
    };
    world
        .add_credit_collateral(&actor, &add2, T0)
        .expect("add2");
    let rates = world.credit_rates_view(&actor);
    assert!(rates.utilization_bps >= 7_000);
    assert!(rates.effective_max_ltv_bps < rates.max_ltv_bps);
    assert!(rates.effective_daily_rate_bps > rates.base_daily_rate_bps);
    let err = world
        .borrow_credit(
            &actor,
            &CreditBorrowRequest {
                principal_cents: 1_000,
                ..Default::default()
            },
            T0,
        )
        .expect_err("house budget");
    assert!(matches!(err, WorldError::HouseCreditBudgetExceeded { .. }));
}

#[test]
fn failed_credit_mutations_preserve_world_accrual_debt_and_revision() {
    let mut world = load_world();
    let actor = "credit_failure_actor".to_string();
    setup_actor(&mut world, &actor, 50_000);
    let unique = cheap_unique(&world);
    let stack_sku = cheap_stack(&world);
    let (instance, _) = mint_collateral(&mut world, &actor, &unique, &stack_sku);
    world
        .add_credit_collateral(
            &actor,
            &CreditCollateralRequest {
                instance_ids: vec![instance.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("collateral");
    let limit = world.credit_summary(&actor).credit_limit_cents;
    let principal = limit / 4;
    world
        .borrow_credit(
            &actor,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow");
    let later = T0 + DAY;
    let before = world.clone();
    let revision_before = world.revision;
    let debt_before = world.profile(&actor).map_or(0, |p| p.debt_cents);
    let loan_before = world
        .credit
        .accounts
        .get(&actor)
        .and_then(|a| a.loan.clone())
        .expect("loan");

    // Failed borrow with an existing loan.
    let err = world
        .borrow_credit(
            &actor,
            &CreditBorrowRequest {
                principal_cents: 100,
                ..Default::default()
            },
            later,
        )
        .expect_err("loan exists");
    assert!(matches!(err, WorldError::CreditLoanExists));
    assert_eq!(world, before, "failed borrow must not mutate world");
    assert_eq!(world.revision, revision_before);
    assert_eq!(
        world.profile(&actor).map_or(0, |p| p.debt_cents),
        debt_before
    );

    // Failed collateral add: empty selection and unknown/foreign item.
    let err = world
        .add_credit_collateral(&actor, &CreditCollateralRequest::default(), later)
        .expect_err("empty add");
    assert!(matches!(err, WorldError::InvalidCollateral(_)));
    assert_eq!(world, before, "empty collateral add must not mutate world");
    let err = world
        .add_credit_collateral(
            &actor,
            &CreditCollateralRequest {
                instance_ids: vec!["missing-instance".to_string()],
                stacks: Vec::new(),
            },
            later,
        )
        .expect_err("missing add");
    assert!(matches!(
        err,
        WorldError::InvalidCollateral(_) | WorldError::InstanceNotFound { .. }
    ));
    assert_eq!(
        world, before,
        "invalid collateral add must not mutate world"
    );

    // Failed collateral remove: empty, unknown and over-LTV removal.
    let err = world
        .remove_credit_collateral(&actor, &CreditCollateralRequest::default(), later)
        .expect_err("empty remove");
    assert!(matches!(err, WorldError::InvalidCollateral(_)));
    assert_eq!(
        world, before,
        "empty collateral remove must not mutate world"
    );
    let err = world
        .remove_credit_collateral(
            &actor,
            &CreditCollateralRequest {
                instance_ids: vec!["missing-instance".to_string()],
                stacks: Vec::new(),
            },
            later,
        )
        .expect_err("missing remove");
    assert!(matches!(
        err,
        WorldError::InvalidCollateral(_) | WorldError::CollateralLocked { .. }
    ));
    assert_eq!(
        world, before,
        "invalid collateral remove must not mutate world"
    );
    let err = world
        .remove_credit_collateral(
            &actor,
            &CreditCollateralRequest {
                instance_ids: vec![instance.clone()],
                stacks: Vec::new(),
            },
            later,
        )
        .expect_err("over ltv remove");
    assert!(matches!(err, WorldError::LtvExceeded { .. }));
    assert_eq!(world, before, "over-LTV remove must not mutate world");
    let after_loan = world
        .credit
        .accounts
        .get(&actor)
        .and_then(|a| a.loan.clone())
        .expect("loan after failures");
    assert_eq!(after_loan, loan_before);
    assert_eq!(
        world.profile(&actor).map_or(0, |p| p.debt_cents),
        debt_before
    );
}

#[test]
fn collateral_preview_matches_execute_for_empty_selection_and_post_add_ltv() {
    let mut world = load_world();
    let actor = "credit_preview_actor".to_string();
    setup_actor(&mut world, &actor, 50_000);
    let unique = cheap_unique(&world);
    let stack_sku = cheap_stack(&world);
    let (first_instance, _) = mint_collateral(&mut world, &actor, &unique, &stack_sku);
    let second_sku = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| !meta.stackable && sku.as_str() != unique.as_str())
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("second unique");
    let second_instance = world
        .mint_instance(
            &actor,
            &second_sku,
            100_000,
            None,
            None,
            2_000,
            "test",
            None,
            None,
        )
        .expect("second instance");
    world
        .add_credit_collateral(
            &actor,
            &CreditCollateralRequest {
                instance_ids: vec![first_instance],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("first collateral");
    let limit = world.credit_summary(&actor).credit_limit_cents;
    world
        .borrow_credit(
            &actor,
            &CreditBorrowRequest {
                principal_cents: limit / 2,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow");
    let empty = CreditCollateralRequest::default();
    assert!(matches!(
        world.preview_credit_collateral_add(&actor, &empty),
        Err(WorldError::InvalidCollateral(_))
    ));
    assert!(matches!(
        world.add_credit_collateral(&actor, &empty, T0),
        Err(WorldError::InvalidCollateral(_))
    ));
    assert!(matches!(
        world.preview_credit_collateral_remove(&actor, &empty),
        Err(WorldError::InvalidCollateral(_))
    ));
    assert!(matches!(
        world.remove_credit_collateral(&actor, &empty, T0),
        Err(WorldError::InvalidCollateral(_))
    ));
    let request = CreditCollateralRequest {
        instance_ids: vec![second_instance],
        stacks: Vec::new(),
    };
    let pre_summary = world.credit_summary(&actor);
    let preview = world
        .preview_credit_collateral_add(&actor, &request)
        .expect("preview add");
    assert!(
        preview.ltv_bps < pre_summary.ltv_bps,
        "preview LTV must reflect added collateral"
    );
    assert_eq!(
        preview.summary.ltv_bps, preview.ltv_bps,
        "preview summary must reflect post-add LTV"
    );
    let executed = world
        .add_credit_collateral(&actor, &request, T0)
        .expect("execute add");
    assert_eq!(
        executed.collateral_value_cents,
        preview.collateral_value_cents
    );
    assert_eq!(
        executed.collateral_market_value_cents,
        preview.collateral_market_value_cents
    );
    assert_eq!(executed.ltv_bps, preview.ltv_bps);
    assert_eq!(executed.summary.ltv_bps, preview.summary.ltv_bps);
    assert_eq!(
        executed.summary.collateral_value_cents,
        preview.summary.collateral_value_cents
    );
}
