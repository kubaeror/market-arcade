//! Task T15: config-gated credit insurance/guarantee pool, premium/claim
//! lifecycle, insolvency bounds and defaulted-collateral lot auction reuse.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::content::config::InsuranceConfig;
use domain::enums::{ContactId, Difficulty, Wallet};
use engine::WorldError;
use engine::credit::{
    INSURANCE_POOL_ACTOR, INTERBANK_COLLATERAL_MARKER, InsurancePolicyRequest, InsuranceState,
    InterbankDrawRequest, InterbankLoan, InterbankOfferRequest,
};
use engine::economy::{
    ExternalFundingKind, fund_external_contribution, money_supply, open_venue_account,
    post_transfer,
};
use engine::ledger::LedgerKind;
use engine::lots::{LotKind, LotStatus};
use engine::venues::StackLine;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const DAY_MS: i64 = 86_400_000;

fn setup_insured_world() -> World {
    let (mut world, _) = common::market_world(T0);
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world.world_events.content.promo_campaigns.clear();
    world.world_events.content.boom_events.clear();
    world.world_time_ms = T0;
    let ib = &mut world.rules.credit.interbank;
    ib.enabled = true;
    ib.require_collateral = true;
    ib.min_daily_rate_bps = 10;
    ib.max_daily_rate_bps = 1_000;
    ib.max_risk_premium_bps = 300;
    ib.max_ltv_bps = 6_000;
    ib.liquidation_ltv_bps = 8_000;
    ib.max_tenor_days = 30;
    ib.min_principal_cents = 1_000;
    ib.max_principal_cents = 1_000_000;
    ib.house_fee_bps = 0;
    ib.max_offers_per_lender = 8;
    ib.max_open_loans_per_lender = 8;
    ib.max_open_loans_per_borrower = 4;
    let ins = &mut world.rules.credit.insurance;
    ins.enabled = true;
    ins.min_coverage_cents = 1_000;
    ins.max_coverage_cents = 5_000_000;
    ins.premium_rate_bps = 500;
    ins.min_premium_cents = 100;
    ins.default_term_days = 30;
    ins.max_term_days = 90;
    ins.max_active_policies_per_actor = 8;
    ins.max_policies = 1_024;
    ins.max_default_auctions = 1_024;
    ins.default_auction_duration_ms = 21_600_000;
    ins.default_auction_discount_bps = 1_500;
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
        "insurance test funding",
        T0,
    )
    .expect("explicit top-up");
}

fn cheapest_unique(world: &World) -> String {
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

fn cheap_stack(world: &World) -> String {
    let mut list: Vec<(i64, String)> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable && meta.seed_price_cents >= 500)
        .map(|(sku, meta)| (meta.seed_price_cents, sku.clone()))
        .collect();
    list.sort();
    list.last().map(|(_, sku)| sku.clone()).expect("stack sku")
}

fn mint_collateral(
    world: &mut World,
    actor: &str,
    with_stack: bool,
) -> (String, Option<String>, i64) {
    let unique = cheapest_unique(world);
    let instance = world
        .mint_instance(
            actor, &unique, 100_000, None, None, 10_000, "test", None, None,
        )
        .expect("instance");
    let market = world.venue_unit_fvm_cents(&unique, Some(&instance));
    let mut collateral = world.credit_collateral_value_for_sku(&unique, market).0;
    let stack_id = if with_stack {
        let stack_sku = cheap_stack(world);
        let stack = world
            .mint_stack(actor, &stack_sku, 5, 20_000, "test", None, None)
            .expect("stack");
        let stack_market = world.venue_fvm_for_lines(
            &[],
            &[StackLine {
                sku: stack_sku.clone(),
                qty: 5,
            }],
        );
        collateral += world
            .credit_collateral_value_for_sku(&stack_sku, stack_market)
            .0;
        Some(stack)
    } else {
        None
    };
    (instance, stack_id, collateral)
}

fn draw_interbank_loan(
    world: &mut World,
    lender: &str,
    borrower: &str,
    principal: i64,
    tenor_days: u32,
    instance_ids: Vec<String>,
    stacks: Vec<StackLine>,
) -> InterbankLoan {
    let offer = world
        .open_interbank_offer(
            lender,
            &InterbankOfferRequest {
                amount_cents: (principal + 1_000).clamp(10_000, 900_000),
                daily_rate_bps: 100,
                tenor_days,
                max_ltv_bps: Some(6_000),
            },
            T0,
        )
        .expect("offer");
    world
        .draw_interbank_loan(
            borrower,
            &InterbankDrawRequest {
                offer_id: offer.id,
                principal_cents: principal,
                instance_ids,
                stacks,
            },
            T0,
        )
        .expect("draw")
}

fn policy_request(kind: &str, loan_id: &str, coverage_cents: i64) -> InsurancePolicyRequest {
    InsurancePolicyRequest {
        reference_kind: kind.to_string(),
        reference_id: loan_id.to_string(),
        coverage_cents,
        term_days: None,
    }
}

fn policy_request_with_term(
    kind: &str,
    loan_id: &str,
    coverage_cents: i64,
    term_days: u32,
) -> InsurancePolicyRequest {
    InsurancePolicyRequest {
        reference_kind: kind.to_string(),
        reference_id: loan_id.to_string(),
        coverage_cents,
        term_days: Some(term_days),
    }
}

fn crash_market_fvm(world: &mut World, sku: &str, factor_bps: i64) {
    let sku = sku.to_string();
    world.market.ensure_state(&sku).ok();
    if let Some(state) = world.market.skus.get_mut(&sku) {
        let reference =
            engine::valuation::mul_div_sat(state.reference_price_cents, factor_bps, 10_000).max(1);
        state.reference_price_cents = reference;
        state.reference_anchor_cents = reference;
        let fvm = engine::valuation::mul_div_sat(state.fvm_cents, factor_bps, 10_000).max(1);
        state.fvm_cents = fvm;
        state.fvm_tick_start_cents = fvm;
    }
}

struct PartialAuctionCase {
    loan_id: String,
    auction_id: String,
    policy_id: String,
    instance_id: String,
    stack_sku: String,
    stack_qty: u64,
    lender: String,
    borrower: String,
    debt_cents: i64,
    collateral_value_cents: i64,
}

fn setup_partial_default_auction(world: &mut World) -> PartialAuctionCase {
    let lender = add_profile(world, "Lender");
    let borrower = add_profile(world, "Borrower");
    fund_vault(world, &lender, 500_000);
    let (instance, stack_id, collateral_value) = mint_collateral(world, &borrower, true);
    let instance_sku = world.inventory.instances[&instance].sku.clone();
    let stack = world.inventory.stacks[&stack_id.clone().expect("stack")].clone();
    let stack_sku = stack.sku.clone();
    let stack_qty = stack.qty;
    let principal = (collateral_value * 5_000 / 10_000).max(1_000);
    let loan = draw_interbank_loan(
        world,
        &lender,
        &borrower,
        principal,
        3,
        vec![instance.clone()],
        vec![StackLine {
            sku: stack_sku.clone(),
            qty: stack_qty,
        }],
    );
    let policy = world
        .open_insurance_policy(
            &lender,
            &policy_request("interbank", &loan.id, principal),
            T0,
        )
        .expect("policy");
    world
        .fund_insurance_pool_external(100_000, T0)
        .expect("fund pool");
    crash_market_fvm(world, &instance_sku, 1_000);
    crash_market_fvm(world, &stack_sku, 1_000);
    drain_vault(world, &borrower, &lender);
    let due = loan.due_at_ms;
    world.world_time_ms = due;
    world.on_interbank_tick(due);
    let auction = world
        .credit
        .insurance
        .default_auctions
        .values()
        .find(|auction| auction.loan_id == loan.id)
        .cloned()
        .expect("default auction");
    let written_off = world.credit.interbank.loans[&loan.id].written_off_cents;
    assert!(
        auction.collateral_value_cents > 0 && auction.collateral_value_cents < written_off,
        "test requires partial collateral value: value {} debt {written_off}",
        auction.collateral_value_cents
    );
    PartialAuctionCase {
        loan_id: loan.id,
        auction_id: auction.id,
        policy_id: policy.id,
        instance_id: instance,
        stack_sku,
        stack_qty,
        lender,
        borrower,
        debt_cents: written_off,
        collateral_value_cents: auction.collateral_value_cents,
    }
}

