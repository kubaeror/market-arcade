//! Task T12: live per-agent accounting, risk budgets, `PnL` and immediate
//! public stats updates.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{Difficulty, Wallet};
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest};
use engine::economy::{
    ExternalFundingKind, fund_external_contribution, money_supply, post_fee_to_house, post_transfer,
};
use engine::ledger::LedgerKind;
use engine::market::{OrderRequest, OrderSide};
use engine::venues::StackLine;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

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
    world.vault.next_promo_serial = 1;
    world.world_time_ms = T0;
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.ensure_bots_initialized(T0);
    (world, alice)
}

fn active_bot_with_cash(world: &World) -> engine::sim::bots::BotFirm {
    world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && world.bot_balances_cents(&bot.actor_id).0 >= 50_000)
        .cloned()
        .expect("funded active bot")
}

fn assert_pnl_identity(world: &World, actor_id: &str) {
    let fin = world.agent_financials(actor_id).expect("financials");
    assert_eq!(
        fin.net_worth_cents,
        world.bot_net_worth_cents(actor_id),
        "agent financials net worth must match bot net worth"
    );
    let external = world
        .bots
        .bots
        .values()
        .find(|bot| bot.actor_id == actor_id)
        .map_or(0, |bot| bot.external_inflow_cents);
    assert_eq!(
        fin.net_worth_cents,
        external
            .saturating_add(fin.realized_pnl_cents)
            .saturating_add(fin.unrealized_pnl_cents),
        "net worth must reconcile external inflows + realized + unrealized PnL"
    );
}

#[test]
fn agent_financials_projection_reconciles_wallet_inventory_and_pnl() {
    let (mut world, _) = setup();
    let bot = active_bot_with_cash(&world);
    let fin = world.agent_financials(&bot.actor_id).expect("financials");
    let (market, vault) = world.bot_balances_cents(&bot.actor_id);
    assert_eq!(fin.market_cents, market);
    assert_eq!(fin.vault_cents, vault);
    assert!(fin.inventory_value_cents >= 0);
    assert!(fin.cost_basis_cents >= 0);
    assert!(fin.weekly_budget_cents > 0);
    assert_eq!(fin.weekly_spent_cents, bot.weekly_spent_cents);
    assert_eq!(fin.fees_cents, bot.fees_cents);
    assert_eq!(
        fin.net_worth_cents,
        world.bot_net_worth_cents(&bot.actor_id)
    );
    assert_eq!(
        fin.unrealized_pnl_cents,
        fin.inventory_value_cents
            .saturating_sub(fin.cost_basis_cents)
    );
    assert_pnl_identity(&world, &bot.actor_id);
    // Refresh updates stored aggregates deterministically.
    let refreshed = world
        .refresh_agent_accounting(&bot.actor_id)
        .expect("refresh");
    assert_eq!(refreshed, fin);
    let stored = world.bots.bots.get(&bot.id).expect("bot");
    assert_eq!(stored.last_net_worth_cents, fin.net_worth_cents);
    assert_eq!(stored.last_unrealized_pnl_cents, fin.unrealized_pnl_cents);
    assert_eq!(stored.realized_pnl_cents, fin.realized_pnl_cents);
}

#[test]
fn topup_immediately_raises_balance_net_worth_and_usable_budget() {
    let (mut world, alice) = setup();
    let bot = active_bot_with_cash(&world);
    let before = world.agent_financials(&bot.actor_id).expect("before");
    let budget_before = before.weekly_budget_cents;
    // Fund Alice explicitly and transfer a top-up to the bot.
    fund_external_contribution(
        &mut world,
        &alice,
        Wallet::Vault,
        1_000_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "test topup source",
        T0,
    )
    .expect("fund alice");
    let topup = 250_000i64;
    post_transfer(
        &mut world,
        &alice,
        &bot.actor_id,
        Wallet::Vault,
        topup,
        LedgerKind::ExternalFlow,
        None,
        "player top-up",
        T0,
    )
    .expect("topup transfer");
    let after = world.agent_financials(&bot.actor_id).expect("after");
    assert_eq!(after.vault_cents, before.vault_cents + topup);
    assert_eq!(after.net_worth_cents, before.net_worth_cents + topup);
    assert!(
        after.weekly_budget_cents > budget_before,
        "usable budget must respond to live equity/top-ups immediately"
    );
    let stored = world.bots.bots.get(&bot.id).expect("bot");
    assert_eq!(
        stored.weekly_budget_cents, after.weekly_budget_cents,
        "stored weekly budget must refresh at settlement/top-up time"
    );
    assert!(
        stored.weekly_budget_remaining() >= topup.min(budget_before),
        "refreshed budget must be spendable on the next action"
    );
    assert_pnl_identity(&world, &bot.actor_id);
}

