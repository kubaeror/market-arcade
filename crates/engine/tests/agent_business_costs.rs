//! Task T14: operating costs, payroll, dividends, external investor
//! contributions/buybacks, deterministic business hooks, live accounting and
//! conservation.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{Difficulty, Wallet};
use engine::WorldError;
use engine::economy::{
    ExternalFundingKind, OwnershipShare, fund_external_contribution, money_supply,
    open_venue_account, post_transfer,
};
use engine::ledger::LedgerKind;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const TICK_MS: i64 = 300_000;

fn setup() -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world.world_events.content.promo_campaigns.clear();
    world.world_events.content.boom_events.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.world_time_ms = T0;
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.ensure_bots_initialized(T0);
    (world, alice)
}

fn enable_business(world: &mut World) {
    let cfg = &mut world.rules.simulation.agent_business;
    cfg.enabled = true;
    cfg.operating_cost_interval_ticks = 288;
    cfg.operating_cost_flat_cents = 0;
    cfg.operating_cost_bps = 0;
    cfg.max_operating_cost_per_period_cents = 10_000;
    cfg.payroll_interval_ticks = 288;
    cfg.payroll_cents_per_period = 0;
    cfg.max_payroll_per_period_cents = 10_000;
    cfg.dividend_interval_ticks = 2_016;
    cfg.dividend_payout_bps = 2_000;
    cfg.max_dividend_per_period_cents = 50_000;
    cfg.max_shareholders_per_agent = 8;
    cfg.investor_contribution_max_cents = 1_000_000;
    cfg.investor_buyback_max_cents = 1_000_000;
}

fn active_bot(world: &World) -> engine::sim::bots::BotFirm {
    world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && world.bot_balances_cents(&bot.actor_id).0 >= 20_000
                && world.bot_balances_cents(&bot.actor_id).1 >= 20_000
        })
        .cloned()
        .expect("funded active bot")
}

fn assert_conserved(world: &World) {
    let snapshot = money_supply(world);
    assert_eq!(snapshot.conservation_residual_cents, 0);
    assert_eq!(snapshot.external_net_inflow_cents, snapshot.total_cents);
}

fn total_cash(world: &World, actor: &str) -> i64 {
    world.venue_balance(actor, Wallet::Market) + world.venue_balance(actor, Wallet::Vault)
}

fn assert_bot_accounting_synced(world: &World, firm_id: &str) {
    let bot = world.bots.bots.get(firm_id).expect("bot firm");
    let fin = world
        .agent_financials(&bot.actor_id)
        .expect("bot financials");
    let computed = world.agent_risk_budget(bot);
    let expected_budget = if bot.weekly_budget_overridden {
        bot.weekly_budget_cents
    } else {
        computed
    }
    .max(bot.weekly_spent_cents);
    assert_eq!(
        bot.weekly_budget_cents, expected_budget,
        "stored weekly budget must refresh to computed risk budget"
    );
    assert_eq!(fin.weekly_budget_cents, bot.weekly_budget_cents);
    assert_eq!(bot.realized_pnl_cents, fin.realized_pnl_cents);
    assert_eq!(bot.last_net_worth_cents, fin.net_worth_cents);
    assert_eq!(bot.last_unrealized_pnl_cents, fin.unrealized_pnl_cents);
    let leader = world
        .leaderboard(Some("bots"), None)
        .items
        .into_iter()
        .find(|item| item.participant_id == firm_id)
        .expect("bot leaderboard row");
    assert_eq!(leader.net_worth_cents, fin.net_worth_cents);
    assert_eq!(leader.realized_pnl_cents, fin.realized_pnl_cents);
}

