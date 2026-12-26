//! Task 10 Credit / Inventory Lombard tests: accounting identities, LTV and
//! house budget, collateral blocking everywhere, interest accrual/catch-up,
//! margin call/grace/cure, liquidation prints/refund/bad debt, Net Worth and
//! League hooks, and bot limits.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, LockKind, LockScope, TradePlatform, Venue, Wallet};
use engine::WorldError;
use engine::credit::{
    COLLATERAL_MARKER, CreditBorrowRequest, CreditCollateralRequest, CreditRepayRequest,
    HOUSE_LIQUIDATION_ACTOR,
};
use engine::inventory::{MoveInventoryRequest, StackMoveRequest};
use engine::items::stickers::{StickerCraftRequest, StickerLineRequest};
use engine::items::tradeup::TradeUpRequest;
use engine::lots::CreateBundleRequest;
use engine::quiet::QuietDealRequest;
use engine::vault::{BuybackLineRequest, BuybackRequest};
use engine::venues::StackLine;
use engine::wanted::WantedAdRequest;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const DAY: i64 = 86_400_000;

fn load_world() -> World {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    world.world_time_ms = T0;
    world.bots.initialized = true;
    world.bots.bots.clear();
    world
}

fn setup_actor(world: &mut World, actor: &str, vault_cents: i64) {
    let account = world
        .venue_accounts
        .accounts
        .entry(actor.to_string())
        .or_default();
    account.vault_cents = vault_cents;
    account.market_cents = 100_000;
    world.market.actor_cash.insert(actor.to_string(), 100_000);
}

fn cheap_unique(world: &World) -> String {
    let mut list: Vec<(i64, String)> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
        .map(|(sku, meta)| (meta.seed_price_cents, sku.clone()))
        .collect();
    list.sort();
    list[0].1.clone()
}

fn cheap_stack(world: &World) -> String {
    let mut list: Vec<(i64, String)> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable && meta.seed_price_cents >= 500)
        .map(|(sku, meta)| (meta.seed_price_cents, sku.clone()))
        .collect();
    list.sort();
    list[0].1.clone()
}

fn mint_collateral(
    world: &mut World,
    actor: &str,
    sku_unique: &str,
    sku_stack: &str,
) -> (String, String) {
    let instance = world
        .mint_instance(
            actor, sku_unique, 100_000, None, None, 10_000, "test", None, None,
        )
        .expect("instance");
    let stack = world
        .mint_stack(actor, sku_stack, 10, 20_000, "test", None, None)
        .expect("stack");
    (instance, stack)
}