fn assert_conserved(world: &World) {
    let supply = money_supply(world);
    assert_eq!(supply.conservation_residual_cents, 0);
    assert_eq!(supply.external_net_inflow_cents, supply.total_cents);
}

fn unlock_elias(world: &mut World, profile_id: &str) {
    let state = world
        .profile_mut(profile_id)
        .expect("profile")
        .contacts
        .get_mut(&ContactId::EliasWard)
        .expect("elias contact");
    state.unlocked = true;
    state.level = 5;
}

fn drain_vault(world: &mut World, from: &str, to: &str) {
    let cash = world.venue_balance(from, Wallet::Vault);
    if cash > 0 {
        post_transfer(
            world,
            from,
            to,
            Wallet::Vault,
            cash,
            LedgerKind::ExternalFlow,
            None,
            "drain borrower cash",
            T0,
        )
        .expect("drain");
    }
    assert_eq!(world.venue_balance(from, Wallet::Vault), 0);
}

#[test]
fn insurance_is_disabled_by_default_without_state_api_or_snapshot_delta() {
    let (mut world, _) = common::market_world(T0);
    assert_eq!(world.rules.credit.insurance, InsuranceConfig::default());
    assert!(!world.rules.credit.insurance.enabled);
    assert!(world.credit.insurance.is_empty());
    let actor = add_profile(&mut world, "Disabled Actor");
    let before = world.clone();
    let snapshot_before = world.to_snapshot_value().expect("snapshot");
    assert!(snapshot_before["credit"].get("insurance").is_none());
    assert!(
        snapshot_before["rules"]["credit"]
            .get("insurance")
            .is_none()
    );
    let rules_json = serde_json::to_value(&world.rules.credit).expect("credit rules json");
    assert!(rules_json.get("insurance").is_none());
    let default_credit_json =
        serde_json::to_value(domain::content::config::CreditConfig::default())
            .expect("default credit config json");
    assert!(default_credit_json.get("insurance").is_none());

    let err = world
        .open_insurance_policy(
            &actor,
            &policy_request("interbank", "ib_loan_000001", 10_000),
            T0,
        )
        .expect_err("disabled policy");
    assert!(matches!(err, WorldError::InsuranceDisabled));
    assert_eq!(world, before);

    let err = world
        .fund_insurance_pool_external(50_000, T0)
        .expect_err("disabled pool funding");
    assert!(matches!(err, WorldError::InsuranceDisabled));
    assert_eq!(world, before);

    let err = world
        .claim_insurance_policy(&actor, "ins_000001", T0)
        .expect_err("disabled claim");
    assert!(matches!(err, WorldError::InsuranceDisabled));
    assert_eq!(world, before);

    world.on_insurance_tick(T0 + DAY_MS);
    assert_eq!(world, before);
    assert!(
        !world
            .venue_accounts
            .accounts
            .contains_key(INSURANCE_POOL_ACTOR)
    );
    assert_eq!(world.revision, before.revision);

    let snapshot = world.to_snapshot_value().expect("snapshot");
    assert_eq!(snapshot, snapshot_before);
    let restored = World::from_snapshot_value(snapshot).expect("restore");
    assert_eq!(restored.credit.insurance, world.credit.insurance);
    assert_eq!(restored.credit.insurance, InsuranceState::default());
}

#[test]
fn insurance_config_validation_rejects_bounds_and_defaults_disabled() {
    let default = InsuranceConfig::default();
    assert!(!default.enabled);
    assert_eq!(
        default,
        InsuranceConfig {
            enabled: false,
            ..InsuranceConfig::default()
        }
    );
    assert!(default.validate().is_ok());
    assert!(default.is_default());

    let invalid_coverage = InsuranceConfig {
        min_coverage_cents: 20_000,
        max_coverage_cents: 10_000,
        ..default.clone()
    };
    assert!(invalid_coverage.validate().is_err());
    let invalid_rate = InsuranceConfig {
        premium_rate_bps: 10_001,
        ..default.clone()
    };
    assert!(invalid_rate.validate().is_err());
    let invalid_term = InsuranceConfig {
        default_term_days: 100,
        max_term_days: 30,
        ..default.clone()
    };
    assert!(invalid_term.validate().is_err());
    let invalid_discount = InsuranceConfig {
        default_auction_discount_bps: 10_000,
        ..default.clone()
    };
    assert!(invalid_discount.validate().is_err());
    let invalid_caps = InsuranceConfig {
        max_active_policies_per_actor: 0,
        ..default
    };
    assert!(invalid_caps.validate().is_err());
}

