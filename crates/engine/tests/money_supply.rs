//! Task T11: explicit external-sector funding, money supply ledger and
//! conservation invariants (no implicit faucets).

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, Wallet};
use engine::WorldError;
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest, CreditRepayRequest};
use engine::economy::{
    EXTERNAL_SECTOR_ACTOR, ExternalFundingKind, fund_external_contribution, money_supply,
    open_venue_account, post_fee_to_house, post_transfer,
};
use engine::ledger::LedgerKind;
use engine::predictions::PredictionTradeRequest;
use engine::venues::StackLine;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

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

fn credit_actor_setup(world: &mut World, actor: &str) -> (String, String) {
    open_venue_account(world, actor).expect("open credit actor");
    fund_external_contribution(
        world,
        actor,
        Wallet::Vault,
        100_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "credit test actor funding",
        T0,
    )
    .expect("fund credit actor");
    let unique = cheap_unique(world);
    let stack_sku = cheap_stack(world);
    let instance = world
        .mint_instance(
            actor, &unique, 100_000, None, None, 10_000, "test", None, None,
        )
        .expect("instance");
    world
        .mint_stack(actor, &stack_sku, 10, 20_000, "test", None, None)
        .expect("stack");
    (instance, stack_sku)
}

fn pledge_collateral(world: &mut World, actor: &str, instance: &str, stack_sku: &str) {
    world
        .add_credit_collateral(
            actor,
            &CreditCollateralRequest {
                instance_ids: vec![instance.to_string()],
                stacks: vec![StackLine {
                    sku: stack_sku.to_string(),
                    qty: 10,
                }],
            },
            T0,
        )
        .expect("pledge collateral");
}

/// Independent wallet+escrow total used to cross-check the engine snapshot.
fn manual_wallet_total(world: &World) -> i64 {
    let mut total = 0i64;
    for profile in &world.profiles {
        total = total
            .saturating_add(profile.balances.market_cents)
            .saturating_add(profile.balances.vault_cents)
            .saturating_add(profile.escrow.market_cents)
            .saturating_add(profile.escrow.vault_cents);
    }
    for account in world.venue_accounts.accounts.values() {
        total = total
            .saturating_add(account.market_cents)
            .saturating_add(account.vault_cents);
    }
    for (actor_id, cash) in &world.market.actor_cash {
        if !world.venue_accounts.accounts.contains_key(actor_id) {
            total = total.saturating_add(*cash);
        }
    }
    total = total
        .saturating_add(world.vault.house.treasury.reserve_cents)
        .saturating_add(world.vault.house.retail.cash_cents)
        .saturating_add(world.vault.house.trade_desk.cash_cents);
    for ad in world.wanted.ads.values() {
        if ad.poster_profile_id.is_none() {
            total = total.saturating_add(ad.escrow_remaining_cents);
        }
    }
    for order in world.market.orders.values() {
        if world.profile(&order.owner_id).is_none() {
            total = total.saturating_add(order.escrow.cash_cents);
        }
    }
    for iceberg in world.market.icebergs.values() {
        if world.profile(&iceberg.owner_id).is_none() {
            total = total.saturating_add(iceberg.hidden_escrow.cash_cents);
        }
    }
    for lot in world.lots.lots.values() {
        for bid in &lot.bids {
            if bid.status == engine::lots::LotBidStatus::Active
                && world.profile(&bid.bidder_id).is_none()
            {
                total = total.saturating_add(bid.amount_cents);
            }
        }
    }
    for market in world.predictions.markets.values() {
        total = total
            .saturating_add(market.pool_cash_cents.max(0))
            .saturating_add(market.house_bankroll_cents.max(0));
    }
    total
}

fn fresh_world() -> World {
    let (world, _) = common::market_world(T0);
    world
}