#[test]
fn business_config_is_disabled_by_default_and_has_no_state_delta() {
    let (mut world, alice) = setup();
    let bot = active_bot(&world);
    let before = world.clone();
    assert!(!world.rules.simulation.agent_business.enabled);
    assert!(world.economy.business.is_empty());
    let snapshot = world.to_snapshot_value().expect("snapshot");
    assert!(snapshot["economy"].get("business").is_none());

    assert!(matches!(
        world.charge_agent_operating_cost(&bot.actor_id, T0),
        Err(WorldError::BusinessDisabled)
    ));
    assert!(matches!(
        world.pay_agent_payroll(&bot.actor_id, &alice, 1_000, T0),
        Err(WorldError::BusinessDisabled)
    ));
    assert!(matches!(
        world.pay_agent_dividend(&bot.actor_id, 1_000, T0),
        Err(WorldError::BusinessDisabled)
    ));
    assert!(matches!(
        world.external_investor_contribute(
            "investor:alpha",
            &bot.actor_id,
            Wallet::Vault,
            1_000,
            T0
        ),
        Err(WorldError::BusinessDisabled)
    ));
    assert!(matches!(
        world.external_investor_buyback("investor:alpha", &bot.actor_id, Wallet::Vault, 1_000, T0),
        Err(WorldError::BusinessDisabled)
    ));
    assert!(matches!(
        world.set_agent_ownership(
            &bot.actor_id,
            &[OwnershipShare {
                holder_id: alice.clone(),
                share_bps: 10_000,
            }],
            T0,
        ),
        Err(WorldError::BusinessDisabled)
    ));
    assert_eq!(world, before);
    world.on_agent_business_tick(T0 + 288 * TICK_MS);
    assert_eq!(world, before);
    let snapshot_after = world.to_snapshot_value().expect("snapshot after");
    assert_eq!(snapshot_after, snapshot);
}

#[test]
fn operating_cost_is_capped_conserved_and_updates_financials_immediately() {
    let (mut world, _) = setup();
    enable_business(&mut world);
    world
        .rules
        .simulation
        .agent_business
        .operating_cost_flat_cents = 500;
    world.rules.simulation.agent_business.operating_cost_bps = 0;
    let bot = active_bot(&world);
    let fin_before = world.agent_financials(&bot.actor_id).expect("before fin");
    let cash_before = total_cash(&world, &bot.actor_id);
    let house_before = world.vault.house.treasury.reserve_cents;
    let supply_before = money_supply(&world);
    let budget_before = fin_before.weekly_budget_cents;

    let charged = world
        .charge_agent_operating_cost(&bot.actor_id, T0)
        .expect("charge cost");
    assert_eq!(charged, 500);
    let fin_after = world.agent_financials(&bot.actor_id).expect("after fin");
    assert_eq!(total_cash(&world, &bot.actor_id), cash_before - 500);
    assert_eq!(world.vault.house.treasury.reserve_cents, house_before + 500);
    assert_eq!(fin_after.net_worth_cents, fin_before.net_worth_cents - 500);
    assert_eq!(
        fin_after.realized_pnl_cents,
        fin_before.realized_pnl_cents - 500
    );
    assert_eq!(fin_after.operating_costs_cents, 500);
    assert_bot_accounting_synced(&world, &bot.id);
    assert!(
        fin_after.weekly_budget_cents < budget_before,
        "operating cost must immediately lower the live risk budget ({} vs {})",
        fin_after.weekly_budget_cents,
        budget_before
    );
    assert_eq!(world.economy.business.operating_costs[&bot.actor_id], 500);
    let supply_after = money_supply(&world);
    assert_eq!(supply_after.total_cents, supply_before.total_cents);
    assert_conserved(&world);

    // Cap and no-negative bound: enormous configured cost charges at most cap
    // and never more than available cash.
    world
        .rules
        .simulation
        .agent_business
        .operating_cost_flat_cents = 999_999;
    world
        .rules
        .simulation
        .agent_business
        .max_operating_cost_per_period_cents = 2_000;
    let charged_capped = world
        .charge_agent_operating_cost(&bot.actor_id, T0)
        .expect("capped charge");
    assert_eq!(charged_capped, 2_000);

    open_venue_account(&mut world, "tiny_desk").expect("open tiny");
    fund_external_contribution(
        &mut world,
        "tiny_desk",
        Wallet::Market,
        300,
        ExternalFundingKind::VenueSeed,
        None,
        "tiny desk",
        T0,
    )
    .expect("fund tiny");
    world
        .rules
        .simulation
        .agent_business
        .max_operating_cost_per_period_cents = 10_000;
    let tiny_charge = world
        .charge_agent_operating_cost("tiny_desk", T0)
        .expect("tiny charge");
    assert_eq!(tiny_charge, 300);
    assert_eq!(world.venue_balance("tiny_desk", Wallet::Market), 0);
    assert_conserved(&world);
}

