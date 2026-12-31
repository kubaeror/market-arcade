//! Insurance policy defaults, config validation, premium and claim lifecycle.

use crate::common;

use domain::content::config::InsuranceConfig;
use domain::enums::Wallet;
use engine::WorldError;
use engine::credit::{INSURANCE_POOL_ACTOR, InsurancePolicyRequest, InsuranceState};
use engine::ledger::LedgerKind;
use engine::world::World;

use super::support::*;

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