fn crash_fvm(world: &mut World, sku: &str, factor_bps: i64) {
    if let Some(state) = world.market.skus.get_mut(sku) {
        let new_ref =
            engine::valuation::mul_div_sat(state.reference_price_cents, factor_bps, 10_000).max(1);
        state.reference_price_cents = new_ref;
        state.reference_anchor_cents = new_ref;
        let new_fvm = engine::valuation::mul_div_sat(state.fvm_cents, factor_bps, 10_000).max(1);
        state.fvm_cents = new_fvm;
        state.fvm_tick_start_cents = new_fvm;
    }
}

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
fn interest_accrual_is_deterministic_and_catchup_equals_live() {
    let mut live = load_world();
    let actor = live
        .create_profile("Accrual", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    if let Some(profile) = live.profile_mut(&actor) {
        profile.balances.vault_cents = 100_000;
        profile.balances.market_cents = 100_000;
    }
    let unique = cheap_unique(&live);
    let stack_sku = cheap_stack(&live);
    let (instance, _) = mint_collateral(&mut live, &actor, &unique, &stack_sku);
    live.add_credit_collateral(
        &actor,
        &CreditCollateralRequest {
            instance_ids: vec![instance],
            stacks: vec![StackLine {
                sku: stack_sku,
                qty: 5,
            }],
        },
        T0,
    )
    .expect("collateral");
    let limit = live.credit_summary(&actor).credit_limit_cents;
    let principal = (limit / 2).max(1_000);
    live.borrow_credit(
        &actor,
        &CreditBorrowRequest {
            principal_cents: principal,
            ..Default::default()
        },
        T0,
    )
    .expect("borrow");
    let mut catchup = live.clone();
    live.advance_ticks(288);
    let rate = live.rules.credit.daily_rate_bps("standard");
    let expected_interest = engine::valuation::mul_div_sat(principal, rate, 10_000);
    let live_loan = live.credit_summary(&actor).loan.expect("loan");
    assert_eq!(live_loan.accrued_interest_cents, expected_interest);
    assert_eq!(live_loan.debt_cents, principal + expected_interest);
    // Catch-up via deferred session exactly x1 equals live.
    catchup.last_clock_real_ms = T0;
    catchup.world_time_ms = T0;
    let (session, _) = catchup
        .select_session_deferred(&actor, false, T0 + DAY)
        .expect("deferred");
    assert!(session.session.catching_up);
    let report = catchup
        .run_full_deferred_catchup(40, T0 + DAY)
        .expect("report");
    assert_eq!(report.ticks, 288);
    let catchup_loan = catchup.credit_summary(&actor).loan.expect("loan");
    assert_eq!(
        catchup_loan.accrued_interest_cents,
        live_loan.accrued_interest_cents
    );
    assert_eq!(catchup_loan.debt_cents, live_loan.debt_cents);
    assert_eq!(
        catchup.venue_balance(&actor, Wallet::Vault),
        live.venue_balance(&actor, Wallet::Vault)
    );
    assert_eq!(catchup.world_time_ms, live.world_time_ms);
    // Partial repayment pays interest first then principal and cancels penalty.
    let partial_principal = (principal / 2).max(1);
    assert!(partial_principal < principal, "principal {principal}");
    let repay = catchup
        .repay_credit(
            &actor,
            &CreditRepayRequest {
                amount_cents: Some(expected_interest + partial_principal),
            },
            T0 + DAY,
        )
        .expect("partial repay");
    assert_eq!(repay.interest_paid_cents, expected_interest);
    assert_eq!(repay.principal_paid_cents, partial_principal);
    assert!(!repay.loan_closed);
    assert_eq!(repay.payoff_after_cents, principal - partial_principal);
}

#[test]
fn margin_call_grace_cure_liquidation_public_prints_and_no_negative_wallet() {
    let mut world = load_world();
    let actor = "margin_actor".to_string();
    setup_actor(&mut world, &actor, 100_000);
    let unique = cheap_unique(&world);
    let stack_sku = cheap_stack(&world);
    let (instance, _) = mint_collateral(&mut world, &actor, &unique, &stack_sku);
    world
        .add_credit_collateral(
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
        .expect("collateral");
    let summary = world.credit_summary(&actor);
    let principal = summary.collateral_value_cents / 2;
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
    // Ensure market state exists for the unique and crash its FVM to ~75% LTV.
    world.market.ensure_state(&unique).expect("state");
    world.market.ensure_state(&stack_sku).expect("state");
    let current_collateral = world.credit_account_collateral_values(&actor).0;
    // Drop FVM so debt / collateral ~ 70% (margin call, below liquidation 80%).
    let factor =
        engine::valuation::mul_div_sat(principal * 10_000 / 7_000, 10_000, current_collateral)
            .clamp(1, 9_999);
    crash_fvm(&mut world, &unique, factor);
    crash_fvm(&mut world, &stack_sku, factor);
    world.on_credit_tick(T0 + 300_000);
    let summary = world.credit_summary(&actor);
    let loan = summary.loan.expect("loan");
    assert!(
        loan.ltv_bps >= 6_500 && loan.ltv_bps < 8_000,
        "ltv {}",
        loan.ltv_bps
    );
    assert!(loan.margin_called_at_ms.is_some());
    assert!(loan.grace_active);
    // Cure by adding another stack of collateral or repaying part of principal.
    world
        .mint_stack(&actor, &stack_sku, 20, 0, "test", None, None)
        .expect("stack2");
    world
        .add_credit_collateral(
            &actor,
            &CreditCollateralRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 20,
                }],
            },
            T0 + 300_000,
        )
        .expect("add cure");
    world.on_credit_tick(T0 + 600_000);
    let cured = world.credit_summary(&actor);
    let cured_loan = cured.loan.clone().expect("loan");
    assert!(cured_loan.margin_called_at_ms.is_none());
    assert!(cured_loan.ltv_bps < 6_500);
    let cured_notes = world
        .credit_history(&actor)
        .into_iter()
        .filter(|entry| entry.kind == "margin_cure")
        .count();
    assert_eq!(cured_notes, 1);

    // Now crash hard again to 90% LTV -> immediate liquidation with public
    // LIQUIDATION prints, debt repaid, remaining collateral released and no
    // negative wallet balance.
    let collateral_now = world.credit_account_collateral_values(&actor).0;
    let debt_now = cured.loan.as_ref().map_or(0, |loan| loan.debt_cents);
    let factor2 = engine::valuation::mul_div_sat(debt_now * 10_000 / 9_000, 10_000, collateral_now)
        .clamp(1, 9_999);
    crash_fvm(&mut world, &unique, factor2);
    crash_fvm(&mut world, &stack_sku, factor2);
    let balance_before = world.venue_balance(&actor, Wallet::Vault);
    let debt_before = world.credit_summary(&actor).loan.expect("loan").debt_cents;
    let tape_before = world.tape_query(&engine::tape::TapeFilter::default()).total;
    world.on_credit_tick(T0 + 900_000);
    assert!(world.credit_summary(&actor).loan.is_none());
    assert!(world.credit.total_liquidations >= 1);
    assert_eq!(world.credit.total_bad_debt_cents, 0);
    let liquidation_prints: Vec<_> = world
        .tape
        .entries
        .iter()
        .filter(|entry| entry.venue == Venue::Liquidation && entry.seller_id == actor)
        .collect();
    assert!(!liquidation_prints.is_empty());
    assert!(world.tape_query(&engine::tape::TapeFilter::default()).total > tape_before);
    for entry in &liquidation_prints {
        assert_eq!(entry.buyer_id, HOUSE_LIQUIDATION_ACTOR);
        assert!(entry.unit_price_cents > 0);
        assert_eq!(
            world
                .vault_effective_sku_state(&entry.sku)
                .buyback_pressure_bps,
            0,
            "liquidation prints must not add buyback pressure"
        );
    }
    let balance_after = world.venue_balance(&actor, Wallet::Vault);
    assert!(balance_after >= 0);
    // Proceeds covered debt: either refund (balance up) or exact; collateral
    // not sold is returned (collateral marker cleared).
    assert_eq!(world.credit_account_collateral_values(&actor).0, 0);
    assert!(
        world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == actor)
            .all(|stack| stack.collateral_id.is_none())
    );
    assert!(
        world
            .inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == actor)
            .all(|instance| instance.collateral_id.is_none())
    );
    let _ = debt_before;
    let _ = balance_before;
    let history = world.credit_history(&actor);
    assert!(history.iter().any(|entry| entry.kind == "liquidation"));
}