#[test]
fn insurance_policy_premium_transfer_pool_lifecycle_expiry_renewal_cancel() {
    let mut world = setup_insured_world();
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 200_000);
    fund_vault(&mut world, &borrower, 50_000);
    let (instance, _stack, collateral_value) = mint_collateral(&mut world, &borrower, false);
    let principal = (collateral_value * 4_000 / 10_000).clamp(1_000, 20_000);
    let loan = draw_interbank_loan(
        &mut world,
        &lender,
        &borrower,
        principal,
        5,
        vec![instance],
        Vec::new(),
    );
    let expected_premium = world.insurance_quote_premium(principal, 30);
    assert_eq!(
        expected_premium,
        engine::valuation::mul_div_sat(principal, 500, 10_000).max(100)
    );
    assert_eq!(
        world.insurance_quote_premium(principal, 30),
        world.insurance_quote_premium(principal, 30)
    );
    // mul_div_sat rounding is half-up: 100.5 -> 101, 100.05 -> 100.
    assert_eq!(world.insurance_quote_premium(2_010, 30), 101);
    assert_eq!(world.insurance_quote_premium(2_001, 30), 100);

    let lender_before = world.venue_balance(&lender, Wallet::Vault);
    let policy = world
        .open_insurance_policy(
            &lender,
            &policy_request("interbank", &loan.id, principal),
            T0,
        )
        .expect("open policy");
    assert_eq!(policy.status, "active");
    assert_eq!(policy.beneficiary_actor, lender);
    assert_eq!(policy.premium_cents, expected_premium);
    assert_eq!(policy.expires_at_ms, T0 + 30 * DAY_MS);
    assert_eq!(
        world.venue_balance(&lender, Wallet::Vault),
        lender_before - expected_premium
    );
    assert_eq!(
        world.insurance_pool_balance_cents(),
        expected_premium,
        "premium is the only initial pool funding"
    );
    assert_eq!(
        world.credit.insurance.total_premiums_cents,
        expected_premium
    );
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == lender
            && entry.kind == LedgerKind::InsurancePremium
            && entry.amount_cents == -expected_premium
            && entry.reference.as_deref() == Some(policy.id.as_str())
    }));
    assert_conserved(&world);

    // Duplicate policy on the same loan and failed/rejected inputs are atomic.
    let before_dup = world.clone();
    let dup = world
        .open_insurance_policy(
            &borrower,
            &policy_request("interbank", &loan.id, principal),
            T0,
        )
        .expect_err("duplicate policy");
    assert!(matches!(dup, WorldError::InsuranceRuleViolation(_)));
    assert_eq!(world, before_dup);

    let before_bad = world.clone();
    let bad = world
        .open_insurance_policy(
            &lender,
            &policy_request("interbank", "missing_loan", principal),
            T0,
        )
        .expect_err("missing loan");
    assert!(matches!(bad, WorldError::InsuranceRuleViolation(_)));
    assert_eq!(world, before_bad);

    // Renewal transfers the premium again and extends from the current expiry.
    let renewal_start = T0 + 5 * DAY_MS;
    let renewed = world
        .renew_insurance_policy(&lender, &policy.id, renewal_start)
        .expect("renew");
    assert_eq!(renewed.status, "active");
    assert_eq!(renewed.renewal_count, 1);
    assert_eq!(renewed.expires_at_ms, T0 + 60 * DAY_MS);
    assert_eq!(world.insurance_pool_balance_cents(), expected_premium * 2);
    assert_eq!(
        world.credit.insurance.total_premiums_cents,
        expected_premium * 2
    );
    assert_conserved(&world);

    // Expiry tick is deterministic and idempotent.
    let expiry = renewed.expires_at_ms;
    world.world_time_ms = expiry;
    world.on_insurance_tick(expiry);
    assert_eq!(
        world.credit.insurance.policies[&policy.id].status,
        "expired"
    );
    let after_expiry = world.clone();
    world.on_insurance_tick(expiry);
    assert_eq!(world, after_expiry);

    // Expired policy can be renewed; cancelled policy cannot.
    let reactivated = world
        .renew_insurance_policy(&lender, &policy.id, expiry)
        .expect("renew expired");
    assert_eq!(reactivated.status, "active");
    assert_eq!(reactivated.expires_at_ms, expiry + 30 * DAY_MS);
    assert_eq!(reactivated.renewal_count, 2);

    let pool_before_cancel = world.insurance_pool_balance_cents();
    let cancelled = world
        .cancel_insurance_policy(&lender, &policy.id, expiry + DAY_MS)
        .expect("cancel active policy");
    assert_eq!(cancelled.status, "cancelled");
    assert_eq!(world.insurance_pool_balance_cents(), pool_before_cancel);
    let before_cancel_retry = world.clone();
    let retry = world
        .cancel_insurance_policy(&lender, &policy.id, expiry + DAY_MS)
        .expect_err("already cancelled");
    assert!(matches!(retry, WorldError::InsuranceRuleViolation(_)));
    assert_eq!(world, before_cancel_retry);
    let renew_cancelled = world
        .renew_insurance_policy(&lender, &policy.id, expiry + 2 * DAY_MS)
        .expect_err("cannot renew cancelled");
    assert!(matches!(
        renew_cancelled,
        WorldError::InsuranceRuleViolation(_)
    ));
    assert_eq!(world, before_cancel_retry);
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == lender
            && entry.kind == LedgerKind::InsurancePremium
            && entry.amount_cents == -expected_premium
            && entry.at_ms == renewal_start
    }));
    world.validate_invariants().expect("invariants");
}

#[test]
fn insurance_claim_pays_beneficiary_bounded_by_loss_and_pool_without_double_payout() {
    let mut world = setup_insured_world();
    world.rules.credit.interbank.require_collateral = false;
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 200_000);
    fund_vault(&mut world, &borrower, 20_000);

    let loan = draw_interbank_loan(
        &mut world,
        &lender,
        &borrower,
        10_000,
        3,
        Vec::new(),
        Vec::new(),
    );
    let policy = world
        .open_insurance_policy(&lender, &policy_request("interbank", &loan.id, 10_000), T0)
        .expect("policy");
    let premium = policy.premium_cents;
    world
        .fund_insurance_pool_external(50_000, T0)
        .expect("external pool funding");
    assert_eq!(world.credit.insurance.total_external_funding_cents, 50_000);
    assert_eq!(world.insurance_pool_balance_cents(), 50_000 + premium);
    assert_conserved(&world);

    // Claiming before default is rejected without mutation.
    let before_early = world.clone();
    let early = world
        .claim_insurance_policy(&lender, &policy.id, T0 + DAY_MS)
        .expect_err("not defaulted");
    assert!(matches!(early, WorldError::InsuranceRuleViolation(_)));
    assert_eq!(world, before_early);

    // Drain borrower cash so the default writes off the whole debt.
    drain_vault(&mut world, &borrower, &lender);
    let due = loan.due_at_ms;
    world.world_time_ms = due;
    world.on_interbank_tick(due);
    let defaulted = world.credit.interbank.loans[&loan.id].clone();
    assert_eq!(defaulted.status, "defaulted");
    let written_off = defaulted.written_off_cents;
    assert!(written_off >= 10_000);

    // Wrong claimant is rejected without mutation.
    let before_wrong = world.clone();
    let wrong = world
        .claim_insurance_policy(&borrower, &policy.id, due)
        .expect_err("wrong claimant");
    assert!(matches!(wrong, WorldError::InsuranceRuleViolation(_)));
    assert_eq!(world, before_wrong);

    let pool_before = world.insurance_pool_balance_cents();
    let lender_before = world.venue_balance(&lender, Wallet::Vault);
    let claim = world
        .claim_insurance_policy(&lender, &policy.id, due)
        .expect("claim");
    let expected_paid = written_off.min(10_000).min(pool_before);
    assert_eq!(claim.paid_cents, expected_paid);
    assert_eq!(claim.uncovered_cents, 0);
    assert_eq!(claim.policy.status, "claimed");
    assert_eq!(claim.policy.paid_cents, expected_paid);
    assert_eq!(claim.pool_balance_after_cents, pool_before - expected_paid);
    assert_eq!(
        world.venue_balance(&lender, Wallet::Vault),
        lender_before + expected_paid
    );
    assert_eq!(
        world.insurance_pool_balance_cents(),
        pool_before - expected_paid
    );
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == lender
            && entry.kind == LedgerKind::InsuranceClaim
            && entry.amount_cents == expected_paid
            && entry.reference.as_deref() == Some(policy.id.as_str())
    }));
    assert_conserved(&world);

    // Second claim never double-pays and leaves the world unchanged.
    let after_claim = world.clone();
    let second = world
        .claim_insurance_policy(&lender, &policy.id, due)
        .expect_err("double claim");
    assert!(matches!(second, WorldError::InsuranceRuleViolation(_)));
    assert_eq!(world, after_claim);

    let snapshot = world.to_snapshot_value().expect("snapshot");
    assert!(snapshot["credit"].get("insurance").is_some());
    let restored = World::from_snapshot_value(snapshot).expect("restore");
    assert_eq!(restored.credit.insurance, world.credit.insurance);
    world.validate_invariants().expect("invariants");
}