#[test]
fn risk_budget_is_bounded_and_risk_profile_aware() {
    let (mut world, alice) = setup();
    let bot = active_bot_with_cash(&world);
    let base = world.agent_financials(&bot.actor_id).expect("base");
    let mut aggressive = bot.clone();
    aggressive.risk_profile = "aggressive".to_string();
    let mut conservative = bot.clone();
    conservative.risk_profile = "conservative".to_string();
    let aggressive_budget = world.agent_risk_budget(&aggressive);
    let conservative_budget = world.agent_risk_budget(&conservative);
    assert!(aggressive_budget > conservative_budget);
    assert!(conservative_budget > 0);
    // Aggressive budget is capped by its risk fraction of live equity.
    let max_aggressive = base.net_worth_cents.max(0).saturating_mul(500) / 10_000;
    assert!(aggressive_budget <= max_aggressive.max(1_000));
    // Huge top-up must not create an unbounded budget.
    fund_external_contribution(
        &mut world,
        &alice,
        Wallet::Vault,
        50_000_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "huge fund",
        T0,
    )
    .expect("fund");
    post_transfer(
        &mut world,
        &alice,
        &bot.actor_id,
        Wallet::Vault,
        10_000_000,
        LedgerKind::ExternalFlow,
        None,
        "huge top-up",
        T0,
    )
    .expect("transfer");
    let after = world.agent_financials(&bot.actor_id).expect("after");
    let fresh_firm = world.bots.bots.get(&bot.id).cloned().expect("firm");
    let huge_budget = world.agent_risk_budget(&fresh_firm);
    let cap = after.net_worth_cents.max(0).saturating_mul(500) / 10_000;
    assert!(
        huge_budget <= cap.max(1_000),
        "risk budget must stay bounded to risk fraction of live equity"
    );
    assert!(huge_budget > 0);
    // A severe drawdown throttles the budget below the undamaged fraction.
    let drain = after
        .net_worth_cents
        .saturating_sub(after.net_worth_cents / 3);
    let drain_amount = drain.min(after.vault_cents);
    if drain_amount > 0 {
        post_transfer(
            &mut world,
            &bot.actor_id,
            &alice,
            Wallet::Vault,
            drain_amount,
            LedgerKind::ExternalFlow,
            None,
            "drawdown",
            T0,
        )
        .expect("drain");
        let firm = world.bots.bots.get(&bot.id).cloned().expect("firm");
        let throttled = world.agent_risk_budget(&firm);
        assert!(
            throttled < huge_budget,
            "drawdown must reduce risk budget ({throttled} vs {huge_budget})"
        );
    }
}

#[test]
fn two_agents_have_isolated_accounting() {
    let (mut world, alice) = setup();
    let bots: Vec<_> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .take(2)
        .cloned()
        .collect();
    assert_eq!(bots.len(), 2);
    let (a, b) = (&bots[0], &bots[1]);
    assert_ne!(a.actor_id, b.actor_id);
    let b_before = world.agent_financials(&b.actor_id).expect("b before");
    let a_before = world.agent_financials(&a.actor_id).expect("a before");
    fund_external_contribution(
        &mut world,
        &alice,
        Wallet::Vault,
        500_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "fund alice",
        T0,
    )
    .expect("fund");
    post_transfer(
        &mut world,
        &alice,
        &a.actor_id,
        Wallet::Vault,
        77_000,
        LedgerKind::ExternalFlow,
        None,
        "only A topup",
        T0,
    )
    .expect("transfer");
    let a_after = world.agent_financials(&a.actor_id).expect("a after");
    let b_after = world.agent_financials(&b.actor_id).expect("b after");
    assert_eq!(a_after.vault_cents, a_before.vault_cents + 77_000);
    assert_eq!(b_after, b_before, "agent B accounting must stay isolated");
}

