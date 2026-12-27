//! Task T13: agent-to-agent interbank credit, deposits/lending offers,
//! risk-based rates, collateral pledge/release, deterministic accrual,
//! repayment/default/liquidation and conservation.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::content::config::InterbankConfig;
use domain::enums::{Difficulty, Wallet};
use engine::WorldError;
use engine::credit::{
    COLLATERAL_MARKER, INTERBANK_COLLATERAL_MARKER, InterbankDrawRequest, InterbankOfferRequest,
    InterbankRepayRequest,
};
use engine::economy::{
    ExternalFundingKind, fund_external_contribution, money_supply, open_venue_account,
};
use engine::ledger::LedgerKind;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const DAY_MS: i64 = 86_400_000;

fn setup_world() -> World {
    let (mut world, _) = common::market_world(T0);
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world.world_events.content.promo_campaigns.clear();
    world.world_events.content.boom_events.clear();
    world.world_time_ms = T0;
    let cfg = &mut world.rules.credit.interbank;
    cfg.enabled = true;
    cfg.require_collateral = true;
    cfg.min_daily_rate_bps = 10;
    cfg.max_daily_rate_bps = 1_000;
    cfg.max_risk_premium_bps = 300;
    cfg.max_ltv_bps = 6_000;
    cfg.liquidation_ltv_bps = 8_000;
    cfg.max_tenor_days = 30;
    cfg.min_principal_cents = 1_000;
    cfg.max_principal_cents = 1_000_000;
    cfg.house_fee_bps = 0;
    cfg.max_offers_per_lender = 8;
    cfg.max_open_loans_per_lender = 8;
    cfg.max_open_loans_per_borrower = 4;
    world
}

fn add_profile(world: &mut World, name: &str) -> String {
    world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id
}

fn fund_vault(world: &mut World, actor: &str, amount_cents: i64) {
    fund_external_contribution(
        world,
        actor,
        Wallet::Vault,
        amount_cents,
        ExternalFundingKind::ExternalTopUp,
        None,
        "interbank test funding",
        T0,
    )
    .expect("explicit top-up");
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
    list.last().map(|(_, sku)| sku.clone()).expect("unique sku")
}

fn mint_collateral(world: &mut World, actor: &str) -> (String, String, i64) {
    let sku = cheap_unique(world);
    let instance = world
        .mint_instance(actor, &sku, 100_000, None, None, 10_000, "test", None, None)
        .expect("instance");
    let market = world.venue_unit_fvm_cents(&sku, Some(&instance));
    let (collateral_value, _) = world.credit_collateral_value_for_sku(&sku, market);
    (instance, sku, collateral_value)
}

fn assert_conserved(world: &World) {
    let snapshot = money_supply(world);
    assert_eq!(snapshot.conservation_residual_cents, 0);
    assert_eq!(snapshot.external_net_inflow_cents, snapshot.total_cents);
}

#[test]
fn interbank_is_disabled_by_default_without_state_delta() {
    let (mut world, _) = common::market_world(T0);
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 100_000);
    let before = world.clone();
    let err = world
        .open_interbank_offer(
            &lender,
            &InterbankOfferRequest {
                amount_cents: 10_000,
                daily_rate_bps: 100,
                tenor_days: 7,
                max_ltv_bps: None,
            },
            T0,
        )
        .expect_err("disabled interbank must reject offers");
    assert!(matches!(err, WorldError::InterbankDisabled));
    assert_eq!(world, before);
    assert!(world.credit.interbank.is_empty());
    let snapshot = world.to_snapshot_value().expect("snapshot");
    assert!(snapshot["credit"].get("interbank").is_none());
    let _ = borrower;
}