#[test]
fn insurance_claim_is_bounded_by_pool_and_never_insolvent() {
    let mut world = setup_insured_world();
    world.rules.credit.interbank.require_collateral = false;
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 200_000);
    fund_vault(&mut world, &borrower, 20_000);

    let loan_a = draw_interbank_loan(
        &mut world,
        &lender,
        &borrower,
        10_000,
        3,
        Vec::new(),
        Vec::new(),
    );
    let policy_a = world
        .open_insurance_policy(
            &lender,
            &policy_request("interbank", &loan_a.id, 10_000),
            T0,
        )
        .expect("policy a");
    let loan_b = draw_interbank_loan(
        &mut world,
        &lender,
        &borrower,
        10_000,
        3,
        Vec::new(),
        Vec::new(),
    );
    let policy_b = world
        .open_insurance_policy(
            &lender,
            &policy_request("interbank", &loan_b.id, 10_000),
            T0,
        )
        .expect("policy b");
    let pool_before_claims = world.insurance_pool_balance_cents();
    assert_eq!(
        pool_before_claims,
        policy_a.premium_cents + policy_b.premium_cents
    );

    drain_vault(&mut world, &borrower, &lender);
    let due = loan_a.due_at_ms.min(loan_b.due_at_ms);
    world.world_time_ms = due + DAY_MS;
    world.on_interbank_tick(due + DAY_MS);
    assert_eq!(world.credit.interbank.loans[&loan_a.id].status, "defaulted");
    assert_eq!(world.credit.interbank.loans[&loan_b.id].status, "defaulted");

    // Pool only contains premiums, so the first claim pays the entire pool
    // and records the uncovered remainder without letting the pool go negative.
    let claim_a = world
        .claim_insurance_policy(&lender, &policy_a.id, due + DAY_MS)
        .expect("partial claim");
    assert_eq!(claim_a.paid_cents, pool_before_claims);
    assert!(claim_a.uncovered_cents > 0);
    assert_eq!(claim_a.pool_balance_after_cents, 0);
    assert_eq!(world.insurance_pool_balance_cents(), 0);
    assert_eq!(
        claim_a.policy.paid_cents + claim_a.policy.uncovered_cents,
        10_000
    );
    assert!(world.venue_balance(&lender, Wallet::Vault) >= 0);
    assert_conserved(&world);

    // Second claim with an empty pool fails closed with no state delta.
    let before_b = world.clone();
    let claim_b = world
        .claim_insurance_policy(&lender, &policy_b.id, due + DAY_MS)
        .expect_err("insolvent pool");
    assert!(matches!(claim_b, WorldError::InsuranceInsolvent));
    assert_eq!(world, before_b);
    assert_eq!(
        world.credit.insurance.policies[&policy_b.id].status,
        "active"
    );

    // Tracked external funding restores solvency; claim remains bounded.
    world
        .fund_insurance_pool_external(300, due + DAY_MS)
        .expect("top up pool");
    let claim_b = world
        .claim_insurance_policy(&lender, &policy_b.id, due + DAY_MS)
        .expect("bounded claim");
    assert_eq!(claim_b.paid_cents, 300);
    assert_eq!(claim_b.uncovered_cents, 10_000 - 300);
    assert_eq!(world.insurance_pool_balance_cents(), 0);
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");
}

#[test]
fn house_credit_default_loss_records_and_claim_pays_house_from_pool() {
    let mut world = setup_insured_world();
    let borrower = add_profile(&mut world, "House Borrower");
    fund_vault(&mut world, &borrower, 100_000);
    let (instance, _stack, _collateral_value) = mint_collateral(&mut world, &borrower, false);
    world
        .add_credit_collateral(
            &borrower,
            &engine::credit::CreditCollateralRequest {
                instance_ids: vec![instance.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("house collateral");
    let limit = world.credit_summary(&borrower).credit_limit_cents;
    let principal = limit * 9 / 10;
    let borrowed = world
        .borrow_credit(
            &borrower,
            &engine::credit::CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow house loan");
    let policy = world
        .open_insurance_policy(
            &borrower,
            &policy_request("house", &borrowed.loan.id, principal),
            T0,
        )
        .expect("house policy");
    assert_eq!(
        policy.beneficiary_actor,
        engine::vault::state::HOUSE_TREASURY_ACTOR
    );
    world
        .fund_insurance_pool_external(100_000, T0)
        .expect("external funding");

    let unique = cheapest_unique(&world);
    world.market.ensure_state(&unique).ok();
    if let Some(state) = world.market.skus.get_mut(&unique) {
        state.reference_price_cents = 10;
        state.reference_anchor_cents = 10;
        state.fvm_cents = 10;
        state.fvm_tick_start_cents = 10;
    }
    world.world_time_ms = T0 + 300_000;
    world.on_credit_tick(T0 + 300_000);
    assert!(world.credit_summary(&borrower).loan.is_none());
    let loss = world
        .credit
        .insurance
        .house_default_losses
        .get(&borrowed.loan.id)
        .copied()
        .expect("house default loss");
    assert!(loss > 0);
    let pool_before = world.insurance_pool_balance_cents();
    let house_before = world.vault.house.treasury.reserve_cents;
    let claim = world
        .claim_insurance_policy(
            engine::vault::state::HOUSE_TREASURY_ACTOR,
            &policy.id,
            T0 + 300_000,
        )
        .expect("house claim");
    let expected = loss.min(principal).min(pool_before);
    assert_eq!(claim.paid_cents, expected);
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        house_before + expected
    );
    assert_eq!(world.insurance_pool_balance_cents(), pool_before - expected);
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");
}

#[test]
fn defaulted_interbank_collateral_auctions_via_lot_settlement_with_guarantee_payout() {
    let mut world = setup_insured_world();
    world.rules.credit.insurance.default_auction_discount_bps = 9_500;
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    let buyer = add_profile(&mut world, "Buyer");
    fund_vault(&mut world, &lender, 500_000);
    fund_vault(&mut world, &buyer, 500_000);
    let (instance, stack_id, collateral_value) = mint_collateral(&mut world, &borrower, true);
    let stack = world
        .inventory
        .stacks
        .get(&stack_id.clone().expect("stack"))
        .cloned()
        .expect("stack stored");
    let stack_sku = stack.sku.clone();
    let principal = (collateral_value * 5_000 / 10_000).max(1_000);
    let loan = draw_interbank_loan(
        &mut world,
        &lender,
        &borrower,
        principal,
        3,
        vec![instance.clone()],
        vec![StackLine {
            sku: stack_sku.clone(),
            qty: 5,
        }],
    );
    assert_eq!(
        world.inventory.instances[&instance]
            .collateral_id
            .as_deref(),
        Some(INTERBANK_COLLATERAL_MARKER)
    );
    let policy = world
        .open_insurance_policy(
            &lender,
            &policy_request("interbank", &loan.id, principal),
            T0,
        )
        .expect("policy");
    let premium = policy.premium_cents;
    world
        .fund_insurance_pool_external(200_000, T0)
        .expect("fund pool");
    assert_eq!(world.insurance_pool_balance_cents(), 200_000 + premium);

    drain_vault(&mut world, &borrower, &lender);
    let supply_before = money_supply(&world);
    let live_units_before = world.supply_ledger_summary().live_units;
    let due = loan.due_at_ms;
    world.world_time_ms = due;
    world.on_interbank_tick(due);

    let defaulted = world.credit.interbank.loans[&loan.id].clone();
    assert_eq!(defaulted.status, "defaulted");
    let written_off = defaulted.written_off_cents;
    assert!(written_off >= principal);
    assert_eq!(defaulted.collateral_instances, Vec::<String>::new());
    assert_eq!(defaulted.collateral_stacks, Vec::<String>::new());
    let auction = world
        .credit
        .insurance
        .default_auctions
        .values()
        .find(|auction| auction.loan_id == loan.id)
        .cloned()
        .expect("default auction");
    assert_eq!(auction.status, "live");
    assert_eq!(auction.lender_actor, lender);
    assert_eq!(auction.borrower_actor, borrower);
    assert_eq!(auction.debt_cents, written_off);
    let lot = world.lot_snapshot(&auction.lot_id).expect("lot");
    assert_eq!(lot.kind, LotKind::Liquidation);
    assert_eq!(lot.status, LotStatus::Live);
    assert_eq!(lot.owner_id, lender);
    assert_eq!(lot.items.len(), 2);
    assert_eq!(world.inventory.instances[&instance].owner_id, lender);
    assert_eq!(world.inventory.instances[&instance].collateral_id, None);
    assert_eq!(
        world.inventory.instances[&instance]
            .escrow_order_id
            .as_deref(),
        Some(format!("lot:{}", auction.lot_id).as_str())
    );
    assert!(
        !world
            .inventory
            .stacks
            .contains_key(&stack_id.clone().expect("stack"))
    );
    let defaulted_snapshot = world.to_snapshot_value().expect("snapshot");
    assert!(defaulted_snapshot["credit"].get("insurance").is_some());
    let restored = World::from_snapshot_value(defaulted_snapshot).expect("restore");
    assert_eq!(restored.credit.insurance, world.credit.insurance);
    assert_eq!(
        world.supply_ledger_summary().live_units,
        live_units_before,
        "auction escrow preserves item supply"
    );
    world
        .validate_invariants()
        .expect("invariants after default auction");

    unlock_elias(&mut world, &buyer);
    let buy_now = lot.buy_now_cents.expect("default auction buy now");
    let lender_before = world.venue_balance(&lender, Wallet::Vault);
    let borrower_before = world.venue_balance(&borrower, Wallet::Vault);
    let buyer_before = world.venue_balance(&buyer, Wallet::Vault);
    let pool_before = world.insurance_pool_balance_cents();
    let house_before = world.vault.house.treasury.reserve_cents;
    let settled = world
        .buy_lot_now(&buyer, &auction.lot_id, due)
        .expect("settle default auction");
    assert_eq!(settled.status, LotStatus::Settled);
    let settlement = settled.settlement.expect("settlement");
    assert_eq!(settlement.hammer_cents, buy_now);
    let commission = buy_now * 500 / 10_000;
    let seller_proceeds = buy_now - commission;
    assert_eq!(settlement.commission_cents, commission);
    assert_eq!(settlement.seller_proceeds_cents, seller_proceeds);
    let lender_repaid = seller_proceeds.min(written_off);
    let refund = seller_proceeds - lender_repaid;
    let shortfall = written_off - lender_repaid;
    let guarantee_paid = shortfall.min(principal).min(pool_before);
    assert_eq!(
        world.venue_balance(&buyer, Wallet::Vault),
        buyer_before - buy_now
    );
    assert_eq!(
        world.venue_balance(&lender, Wallet::Vault),
        lender_before + lender_repaid + guarantee_paid
    );
    assert_eq!(
        world.venue_balance(&borrower, Wallet::Vault),
        borrower_before + refund
    );
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        house_before + commission
    );
    assert_eq!(
        world.insurance_pool_balance_cents(),
        pool_before - guarantee_paid
    );
    let after_auction = world.credit.insurance.default_auctions[&auction.id].clone();
    assert_eq!(after_auction.status, "settled");
    assert_eq!(after_auction.recovered_cents, lender_repaid);
    assert_eq!(after_auction.borrower_refund_cents, refund);
    assert_eq!(after_auction.guarantee_paid_cents, guarantee_paid);
    assert_eq!(
        world.credit.interbank.loans[&loan.id].written_off_cents,
        shortfall
    );
    assert_eq!(
        world.credit.interbank.total_bad_debt_cents, shortfall,
        "auction recovery reduces booked interbank bad debt"
    );
    let claimed = world.credit.insurance.policies[&policy.id].clone();
    assert_eq!(claimed.status, "claimed");
    assert_eq!(claimed.paid_cents, guarantee_paid);
    assert_eq!(claimed.uncovered_cents, 0);
    assert_eq!(world.inventory.instances[&instance].owner_id, buyer);
    assert_eq!(world.inventory.instances[&instance].escrow_order_id, None);
    assert!(
        world
            .owned_stacks(&buyer)
            .iter()
            .any(|stack| stack.sku == stack_sku && stack.qty == 5)
    );
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == lender
            && entry.kind == LedgerKind::InsuranceClaim
            && entry.amount_cents == guarantee_paid
            && entry.reference.as_deref() == Some(policy.id.as_str())
    }));
    if refund > 0 {
        assert!(world.ledger.iter().any(|entry| {
            entry.profile_id == borrower
                && entry.kind == LedgerKind::DefaultAuctionProceeds
                && entry.amount_cents == refund
        }));
    }
    assert_eq!(money_supply(&world).total_cents, supply_before.total_cents);
    assert_conserved(&world);
    assert_eq!(world.supply_ledger_summary().live_units, live_units_before);
    // No double payout after settlement.
    let after_settlement = world.clone();
    let double_claim = world
        .claim_insurance_policy(&lender, &policy.id, due)
        .expect_err("claimed policy");
    assert!(matches!(
        double_claim,
        WorldError::InsuranceRuleViolation(_)
    ));
    assert_eq!(world, after_settlement);
    world
        .validate_invariants()
        .expect("invariants after settlement");
}