#[test]
fn fees_reduce_pnl_and_are_tracked_for_agent() {
    let (mut world, _) = setup();
    let bot = active_bot_with_cash(&world);
    let before = world.agent_financials(&bot.actor_id).expect("before");
    let cash_before = money_supply(&world);
    post_fee_to_house(
        &mut world,
        &bot.actor_id,
        Wallet::Market,
        1_200,
        Some("pnl_fee".to_string()),
        "fee",
        T0,
    )
    .expect("fee");
    let after = world.agent_financials(&bot.actor_id).expect("after");
    assert_eq!(after.fees_cents, before.fees_cents + 1_200);
    assert_eq!(after.market_cents, before.market_cents - 1_200);
    assert_eq!(after.net_worth_cents, before.net_worth_cents - 1_200);
    assert_eq!(after.realized_pnl_cents, before.realized_pnl_cents - 1_200);
    assert_eq!(after.unrealized_pnl_cents, before.unrealized_pnl_cents);
    assert_pnl_identity(&world, &bot.actor_id);
    assert_eq!(money_supply(&world).total_cents, cash_before.total_cents);
}

#[test]
fn leaderboard_rival_and_public_profile_reflect_topup_without_ticks() {
    let (mut world, alice) = setup();
    let bot = active_bot_with_cash(&world);
    let firm_id = bot.id.clone();
    let bot_before = world.agent_financials(&bot.actor_id).expect("bot before");
    let leader_before = world
        .leaderboard(Some("bots"), None)
        .items
        .into_iter()
        .find(|item| item.participant_id == firm_id)
        .expect("bot leaderboard row");
    assert_eq!(leader_before.net_worth_cents, bot_before.net_worth_cents);
    assert_eq!(
        leader_before.realized_pnl_cents,
        bot_before.realized_pnl_cents
    );
    let rival_before = world
        .rival_profile_view(&firm_id, T0)
        .expect("rival profile");
    assert_eq!(
        rival_before.firm.net_worth_cents,
        bot_before.net_worth_cents
    );
    let profile_before = world.public_profile_view(&alice).expect("public profile");
    let alice_net_before = profile_before.net_worth_cents;
    let alice_leader_before = world
        .leaderboard(Some("profiles"), None)
        .items
        .into_iter()
        .find(|item| item.participant_id == alice)
        .expect("profile leaderboard row")
        .net_worth_cents;
    fund_external_contribution(
        &mut world,
        &alice,
        Wallet::Vault,
        1_000_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "fund alice",
        T0,
    )
    .expect("fund");
    post_transfer(
        &mut world,
        &alice,
        &bot.actor_id,
        Wallet::Vault,
        123_456,
        LedgerKind::ExternalFlow,
        None,
        "rival topup",
        T0,
    )
    .expect("bot topup");
    post_transfer(
        &mut world,
        &alice,
        &bot.actor_id,
        Wallet::Vault,
        0,
        LedgerKind::ExternalFlow,
        None,
        "noop",
        T0,
    )
    .expect("noop");
    // Top up a second profile so public profile/leaderboard profile stats move.
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let bob_before = world
        .public_profile_view(&bob)
        .expect("bob public")
        .net_worth_cents;
    post_transfer(
        &mut world,
        &alice,
        &bob,
        Wallet::Vault,
        9_000,
        LedgerKind::ExchangeSettlement,
        None,
        "profile topup",
        T0,
    )
    .expect("profile topup");
    let bob_after = world
        .public_profile_view(&bob)
        .expect("bob public")
        .net_worth_cents;
    assert_eq!(bob_after, bob_before + 9_000);
    let bob_leader = world
        .leaderboard(Some("profiles"), None)
        .items
        .into_iter()
        .find(|item| item.participant_id == bob)
        .expect("bob leaderboard")
        .net_worth_cents;
    assert_eq!(bob_leader, bob_after);

    let bot_after = world.agent_financials(&bot.actor_id).expect("bot after");
    assert_eq!(bot_after.vault_cents, bot_before.vault_cents + 123_456);
    let leader_after = world
        .leaderboard(Some("bots"), None)
        .items
        .into_iter()
        .find(|item| item.participant_id == firm_id)
        .expect("bot leaderboard row after");
    assert_eq!(leader_after.net_worth_cents, bot_after.net_worth_cents);
    assert_eq!(
        leader_after.realized_pnl_cents,
        bot_after.realized_pnl_cents
    );
    let rival_after = world
        .rival_profile_view(&firm_id, T0)
        .expect("rival profile after");
    assert_eq!(rival_after.firm.net_worth_cents, bot_after.net_worth_cents);
    assert_eq!(
        rival_after.firm.realized_pnl_cents,
        bot_after.realized_pnl_cents
    );
    // Ensure the profile public net worth (not just leaderboard) updated too.
    let profile_after = world.public_profile_view(&alice).expect("public profile");
    assert_ne!(profile_after.net_worth_cents, alice_net_before);
    assert_ne!(alice_leader_before, profile_after.net_worth_cents);
}

