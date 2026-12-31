//! Shared fixtures, constants and helpers for credit insurance integration tests.

use domain::enums::{Difficulty, Wallet};
use engine::credit::{
    InsurancePolicyRequest, InterbankDrawRequest, InterbankLoan, InterbankOfferRequest,
};
use engine::economy::{
    ExternalFundingKind, fund_external_contribution, money_supply, post_transfer,
};
use engine::ledger::LedgerKind;
use engine::venues::StackLine;
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const DAY_MS: i64 = 86_400_000;

pub(super) fn setup_insured_world() -> World {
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

pub(super) fn add_profile(world: &mut World, name: &str) -> String {
    world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id
}

pub(super) fn fund_vault(world: &mut World, actor: &str, amount_cents: i64) {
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

pub(super) fn cheapest_unique(world: &World) -> String {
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

pub(super) fn mint_collateral(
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

pub(super) fn draw_interbank_loan(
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

pub(super) fn policy_request(
    kind: &str,
    loan_id: &str,
    coverage_cents: i64,
) -> InsurancePolicyRequest {
    InsurancePolicyRequest {
        reference_kind: kind.to_string(),
        reference_id: loan_id.to_string(),
        coverage_cents,
        term_days: None,
    }
}

pub(super) fn crash_market_fvm(world: &mut World, sku: &str, factor_bps: i64) {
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

pub(super) fn assert_conserved(world: &World) {
    let supply = money_supply(world);
    assert_eq!(supply.conservation_residual_cents, 0);
    assert_eq!(supply.external_net_inflow_cents, supply.total_cents);
}

pub(super) fn drain_vault(world: &mut World, from: &str, to: &str) {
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