#[test]
fn defaulted_collateral_auction_excess_refunds_borrower() {
    let mut world = setup_insured_world();
    world.rules.credit.insurance.default_auction_discount_bps = 2_000;
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    let buyer = add_profile(&mut world, "Buyer");
    fund_vault(&mut world, &lender, 500_000);
    fund_vault(&mut world, &buyer, 500_000);
    let (instance, stack_id, _collateral_value) = mint_collateral(&mut world, &borrower, true);
    let stack_sku = world
        .inventory
        .stacks
        .get(&stack_id.clone().expect("stack"))
        .expect("stack")
        .sku
        .clone();
    let principal = 1_000;
    let loan = draw_interbank_loan(
        &mut world,
        &lender,
        &borrower,
        principal,
        3,
        vec![instance],
        vec![StackLine {
            sku: stack_sku,
            qty: 5,
        }],
    );
    let policy = world
        .open_insurance_policy(
            &lender,
            &policy_request("interbank", &loan.id, principal),
            T0,
        )
        .expect("policy");
    let pool_before = world.insurance_pool_balance_cents();

    drain_vault(&mut world, &borrower, &lender);
    let due = loan.due_at_ms;
    world.world_time_ms = due;
    world.on_interbank_tick(due);
    let written_off = world.credit.interbank.loans[&loan.id].written_off_cents;
    assert!(written_off >= principal);
    let auction = world
        .credit
        .insurance
        .default_auctions
        .values()
        .find(|auction| auction.loan_id == loan.id)
        .cloned()
        .expect("auction");
    let lot = world.lot_snapshot(&auction.lot_id).expect("lot");
    let buy_now = lot.buy_now_cents.expect("buy now");
    unlock_elias(&mut world, &buyer);
    let lender_before = world.venue_balance(&lender, Wallet::Vault);
    let borrower_before = world.venue_balance(&borrower, Wallet::Vault);
    let buyer_before = world.venue_balance(&buyer, Wallet::Vault);
    let bought = world
        .buy_lot_now(&buyer, &auction.lot_id, due)
        .expect("buy default auction");
    let settlement = bought.settlement.expect("settlement");
    let seller_proceeds = settlement.seller_proceeds_cents;
    assert!(
        seller_proceeds > written_off,
        "test requires excess proceeds: proceeds {seller_proceeds} debt {written_off}"
    );
    let refund = seller_proceeds - written_off;
    assert!(refund > 0);
    assert_eq!(
        world.venue_balance(&buyer, Wallet::Vault),
        buyer_before - buy_now
    );
    assert_eq!(
        world.venue_balance(&lender, Wallet::Vault),
        lender_before + written_off
    );
    assert_eq!(
        world.venue_balance(&borrower, Wallet::Vault),
        borrower_before + refund
    );
    assert_eq!(world.insurance_pool_balance_cents(), pool_before);
    assert_eq!(world.credit.interbank.loans[&loan.id].written_off_cents, 0);
    assert_eq!(world.credit.interbank.total_bad_debt_cents, 0);
    let settled = world.credit.insurance.default_auctions[&auction.id].clone();
    assert_eq!(settled.status, "settled");
    assert_eq!(settled.borrower_refund_cents, refund);
    assert_eq!(settled.guarantee_paid_cents, 0);
    assert_eq!(world.credit.insurance.policies[&policy.id].status, "active");
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == borrower
            && entry.kind == LedgerKind::DefaultAuctionProceeds
            && entry.amount_cents == refund
    }));
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");
}