fn assert_conserved(world: &World) {
    let snapshot = money_supply(world);
    let manual = manual_wallet_total(world);
    assert_eq!(snapshot.total_cents, manual, "snapshot total vs wallets");
    assert_eq!(
        snapshot
            .by_wallet
            .market_cents
            .saturating_add(snapshot.by_wallet.vault_cents),
        snapshot.total_cents,
        "by_wallet must sum to total"
    );
    assert_eq!(
        snapshot
            .profiles_cents
            .saturating_add(snapshot.agents_cents)
            .saturating_add(snapshot.house_cents),
        snapshot.total_cents,
        "bucket totals must sum to total"
    );
    assert_eq!(snapshot.conservation_residual_cents, 0);
    assert_eq!(snapshot.external_net_inflow_cents, snapshot.total_cents);
}

#[test]
fn fresh_world_ledger_matches_wallet_sum_and_tracks_house_and_venue_capital() {
    let world = fresh_world();
    assert!(
        world.economy.external_net_inflow_cents > 0,
        "fresh seed must record tracked external funding"
    );
    assert!(
        world.economy.minted_house_capital_cents > 0,
        "house treasury/books must be explicitly funded"
    );
    assert!(
        world.economy.minted_venue_seed_capital_cents > 0,
        "contact/bot/desk seed accounts must be explicitly funded"
    );
    assert_eq!(
        world.economy.external_sector_balance_cents,
        -world.economy.external_net_inflow_cents
    );
    assert_eq!(
        world.economy.external_sector_actor_id,
        EXTERNAL_SECTOR_ACTOR
    );
    let snapshot = money_supply(&world);
    assert_eq!(snapshot.total_cents, manual_wallet_total(&world));
    assert!(snapshot.house_cents > 0);
    assert!(snapshot.agents_cents > 0);
    assert_eq!(snapshot.external_net_inflow_cents, snapshot.total_cents);
    assert_eq!(
        snapshot.house_fees_cents,
        world.vault.house.treasury.fees_cents
    );
    assert_conserved(&world);
    // The house reserve is funded through the ledger, not a static default.
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        world.vault.house.treasury.target_cents
    );
    for account in world.venue_accounts.accounts.values() {
        assert!(account.market_cents >= 0 && account.vault_cents >= 0);
    }
}

#[test]
fn unknown_actor_provisioning_fails_without_explicit_funding() {
    let mut world = fresh_world();
    let err = world
        .ensure_venue_account("ghost_random_actor")
        .expect_err("unknown actors must not be auto-provisioned");
    assert!(matches!(err, WorldError::ProfileNotFound));
    assert!(!world.venue_account_exists("ghost_random_actor", Wallet::Market));
    assert!(!world.venue_account_exists("ghost_random_actor", Wallet::Vault));
    let err = fund_external_contribution(
        &mut world,
        "ghost_random_actor",
        Wallet::Market,
        10_000,
        ExternalFundingKind::VenueSeed,
        None,
        "ghost funding",
        T0,
    )
    .expect_err("unknown actor funding must fail");
    assert!(matches!(err, WorldError::ProfileNotFound));
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let err = post_transfer(
        &mut world,
        &alice,
        "ghost_random_actor",
        Wallet::Vault,
        1_000,
        LedgerKind::ExchangeSettlement,
        None,
        "ghost transfer",
        T0,
    )
    .expect_err("transfer to unknown actor must fail");
    assert!(matches!(err, WorldError::ProfileNotFound));
    // Explicit zero-account opening still works but never funds anything.
    let opened = open_venue_account(&mut world, "ghost_random_actor").expect("open zero");
    assert_eq!(opened.market_cents, 0);
    assert_eq!(opened.vault_cents, 0);
    // Only an explicit tracked external contribution can fund it.
    let before_funding = money_supply(&world);
    fund_external_contribution(
        &mut world,
        "ghost_random_actor",
        Wallet::Market,
        12_345,
        ExternalFundingKind::VenueSeed,
        Some("fixture".to_string()),
        "explicit fixture funding",
        T0,
    )
    .expect("explicit funding");
    let after = money_supply(&world);
    assert_eq!(
        world.venue_balance("ghost_random_actor", Wallet::Market),
        12_345
    );
    assert_eq!(
        after.total_cents,
        before_funding.total_cents.saturating_add(12_345)
    );
    assert_eq!(after.external_net_inflow_cents, after.total_cents);
    assert_eq!(after.conservation_residual_cents, 0);
}