#[test]
fn escrow_collateral_and_loan_accounting_stay_consistent() {
    let (mut world, _) = setup();
    let bot = world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && world.bot_balances_cents(&bot.actor_id).0 >= 50_000
                && world.inventory.stacks.values().any(|stack| {
                    stack.owner_id == bot.actor_id
                        && stack.qty > 0
                        && !stack.is_collateral()
                        && !stack.is_locked_for(T0, domain::enums::TradePlatform::NonMarket)
                        && world
                            .catalog
                            .sku(&stack.sku)
                            .is_some_and(|meta| meta.stackable && meta.seed_price_cents >= 1_000)
                })
        })
        .cloned()
        .expect("bot with cash and stack inventory");
    let sku = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable && meta.seed_price_cents >= 1_000)
        .map(|(sku, _)| sku.clone())
        .min()
        .expect("stackable sku");
    let before = world.agent_financials(&bot.actor_id).expect("before");
    // Resting limit buy escrow moves cash to escrow without changing net worth.
    let placed = world
        .place_order(
            &bot.actor_id,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                price_cents: Some(1),
                qty: 10,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("resting bid");
    let order_id = placed.order.id.clone();
    let escrowed = world.agent_financials(&bot.actor_id).expect("escrowed");
    assert_eq!(escrowed.market_cents, before.market_cents - 10);
    assert_eq!(escrowed.escrowed_cents, before.escrowed_cents + 10);
    assert_eq!(escrowed.net_worth_cents, before.net_worth_cents);
    world
        .cancel_order(&bot.actor_id, &order_id, T0)
        .expect("cancel bid");
    let cancelled = world.agent_financials(&bot.actor_id).expect("cancelled");
    assert_eq!(cancelled.market_cents, before.market_cents);
    assert_eq!(cancelled.escrowed_cents, before.escrowed_cents);
    assert_eq!(cancelled.net_worth_cents, before.net_worth_cents);
    // Collateral remains owned inventory while pledged; borrowing adds cash
    // and matching debt so net worth changes only by the origination fee.
    let (stack_sku, stack_qty) = world
        .inventory
        .stacks
        .values()
        .find(|stack| {
            stack.owner_id == bot.actor_id
                && stack.qty > 0
                && !stack.is_collateral()
                && !stack.is_locked_for(T0, domain::enums::TradePlatform::NonMarket)
                && world
                    .catalog
                    .sku(&stack.sku)
                    .is_some_and(|meta| meta.stackable && meta.seed_price_cents >= 1_000)
        })
        .map(|stack| (stack.sku.clone(), stack.qty.min(3)))
        .expect("bot stack to pledge");
    let pledged = world.add_credit_collateral(
        &bot.actor_id,
        &CreditCollateralRequest {
            instance_ids: Vec::new(),
            stacks: vec![StackLine {
                sku: stack_sku,
                qty: stack_qty,
            }],
        },
        T0,
    );
    if pledged.is_ok() {
        let collateral_fin = world.agent_financials(&bot.actor_id).expect("collateral");
        assert_eq!(
            collateral_fin.inventory_value_cents, cancelled.inventory_value_cents,
            "collateralized inventory must remain counted at live value"
        );
        assert_eq!(collateral_fin.net_worth_cents, cancelled.net_worth_cents);
        let summary = world.credit_summary(&bot.actor_id);
        let principal = summary.credit_limit_cents.clamp(0, 500);
        if principal > 0 {
            let borrowed = world
                .borrow_credit(
                    &bot.actor_id,
                    &CreditBorrowRequest {
                        principal_cents: principal,
                        ..Default::default()
                    },
                    T0,
                )
                .expect("borrow");
            let after_loan = world.agent_financials(&bot.actor_id).expect("loan");
            assert_eq!(
                after_loan.vault_cents,
                collateral_fin.vault_cents + principal - borrowed.origination_fee_cents
            );
            assert_eq!(
                after_loan.fees_cents,
                collateral_fin.fees_cents + borrowed.origination_fee_cents
            );
            assert_eq!(
                after_loan.net_worth_cents,
                collateral_fin.net_worth_cents - borrowed.origination_fee_cents,
                "loan principal and debt cancel; only origination fee reduces net worth"
            );
            assert_pnl_identity(&world, &bot.actor_id);
        }
    }
}