#[test]
fn cancelled_default_collateral_auction_returns_items_to_lender_and_marks_closed() {
    let mut world = setup_insured_world();
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 500_000);
    let (instance, stack_id, collateral_value) = mint_collateral(&mut world, &borrower, true);
    let stack = world
        .inventory
        .stacks
        .get(&stack_id.clone().expect("stack"))
        .cloned()
        .expect("stack");
    let stack_sku = stack.sku.clone();
    let stack_qty = stack.qty;
    let principal = (collateral_value * 4_000 / 10_000).max(1_000);
    let loan = draw_interbank_loan(
        &mut world,
        &lender,
        &borrower,
        principal,
        3,
        vec![instance.clone()],
        vec![StackLine {
            sku: stack_sku.clone(),
            qty: stack_qty,
        }],
    );
    let policy = world
        .open_insurance_policy(
            &lender,
            &policy_request("interbank", &loan.id, principal),
            T0,
        )
        .expect("policy");
    world
        .fund_insurance_pool_external(50_000, T0)
        .expect("fund pool");
    drain_vault(&mut world, &borrower, &lender);
    let due = loan.due_at_ms;
    world.world_time_ms = due;
    world.on_interbank_tick(due);
    let auction = world
        .credit
        .insurance
        .default_auctions
        .values()
        .find(|auction| auction.loan_id == loan.id)
        .cloned()
        .expect("auction");
    let lot = world.lot_snapshot(&auction.lot_id).expect("lot");
    // Lender cannot self-cancel a default auction lot; operator cancel returns
    // the escrowed collateral to the lender and closes the auction record.
    let player_cancel = world
        .cancel_lot(&lender, &lot.id, due)
        .expect_err("player cannot cancel default auction");
    assert!(matches!(player_cancel, WorldError::InvalidLot(_)));
    let cancelled = world
        .operator_cancel_lot(&lot.id, "default auction cleanup", due)
        .expect("operator cancel");
    assert_eq!(cancelled.status, LotStatus::Cancelled);
    let closed = world.credit.insurance.default_auctions[&auction.id].clone();
    assert_eq!(closed.status, "cancelled");
    assert_eq!(world.inventory.instances[&instance].owner_id, lender);
    assert_eq!(world.inventory.instances[&instance].escrow_order_id, None);
    assert_eq!(world.inventory.instances[&instance].collateral_id, None);
    assert!(
        world
            .inventory
            .stacks
            .values()
            .any(|stack| stack.owner_id == lender
                && stack.sku == stack_sku
                && stack.qty == stack_qty)
    );
    // Retained collateral value covers the defaulted debt, so no unsecured
    // loss remains for a guarantee claim (no double recovery / pool drain).
    let expected_recovery = closed.collateral_value_cents.min(closed.debt_cents);
    assert!(expected_recovery > 0);
    assert_eq!(closed.returned_collateral_value_cents, expected_recovery);
    assert_eq!(
        world.credit.interbank.loans[&loan.id].written_off_cents,
        closed.debt_cents - expected_recovery
    );
    let remaining_loss = world.credit.interbank.loans[&loan.id].written_off_cents;
    assert_eq!(remaining_loss, 0);
    assert_eq!(world.credit.interbank.total_bad_debt_cents, remaining_loss);
    let pool_before = world.insurance_pool_balance_cents();
    let after_cancel = world.clone();
    let claim = world
        .claim_insurance_policy(&lender, &policy.id, due)
        .expect_err("retained collateral covers default loss");
    assert!(matches!(claim, WorldError::InsuranceRuleViolation(_)));
    assert_eq!(world, after_cancel);
    assert_eq!(world.insurance_pool_balance_cents(), pool_before);
    assert_eq!(world.credit.insurance.policies[&policy.id].status, "active");
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");
}

#[test]
fn unsold_default_auction_returned_collateral_caps_claim_and_conserves() {
    let mut world = setup_insured_world();
    let fixture = setup_partial_default_auction(&mut world);
    let lot = world
        .lot_snapshot(&world.credit.insurance.default_auctions[&fixture.auction_id].lot_id)
        .expect("lot");
    let supply_before = money_supply(&world);
    world.world_time_ms = lot.end_at_ms;
    world.on_venues_tick(lot.end_at_ms);
    let unsold = world
        .lot_snapshot(&world.credit.insurance.default_auctions[&fixture.auction_id].lot_id)
        .expect("lot");
    assert_eq!(unsold.status, LotStatus::Unsold);
    let auction = world.credit.insurance.default_auctions[&fixture.auction_id].clone();
    assert_eq!(auction.status, "unsold");
    assert_eq!(
        auction.returned_collateral_value_cents,
        fixture.collateral_value_cents
    );
    let remaining = fixture.debt_cents - fixture.collateral_value_cents;
    assert_eq!(
        world.credit.interbank.loans[&fixture.loan_id].written_off_cents,
        remaining
    );
    assert_eq!(world.credit.interbank.total_bad_debt_cents, remaining);
    assert_eq!(
        world.inventory.instances[&fixture.instance_id].owner_id,
        fixture.lender
    );
    assert!(
        world
            .inventory
            .stacks
            .values()
            .any(|stack| stack.owner_id == fixture.lender
                && stack.sku == fixture.stack_sku
                && stack.qty == fixture.stack_qty)
    );
    let pool_before = world.insurance_pool_balance_cents();
    let policy = world.credit.insurance.policies[&fixture.policy_id].clone();
    let claim = world
        .claim_insurance_policy(&fixture.lender, &fixture.policy_id, lot.end_at_ms)
        .expect("partial unsecured claim");
    let expected_eligible = policy.covered_cents.min(remaining);
    let expected_paid = expected_eligible.min(pool_before);
    assert_eq!(claim.paid_cents, expected_paid);
    assert!(claim.paid_cents < fixture.debt_cents);
    assert!(
        fixture.collateral_value_cents + claim.paid_cents <= fixture.debt_cents,
        "lender recovery exceeds defaulted debt"
    );
    assert_eq!(
        world.insurance_pool_balance_cents(),
        pool_before - expected_paid
    );
    let after_claim = world.clone();
    let double_claim = world
        .claim_insurance_policy(&fixture.lender, &fixture.policy_id, lot.end_at_ms)
        .expect_err("double claim");
    assert!(matches!(
        double_claim,
        WorldError::InsuranceRuleViolation(_)
    ));
    assert_eq!(world, after_claim);
    assert_eq!(money_supply(&world).total_cents, supply_before.total_cents);
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");
    let _ = fixture.borrower;
}

