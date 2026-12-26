//! Task T11: explicit external-sector funding, money supply ledger and
//! conservation invariants (no implicit faucets).

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, Wallet};
use engine::WorldError;
use engine::economy::{
    EXTERNAL_SECTOR_ACTOR, ExternalFundingKind, fund_external_contribution, money_supply,
    open_venue_account, post_fee_to_house, post_transfer,
};
use engine::ledger::LedgerKind;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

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
        world.bots.bots.get(&analyst.id).map(|b| b.status.as_str()),
        Some("former"),
        "drained analyst must be bankrupted"
    );
    assert_eq!(after.total_cents, before.total_cents);
    assert_eq!(
        after.external_net_inflow_cents,
        before.external_net_inflow_cents
    );
    assert_eq!(after.conservation_residual_cents, 0);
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
