//! Shared constants, fixtures and helpers for deeper finite-capital bot tests.

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::Wallet;
use engine::ledger::LedgerKind;
use engine::market::OrderSide;
use engine::market::requests::OrderRequest;
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const DAY: i64 = 86_400_000;

pub(super) fn load(data_dir: &std::path::Path) -> (World, Catalog, ContentBundle) {
    let (catalog, content) = common::load_catalog_and_content(data_dir);
    let config = content.config.clone();
    let world =
        engine::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    (world, catalog, content)
}

pub(super) fn clean_world() -> World {
    let (mut world, _catalog, _content) = load(&common::curated_data_dir());
    world.rules.booms.enabled = false;
    world.world_events.active_booms.clear();
    world.world_events.boom_history.clear();
    world.world_events.boom_bootstrapped = true;
    world.world_events.last_boom_started_ms = None;
    world.world_events.next_boom_due_ms = None;
    world.world_events.boom_cooldowns.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.world_events.content.boom_events.clear();
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.world_events.content.promo_campaigns.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    world
}

pub(super) fn fund_bot(world: &mut World, actor_id: &str, wallet: Wallet, cents: i64) {
    let _ = world.credit_venue_wallet(
        actor_id,
        wallet,
        cents,
        LedgerKind::ExternalFlow,
        None,
        "test bot funding",
        world.world_time_ms,
    );
}

pub(super) fn isolate_other_bots(world: &mut World, keep: &[String]) {
    for bot in world.bots.bots.values_mut() {
        if keep.contains(&bot.id) {
            continue;
        }
        bot.weekly_budget_cents = bot.weekly_budget_cents.max(1);
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = bot.weekly_budget_cents;
    }
}

/// Units of `sku` currently held by `actor_id`, including stacks sitting in
/// open resting sell orders (same-platform Market relists are allowed while
/// the acquisition lock only blocks Platform 2).
pub(super) fn bot_specialist_units(world: &World, actor_id: &str, sku: &str) -> u64 {
    let inventory: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == actor_id && stack.sku == sku)
        .map(|stack| stack.qty)
        .sum();
    let listed: u64 = world
        .market
        .orders
        .values()
        .filter(|order| {
            order.owner_id == actor_id
                && order.sku == sku
                && order.side == OrderSide::Sell
                && order.status.is_open()
        })
        .flat_map(|order| order.escrow.stack_lots.iter())
        .filter(|lot| lot.sku == sku)
        .map(|lot| lot.qty)
        .sum();
    inventory.saturating_add(listed)
}

pub(super) fn find_bot(world: &World, archetype: &str) -> engine::sim::bots::BotFirm {
    world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == archetype)
        .cloned()
        .expect("bot archetype")
}

pub(super) fn assert_bot_finance_invariants(world: &World) {
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        let (market, vault) = world.bot_balances_cents(&bot.actor_id);
        assert!(market >= 0, "{} market negative", bot.id);
        assert!(vault >= 0, "{} vault negative", bot.id);
        assert!(
            bot.weekly_spent_cents <= bot.weekly_budget_cents,
            "{} overspent {}/{}",
            bot.id,
            bot.weekly_spent_cents,
            bot.weekly_budget_cents
        );
        assert!(world.actor_cash(&bot.actor_id) >= 0);
    }
}

pub(super) fn seller_order(
    world: &mut World,
    seller: &str,
    sku: &str,
    price: i64,
    instance_ids: Option<Vec<String>>,
) -> String {
    let outcome = world
        .place_order(
            seller,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: sku.to_string(),
                price_cents: Some(price),
                qty: 1,
                instance_ids,
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("sell order");
    assert!(outcome.order.status.is_open(), "sell ask should rest");
    outcome.order.id
}
