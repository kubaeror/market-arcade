//! Defaulted-collateral auction lifecycle, settlement, cancellation and seizure scenarios.

use domain::enums::{ContactId, Wallet};
use engine::WorldError;
use engine::credit::INTERBANK_COLLATERAL_MARKER;
use engine::economy::{money_supply, open_venue_account};
use engine::ledger::LedgerKind;
use engine::lots::{LotKind, LotStatus};
use engine::venues::StackLine;
use engine::world::World;

use super::support::*;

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