#[test]
fn interbank_offer_draw_accrual_and_repayment_transfer_and_conserve() {
    let mut world = setup_world();
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 500_000);
    let lender_initial = world.venue_balance(&lender, Wallet::Vault);
    let (instance, sku, collateral_value) = mint_collateral(&mut world, &borrower);
    assert!(
        collateral_value > 2_000,
        "collateral value {collateral_value}"
    );
    let principal = (collateral_value * 5_000 / 10_000).min(50_000).max(1_000);

    let offer = world
        .open_interbank_offer(
            &lender,
            &InterbankOfferRequest {
                amount_cents: 100_000,
                daily_rate_bps: 100,
                tenor_days: 10,
                max_ltv_bps: Some(6_000),
            },
            T0,
        )
        .expect("offer");
    assert_eq!(offer.remaining_cents, 100_000);
    assert_eq!(offer.lender_actor, lender);
    assert_eq!(world.venue_balance(&lender, Wallet::Vault), lender_initial);

    let supply_before = money_supply(&world);
    let lender_before = world.venue_balance(&lender, Wallet::Vault);
    let borrower_before = world.venue_balance(&borrower, Wallet::Vault);
    let borrower_net_before = world.agent_financials(&borrower).expect("before fin");

    let loan = world
        .draw_interbank_loan(
            &borrower,
            &InterbankDrawRequest {
                offer_id: offer.id.clone(),
                principal_cents: principal,
                instance_ids: vec![instance.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("draw");
    assert_eq!(loan.principal_cents, principal);
    assert_eq!(loan.lender_actor, lender);
    assert_eq!(loan.borrower_actor, borrower);
    assert_eq!(loan.status, "active");
    assert!(loan.daily_rate_bps >= 100);
    assert_eq!(loan.due_at_ms, T0 + 10 * DAY_MS);
    assert_eq!(
        world.credit.interbank.offers[&offer.id].remaining_cents,
        100_000 - principal
    );
    assert_eq!(
        world.venue_balance(&lender, Wallet::Vault),
        lender_before - principal
    );
    assert_eq!(
        world.venue_balance(&borrower, Wallet::Vault),
        borrower_before + principal
    );
    let supply_after_draw = money_supply(&world);
    assert_eq!(supply_after_draw.total_cents, supply_before.total_cents);
    assert_eq!(supply_after_draw.conservation_residual_cents, 0);
    // Collateral uses the isolated interbank registry/marker, never house
    // credit account collateral lists.
    assert_eq!(
        world.inventory.instances[&instance]
            .collateral_id
            .as_deref(),
        Some(INTERBANK_COLLATERAL_MARKER)
    );
    assert_eq!(world.inventory.instances[&instance].owner_id, borrower);
    assert!(
        world
            .credit
            .accounts
            .get(&borrower)
            .is_none_or(|account| account.collateral_instances.is_empty())
    );
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == borrower
            && entry.kind == LedgerKind::InterbankLending
            && entry.amount_cents == principal
            && entry.reference.as_deref() == Some(loan.id.as_str())
    }));
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == lender
            && entry.kind == LedgerKind::InterbankLending
            && entry.amount_cents == -principal
            && entry.reference.as_deref() == Some(loan.id.as_str())
    }));
    let borrower_net_after = world.agent_financials(&borrower).expect("after fin");
    assert_eq!(
        borrower_net_before.net_worth_cents,
        borrower_net_after.net_worth_cents
    );
    // Interest accrues linearly for one day and transfers borrower -> lender.
    world.world_time_ms = T0 + DAY_MS;
    world.on_interbank_tick(T0 + DAY_MS);
    let expected_interest = principal * loan.daily_rate_bps / 10_000;
    assert!(expected_interest > 0);
    let loan_after = world.credit.interbank.loans[&loan.id].clone();
    assert_eq!(loan_after.accrued_interest_cents, 0);
    assert!(loan_after.total_interest_paid_cents >= expected_interest);
    assert_eq!(
        world.venue_balance(&lender, Wallet::Vault),
        lender_before - principal + expected_interest
    );
    assert_eq!(
        world.venue_balance(&borrower, Wallet::Vault),
        borrower_before + principal - expected_interest
    );
    assert_eq!(
        world.credit.interbank.total_interest_paid_cents,
        expected_interest
    );
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == borrower
            && entry.kind == LedgerKind::InterbankInterest
            && entry.amount_cents == -expected_interest
            && entry.reference.as_deref() == Some(loan.id.as_str())
    }));
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == lender
            && entry.kind == LedgerKind::InterbankInterest
            && entry.amount_cents == expected_interest
            && entry.reference.as_deref() == Some(loan.id.as_str())
    }));
    assert_conserved(&world);

    let borrower_cash = world.venue_balance(&borrower, Wallet::Vault);
    let repaid = world
        .repay_interbank_loan(
            &borrower,
            &InterbankRepayRequest {
                loan_id: loan.id.clone(),
                amount_cents: None,
            },
            T0 + DAY_MS,
        )
        .expect("repay");
    assert_eq!(repaid.status, "repaid");
    assert_eq!(repaid.principal_cents, 0);
    assert_eq!(repaid.accrued_interest_cents, 0);
    assert_eq!(
        world.venue_balance(&lender, Wallet::Vault),
        lender_before + expected_interest
    );
    assert_eq!(
        world.venue_balance(&borrower, Wallet::Vault),
        borrower_cash - principal
    );
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == borrower
            && entry.kind == LedgerKind::InterbankRepayment
            && entry.amount_cents == -principal
            && entry.reference.as_deref() == Some(loan.id.as_str())
    }));
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == lender
            && entry.kind == LedgerKind::InterbankRepayment
            && entry.amount_cents == principal
            && entry.reference.as_deref() == Some(loan.id.as_str())
    }));
    assert_eq!(world.inventory.instances[&instance].collateral_id, None);
    assert_eq!(world.inventory.instances[&instance].owner_id, borrower);
    assert!(
        world
            .credit
            .accounts
            .get(&borrower)
            .is_none_or(|account| account.collateral_instances.is_empty())
    );
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");
    let _ = sku;
}

