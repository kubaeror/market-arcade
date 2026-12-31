//! Shared constants, fixtures and helpers for settlement transfer tests.

use domain::enums::Difficulty;
use engine::vault::state::HOUSE_RETAIL_ACTOR;
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const STICKER: &str = "sticker-34_stack";

pub(super) fn setup(name: &str) -> (World, String) {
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
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

pub(super) fn fund(world: &mut World, profile: &str, vault: i64, market: i64) {
    let profile = world.profile_mut(profile).expect("profile");
    profile.balances.vault_cents = vault;
    profile.balances.market_cents = market;
}

pub(super) fn ensure_house_stack(world: &mut World, sku: &str, qty: u64) {
    let meta = world.catalog.sku(sku).expect("sku meta").clone();
    let price = meta.seed_price_cents.max(1);
    world
        .mint_stack(
            HOUSE_RETAIL_ACTOR,
            sku,
            qty,
            price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
            "vault_initial",
            None,
            None,
        )
        .expect("house stack");
    world.vault_adjust_stock(sku, i64::try_from(qty).unwrap_or(i64::MAX));
}

/// Sum of all cash held by profiles, non-profile venue accounts, order/wanted
/// escrow ledgers and the house books (Treasury reserve, Retail Book cash,
/// Trade Desk cash). Used to assert settlement transfers conserve money.
pub(super) fn total_cash(world: &World) -> i64 {
    let mut total = 0i64;
    for profile in &world.profiles {
        total = total
            .saturating_add(profile.balances.vault_cents)
            .saturating_add(profile.balances.market_cents)
            .saturating_add(profile.escrow.vault_cents)
            .saturating_add(profile.escrow.market_cents);
    }
    for account in world.venue_accounts.accounts.values() {
        total = total
            .saturating_add(account.vault_cents)
            .saturating_add(account.market_cents);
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