#[test]
fn payroll_transfers_to_recipient_with_ledger_and_limits() {
    let (mut world, alice) = setup();
    enable_business(&mut world);
    world
        .rules
        .simulation
        .agent_business
        .max_payroll_per_period_cents = 4_000;
    let bot = active_bot(&world);
    fund_external_contribution(
        &mut world,
        &alice,
        Wallet::Vault,
        50_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "owner funding",
        T0,
    )
    .expect("fund owner");
    // Make the profile the payer so ledger entries are visible.
    let owner = world
        .create_profile("Employer", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.ledger.clear();
    let payer_before = total_cash(&world, &owner);
    let recipient_before = total_cash(&world, &alice);
    let paid = world
        .pay_agent_payroll(&owner, &alice, 3_000, T0)
        .expect("payroll");
    assert_eq!(paid, 3_000);
    assert_eq!(total_cash(&world, &owner), payer_before - 3_000);
    assert_eq!(total_cash(&world, &alice), recipient_before + 3_000);
    let payroll_entry = world
        .ledger
        .iter()
        .find(|entry| entry.profile_id == owner && entry.kind == LedgerKind::Payroll)
        .expect("payer payroll ledger entry");
    assert_eq!(payroll_entry.amount_cents, -3_000);
    assert_eq!(payroll_entry.counterparty_label.as_deref(), Some("Alice"));
    assert!(payroll_entry.note.contains("$30.00"));
    assert!(
        world
            .ledger
            .iter()
            .any(|entry| entry.profile_id == alice && entry.kind == LedgerKind::Payroll)
    );
    assert_eq!(world.economy.business.payroll_paid[&owner], 3_000);
    assert_conserved(&world);
    // Bot payer and bot recipient both refresh live accounting/risk budget.
    let bot_before = world.agent_financials(&bot.actor_id).expect("bot before");
    let bot_budget_before = bot_before.weekly_budget_cents;
    world
        .pay_agent_payroll(&bot.actor_id, &alice, 2_000, T0)
        .expect("bot payroll");
    let bot_after = world.agent_financials(&bot.actor_id).expect("bot after");
    assert_eq!(
        bot_after.net_worth_cents,
        bot_before.net_worth_cents - 2_000
    );
    assert!(bot_after.weekly_budget_cents < bot_budget_before);
    assert_bot_accounting_synced(&world, &bot.id);
    let recipient_before = world
        .agent_financials(&bot.actor_id)
        .expect("recipient before");
    let recipient_budget_before = recipient_before.weekly_budget_cents;
    world
        .pay_agent_payroll(&owner, &bot.actor_id, 1_000, T0)
        .expect("payroll to bot");
    let recipient_after = world
        .agent_financials(&bot.actor_id)
        .expect("recipient after");
    assert_eq!(
        recipient_after.net_worth_cents,
        recipient_before.net_worth_cents + 1_000
    );
    assert!(recipient_after.weekly_budget_cents > recipient_budget_before);
    assert_bot_accounting_synced(&world, &bot.id);
    assert_conserved(&world);

    let before_error = world.clone();
    assert!(matches!(
        world.pay_agent_payroll(&owner, &alice, 5_000, T0),
        Err(WorldError::BusinessRuleViolation(_))
    ));
    assert_eq!(world, before_error);
}

#[test]
fn dividends_allocate_ownership_shares_and_track_external_investor() {
    let (mut world, alice) = setup();
    enable_business(&mut world);
    let bot = active_bot(&world);
    world
        .rules
        .simulation
        .agent_business
        .max_dividend_per_period_cents = 50_000;
    fund_external_contribution(
        &mut world,
        &alice,
        Wallet::Vault,
        50_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "owner funding",
        T0,
    )
    .expect("fund owner");
    let shares = vec![
        OwnershipShare {
            holder_id: alice.clone(),
            share_bps: 5_000,
        },
        OwnershipShare {
            holder_id: "investor:alpha".to_string(),
            share_bps: 2_500,
        },
    ];
    world
        .set_agent_ownership(&bot.actor_id, &shares, T0)
        .expect("set ownership");
    let payer_before = total_cash(&world, &bot.actor_id);
    let alice_before = total_cash(&world, &alice);
    let supply_before = money_supply(&world);
    let fin_before = world.agent_financials(&bot.actor_id).expect("fin before");
    let budget_before = fin_before.weekly_budget_cents;
    let gross = 20_000;
    let distributed = world
        .pay_agent_dividend(&bot.actor_id, gross, T0)
        .expect("dividend");
    assert_eq!(distributed, 15_000, "50% + 25% of gross; 25% retained");
    assert_eq!(total_cash(&world, &bot.actor_id), payer_before - 15_000);
    assert_eq!(total_cash(&world, &alice), alice_before + 10_000);
    let supply_after = money_supply(&world);
    assert_eq!(
        supply_after.total_cents,
        supply_before.total_cents - 5_000,
        "external investor share leaves the internal money supply"
    );
    assert_eq!(
        supply_after.external_net_inflow_cents,
        supply_before.external_net_inflow_cents - 5_000
    );
    assert_conserved(&world);
    let fin_after = world.agent_financials(&bot.actor_id).expect("fin after");
    assert_eq!(
        fin_after.net_worth_cents,
        fin_before.net_worth_cents - 15_000
    );
    assert_eq!(fin_after.dividends_cents, 15_000);
    assert_bot_accounting_synced(&world, &bot.id);
    assert!(fin_after.weekly_budget_cents < budget_before);
    assert_eq!(world.economy.business.dividends_paid[&bot.actor_id], 15_000);
    assert_eq!(
        world.economy.business.dividend_payouts[&bot.actor_id]["investor:alpha"],
        5_000
    );

    // Invalid ownership structures are rejected without state delta.
    let before = world.clone();
    assert!(
        world
            .set_agent_ownership(
                &bot.actor_id,
                &[
                    OwnershipShare {
                        holder_id: alice.clone(),
                        share_bps: 6_000,
                    },
                    OwnershipShare {
                        holder_id: "investor:beta".to_string(),
                        share_bps: 5_000,
                    },
                ],
                T0,
            )
            .is_err()
    );
    assert_eq!(world, before);
    assert!(
        world
            .set_agent_ownership(
                &bot.actor_id,
                &[OwnershipShare {
                    holder_id: "ghost_holder".to_string(),
                    share_bps: 1_000,
                }],
                T0,
            )
            .is_err()
    );
    assert_eq!(world, before);
}

#[test]
fn profile_business_flows_write_user_visible_ledger_entries() {
    let (mut world, alice) = setup();
    enable_business(&mut world);
    let company = world
        .create_profile("Company", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    fund_external_contribution(
        &mut world,
        &alice,
        Wallet::Vault,
        100_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "owner funding",
        T0,
    )
    .expect("fund");
    world.ledger.clear();
    world
        .set_agent_ownership(
            &company,
            &[OwnershipShare {
                holder_id: alice.clone(),
                share_bps: 10_000,
            }],
            T0,
        )
        .expect("ownership");
    let before = total_cash(&world, &company);
    let paid = world
        .pay_agent_dividend(&company, 12_345, T0)
        .expect("dividend");
    assert_eq!(paid, 12_345);
    assert_eq!(total_cash(&world, &company), before - 12_345);
    let entry = world
        .ledger
        .iter()
        .find(|entry| entry.profile_id == company && entry.kind == LedgerKind::Dividend)
        .expect("payer dividend ledger entry");
    assert_eq!(entry.amount_cents, -12_345);
    assert_eq!(entry.counterparty_label.as_deref(), Some("Alice"));
    assert!(entry.note.contains("$123.45"));
    let credit = world
        .ledger
        .iter()
        .find(|entry| entry.profile_id == alice && entry.kind == LedgerKind::Dividend)
        .expect("recipient dividend ledger entry");
    assert_eq!(credit.amount_cents, 12_345);
    assert_eq!(credit.counterparty_label.as_deref(), Some("Company"));
    assert_conserved(&world);
}

#[test]
fn external_investor_contribution_and_buyback_are_tracked_and_conserved() {
    let (mut world, _) = setup();
    enable_business(&mut world);
    world
        .rules
        .simulation
        .agent_business
        .investor_contribution_max_cents = 200_000;
    world
        .rules
        .simulation
        .agent_business
        .investor_buyback_max_cents = 100_000;
    let bot = active_bot(&world);
    let fin_before = world.agent_financials(&bot.actor_id).expect("before");
    let cash_before = total_cash(&world, &bot.actor_id);
    let supply_before = money_supply(&world);
    let budget_before = fin_before.weekly_budget_cents;
    world
        .external_investor_contribute("investor:alpha", &bot.actor_id, Wallet::Vault, 50_000, T0)
        .expect("contribution");
    let fin_after_contribution = world
        .agent_financials(&bot.actor_id)
        .expect("after contribution");
    assert_eq!(total_cash(&world, &bot.actor_id), cash_before + 50_000);
    assert_eq!(
        fin_after_contribution.net_worth_cents,
        fin_before.net_worth_cents + 50_000
    );
    assert_eq!(
        fin_after_contribution.realized_pnl_cents, fin_before.realized_pnl_cents,
        "external investor contribution is capital, not trading profit"
    );
    assert_eq!(fin_after_contribution.investor_contributions_cents, 50_000);
    assert_bot_accounting_synced(&world, &bot.id);
    assert_eq!(
        fin_after_contribution.weekly_budget_cents,
        world.agent_risk_budget(world.bots.bots.get(&bot.id).expect("bot"))
    );
    assert!(
        fin_after_contribution.weekly_budget_cents > budget_before,
        "contribution must immediately raise the live risk budget"
    );
    assert_eq!(world.economy.minted_investor_capital_cents, 50_000);
    assert_eq!(
        world.economy.business.investor_contributions[&bot.actor_id]["investor:alpha"],
        50_000
    );
    let supply_after_contribution = money_supply(&world);
    assert_eq!(
        supply_after_contribution.total_cents,
        supply_before.total_cents + 50_000
    );
    assert_eq!(
        supply_after_contribution.external_net_inflow_cents,
        supply_before.external_net_inflow_cents + 50_000
    );
    assert_conserved(&world);

    let cash_after_contribution = total_cash(&world, &bot.actor_id);
    let net_after_contribution = fin_after_contribution.net_worth_cents;
    world
        .external_investor_buyback("investor:alpha", &bot.actor_id, Wallet::Vault, 20_000, T0)
        .expect("buyback");
    let fin_after_buyback = world
        .agent_financials(&bot.actor_id)
        .expect("after buyback");
    assert_eq!(
        total_cash(&world, &bot.actor_id),
        cash_after_contribution - 20_000
    );
    assert_eq!(
        fin_after_buyback.net_worth_cents,
        net_after_contribution - 20_000
    );
    assert_eq!(
        fin_after_buyback.realized_pnl_cents, fin_after_contribution.realized_pnl_cents,
        "buyback returns capital without changing realized PnL"
    );
    assert_eq!(fin_after_buyback.investor_buybacks_cents, 20_000);
    assert_bot_accounting_synced(&world, &bot.id);
    assert!(fin_after_buyback.weekly_budget_cents < fin_after_contribution.weekly_budget_cents);
    assert_eq!(world.economy.investor_buybacks_cents, 20_000);
    assert_eq!(
        world.economy.business.investor_buybacks[&bot.actor_id]["investor:alpha"],
        20_000
    );
    let supply_after_buyback = money_supply(&world);
    assert_eq!(
        supply_after_buyback.total_cents,
        supply_after_contribution.total_cents - 20_000
    );
    assert_eq!(
        supply_after_buyback.external_net_inflow_cents,
        supply_after_contribution.external_net_inflow_cents - 20_000
    );
    assert_conserved(&world);

    // Buyback beyond the investor's remaining contributed capital is rejected.
    let before_over = world.clone();
    assert!(matches!(
        world
            .external_investor_buyback("investor:alpha", &bot.actor_id, Wallet::Vault, 31_000, T0,),
        Err(WorldError::BusinessRuleViolation(_))
    ));
    assert_eq!(world, before_over);
}

#[test]
fn scheduled_business_tick_is_idempotent_bounded_and_respects_intervals() {
    let (mut world, alice) = setup();
    enable_business(&mut world);
    let bot = active_bot(&world);
    world
        .rules
        .simulation
        .agent_business
        .operating_cost_interval_ticks = 2;
    world
        .rules
        .simulation
        .agent_business
        .operating_cost_flat_cents = 250;
    world.rules.simulation.agent_business.payroll_interval_ticks = 2;
    world
        .rules
        .simulation
        .agent_business
        .payroll_cents_per_period = 150;
    world
        .rules
        .simulation
        .agent_business
        .max_payroll_per_period_cents = 500;
    world
        .rules
        .simulation
        .agent_business
        .dividend_interval_ticks = 4;
    world.rules.simulation.agent_business.dividend_payout_bps = 5_000;
    world
        .rules
        .simulation
        .agent_business
        .max_dividend_per_period_cents = 5_000;
    world.rules.credit.interbank.enabled = false;
    fund_external_contribution(
        &mut world,
        &alice,
        Wallet::Vault,
        1_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "owner",
        T0,
    )
    .expect("fund owner");
    world
        .set_agent_ownership(
            &bot.actor_id,
            &[OwnershipShare {
                holder_id: alice.clone(),
                share_bps: 10_000,
            }],
            T0,
        )
        .expect("ownership");
    // Give the payer positive realized PnL so the dividend interval has a
    // deterministic distributable pool.
    post_transfer(
        &mut world,
        &alice,
        &bot.actor_id,
        Wallet::Vault,
        5_000,
        LedgerKind::ExternalFlow,
        None,
        "realized profit fixture",
        T0,
    )
    .expect("profit fixture");
    let before_tick2 = total_cash(&world, &bot.actor_id);
    world.on_agent_business_tick(T0 + 2 * TICK_MS);
    let after_tick2 = total_cash(&world, &bot.actor_id);
    assert!(after_tick2 < before_tick2, "operating cost/payroll charged");
    assert_eq!(
        world.economy.business.dividends_paid.get(&bot.actor_id),
        None
    );
    let after_tick2_snapshot = world.clone();
    world.on_agent_business_tick(T0 + 2 * TICK_MS);
    assert_eq!(world, after_tick2_snapshot, "same tick must be idempotent");
    world.on_agent_business_tick(T0 + 4 * TICK_MS);
    assert!(
        world
            .economy
            .business
            .dividends_paid
            .contains_key(&bot.actor_id),
        "dividend interval fired"
    );
    assert_conserved(&world);
    assert_bot_accounting_synced(&world, &bot.id);
    assert!(world.venue_balance(&bot.actor_id, Wallet::Vault) >= 0);
    assert!(world.venue_balance(&bot.actor_id, Wallet::Market) >= 0);
    assert!(world.validate_invariants().is_ok());
}

#[test]
fn scheduled_dividends_use_remaining_positive_pnl_and_self_shares_are_retained() {
    let (mut world, alice) = setup();
    enable_business(&mut world);
    let bot = active_bot(&world);
    world
        .rules
        .simulation
        .agent_business
        .dividend_interval_ticks = 4;
    world.rules.simulation.agent_business.dividend_payout_bps = 5_000;
    world
        .rules
        .simulation
        .agent_business
        .max_dividend_per_period_cents = 10_000_000;
    world
        .rules
        .simulation
        .agent_business
        .operating_cost_interval_ticks = 1_000;
    world
        .rules
        .simulation
        .agent_business
        .payroll_cents_per_period = 0;
    fund_external_contribution(
        &mut world,
        &alice,
        Wallet::Vault,
        20_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "owner funding",
        T0,
    )
    .expect("fund owner");
    // Self-held half is retained; Alice receives the distributed half only.
    world
        .set_agent_ownership(
            &bot.actor_id,
            &[
                OwnershipShare {
                    holder_id: bot.actor_id.clone(),
                    share_bps: 5_000,
                },
                OwnershipShare {
                    holder_id: alice.clone(),
                    share_bps: 5_000,
                },
            ],
            T0,
        )
        .expect("ownership");
    let cash_before = total_cash(&world, &bot.actor_id);
    let alice_before = total_cash(&world, &alice);
    let ledger_before = world.ledger.len();
    let paid = world
        .pay_agent_dividend(&bot.actor_id, 10_000, T0)
        .expect("self-share dividend");
    assert_eq!(paid, 5_000, "self-held half is retained, not transferred");
    assert_eq!(total_cash(&world, &bot.actor_id), cash_before - 5_000);
    assert_eq!(total_cash(&world, &alice), alice_before + 5_000);
    assert_eq!(world.economy.business.dividends_paid[&bot.actor_id], 5_000);
    assert!(
        !world.economy.business.dividend_payouts[&bot.actor_id].contains_key(&bot.actor_id),
        "no fake self-share payout record"
    );
    assert!(world.ledger.len() > ledger_before);
    assert!(
        world
            .ledger
            .iter()
            .skip(ledger_before)
            .all(|entry| entry.profile_id == alice)
    );
    assert_bot_accounting_synced(&world, &bot.id);

    // Repeated scheduled dividends use the remaining positive cumulative PnL.
    world
        .set_agent_ownership(
            &bot.actor_id,
            &[OwnershipShare {
                holder_id: alice.clone(),
                share_bps: 10_000,
            }],
            T0,
        )
        .expect("pure owner ownership");
    post_transfer(
        &mut world,
        &alice,
        &bot.actor_id,
        Wallet::Vault,
        10_000,
        LedgerKind::ExternalFlow,
        None,
        "profit fixture",
        T0,
    )
    .expect("profit");
    let pre1 = world.agent_financials(&bot.actor_id).expect("pre1");
    let expected1 = (pre1.realized_pnl_cents.max(0) * 5_000 / 10_000)
        .min(10_000_000)
        .min(total_cash(&world, &bot.actor_id));
    assert!(expected1 > 0);
    world.on_agent_business_tick(T0 + 4 * TICK_MS);
    assert_eq!(
        world.economy.business.dividends_paid[&bot.actor_id],
        5_000 + expected1
    );
    assert_bot_accounting_synced(&world, &bot.id);
    let pre2 = world.agent_financials(&bot.actor_id).expect("pre2");
    let expected2 = (pre2.realized_pnl_cents.max(0) * 5_000 / 10_000)
        .min(10_000_000)
        .min(total_cash(&world, &bot.actor_id));
    assert!(expected2 > 0 && expected2 < expected1);
    world.on_agent_business_tick(T0 + 8 * TICK_MS);
    assert_eq!(
        world.economy.business.dividends_paid[&bot.actor_id],
        5_000 + expected1 + expected2
    );
    assert_bot_accounting_synced(&world, &bot.id);
    assert_conserved(&world);
}

#[test]
fn scheduled_business_tick_is_noop_when_no_interval_is_due() {
    let (mut world, _) = setup();
    enable_business(&mut world);
    world
        .rules
        .simulation
        .agent_business
        .operating_cost_flat_cents = 250;
    world.rules.simulation.agent_business.payroll_interval_ticks = 2;
    world
        .rules
        .simulation
        .agent_business
        .payroll_cents_per_period = 0;
    let before = world.clone();
    // Tick index 0 is guarded, non-due intervals must not touch actors or
    // last_* schedule markers, and a payroll interval with zero pay is not due.
    world.on_agent_business_tick(0);
    assert_eq!(world, before);
    world.on_agent_business_tick(T0 + TICK_MS);
    assert_eq!(world, before);
    world.on_agent_business_tick(T0 + 2 * TICK_MS);
    assert_eq!(world, before);
}

#[test]
fn business_snapshot_roundtrip_and_ownership_validation() {
    let (mut world, alice) = setup();
    enable_business(&mut world);
    let bot = active_bot(&world);
    world
        .set_agent_ownership(
            &bot.actor_id,
            &[
                OwnershipShare {
                    holder_id: alice.clone(),
                    share_bps: 7_500,
                },
                OwnershipShare {
                    holder_id: "investor:alpha".to_string(),
                    share_bps: 2_500,
                },
            ],
            T0,
        )
        .expect("ownership");
    world
        .external_investor_contribute("investor:alpha", &bot.actor_id, Wallet::Vault, 10_000, T0)
        .expect("contribution");
    world
        .charge_agent_operating_cost(&bot.actor_id, T0)
        .expect("charge");
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let restored = World::from_snapshot_value(snapshot.clone()).expect("restore");
    assert_eq!(restored.economy.business, world.economy.business);
    assert_eq!(restored.economy, world.economy);
    assert_eq!(restored.credit.interbank, world.credit.interbank);
    let reserialized = restored.to_snapshot_value().expect("reserialize");
    assert_eq!(reserialized, snapshot);

    // More than max_shareholders is rejected.
    let cfg_max = world
        .rules
        .simulation
        .agent_business
        .max_shareholders_per_agent;
    let shares: Vec<OwnershipShare> = (0..=cfg_max)
        .map(|index| OwnershipShare {
            holder_id: format!("investor:{index}"),
            share_bps: 10,
        })
        .collect();
    let before = world.clone();
    assert!(matches!(
        world.set_agent_ownership(&bot.actor_id, &shares, T0),
        Err(WorldError::BusinessRuleViolation(_))
    ));
    assert_eq!(world, before);
}