#[test]
fn market_settlement_updates_bot_financials_and_public_stats_immediately() {
    let (mut world, alice) = setup();
    // Cancel existing resting asks and place a controlled bot ask on a
    // stackable SKU owned by the bot so the buyer trade deterministically
    // settles against that bot.
    let open_sells: Vec<(String, String)> = world
        .market
        .orders
        .values()
        .filter(|order| order.status.is_open() && order.side == OrderSide::Sell)
        .map(|order| (order.owner_id.clone(), order.id.clone()))
        .collect();
    for (owner, id) in open_sells {
        let _ = world.cancel_order(&owner, &id, T0);
    }
    let (seller_firm, sell_sku) = {
        let mut found = None;
        for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
            let stack = world
                .inventory
                .stacks
                .values()
                .filter(|stack| stack.owner_id == bot.actor_id && stack.qty > 0)
                .filter(|stack| world.catalog.sku(&stack.sku).is_some_and(|m| m.stackable))
                .find(|stack| {
                    !stack.is_locked_for(world.world_time_ms, domain::enums::TradePlatform::Market)
                        && !stack.is_collateral()
                });
            if stack.is_some() {
                found = Some((bot.clone(), stack.map(|s| s.sku.clone())));
                break;
            }
        }
        let (bot, sku) = found.expect("bot with stackable inventory");
        (bot, sku.expect("sku"))
    };
    let price = 100i64;
    world
        .place_order(
            &seller_firm.actor_id,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: sell_sku.clone(),
                price_cents: Some(price),
                qty: 1,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("bot ask");
    let order = world
        .market
        .orders
        .values()
        .find(|order| {
            order.owner_id == seller_firm.actor_id
                && order.status.is_open()
                && order.side == OrderSide::Sell
                && order.sku == sell_sku
        })
        .cloned()
        .expect("resting bot ask");
    let seller = order.owner_id.clone();
    let seller_firm = world
        .bots
        .bots
        .get(&seller_firm.id)
        .cloned()
        .expect("bot firm");
    let before = world.agent_financials(&seller).expect("before");
    let seller_market_before = world.bot_balances_cents(&seller).0;
    let initial_budget = before.weekly_budget_cents;
    // Fund buyer profile and cross the resting ask at market.
    fund_external_contribution(
        &mut world,
        &alice,
        Wallet::Market,
        5_000_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "buyer funds",
        T0,
    )
    .expect("fund buyer");
    let cash_before = money_supply(&world);
    let buy = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "market".to_string(),
                side: "buy".to_string(),
                sku: order.sku.clone(),
                qty: 1,
                max_price_per_unit_cents: Some(price),
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("market buy");
    assert_eq!(buy.trades.len(), 1);
    let trade = &buy.trades[0];
    let fee = trade.fee_cents;
    let gross = trade.gross_cents;
    assert_eq!(gross, price);
    let after = world.agent_financials(&seller).expect("after");
    assert_eq!(
        world.bot_balances_cents(&seller).0,
        seller_market_before + gross - fee,
        "seller must receive net proceeds immediately"
    );
    assert_eq!(after.market_cents, before.market_cents + gross - fee);
    assert_eq!(after.fees_cents, before.fees_cents + fee);
    assert_ne!(after.net_worth_cents, before.net_worth_cents);
    assert_eq!(
        world
            .bots
            .bots
            .get(&seller_firm.id)
            .expect("firm")
            .fees_cents,
        after.fees_cents
    );
    assert!(after.weekly_budget_cents != 0 && after.weekly_budget_cents > initial_budget.min(0));
    assert_pnl_identity(&world, &seller);
    // Money supply is conserved by the trade.
    let cash_after = money_supply(&world);
    assert_eq!(cash_after.total_cents, cash_before.total_cents);
    assert_eq!(
        world.vault.house.treasury.fees_cents,
        cash_after.house_fees_cents
    );
    // Leaderboard and rival API views reflect the post-trade net worth now.
    let leader = world
        .leaderboard(Some("bots"), None)
        .items
        .into_iter()
        .find(|item| item.participant_id == seller_firm.id)
        .expect("leaderboard row");
    assert_eq!(leader.net_worth_cents, after.net_worth_cents);
    assert_eq!(leader.realized_pnl_cents, after.realized_pnl_cents);
    let rival = world
        .rival_profile_view(&seller_firm.id, T0)
        .expect("rival profile");
    assert_eq!(rival.firm.net_worth_cents, after.net_worth_cents);
    assert_eq!(rival.firm.realized_pnl_cents, after.realized_pnl_cents);
}