#[test]
fn liquidation_shortfall_is_house_bad_debt_not_negative_wallet() {
    let mut world = load_world();
    let actor = "bad_debt_actor".to_string();
    setup_actor(&mut world, &actor, 50_000);
    let unique = cheap_unique(&world);
    let stack_sku = cheap_stack(&world);
    let (instance, _) = mint_collateral(&mut world, &actor, &unique, &stack_sku);
    world
        .add_credit_collateral(
            &actor,
            &CreditCollateralRequest {
                instance_ids: vec![instance],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("collateral");
    let limit = world.credit_summary(&actor).credit_limit_cents;
    let principal = limit * 9 / 10;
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
    world.market.ensure_state(&unique).expect("state");
    crash_fvm(&mut world, &unique, 1_000); // 90% crash -> liquidation shortfall
    let balance = world.venue_balance(&actor, Wallet::Vault);
    world.on_credit_tick(T0 + 300_000);
    assert!(world.credit.total_bad_debt_cents > 0);
    assert_eq!(world.credit_summary(&actor).loan, None);
    assert!(world.venue_balance(&actor, Wallet::Vault) >= 0);
    assert!(world.venue_balance(&actor, Wallet::Vault) <= balance + principal);
}

#[test]
fn debt_net_worth_league_hooks_and_bot_limits() {
    let mut world = load_world();
    let profile = world
        .create_profile("Lombard", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.join_league(&profile, T0).expect("join");
    world.refresh_league_current_snapshot(&profile, T0);
    let start_snapshot = world.leagues.league.memberships[&profile]
        .current
        .clone()
        .expect("snapshot");
    let unique = cheap_unique(&world);
    let instance = world
        .mint_instance(
            &profile, &unique, 100_000, None, None, 10_000, "test", None, None,
        )
        .expect("inst");
    world
        .add_credit_collateral(
            &profile,
            &CreditCollateralRequest {
                instance_ids: vec![instance],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("collateral");
    world.refresh_profile_inventory_fvm(&profile).expect("fvm");
    let ext_before = world
        .profile(&profile)
        .expect("profile")
        .external_inflow_cents;
    let nw_before = world.profile(&profile).expect("profile").net_worth_cents();
    let limit = world.credit_summary(&profile).credit_limit_cents;
    let principal = limit / 2;
    let borrowed = world
        .borrow_credit(
            &profile,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow");
    let profile_after = world.profile(&profile).expect("profile").clone();
    assert_eq!(profile_after.external_inflow_cents, ext_before);
    assert_eq!(profile_after.debt_cents, principal);
    assert_eq!(
        profile_after.net_worth_cents(),
        nw_before - borrowed.origination_fee_cents,
        "borrow adds cash+debt net of origination fee while collateral stays in assets"
    );
    let end_nw = world.league_profile_net_worth_cents(&profile);
    let external_delta = world.league_profile_external_inflows_cents(&profile)
        - start_snapshot.external_inflow_cents;
    assert_eq!(external_delta, 0);
    let score = engine::world_events::leagues::league_score_cents(
        end_nw - start_snapshot.net_worth_cents,
        external_delta,
    );
    assert_eq!(score, end_nw - start_snapshot.net_worth_cents);

    // Bot actor obeys same limits and can borrow/repay within LTV.
    let bot = "bot_lombard_test".to_string();
    setup_actor(&mut world, &bot, 50_000);
    let bot_unique = cheap_unique(&world);
    let bot_instance = world
        .mint_instance(
            &bot,
            &bot_unique,
            100_000,
            None,
            None,
            10_000,
            "test",
            None,
            None,
        )
        .expect("bot inst");
    world
        .add_credit_collateral(
            &bot,
            &CreditCollateralRequest {
                instance_ids: vec![bot_instance],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("bot collateral");
    let bot_limit = world.credit_summary(&bot).credit_limit_cents;
    let err = world
        .borrow_credit(
            &bot,
            &CreditBorrowRequest {
                principal_cents: bot_limit + 1,
                ..Default::default()
            },
            T0,
        )
        .expect_err("bot ltv");
    assert!(matches!(err, WorldError::LtvExceeded { .. }));
    let bot_loan = world
        .borrow_credit(
            &bot,
            &CreditBorrowRequest {
                principal_cents: bot_limit / 2,
                ..Default::default()
            },
            T0,
        )
        .expect("bot borrow");
    assert!(bot_loan.loan.principal_cents <= bot_limit);
    assert!(world.venue_balance(&bot, Wallet::Vault) >= 0);
    world
        .repay_credit(&bot, &CreditRepayRequest { amount_cents: None }, T0)
        .expect("bot repay");
    assert!(world.credit_summary(&bot).loan.is_none());
}

#[test]
fn collateral_blocked_in_all_requested_paths_with_specific_errors() {
    use domain::enums::ContactId;
    use domain::enums::Difficulty;

    let mut world = load_world();
    let alice = world
        .create_profile("Blocked Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    if let Some(profile) = world.profile_mut(&alice) {
        profile.balances.vault_cents = 200_000;
        profile.balances.market_cents = 200_000;
        let cipher = profile
            .contacts
            .get_mut(&ContactId::CipherNowak)
            .expect("cipher");
        cipher.unlocked = true;
        cipher.level = 1;
    }
    let unique = cheap_unique(&world);
    let stack_sku = cheap_stack(&world);
    let container = world
        .catalog
        .skus
        .keys()
        .find(|sku| world.catalog.container_by_sku(sku).is_some())
        .cloned()
        .expect("container");
    let (instance, _) = mint_collateral(&mut world, &alice, &unique, &stack_sku);
    let container_stack = world
        .mint_stack(&alice, &container, 2, 100, "test", None, None)
        .expect("container stack");
    world
        .add_credit_collateral(
            &alice,
            &CreditCollateralRequest {
                instance_ids: vec![instance.clone()],
                stacks: vec![
                    StackLine {
                        sku: stack_sku.clone(),
                        qty: 10,
                    },
                    StackLine {
                        sku: container.clone(),
                        qty: 2,
                    },
                ],
            },
            T0,
        )
        .expect("collateral");

    // Containers: preview reason + execution CollateralLocked.
    let container_request = engine::items::containers::ContainerOpenRequest {
        sku: container.clone(),
        qty: Some(1),
        all_possible: None,
    };
    let preview = world
        .preview_container_open(&alice, &container_request)
        .expect("preview");
    assert!(!preview.can_open);
    assert_eq!(preview.reason.as_deref(), Some("collateral_locked"));
    let err = world
        .open_containers(&alice, &container_request, T0)
        .expect_err("container blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );

    // Exchange instances + stacks.
    for request in [
        engine::exchange::ExchangeOfferRequest {
            partner_id: "trade_desk".to_string(),
            give_instances: vec![instance.clone()],
            ..Default::default()
        },
        engine::exchange::ExchangeOfferRequest {
            partner_id: "trade_desk".to_string(),
            give_stacks: vec![StackLine {
                sku: stack_sku.clone(),
                qty: 1,
            }],
            ..Default::default()
        },
    ] {
        let err = world
            .create_exchange_offer(&alice, &request, T0)
            .expect_err("exchange blocked");
        assert!(
            matches!(err, WorldError::CollateralLocked { .. }),
            "{err:?}"
        );
    }

    // Quiet Desk instances + stacks.
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .id
        .clone();
    for request in [
        QuietDealRequest {
            counterparty_id: Some(cp.clone()),
            give_instances: vec![instance.clone()],
            ..Default::default()
        },
        QuietDealRequest {
            counterparty_id: Some(cp),
            give_stacks: vec![StackLine {
                sku: stack_sku.clone(),
                qty: 1,
            }],
            ..Default::default()
        },
    ] {
        let err = world
            .preview_quiet_deal(&alice, &request)
            .expect_err("quiet blocked");
        assert!(
            matches!(err, WorldError::CollateralLocked { .. }),
            "{err:?}"
        );
    }

    // Lockers (instances and stacks).
    let collateral_stack_id = world
        .credit
        .accounts
        .get(&alice)
        .and_then(|account| account.collateral_stacks.first().cloned())
        .expect("collateral stack id");
    let err = world
        .move_inventory(
            &alice,
            &MoveInventoryRequest {
                instance_ids: vec![instance.clone()],
                stacks: Vec::new(),
                locker_id: Some("locker_1".to_string()),
            },
        )
        .expect_err("instance locker blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );
    let err = world
        .move_inventory(
            &alice,
            &MoveInventoryRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackMoveRequest {
                    stack_id: collateral_stack_id,
                    qty: Some(1),
                }],
                locker_id: Some("locker_1".to_string()),
            },
        )
        .expect_err("stack locker blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );

    // Wanted Board fulfillment (instance + stack).
    setup_actor(&mut world, "blocked_buyer", 500_000);
    let wanted_instance = world
        .create_actor_wanted_ad(
            "blocked_buyer",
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
        .expect("wanted instance");
    let err = world
        .fulfill_wanted_ad_as(
            &alice,
            &wanted_instance.id,
            &engine::wanted::WantedFulfillRequest {
                instance_ids: vec![instance.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect_err("wanted instance blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );
    let wanted_stack = world
        .create_actor_wanted_ad(
            "blocked_buyer",
            &WantedAdRequest {
                criteria: engine::wanted::WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..Default::default()
                },
                quantity: 1,
                price_per_unit_cents: 500,
                partial_fill: false,
                duration_ms: None,
                title: String::new(),
            },
            T0,
        )
        .expect("wanted stack");
    let err = world
        .fulfill_wanted_ad_as(
            &alice,
            &wanted_stack.id,
            &engine::wanted::WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
            },
            T0,
        )
        .expect_err("wanted stack blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );

    // Lot House bundle creation (instance + stack).
    for request in [
        CreateBundleRequest {
            title: "blocked".to_string(),
            description: "blocked".to_string(),
            instances: vec![instance.clone()],
            stacks: Vec::new(),
            price_cents: 1_000,
            duration_days: 1,
        },
        CreateBundleRequest {
            title: "blocked".to_string(),
            description: "blocked".to_string(),
            instances: Vec::new(),
            stacks: vec![StackLine {
                sku: stack_sku.clone(),
                qty: 1,
            }],
            price_cents: 1_000,
            duration_days: 1,
        },
    ] {
        let err = world
            .create_bundle_lot(&alice, &request, T0)
            .expect_err("lot blocked");
        assert!(
            matches!(err, WorldError::CollateralLocked { .. }),
            "{err:?}"
        );
    }

    // Trade-up + sticker craft.
    let err = world
        .preview_trade_up(
            &alice,
            &TradeUpRequest {
                instance_ids: vec![instance.clone()],
            },
        )
        .expect_err("tradeup blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );
    let err = world
        .preview_sticker_craft(
            &alice,
            &instance,
            &StickerCraftRequest {
                stickers: vec![StickerLineRequest {
                    sku: stack_sku,
                    qty: 1,
                }],
            },
        )
        .expect_err("sticker blocked");
    assert!(
        matches!(err, WorldError::CollateralLocked { .. }),
        "{err:?}"
    );
    let _ = container_stack;
}

#[test]
fn grace_expiry_liquidates_and_refunds_exact_proceeds() {
    let mut world = load_world();
    let actor = "grace_refund_actor".to_string();
    setup_actor(&mut world, &actor, 100_000);
    let unique = cheap_unique(&world);
    let stack_sku = cheap_stack(&world);
    let (instance, _) = mint_collateral(&mut world, &actor, &unique, &stack_sku);
    world
        .add_credit_collateral(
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
        .expect("collateral");
    let summary = world.credit_summary(&actor);
    let principal = summary.credit_limit_cents / 2;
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
    world.market.ensure_state(&unique).expect("state");
    world.market.ensure_state(&stack_sku).expect("state");
    let coll = world.credit_account_collateral_values(&actor).0;
    let factor =
        engine::valuation::mul_div_sat(principal * 10_000 / 7_000, 10_000, coll).clamp(1, 9_999);
    crash_fvm(&mut world, &unique, factor);
    crash_fvm(&mut world, &stack_sku, factor);
    let margin_tick = T0 + 300_000;
    world.on_credit_tick(margin_tick);
    let loan = world.credit_summary(&actor).loan.expect("loan");
    assert!(loan.margin_deadline_ms.is_some());
    assert!(
        world
            .credit_history(&actor)
            .iter()
            .any(|entry| entry.kind == "margin_call")
    );
    let deadline = loan.margin_deadline_ms.expect("deadline");
    assert!(deadline > margin_tick);
    world.credit_sync_actor(&actor, deadline);
    let debt = world.credit_summary(&actor).loan.expect("loan").debt_cents;
    let balance_before = world.venue_balance(&actor, Wallet::Vault);
    let tape_before = world.tape.entries.len();
    world.on_credit_tick(deadline);
    assert!(world.credit_summary(&actor).loan.is_none());
    let prints: Vec<_> = world
        .tape
        .entries
        .iter()
        .skip(tape_before)
        .filter(|entry| entry.venue == Venue::Liquidation && entry.seller_id == actor)
        .collect();
    assert!(!prints.is_empty(), "grace expiry must liquidate collateral");
    let proceeds: i64 = prints.iter().map(|entry| entry.gross_cents).sum();
    let refund = proceeds.saturating_sub(debt);
    assert_eq!(
        world.venue_balance(&actor, Wallet::Vault),
        balance_before + refund,
        "excess proceeds must be refunded exactly"
    );
    assert_eq!(world.credit.total_bad_debt_cents, 0);
    assert_eq!(world.credit_account_collateral_values(&actor).0, 0);
}

#[test]
fn repeated_tiny_repayments_do_not_reset_margin_grace() {
    let mut world = load_world();
    let actor = "grace_repay_actor".to_string();
    setup_actor(&mut world, &actor, 150_000);
    let unique = cheap_unique(&world);
    let stack_sku = cheap_stack(&world);
    let (instance, _) = mint_collateral(&mut world, &actor, &unique, &stack_sku);
    world
        .add_credit_collateral(
            &actor,
            &CreditCollateralRequest {
                instance_ids: vec![instance],
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 10,
                }],
            },
            T0,
        )
        .expect("collateral");
    let summary = world.credit_summary(&actor);
    let principal = summary.credit_limit_cents / 2;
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
    world.market.ensure_state(&unique).expect("state");
    world.market.ensure_state(&stack_sku).expect("state");
    let coll = world.credit_account_collateral_values(&actor).0;
    let factor =
        engine::valuation::mul_div_sat(principal * 10_000 / 7_000, 10_000, coll).clamp(1, 9_999);
    crash_fvm(&mut world, &unique, factor);
    crash_fvm(&mut world, &stack_sku, factor);
    let call_tick = T0 + 300_000;
    world.on_credit_tick(call_tick);
    let deadline = world
        .credit_summary(&actor)
        .loan
        .expect("loan")
        .margin_deadline_ms
        .expect("deadline");
    for step in 1..=3i64 {
        world
            .repay_credit(
                &actor,
                &CreditRepayRequest {
                    amount_cents: Some(1),
                },
                call_tick + step * 300_000,
            )
            .expect("tiny repay");
        let loan = world.credit_summary(&actor).loan.expect("loan");
        assert_eq!(loan.margin_deadline_ms, Some(deadline));
        assert!(loan.margin_called_at_ms.is_some());
    }
    world.on_credit_tick(deadline);
    assert!(
        world.credit_summary(&actor).loan.is_none(),
        "original grace deadline must still liquidate"
    );
}

#[test]
fn effective_now_accrues_interest_and_syncs_profile_debt() {
    use domain::enums::Difficulty;
    let mut world = load_world();
    let profile = world
        .create_profile("Accrual Now", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    if let Some(p) = world.profile_mut(&profile) {
        p.balances.vault_cents = 500_000;
        p.balances.market_cents = 100_000;
    }
    let unique = cheap_unique(&world);
    let instance = world
        .mint_instance(
            &profile, &unique, 100_000, None, None, 10_000, "test", None, None,
        )
        .expect("instance");
    world
        .add_credit_collateral(
            &profile,
            &CreditCollateralRequest {
                instance_ids: vec![instance],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("collateral");
    let limit = world.credit_summary(&profile).credit_limit_cents;
    let principal = limit / 2;
    world
        .borrow_credit(
            &profile,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow");
    let later = T0 + DAY;
    let rate = world.rules.credit.daily_rate_bps("standard");
    let expected_interest = principal.saturating_mul(rate) / 10_000;
    let preview = world
        .preview_credit_repay_with_now(&profile, &CreditRepayRequest { amount_cents: None }, later)
        .expect("preview at later");
    assert_eq!(preview.accrued_interest_cents, expected_interest);
    assert_eq!(preview.payoff_cents, principal + expected_interest);
    // Preview must not mutate; explicit sync persists Profile debt for net worth.
    assert_eq!(
        world.profile(&profile).expect("profile").debt_cents,
        principal
    );
    world.credit_sync_actor(&profile, later);
    assert_eq!(
        world.profile(&profile).expect("profile").debt_cents,
        principal + expected_interest
    );
    let repaid = world
        .repay_credit(&profile, &CreditRepayRequest { amount_cents: None }, later)
        .expect("repay later");
    assert_eq!(repaid.interest_paid_cents, expected_interest);
    assert!(repaid.loan_closed);
    assert_eq!(world.profile(&profile).expect("profile").debt_cents, 0);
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

#[test]
fn mixed_lock_same_sku_collateral_preserves_per_lot_metadata_through_pledge_remove_release() {
    let mut world = load_world();
    let actor = "mixed_lock_actor";
    setup_actor(&mut world, actor, 100_000);
    let stack_sku = cheap_stack(&world);
    let unlock = T0 + 10 * DAY;
    // First stack is unlocked (and gets the lower id, so the pledge planner
    // takes it first); second stack carries a Platform2 Market-blocking lock.
    let first_id = world
        .mint_stack(actor, &stack_sku, 2, 200, "test", None, None)
        .expect("first stack");
    let second_id = world
        .mint_stack_scoped(
            actor,
            &stack_sku,
            3,
            300,
            "vault",
            Some(unlock),
            Some(LockKind::Reward),
            LockScope::Market,
        )
        .expect("market locked stack");
    assert!(first_id < second_id);
    let request = CreditCollateralRequest {
        instance_ids: Vec::new(),
        stacks: vec![StackLine {
            sku: stack_sku.clone(),
            qty: 5,
        }],
    };
    world
        .add_credit_collateral(actor, &request, T0)
        .expect("mixed pledge");
    let collateral_ids = world
        .credit
        .accounts
        .get(actor)
        .expect("credit account")
        .collateral_stacks
        .clone();
    assert_eq!(collateral_ids.len(), 2);
    let mut saw_unlocked_lot = false;
    let mut saw_market_lot = false;
    for id in &collateral_ids {
        let stack = world.inventory.stacks.get(id).expect("collateral stack");
        assert!(stack.is_collateral());
        if stack.qty == 2 {
            assert_eq!(stack.unlock_at_ms, None);
            assert_eq!(stack.lock_kind, None);
            assert_eq!(stack.lock_scope, LockScope::Both);
            saw_unlocked_lot = true;
        } else {
            assert_eq!(stack.qty, 3);
            assert_eq!(stack.unlock_at_ms, Some(unlock));
            assert_eq!(stack.lock_kind, Some(LockKind::Reward));
            assert_eq!(stack.lock_scope, LockScope::Market);
            saw_market_lot = true;
        }
    }
    assert!(saw_unlocked_lot && saw_market_lot);

    // Partial collateral removal splits the first (unlocked) lot and must
    // preserve each lot's own metadata.
    let removed = world
        .remove_credit_collateral(
            actor,
            &CreditCollateralRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
            },
            T0,
        )
        .expect("partial remove");
    assert_eq!(removed.added_or_removed_stacks.len(), 1);
    let freed = world
        .inventory
        .stacks
        .get(&removed.added_or_removed_stacks[0])
        .expect("freed stack");
    assert!(!freed.is_collateral());
    assert_eq!(freed.qty, 1);
    assert_eq!(freed.unlock_at_ms, None);
    assert_eq!(freed.lock_kind, None);
    assert_eq!(freed.lock_scope, LockScope::Both);
    let remaining_market_lot = collateral_ids
        .iter()
        .map(|id| world.inventory.stacks.get(id).expect("collateral"))
        .find(|stack| stack.qty == 3)
        .expect("market locked collateral lot");
    assert_eq!(remaining_market_lot.unlock_at_ms, Some(unlock));
    assert_eq!(remaining_market_lot.lock_kind, Some(LockKind::Reward));
    assert_eq!(remaining_market_lot.lock_scope, LockScope::Market);

    // Release all remaining collateral; the exact lock records survive.
    world
        .remove_credit_collateral(
            actor,
            &CreditCollateralRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 4,
                }],
            },
            T0,
        )
        .expect("release remaining collateral");
    let free_stacks: Vec<_> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == actor && stack.sku == stack_sku)
        .collect();
    let unlocked_qty: u64 = free_stacks
        .iter()
        .filter(|stack| {
            stack.lock_scope == LockScope::Both
                && stack.lock_kind.is_none()
                && stack.unlock_at_ms.is_none()
        })
        .map(|stack| stack.qty)
        .sum();
    let market_locked_qty: u64 = free_stacks
        .iter()
        .filter(|stack| {
            stack.lock_scope == LockScope::Market
                && stack.lock_kind == Some(LockKind::Reward)
                && stack.unlock_at_ms == Some(unlock)
        })
        .map(|stack| stack.qty)
        .sum();
    assert_eq!(unlocked_qty, 2);
    assert_eq!(market_locked_qty, 3);
    assert_eq!(free_stacks.iter().map(|stack| stack.qty).sum::<u64>(), 5);
    assert!(free_stacks.iter().all(|stack| !stack.is_collateral()));
    // Market planning can only consume the 2 unlocked units; trying to sell 3
    // would select the locked lot and must report ItemLocked, never bypass.
    match world
        .plan_sell_for(TradePlatform::Market, actor, &stack_sku, true, 3, None)
        .expect_err("market lock preserved after collateral release")
    {
        WorldError::ItemLocked { unlock_at_ms, .. } => assert_eq!(unlock_at_ms, unlock),
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(
        world
            .plan_sell_for(TradePlatform::Market, actor, &stack_sku, true, 2, None)
            .is_ok()
    );
}

#[test]
fn mixed_lock_collateral_liquidation_preserves_remaining_locks_and_house_acquisition_scope() {
    let mut world = load_world();
    let actor = "mixed_liq_actor";
    setup_actor(&mut world, actor, 100_000);
    let stack_sku = cheap_stack(&world);
    let unlock = T0 + 10 * DAY;
    let first_id = world
        .mint_stack(actor, &stack_sku, 10, 1_000, "test", None, None)
        .expect("unlocked stack");
    let second_id = world
        .mint_stack_scoped(
            actor,
            &stack_sku,
            10,
            1_000,
            "vault",
            Some(unlock),
            Some(LockKind::Reward),
            LockScope::Market,
        )
        .expect("market locked stack");
    assert!(first_id < second_id);
    world
        .add_credit_collateral(
            actor,
            &CreditCollateralRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 20,
                }],
            },
            T0,
        )
        .expect("pledge mixed stacks");
    let summary = world.credit_summary(actor);
    let principal = (summary.credit_limit_cents / 2).max(1_000);
    world
        .borrow_credit(
            actor,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow");
    world.market.ensure_state(&stack_sku).expect("market state");
    let collateral_now = world.credit_account_collateral_values(actor).0;
    let factor = engine::valuation::mul_div_sat(principal * 10_000 / 9_000, 10_000, collateral_now)
        .clamp(1, 9_999);
    crash_fvm(&mut world, &stack_sku, factor);
    world.on_credit_tick(T0 + 300_000);
    assert!(world.credit_summary(actor).loan.is_none());
    assert_eq!(world.credit_account_collateral_values(actor).0, 0);
    assert!(
        world
            .tape
            .entries
            .iter()
            .any(|entry| entry.venue == Venue::Liquidation && entry.seller_id == actor)
    );
    // Any remaining self-owned collateral stacks must still carry the
    // Platform2 acquisition scope/kind/expiry, never stripped to unlocked.
    let remaining: Vec<_> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == actor && stack.sku == stack_sku)
        .collect();
    let remaining_qty: u64 = remaining.iter().map(|stack| stack.qty).sum();
    assert!(
        remaining_qty > 0,
        "expected partially liquidated locked lot to remain"
    );
    for stack in &remaining {
        assert!(!stack.is_collateral());
        assert_eq!(stack.lock_scope, LockScope::Market);
        assert_eq!(stack.lock_kind, Some(LockKind::Reward));
        assert_eq!(stack.unlock_at_ms, Some(unlock));
    }
    assert!(matches!(
        world.plan_sell_for(TradePlatform::Market, actor, &stack_sku, true, remaining_qty, None),
        Err(WorldError::ItemLocked { unlock_at_ms, .. }) if unlock_at_ms == unlock
    ));
    // Liquidation proceeds into the House Liquidation actor carry a fresh
    // Platform2 acquisition (Market-blocking Purchase) lock.
    let house_stacks: Vec<_> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == HOUSE_LIQUIDATION_ACTOR && stack.sku == stack_sku)
        .collect();
    assert!(house_stacks.iter().map(|stack| stack.qty).sum::<u64>() > 0);
    for stack in house_stacks {
        assert_eq!(stack.source, "liquidation");
        assert_eq!(stack.lock_scope, LockScope::Market);
        assert_eq!(stack.lock_kind, Some(LockKind::Purchase));
        assert!(
            stack
                .unlock_at_ms
                .is_some_and(|until| until > world.world_time_ms)
        );
        assert!(stack.is_locked_for(world.world_time_ms, TradePlatform::Market));
        assert!(!stack.is_locked_for(world.world_time_ms, TradePlatform::NonMarket));
    }
}