#[test]
fn cancelled_default_auction_partial_collateral_caps_claim_and_conserves() {
    let mut world = setup_insured_world();
    let fixture = setup_partial_default_auction(&mut world);
    let lot_id = world.credit.insurance.default_auctions[&fixture.auction_id]
        .lot_id
        .clone();
    let due = world.world_time_ms;
    let cancelled = world
        .operator_cancel_lot(&lot_id, "partial collateral cancel", due)
        .expect("cancel default auction");
    assert_eq!(cancelled.status, LotStatus::Cancelled);
    let auction = world.credit.insurance.default_auctions[&fixture.auction_id].clone();
    assert_eq!(auction.status, "cancelled");
    assert_eq!(
        auction.returned_collateral_value_cents,
        fixture.collateral_value_cents
    );
    let remaining = fixture.debt_cents - fixture.collateral_value_cents;
    assert_eq!(
        world.credit.interbank.loans[&fixture.loan_id].written_off_cents,
        remaining
    );
    assert_eq!(world.credit.interbank.total_bad_debt_cents, remaining);
    let pool_before = world.insurance_pool_balance_cents();
    let policy = world.credit.insurance.policies[&fixture.policy_id].clone();
    let claim = world
        .claim_insurance_policy(&fixture.lender, &fixture.policy_id, due)
        .expect("partial unsecured claim after cancel");
    let expected_paid = policy.covered_cents.min(remaining).min(pool_before);
    assert_eq!(claim.paid_cents, expected_paid);
    assert!(fixture.collateral_value_cents + claim.paid_cents <= fixture.debt_cents);
    assert_eq!(
        world.insurance_pool_balance_cents(),
        pool_before - expected_paid
    );
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");
    let _ = fixture.borrower;
}

#[test]
fn direct_seizure_with_insurance_accounts_for_collateral_before_claim() {
    let mut world = setup_insured_world();
    world.rules.credit.insurance.max_default_auctions = 1;
    let lender = add_profile(&mut world, "Lender");
    let borrower_a = add_profile(&mut world, "Borrower A");
    let borrower_b = add_profile(&mut world, "Borrower B");
    fund_vault(&mut world, &lender, 1_000_000);
    let (instance_a, _stack_a, _value_a) = mint_collateral(&mut world, &borrower_a, false);
    let (instance_b, _stack_b, _value_b) = mint_collateral(&mut world, &borrower_b, false);
    let loan_a = draw_interbank_loan(
        &mut world,
        &lender,
        &borrower_a,
        1_000,
        3,
        vec![instance_a],
        Vec::new(),
    );
    let loan_b = draw_interbank_loan(
        &mut world,
        &lender,
        &borrower_b,
        1_000,
        3,
        vec![instance_b.clone()],
        Vec::new(),
    );
    let policy_b = world
        .open_insurance_policy(&lender, &policy_request("interbank", &loan_b.id, 1_000), T0)
        .expect("policy b");
    world
        .fund_insurance_pool_external(50_000, T0)
        .expect("fund pool");
    drain_vault(&mut world, &borrower_a, &lender);
    drain_vault(&mut world, &borrower_b, &lender);
    let live_units_before = world.supply_ledger_summary().live_units;
    let due = loan_a.due_at_ms.min(loan_b.due_at_ms);
    world.world_time_ms = due;
    world.on_interbank_tick(due);
    assert_eq!(world.credit.interbank.loans[&loan_a.id].status, "defaulted");
    assert_eq!(world.credit.interbank.loans[&loan_b.id].status, "defaulted");
    assert_eq!(world.credit.insurance.default_auctions.len(), 1);
    assert_eq!(
        world.credit.interbank.loans[&loan_b.id].written_off_cents, 0,
        "directly seized collateral covers the defaulted debt"
    );
    assert_eq!(world.inventory.instances[&instance_b].owner_id, lender);
    assert_eq!(world.inventory.instances[&instance_b].collateral_id, None);
    let pool_before = world.insurance_pool_balance_cents();
    let after_default = world.clone();
    let claim = world
        .claim_insurance_policy(&lender, &policy_b.id, due)
        .expect_err("no unsecured loss after direct seizure");
    assert!(matches!(claim, WorldError::InsuranceRuleViolation(_)));
    assert_eq!(world, after_default);
    assert_eq!(world.insurance_pool_balance_cents(), pool_before);
    assert_eq!(world.supply_ledger_summary().live_units, live_units_before);
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");
}

#[test]
fn expired_policy_renewal_after_interbank_default_is_rejected_atomically() {
    let mut world = setup_insured_world();
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 200_000);
    fund_vault(&mut world, &borrower, 50_000);
    let (instance, _stack, collateral_value) = mint_collateral(&mut world, &borrower, false);
    let principal = (collateral_value * 4_000 / 10_000).clamp(1_000, 20_000);
    let loan = draw_interbank_loan(
        &mut world,
        &lender,
        &borrower,
        principal,
        3,
        vec![instance],
        Vec::new(),
    );
    let policy = world
        .open_insurance_policy(
            &lender,
            &policy_request_with_term("interbank", &loan.id, principal, 1),
            T0,
        )
        .expect("policy");
    world.world_time_ms = T0 + DAY_MS;
    world.on_insurance_tick(T0 + DAY_MS);
    assert_eq!(
        world.credit.insurance.policies[&policy.id].status,
        "expired"
    );
    drain_vault(&mut world, &borrower, &lender);
    let due = loan.due_at_ms;
    world.world_time_ms = due;
    world.on_interbank_tick(due);
    assert_eq!(world.credit.interbank.loans[&loan.id].status, "defaulted");
    let pool_before = world.insurance_pool_balance_cents();
    let before_renew = world.clone();
    let renew = world
        .renew_insurance_policy(&lender, &policy.id, due)
        .expect_err("known loss cannot be renewed");
    assert!(matches!(renew, WorldError::InsuranceRuleViolation(_)));
    assert_eq!(world, before_renew);
    assert_eq!(world.insurance_pool_balance_cents(), pool_before);
    assert_eq!(
        world.credit.insurance.policies[&policy.id].status,
        "expired"
    );
    let claim = world
        .claim_insurance_policy(&lender, &policy.id, due)
        .expect_err("expired policy cannot claim");
    assert!(matches!(claim, WorldError::InsuranceRuleViolation(_)));
    assert_eq!(world, before_renew);
    assert_eq!(world.insurance_pool_balance_cents(), pool_before);
}