#[test]
fn interbank_unpaid_interest_is_bounded_and_paid_first_on_repayment() {
    let mut world = setup_world();
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 500_000);
    let (instance, _sku, collateral_value) = mint_collateral(&mut world, &borrower);
    let principal = (collateral_value * 4_000 / 10_000).min(10_000).max(1_000);
    let offer = world
        .open_interbank_offer(
            &lender,
            &InterbankOfferRequest {
                amount_cents: 100_000,
                daily_rate_bps: 500,
                tenor_days: 10,
                max_ltv_bps: Some(6_000),
            },
            T0,
        )
        .expect("offer");
    let loan = world
        .draw_interbank_loan(
            &borrower,
            &InterbankDrawRequest {
                offer_id: offer.id,
                principal_cents: principal,
                instance_ids: vec![instance],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("draw");
    // Drain borrower cash to near zero via explicit transfer to lender.
    let borrower_cash = world.venue_balance(&borrower, Wallet::Vault);
    if borrower_cash > 0 {
        engine::economy::post_transfer(
            &mut world,
            &borrower,
            &lender,
            Wallet::Vault,
            borrower_cash,
            engine::ledger::LedgerKind::ExternalFlow,
            None,
            "drain cash",
            T0,
        )
        .expect("drain");
    }
    assert_eq!(world.venue_balance(&borrower, Wallet::Vault), 0);
    let lender_before = world.venue_balance(&lender, Wallet::Vault);
    world.world_time_ms = T0 + DAY_MS;
    world.on_interbank_tick(T0 + DAY_MS);
    let expected_interest = principal * loan.daily_rate_bps / 10_000;
    let after_one_day = world.credit.interbank.loans[&loan.id].clone();
    assert_eq!(after_one_day.accrued_interest_cents, expected_interest);
    assert_eq!(after_one_day.total_interest_paid_cents, 0);
    assert_eq!(world.venue_balance(&borrower, Wallet::Vault), 0);
    assert_eq!(world.venue_balance(&lender, Wallet::Vault), lender_before);
    assert_conserved(&world);
    assert!(world.venue_balance(&borrower, Wallet::Vault) >= 0);
    // Top up only enough for interest + part of principal, then repay.
    fund_vault(&mut world, &borrower, expected_interest + 1_000);
    let borrower_before = world.venue_balance(&borrower, Wallet::Vault);
    let repaid = world
        .repay_interbank_loan(
            &borrower,
            &InterbankRepayRequest {
                loan_id: loan.id.clone(),
                amount_cents: Some(expected_interest + 1_000),
            },
            T0 + DAY_MS,
        )
        .expect("partial repay");
    assert_eq!(repaid.status, "active");
    assert_eq!(repaid.accrued_interest_cents, 0);
    assert_eq!(repaid.principal_cents, principal - 1_000);
    assert_eq!(
        world.venue_balance(&borrower, Wallet::Vault),
        borrower_before - expected_interest - 1_000
    );
    assert_eq!(
        world.venue_balance(&lender, Wallet::Vault),
        lender_before + expected_interest + 1_000
    );
    assert_conserved(&world);
}

#[test]
fn interbank_house_fee_and_risk_pricing_are_bounded_deterministic() {
    let mut world = setup_world();
    world.rules.credit.interbank.house_fee_bps = 1_000;
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 500_000);
    let (instance, _sku, collateral_value) = mint_collateral(&mut world, &borrower);
    let principal = (collateral_value * 4_000 / 10_000).min(10_000).max(1_000);

    let low_ltv_rate =
        world.interbank_quote_risk_rate(&lender, &borrower, principal, collateral_value * 4, 100);
    let high_ltv_rate =
        world.interbank_quote_risk_rate(&lender, &borrower, principal, collateral_value, 100);
    assert!(low_ltv_rate >= 10 && low_ltv_rate <= 1_000);
    assert!(high_ltv_rate >= low_ltv_rate);
    assert_eq!(
        world.interbank_quote_risk_rate(&lender, &borrower, principal, collateral_value, 100),
        high_ltv_rate,
        "risk pricing must be deterministic"
    );

    let offer = world
        .open_interbank_offer(
            &lender,
            &InterbankOfferRequest {
                amount_cents: 100_000,
                daily_rate_bps: 100,
                tenor_days: 10,
                max_ltv_bps: Some(6_000),
            },
            T0,
        )
        .expect("offer");
    let loan = world
        .draw_interbank_loan(
            &borrower,
            &InterbankDrawRequest {
                offer_id: offer.id,
                principal_cents: principal,
                instance_ids: vec![instance],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("draw");
    let house_before = world.vault.house.treasury.reserve_cents;
    let lender_before = world.venue_balance(&lender, Wallet::Vault);
    world.world_time_ms = T0 + DAY_MS;
    world.on_interbank_tick(T0 + DAY_MS);
    let interest = principal * loan.daily_rate_bps / 10_000;
    let fee = interest * 1_000 / 10_000;
    assert!(fee > 0);
    assert_eq!(world.vault.house.treasury.reserve_cents, house_before + fee);
    assert_eq!(
        world.venue_balance(&lender, Wallet::Vault),
        lender_before + interest - fee
    );
    assert_eq!(world.credit.interbank.total_house_fees_cents, fee);
    assert_eq!(world.vault.house.treasury.fees_cents, fee);
    assert_conserved(&world);
}

#[test]
fn interbank_default_seizes_collateral_conserves_money_and_supply() {
    let mut world = setup_world();
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 500_000);
    let (instance, _sku, collateral_value) = mint_collateral(&mut world, &borrower);
    let principal = (collateral_value * 5_000 / 10_000).min(20_000).max(1_000);
    let offer = world
        .open_interbank_offer(
            &lender,
            &InterbankOfferRequest {
                amount_cents: 100_000,
                daily_rate_bps: 300,
                tenor_days: 3,
                max_ltv_bps: Some(6_000),
            },
            T0,
        )
        .expect("offer");
    let loan = world
        .draw_interbank_loan(
            &borrower,
            &InterbankDrawRequest {
                offer_id: offer.id,
                principal_cents: principal,
                instance_ids: vec![instance.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("draw");
    // Spend the borrower's cash so default is uncovered and bounded.
    let borrower_cash = world.venue_balance(&borrower, Wallet::Vault);
    if borrower_cash > 0 {
        engine::economy::post_transfer(
            &mut world,
            &borrower,
            &lender,
            Wallet::Vault,
            borrower_cash,
            engine::ledger::LedgerKind::ExternalFlow,
            None,
            "drain cash",
            T0,
        )
        .expect("drain");
    }
    let supply_before = money_supply(&world);
    let live_units_before = world.supply_ledger_summary().live_units;
    let due = loan.due_at_ms;
    world.world_time_ms = due + DAY_MS;
    world.on_interbank_tick(due + DAY_MS);
    let after = world.credit.interbank.loans[&loan.id].clone();
    assert_eq!(after.status, "defaulted");
    assert!(world.credit.interbank.total_defaults >= 1);
    assert!(world.credit.interbank.total_liquidations >= 1);
    assert_eq!(world.inventory.instances[&instance].owner_id, lender);
    assert_eq!(world.inventory.instances[&instance].collateral_id, None);
    assert_eq!(
        world.supply_ledger_summary().live_units,
        live_units_before,
        "collateral seizure preserves item supply"
    );
    let supply_after = money_supply(&world);
    assert_eq!(supply_after.total_cents, supply_before.total_cents);
    assert_eq!(supply_after.conservation_residual_cents, 0);
    assert!(world.venue_balance(&borrower, Wallet::Vault) >= 0);
    assert_eq!(world.venue_balance(&borrower, Wallet::Vault), 0);
    world
        .validate_invariants()
        .expect("invariants after default");
    let _ = supply_before;
}

#[test]
fn interbank_draw_validation_rejects_bad_requests_without_state_delta() {
    let mut world = setup_world();
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 500_000);
    // Out-of-bounds offer rate/tenor/amount are rejected before mutation.
    let before = world.clone();
    assert!(matches!(
        world.open_interbank_offer(
            &lender,
            &InterbankOfferRequest {
                amount_cents: 10_000,
                daily_rate_bps: 10,
                tenor_days: 60,
                max_ltv_bps: None,
            },
            T0,
        ),
        Err(WorldError::InterbankRuleViolation(_))
    ));
    assert_eq!(world, before);
    let offer = world
        .open_interbank_offer(
            &lender,
            &InterbankOfferRequest {
                amount_cents: 50_000,
                daily_rate_bps: 100,
                tenor_days: 5,
                max_ltv_bps: Some(6_000),
            },
            T0,
        )
        .expect("offer");
    let before_draw = world.clone();
    // Self-lending is rejected.
    assert!(matches!(
        world.draw_interbank_loan(
            &lender,
            &InterbankDrawRequest {
                offer_id: offer.id.clone(),
                principal_cents: 5_000,
                instance_ids: Vec::new(),
                stacks: Vec::new(),
            },
            T0,
        ),
        Err(WorldError::InterbankRuleViolation(_))
    ));
    // Missing collateral is rejected when require_collateral is enabled.
    assert!(matches!(
        world.draw_interbank_loan(
            &borrower,
            &InterbankDrawRequest {
                offer_id: offer.id,
                principal_cents: 5_000,
                instance_ids: Vec::new(),
                stacks: Vec::new(),
            },
            T0,
        ),
        Err(WorldError::InvalidCollateral(_))
    ));
    assert_eq!(world, before_draw);
}

#[test]
fn interbank_agent_strategy_hooks_are_deterministic_and_scheduler_independent() {
    let mut world = setup_world();
    world.rules.credit.interbank.require_collateral = false;
    let _alice = add_profile(&mut world, "Alice");
    world.ensure_bots_initialized(T0);
    let bots: Vec<_> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && world.bot_balances_cents(&bot.actor_id).1 >= 50_000)
        .take(2)
        .cloned()
        .collect();
    assert!(bots.len() >= 2, "need two funded bots");
    let lender = &bots[0].actor_id;
    let borrower = &bots[1].actor_id;
    let offer = world
        .interbank_agent_offer(lender, T0)
        .expect("offer hook")
        .expect("deterministic offer");
    assert!(offer.remaining_cents > 0);
    assert!(offer.daily_rate_bps >= 10 && offer.daily_rate_bps <= 1_000);
    let loan = world
        .interbank_agent_borrow(borrower, Some(&offer.id), T0)
        .expect("borrow hook")
        .expect("deterministic loan");
    assert_eq!(loan.lender_actor, *lender);
    assert_eq!(loan.borrower_actor, *borrower);
    assert_eq!(loan.status, "active");
    assert_conserved(&world);
    let loan_id = loan.id;
    assert!(
        world
            .interbank_agent_repay(borrower, Some(&loan_id), T0)
            .expect("repay hook")
    );
    assert_eq!(world.credit.interbank.loans[&loan_id].status, "repaid");
    assert_conserved(&world);
}

#[test]
fn interbank_lifecycle_settlement_hook_closes_obligations_conserved() {
    let mut world = setup_world();
    world.rules.credit.interbank.require_collateral = false;
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 200_000);
    let offer = world
        .open_interbank_offer(
            &lender,
            &InterbankOfferRequest {
                amount_cents: 50_000,
                daily_rate_bps: 100,
                tenor_days: 10,
                max_ltv_bps: None,
            },
            T0,
        )
        .expect("offer");
    let loan = world
        .draw_interbank_loan(
            &borrower,
            &InterbankDrawRequest {
                offer_id: offer.id.clone(),
                principal_cents: 20_000,
                instance_ids: Vec::new(),
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("draw");
    world.settle_interbank_for_actor(&borrower, T0 + DAY_MS);
    let settled = world.credit.interbank.loans[&loan.id].clone();
    assert!(!settled.is_active());
    assert_eq!(settled.debt_cents(), 0);
    assert_eq!(world.interbank_active_debt_cents(&borrower), 0);
    assert_conserved(&world);
    // Cancelling lender offers through the same lifecycle hook.
    world.settle_interbank_for_actor(&lender, T0 + DAY_MS);
    assert!(!world.credit.interbank.offers[&offer.id].active);
}

#[test]
fn interbank_offer_operations_on_venue_accounts_and_validation() {
    let mut world = setup_world();
    open_venue_account(&mut world, "lender_desk").expect("open lender");
    open_venue_account(&mut world, "borrower_desk").expect("open borrower");
    fund_external_contribution(
        &mut world,
        "lender_desk",
        Wallet::Vault,
        200_000,
        ExternalFundingKind::VenueSeed,
        None,
        "lender desk",
        T0,
    )
    .expect("fund lender");
    world.rules.credit.interbank.require_collateral = false;
    let offer = world
        .open_interbank_offer(
            "lender_desk",
            &InterbankOfferRequest {
                amount_cents: 20_000,
                daily_rate_bps: 150,
                tenor_days: 2,
                max_ltv_bps: None,
            },
            T0,
        )
        .expect("offer");
    let loan = world
        .draw_interbank_loan(
            "borrower_desk",
            &InterbankDrawRequest {
                offer_id: offer.id.clone(),
                principal_cents: 20_000,
                instance_ids: Vec::new(),
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("uncollateralized draw when disabled");
    assert_eq!(loan.principal_cents, 20_000);
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let restored = World::from_snapshot_value(snapshot.clone()).expect("restore");
    assert_eq!(restored.credit.interbank, world.credit.interbank);
    let reserialized = restored.to_snapshot_value().expect("reserialize");
    assert_eq!(reserialized, snapshot);
    assert_conserved(&world);
}

#[test]
fn interbank_collateral_is_isolated_from_house_credit_remove_and_borrow() {
    let mut world = setup_world();
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 500_000);
    let (instance, _sku, collateral_value) = mint_collateral(&mut world, &borrower);
    let principal = (collateral_value * 4_000 / 10_000).min(10_000).max(1_000);
    let offer = world
        .open_interbank_offer(
            &lender,
            &InterbankOfferRequest {
                amount_cents: 100_000,
                daily_rate_bps: 100,
                tenor_days: 10,
                max_ltv_bps: Some(6_000),
            },
            T0,
        )
        .expect("offer");
    let loan = world
        .draw_interbank_loan(
            &borrower,
            &InterbankDrawRequest {
                offer_id: offer.id,
                principal_cents: principal,
                instance_ids: vec![instance.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("interbank draw");
    assert_eq!(
        world.inventory.instances[&instance]
            .collateral_id
            .as_deref(),
        Some(INTERBANK_COLLATERAL_MARKER)
    );
    // House collateral removal cannot unpledge interbank collateral.
    let remove = world.remove_credit_collateral(
        &borrower,
        &engine::credit::CreditCollateralRequest {
            instance_ids: vec![instance.clone()],
            stacks: Vec::new(),
        },
        T0,
    );
    assert!(matches!(remove, Err(WorldError::CollateralLocked { .. })));
    assert_eq!(
        world.inventory.instances[&instance]
            .collateral_id
            .as_deref(),
        Some(INTERBANK_COLLATERAL_MARKER)
    );
    assert!(world.credit.interbank.loans[&loan.id].is_active());
    // House collateral add cannot double-pledge the same interbank item.
    let add = world.add_credit_collateral(
        &borrower,
        &engine::credit::CreditCollateralRequest {
            instance_ids: vec![instance.clone()],
            stacks: Vec::new(),
        },
        T0,
    );
    assert!(matches!(add, Err(WorldError::InvalidCollateral(_))));
    // House borrow is rejected while an active interbank loan exists and the
    // interbank pledge stays intact.
    let borrow = world.borrow_credit(
        &borrower,
        &engine::credit::CreditBorrowRequest {
            principal_cents: 1_000,
            instance_ids: vec![instance.clone()],
            stacks: Vec::new(),
        },
        T0,
    );
    assert!(matches!(borrow, Err(WorldError::InterbankRuleViolation(_))));
    assert!(world.credit.interbank.loans[&loan.id].is_active());
    assert_eq!(
        world.inventory.instances[&instance]
            .collateral_id
            .as_deref(),
        Some(INTERBANK_COLLATERAL_MARKER)
    );
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");

    // Conversely, house-pledged collateral cannot be drawn by an interbank loan.
    let other = add_profile(&mut world, "Other Borrower");
    let (house_instance, _sku, _value) = mint_collateral(&mut world, &other);
    world
        .add_credit_collateral(
            &other,
            &engine::credit::CreditCollateralRequest {
                instance_ids: vec![house_instance.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("house pledge");
    assert_eq!(
        world.inventory.instances[&house_instance]
            .collateral_id
            .as_deref(),
        Some(COLLATERAL_MARKER)
    );
    let offer2 = world
        .open_interbank_offer(
            &lender,
            &InterbankOfferRequest {
                amount_cents: 50_000,
                daily_rate_bps: 100,
                tenor_days: 10,
                max_ltv_bps: Some(6_000),
            },
            T0,
        )
        .expect("offer2");
    let draw2 = world.draw_interbank_loan(
        &other,
        &InterbankDrawRequest {
            offer_id: offer2.id,
            principal_cents: 1_000,
            instance_ids: vec![house_instance.clone()],
            stacks: Vec::new(),
        },
        T0,
    );
    assert!(matches!(draw2, Err(WorldError::InvalidCollateral(_))));
    assert_eq!(
        world.inventory.instances[&house_instance]
            .collateral_id
            .as_deref(),
        Some(COLLATERAL_MARKER)
    );
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");
}

#[test]
fn uncollateralized_interbank_loan_runs_to_maturity_without_next_tick_seizure() {
    let mut world = setup_world();
    world.rules.credit.interbank.require_collateral = false;
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 200_000);
    let offer = world
        .open_interbank_offer(
            &lender,
            &InterbankOfferRequest {
                amount_cents: 100_000,
                daily_rate_bps: 100,
                tenor_days: 10,
                max_ltv_bps: None,
            },
            T0,
        )
        .expect("offer");
    let loan = world
        .draw_interbank_loan(
            &borrower,
            &InterbankDrawRequest {
                offer_id: offer.id,
                principal_cents: 20_000,
                instance_ids: Vec::new(),
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("unsecured draw");
    // One day into a 10-day loan: accrual happens, no immediate LTV seizure.
    world.world_time_ms = T0 + DAY_MS;
    world.on_interbank_tick(T0 + DAY_MS);
    let mid = world.credit.interbank.loans[&loan.id].clone();
    assert!(mid.is_active());
    assert_eq!(mid.status, "active");
    assert_eq!(world.credit.interbank.total_defaults, 0);
    assert_eq!(world.credit.interbank.total_liquidations, 0);
    assert!(mid.total_interest_paid_cents > 0);
    assert_conserved(&world);
    // Mid-tenor multi-day tick still active until due date.
    world.world_time_ms = T0 + 9 * DAY_MS;
    world.on_interbank_tick(T0 + 9 * DAY_MS);
    assert!(world.credit.interbank.loans[&loan.id].is_active());
    // Maturity tick settles the unsecured credit line.
    world.world_time_ms = T0 + 10 * DAY_MS;
    world.on_interbank_tick(T0 + 10 * DAY_MS);
    let due = world.credit.interbank.loans[&loan.id].clone();
    assert!(!due.is_active());
    assert_eq!(world.interbank_active_debt_cents(&borrower), 0);
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");
}

#[test]
fn interbank_agent_repay_hook_handles_accrued_interest_and_partial_then_full_repay() {
    let mut world = setup_world();
    world.rules.credit.interbank.require_collateral = false;
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 200_000);
    let offer = world
        .open_interbank_offer(
            &lender,
            &InterbankOfferRequest {
                amount_cents: 100_000,
                daily_rate_bps: 100,
                tenor_days: 10,
                max_ltv_bps: None,
            },
            T0,
        )
        .expect("offer");
    let loan = world
        .draw_interbank_loan(
            &borrower,
            &InterbankDrawRequest {
                offer_id: offer.id,
                principal_cents: 20_000,
                instance_ids: Vec::new(),
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("draw");
    // Leave borrower with exactly 19,000 Vault cash (< principal 20,000).
    let cash = world.venue_balance(&borrower, Wallet::Vault);
    let drain = cash.saturating_sub(19_000);
    engine::economy::post_transfer(
        &mut world,
        &borrower,
        &lender,
        Wallet::Vault,
        drain,
        LedgerKind::ExternalFlow,
        None,
        "drain for hook repay",
        T0,
    )
    .expect("drain");
    assert_eq!(world.venue_balance(&borrower, Wallet::Vault), 19_000);
    // Five days of accrued interest (1,000) are charged during hook accrual;
    // old hook amount (19,000) would exceed post-accrual balance (18,000).
    let repay_at = T0 + 5 * DAY_MS;
    world.world_time_ms = repay_at;
    assert!(
        world
            .interbank_agent_repay(&borrower, Some(&loan.id), repay_at)
            .expect("hook repay partial")
    );
    let partial = world.credit.interbank.loans[&loan.id].clone();
    let expected_accrued = 20_000i64
        .saturating_mul(loan.daily_rate_bps)
        .saturating_mul(5)
        / 10_000;
    let post_accrual_cash = 19_000 - expected_accrued;
    assert!(expected_accrued > 0);
    assert!(partial.is_active());
    assert_eq!(partial.principal_cents, 20_000 - post_accrual_cash);
    assert_eq!(partial.accrued_interest_cents, 0);
    assert_eq!(world.venue_balance(&borrower, Wallet::Vault), 0);
    assert_conserved(&world);
    // Top up and repay the remaining principal after another elapsed day.
    fund_vault(&mut world, &borrower, 10_000);
    let later = T0 + 6 * DAY_MS;
    world.world_time_ms = later;
    assert!(
        world
            .interbank_agent_repay(&borrower, Some(&loan.id), later)
            .expect("hook repay full")
    );
    let full = world.credit.interbank.loans[&loan.id].clone();
    assert!(!full.is_active());
    assert_eq!(full.debt_cents(), 0);
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");
}

#[test]
fn profile_retirement_settles_interbank_loans_offers_and_collateral() {
    let mut world = setup_world();
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 500_000);
    let (instance, _sku, collateral_value) = mint_collateral(&mut world, &borrower);
    let principal = (collateral_value * 5_000 / 10_000).min(20_000).max(1_000);
    let lender_offer = world
        .open_interbank_offer(
            &lender,
            &InterbankOfferRequest {
                amount_cents: 100_000,
                daily_rate_bps: 100,
                tenor_days: 10,
                max_ltv_bps: Some(6_000),
            },
            T0,
        )
        .expect("lender offer");
    let loan = world
        .draw_interbank_loan(
            &borrower,
            &InterbankDrawRequest {
                offer_id: lender_offer.id.clone(),
                principal_cents: principal,
                instance_ids: vec![instance.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("draw");
    // Borrower also has an active offer that retirement must cancel.
    let borrower_offer = world
        .open_interbank_offer(
            &borrower,
            &InterbankOfferRequest {
                amount_cents: 1_000,
                daily_rate_bps: 100,
                tenor_days: 5,
                max_ltv_bps: None,
            },
            T0,
        )
        .expect("borrower offer");
    // Drain borrower Vault cash so retirement liquidation seizes collateral.
    let cash = world.venue_balance(&borrower, Wallet::Vault);
    if cash > 0 {
        engine::economy::post_transfer(
            &mut world,
            &borrower,
            &lender,
            Wallet::Vault,
            cash,
            LedgerKind::ExternalFlow,
            None,
            "drain for retirement",
            T0,
        )
        .expect("drain");
    }
    world
        .retire_profile(&borrower, T0 + DAY_MS)
        .expect("retire borrower");
    assert!(world.profile(&borrower).expect("borrower").retired);
    assert!(!world.credit.interbank.offers[&borrower_offer.id].active);
    let settled = world.credit.interbank.loans[&loan.id].clone();
    assert!(!settled.is_active());
    assert_eq!(world.interbank_active_debt_cents(&borrower), 0);
    assert_eq!(world.inventory.instances[&instance].owner_id, lender);
    assert_eq!(world.inventory.instances[&instance].collateral_id, None);
    // Retiring the lender cancels its remaining active offer too.
    world
        .retire_profile(&lender, T0 + DAY_MS)
        .expect("retire lender");
    assert!(!world.credit.interbank.offers[&lender_offer.id].active);
    assert_conserved(&world);
    assert!(world.venue_balance(&borrower, Wallet::Vault) >= 0);
    world.validate_invariants().expect("invariants");
}

#[test]
fn interbank_config_validation_rejects_bounds_and_defaults_disabled() {
    let default = InterbankConfig::default();
    assert!(!default.enabled);
    assert!(default.validate().is_ok());
    let invalid_tenor = InterbankConfig {
        max_tenor_days: 0,
        ..default.clone()
    };
    assert!(invalid_tenor.validate().is_err());
    let invalid_rate = InterbankConfig {
        min_daily_rate_bps: 500,
        max_daily_rate_bps: 100,
        ..default.clone()
    };
    assert!(invalid_rate.validate().is_err());
    let invalid_ltv = InterbankConfig {
        max_ltv_bps: 0,
        ..default.clone()
    };
    assert!(invalid_ltv.validate().is_err());
    let invalid_principal = InterbankConfig {
        min_principal_cents: 10_000,
        max_principal_cents: 1_000,
        ..default
    };
    assert!(invalid_principal.validate().is_err());
}