#[test]
fn profile_creation_and_explicit_funding_are_tracked() {
    let mut world = fresh_world();
    let before = money_supply(&world);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let profile = world.profile(&alice).expect("profile").clone();
    let starting = profile
        .balances
        .market_cents
        .saturating_add(profile.balances.vault_cents);
    let after = money_supply(&world);
    assert_eq!(
        after.total_cents,
        before.total_cents.saturating_add(starting)
    );
    assert_eq!(after.external_net_inflow_cents, after.total_cents);
    assert_eq!(
        after
            .external_net_inflow_cents
            .saturating_sub(before.external_net_inflow_cents),
        starting
    );
    assert!(world.economy.minted_player_capital_cents >= starting);
    // Extra explicit external top-up is tracked and conserved.
    fund_external_contribution(
        &mut world,
        &alice,
        Wallet::Vault,
        50_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "explicit top-up",
        T0,
    )
    .expect("top-up");
    let topped = money_supply(&world);
    assert_eq!(topped.total_cents, after.total_cents.saturating_add(50_000));
    assert_eq!(topped.external_net_inflow_cents, topped.total_cents);
    assert_conserved(&world);
}

#[test]
fn bot_registration_capital_is_funded_from_external_with_conservation() {
    let mut world = fresh_world();
    let _alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile");
    let before = money_supply(&world);
    let minted_before = world.economy.minted_entrant_capital_cents;
    world.ensure_bots_initialized(T0);
    let after = money_supply(&world);
    let minted_delta = world
        .economy
        .minted_entrant_capital_cents
        .saturating_sub(minted_before);
    assert!(minted_delta > 0, "entrant capital must be tracked");
    assert!(
        after.total_cents > before.total_cents,
        "bot cash capital must be minted through external ledger"
    );
    assert_eq!(
        after
            .external_net_inflow_cents
            .saturating_sub(before.external_net_inflow_cents),
        after.total_cents.saturating_sub(before.total_cents),
        "bot registration must conserve external issuance"
    );
    assert_eq!(after.external_net_inflow_cents, after.total_cents);
    assert!(!world.bots.bots.is_empty());
    for bot in world.bots.bots.values() {
        assert!(
            world.venue_account_exists(&bot.actor_id, Wallet::Market),
            "registered bot {} must have an explicit venue account",
            bot.actor_id
        );
        let (market, vault) = world.bot_balances_cents(&bot.actor_id);
        assert!(market >= 0 && vault >= 0);
    }
    assert_conserved(&world);
}

#[test]
fn fee_transfer_conserves_cash_and_tracks_house_fees() {
    let mut world = fresh_world();
    let _alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile");
    world.ensure_bots_initialized(T0);
    let bot = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && world.bot_balances_cents(&bot.actor_id).0 >= 10_000)
        .cloned()
        .expect("funded bot");
    let before = money_supply(&world);
    let bot_before = world.bot_balances_cents(&bot.actor_id).0;
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let fees_before = world.vault.house.treasury.fees_cents;
    post_fee_to_house(
        &mut world,
        &bot.actor_id,
        Wallet::Market,
        2_500,
        Some("test_fee".to_string()),
        "test fee",
        T0,
    )
    .expect("fee transfer");
    let after = money_supply(&world);
    assert_eq!(after.total_cents, before.total_cents);
    assert_eq!(
        after.external_net_inflow_cents,
        before.external_net_inflow_cents
    );
    assert_eq!(after.conservation_residual_cents, 0);
    assert_eq!(
        world.bot_balances_cents(&bot.actor_id).0,
        bot_before - 2_500
    );
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before + 2_500
    );
    assert_eq!(world.vault.house.treasury.fees_cents, fees_before + 2_500);
    assert_eq!(
        after.house_fees_cents,
        world.vault.house.treasury.fees_cents
    );
    let firm = world.bots.bots.get(&bot.id).expect("bot firm");
    assert_eq!(firm.fees_cents, 2_500);
}