#[test]
fn renewal_rejected_for_repaid_interbank_and_defaulted_house_loans() {
    // Reaped/closed interbank loan cannot be renewed.
    let mut world = setup_insured_world();
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    fund_vault(&mut world, &lender, 200_000);
    fund_vault(&mut world, &borrower, 200_000);
    let (instance, _stack, collateral_value) = mint_collateral(&mut world, &borrower, false);
    let principal = (collateral_value * 4_000 / 10_000).clamp(1_000, 20_000);
    let loan = draw_interbank_loan(
        &mut world,
        &lender,
        &borrower,
        principal,
        10,
        vec![instance],
        Vec::new(),
    );
    let policy = world
        .open_insurance_policy(
            &lender,
            &policy_request("interbank", &loan.id, principal),
            T0,
        )
        .expect("policy");
    world
        .repay_interbank_loan(
            &borrower,
            &engine::credit::InterbankRepayRequest {
                loan_id: loan.id.clone(),
                amount_cents: None,
            },
            T0 + DAY_MS,
        )
        .expect("repay");
    assert_eq!(world.credit.interbank.loans[&loan.id].status, "repaid");
    let pool_before = world.insurance_pool_balance_cents();
    let before_renew = world.clone();
    let renew = world
        .renew_insurance_policy(&lender, &policy.id, T0 + DAY_MS)
        .expect_err("repaid loan cannot be renewed");
    assert!(matches!(renew, WorldError::InsuranceRuleViolation(_)));
    assert_eq!(world, before_renew);
    assert_eq!(world.insurance_pool_balance_cents(), pool_before);

    // Defaulted/liquidated house loan cannot be renewed after expiry either.
    let mut world = setup_insured_world();
    let borrower = add_profile(&mut world, "House Borrower");
    fund_vault(&mut world, &borrower, 100_000);
    let (instance, _stack, _value) = mint_collateral(&mut world, &borrower, false);
    let unique_sku = world.inventory.instances[&instance].sku.clone();
    world
        .add_credit_collateral(
            &borrower,
            &engine::credit::CreditCollateralRequest {
                instance_ids: vec![instance],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("house collateral");
    let limit = world.credit_summary(&borrower).credit_limit_cents;
    let principal = limit * 9 / 10;
    let borrowed = world
        .borrow_credit(
            &borrower,
            &engine::credit::CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            T0,
        )
        .expect("house borrow");
    let policy = world
        .open_insurance_policy(
            &borrower,
            &policy_request_with_term("house", &borrowed.loan.id, principal, 1),
            T0,
        )
        .expect("house policy");
    world.world_time_ms = T0 + DAY_MS;
    world.on_insurance_tick(T0 + DAY_MS);
    crash_market_fvm(&mut world, &unique_sku, 10);
    world.world_time_ms = T0 + DAY_MS + 300_000;
    world.on_credit_tick(T0 + DAY_MS + 300_000);
    assert!(world.credit_summary(&borrower).loan.is_none());
    assert!(
        world
            .credit
            .insurance
            .house_default_losses
            .get(&borrowed.loan.id)
            .copied()
            .unwrap_or(0)
            > 0
    );
    let before_renew = world.clone();
    let renew = world
        .renew_insurance_policy(&borrower, &policy.id, T0 + DAY_MS + 300_000)
        .expect_err("defaulted house loan cannot be renewed");
    assert!(matches!(renew, WorldError::InsuranceRuleViolation(_)));
    assert_eq!(world, before_renew);
}

#[test]
fn default_auction_settlement_preflight_rejects_missing_borrower_account() {
    let mut world = setup_insured_world();
    let lender = add_profile(&mut world, "Lender");
    let buyer = add_profile(&mut world, "Buyer");
    fund_vault(&mut world, &lender, 500_000);
    fund_vault(&mut world, &buyer, 500_000);
    let borrower = "venue_borrower".to_string();
    open_venue_account(&mut world, &borrower).expect("open venue borrower");
    let (instance, _stack, _value) = mint_collateral(&mut world, &borrower, false);
    let loan = draw_interbank_loan(
        &mut world,
        &lender,
        &borrower,
        1_000,
        3,
        vec![instance],
        Vec::new(),
    );
    let policy = world
        .open_insurance_policy(&lender, &policy_request("interbank", &loan.id, 1_000), T0)
        .expect("policy");
    drain_vault(&mut world, &borrower, &lender);
    let due = loan.due_at_ms;
    world.world_time_ms = due;
    world.on_interbank_tick(due);
    let auction = world
        .credit
        .insurance
        .default_auctions
        .values()
        .find(|auction| auction.loan_id == loan.id)
        .cloned()
        .expect("auction");
    let lot = world.lot_snapshot(&auction.lot_id).expect("lot");
    assert!(
        lot.buy_now_cents.unwrap_or(0) > world.credit.interbank.loans[&loan.id].written_off_cents
    );
    world.venue_accounts.accounts.remove(&borrower);
    unlock_elias(&mut world, &buyer);
    let before = world.clone();
    let failed = world
        .buy_lot_now(&buyer, &auction.lot_id, due)
        .expect_err("missing borrower refund recipient must fail preflight");
    assert!(matches!(failed, WorldError::InvalidLot(_)));
    assert_eq!(world, before);
    assert_eq!(
        world.lot_snapshot(&auction.lot_id).expect("lot").status,
        LotStatus::Live
    );
    assert_eq!(
        world.credit.insurance.default_auctions[&auction.id].status,
        "live"
    );
    let cancelled = world
        .operator_cancel_lot(&auction.lot_id, "missing borrower cleanup", due)
        .expect("operator cancel");
    assert_eq!(cancelled.status, LotStatus::Cancelled);
    assert_eq!(
        world.credit.insurance.default_auctions[&auction.id].status,
        "cancelled"
    );
    let closed = world.credit.insurance.default_auctions[&auction.id].clone();
    assert!(closed.returned_collateral_value_cents > 0);
    let pool_before = world.insurance_pool_balance_cents();
    let claim = world
        .claim_insurance_policy(&lender, &policy.id, due)
        .expect_err("collateral covered default loss");
    assert!(matches!(claim, WorldError::InsuranceRuleViolation(_)));
    assert_eq!(world.insurance_pool_balance_cents(), pool_before);
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");
}

#[test]
fn default_auction_settlement_refunds_retired_borrower_and_conserves() {
    let mut world = setup_insured_world();
    let lender = add_profile(&mut world, "Lender");
    let borrower = add_profile(&mut world, "Borrower");
    let buyer = add_profile(&mut world, "Buyer");
    fund_vault(&mut world, &lender, 500_000);
    fund_vault(&mut world, &buyer, 500_000);
    let (instance, _stack, _value) = mint_collateral(&mut world, &borrower, false);
    let loan = draw_interbank_loan(
        &mut world,
        &lender,
        &borrower,
        1_000,
        3,
        vec![instance],
        Vec::new(),
    );
    drain_vault(&mut world, &borrower, &lender);
    let due = loan.due_at_ms;
    world.world_time_ms = due;
    world.on_interbank_tick(due);
    let auction = world
        .credit
        .insurance
        .default_auctions
        .values()
        .find(|auction| auction.loan_id == loan.id)
        .cloned()
        .expect("auction");
    world
        .retire_profile(&borrower, due)
        .expect("retire defaulted borrower");
    assert!(world.profile(&borrower).expect("profile").retired);
    let lot = world.lot_snapshot(&auction.lot_id).expect("lot");
    let buy_now = lot.buy_now_cents.expect("buy now");
    unlock_elias(&mut world, &buyer);
    let lender_before = world.venue_balance(&lender, Wallet::Vault);
    let borrower_before = world.venue_balance(&borrower, Wallet::Vault);
    let buyer_before = world.venue_balance(&buyer, Wallet::Vault);
    let written_off = world.credit.interbank.loans[&loan.id].written_off_cents;
    let settled = world
        .buy_lot_now(&buyer, &auction.lot_id, due)
        .expect("buy default auction with retired borrower");
    assert_eq!(settled.status, LotStatus::Settled);
    let settlement = settled.settlement.expect("settlement");
    assert!(
        settlement.seller_proceeds_cents > written_off,
        "test requires a surplus refund"
    );
    let refund = settlement.seller_proceeds_cents - written_off;
    assert_eq!(
        world.venue_balance(&buyer, Wallet::Vault),
        buyer_before - buy_now
    );
    assert_eq!(
        world.venue_balance(&lender, Wallet::Vault),
        lender_before + written_off
    );
    assert_eq!(
        world.venue_balance(&borrower, Wallet::Vault),
        borrower_before + refund
    );
    let settled_auction = world.credit.insurance.default_auctions[&auction.id].clone();
    assert_eq!(settled_auction.status, "settled");
    assert_eq!(settled_auction.borrower_refund_cents, refund);
    assert_eq!(settled_auction.surplus_fallback_cents, 0);
    assert_eq!(world.credit.interbank.loans[&loan.id].written_off_cents, 0);
    assert_conserved(&world);
    world.validate_invariants().expect("invariants");
}