#[test]
fn bankrupt_analyst_liquidation_conserves_cash_without_new_issuance() {
    let mut world = fresh_world();
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.ensure_bots_initialized(T0);
    let analyst = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "analyst")
        .cloned()
        .expect("analyst bot");
    let (market, vault) = world.bot_balances_cents(&analyst.actor_id);
    if market > 0 {
        post_transfer(
            &mut world,
            &analyst.actor_id,
            &alice,
            Wallet::Market,
            market,
            LedgerKind::ExternalFlow,
            None,
            "drain analyst market",
            T0,
        )
        .expect("drain market");
    }
    if vault > 0 {
        post_transfer(
            &mut world,
            &analyst.actor_id,
            &alice,
            Wallet::Vault,
            vault,
            LedgerKind::ExternalFlow,
            None,
            "drain analyst vault",
            T0,
        )
        .expect("drain vault");
    }
    let before = money_supply(&world);
    let tick_ms = world.rules.tick_ms.max(1);
    let current_tick = world.world_time_ms.div_euclid(tick_ms);
    let next_maint = (current_tick / 72 + 1) * 72;
    let tick_end_ms = next_maint * tick_ms;
    world.on_sim_bots_maintenance(tick_end_ms);
    let after = money_supply(&world);
    assert_eq!(
        world.former_agent(&analyst.id).map(|former| former.status),
        Some(engine::sim::bots::AgentStatus::Bankrupt),
        "drained analyst must be bankrupted and archived"
    );
    assert!(world.firm_actor_is_inactive(&analyst.actor_id));
    assert_eq!(after.total_cents, before.total_cents);
    assert_eq!(
        after.external_net_inflow_cents,
        before.external_net_inflow_cents
    );
    assert_eq!(after.conservation_residual_cents, 0);
}

#[test]
fn prediction_pool_cash_buy_sell_and_resolve_conserve_money_supply() {
    let mut world = fresh_world();
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    assert!(world.ensure_prediction_markets(T0) > 0);
    assert_conserved(&world);
    let market_id = world
        .predictions
        .markets
        .values()
        .find(|market| {
            market.status == engine::predictions::PredictionMarketStatus::Open
                && market.resolve_at_ms > T0
        })
        .expect("open prediction market")
        .id
        .clone();
    fund_external_contribution(
        &mut world,
        &alice,
        Wallet::Vault,
        100_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "prediction test funding",
        T0,
    )
    .expect("fund alice");
    assert_conserved(&world);
    let _buy = world
        .execute_prediction_trade(
            &alice,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: "yes".to_string(),
                action: "buy".to_string(),
                amount_cents: Some(5_000),
                ..PredictionTradeRequest::default()
            },
            T0,
        )
        .expect("prediction buy");
    let pool_after_buy = world.predictions.markets[&market_id].pool_cash_cents;
    assert!(pool_after_buy > 0, "buy must fund pool cash");
    let snapshot = money_supply(&world);
    assert_eq!(snapshot.total_cents, manual_wallet_total(&world));
    assert_eq!(snapshot.conservation_residual_cents, 0);
    assert_conserved(&world);
    let shares = world.predictions.markets[&market_id]
        .positions
        .get(&alice)
        .map_or(0, |position| position.yes_micro);
    assert!(shares > 0);
    let sell = world
        .execute_prediction_trade(
            &alice,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: "yes".to_string(),
                action: "sell".to_string(),
                shares_micro: Some(shares),
                ..PredictionTradeRequest::default()
            },
            T0,
        )
        .expect("prediction sell");
    assert!(sell.preview.net_credit_cents > 0);
    assert_conserved(&world);
    let resolve_at = world.predictions.markets[&market_id].resolve_at_ms;
    world.world_time_ms = resolve_at;
    world.settle_prediction_market(&market_id, resolve_at);
    assert_eq!(
        world.predictions.markets[&market_id].pool_cash_cents, 0,
        "resolution must release/residual pool cash"
    );
    assert_conserved(&world);
}

#[test]
fn credit_borrow_and_repay_conserve_money_supply() {
    let mut world = fresh_world();
    let actor = "credit_agent";
    let (instance, stack_sku) = credit_actor_setup(&mut world, actor);
    pledge_collateral(&mut world, actor, &instance, &stack_sku);
    assert_conserved(&world);
    let summary = world.credit_summary(actor);
    assert!(summary.collateral_value_cents > 0);
    let principal = (summary.collateral_value_cents / 2).max(100);
    world
        .borrow_credit(
            actor,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..CreditBorrowRequest::default()
            },
            T0,
        )
        .expect("borrow");
    let during_loan = money_supply(&world);
    assert_eq!(
        during_loan.conservation_residual_cents, 0,
        "open loan principal must be tracked in money supply conservation"
    );
    assert_conserved(&world);
    world
        .repay_credit(actor, &CreditRepayRequest { amount_cents: None }, T0)
        .expect("repay");
    assert!(world.credit_summary(actor).loan.is_none());
    let after_repay = money_supply(&world);
    assert_eq!(after_repay.conservation_residual_cents, 0);
    assert_conserved(&world);
}

#[test]
fn credit_liquidation_conserves_money_supply() {
    let mut world = fresh_world();
    let actor = "credit_liq_agent";
    let (instance, stack_sku) = credit_actor_setup(&mut world, actor);
    let unique = world
        .inventory
        .instances
        .get(&instance)
        .expect("instance")
        .sku
        .clone();
    pledge_collateral(&mut world, actor, &instance, &stack_sku);
    let summary = world.credit_summary(actor);
    let principal = (summary.collateral_value_cents / 2).max(100);
    world
        .borrow_credit(
            actor,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..CreditBorrowRequest::default()
            },
            T0,
        )
        .expect("borrow");
    assert_conserved(&world);
    world.market.ensure_state(&unique).expect("unique state");
    world.market.ensure_state(&stack_sku).expect("stack state");
    let current_collateral = world.credit_account_collateral_values(actor).0;
    let factor =
        engine::valuation::mul_div_sat(principal * 10_000 / 9_000, 10_000, current_collateral)
            .clamp(1, 9_999);
    crash_fvm(&mut world, &unique, factor);
    crash_fvm(&mut world, &stack_sku, factor);
    world.on_credit_tick(T0 + 300_000);
    assert!(
        world.credit_summary(actor).loan.is_none(),
        "90% LTV must trigger liquidation"
    );
    assert!(world.credit.total_liquidations >= 1);
    let after = money_supply(&world);
    assert_eq!(
        after.conservation_residual_cents, 0,
        "liquidation proceeds/repayment must conserve money supply"
    );
    assert_conserved(&world);
}

#[test]
fn full_catalog_fresh_world_conserves_external_funding() {
    let data_dir = common::repository_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let world = engine::world::initialize_new_world(&catalog, &content, &config, 730, T0)
        .expect("full catalog world");
    assert_conserved(&world);
    assert!(world.economy.minted_house_capital_cents > 0);
    assert!(world.economy.minted_venue_seed_capital_cents > 0);
    if world.market_maker.seeded {
        assert!(
            world.economy.minted_venue_seed_capital_cents
                >= world.market_maker.initial_capital_cents,
            "backed market maker capital must be externally tracked"
        );
    }
}

#[test]
fn snapshot_roundtrip_preserves_macro_ledger() {
    let mut world = fresh_world();
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.ensure_bots_initialized(T0);
    fund_external_contribution(
        &mut world,
        &alice,
        Wallet::Market,
        25_000,
        ExternalFundingKind::ExternalTopUp,
        None,
        "persisted top-up",
        T0,
    )
    .expect("top-up");
    let snapshot = money_supply(&world);
    let value = world.to_snapshot_value().expect("snapshot");
    assert!(
        value.get("economy").is_some(),
        "non-empty macro ledger must serialize"
    );
    let decoded = World::from_snapshot_value(value).expect("decode snapshot");
    assert_eq!(decoded.economy, world.economy);
    assert_eq!(money_supply(&decoded), snapshot);
    assert_eq!(
        decoded.economy.external_sector_balance_cents,
        -snapshot.total_cents
    );
    assert_eq!(
        decoded.vault.house.treasury.fees_cents,
        world.vault.house.treasury.fees_cents
    );
}
