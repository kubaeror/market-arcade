//! Shared fixtures and helpers for promo resale loop tests.

use domain::enums::ContactId;
use engine::market::requests::OrderRequest;
use engine::vault::{CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR, Promo, sku_quote};
use engine::world::{World, initialize_new_world};

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const TICK: i64 = 300_000;
pub(super) const DAY: i64 = 86_400_000;

pub(super) fn base_world() -> World {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    let mut world =
        initialize_new_world(&catalog, &content, &config, 730, T0).expect("world initializes");
    // Isolate promo-resale tests from unrelated campaign/boom queues.
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.world_events.content.promo_campaigns.clear();
    world.world_events.content.boom_events.clear();
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    world
        .rules
        .vault
        .intake
        .initial
        .clearance_candidate_days_of_supply = 1_000_000;
    world.mib.pending.clear();
    world.world_time_ms = T0;
    world
}

pub(super) fn advance_ticks_by(world: &mut World, ticks: i64) {
    world.advance_ticks(u64::try_from(ticks.max(0)).unwrap_or(0));
}

pub(super) fn unlock(world: &mut World, profile: &str, contact: ContactId, level: u8) {
    let state = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    state.unlocked = true;
    state.level = level;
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
            "test_house_topup",
            None,
            None,
        )
        .expect("mint house stack");
    world.vault_adjust_stock(sku, i64::try_from(qty).unwrap_or(i64::MAX));
    let _ = world.refresh_vault_intake_sku(sku, world.world_time_ms);
}

pub(super) fn create_promo(
    world: &mut World,
    sku: &str,
    discount_bps: u64,
    qty_limit: u64,
    days: i64,
) -> Promo {
    let now = world.world_time_ms;
    world
        .create_vault_promo(
            sku,
            "scheduled",
            discount_bps,
            qty_limit,
            now,
            now + days.saturating_mul(DAY),
        )
        .expect("promo")
}

pub(super) fn buy_stack(world: &mut World, profile: &str, sku: &str, qty: u64) -> (i64, i64) {
    let quote = sku_quote(world, sku, Some(profile)).expect("quote");
    let sale = quote.sale_cents;
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.to_string()),
            qty: Some(qty),
            expected_unit_price_cents: Some(sale),
        }],
        expected_total_cents: Some(sale.saturating_mul(i64::try_from(qty).unwrap_or(1))),
        accept_changed: true,
    };
    let purchased = world
        .execute_checkout(profile, &request, world.world_time_ms)
        .expect("promo checkout");
    (purchased.total_cents, sale)
}

pub(super) fn sell_market_once(world: &mut World, profile: &str, sku: &str) -> (i64, u64) {
    let before = world
        .profile(profile)
        .expect("profile")
        .balances
        .market_cents;
    let request = OrderRequest {
        kind: "market".to_string(),
        side: "sell".to_string(),
        sku: sku.to_string(),
        qty: 1,
        ..OrderRequest::default()
    };
    let mut filled_qty = 0u64;
    if let Ok(preview) = world.preview_order(profile, &request)
        && preview.immediate_fill_qty > 0
        && let Some(confirm) = preview.confirm_price_cents
    {
        let request = OrderRequest {
            min_price_per_unit_cents: Some(confirm),
            ..request
        };
        if let Ok(outcome) = world.place_order(profile, &request, world.world_time_ms) {
            filled_qty = outcome.trades.iter().map(|trade| trade.qty).sum();
        }
    }
    let net = world
        .profile(profile)
        .expect("profile")
        .balances
        .market_cents
        .saturating_sub(before);
    (net, filled_qty)
}

pub(super) fn bot_quotes_above_cap_count(world: &World, sku: &str) -> usize {
    let cap =
        world.promo_aware_max_buy_price(sku, world.sku_fvm_cents(sku).max(1).saturating_mul(2));
    let bot_actors: std::collections::BTreeSet<String> = world
        .bots
        .bots
        .values()
        .map(|bot| bot.actor_id.clone())
        .collect();
    let orders_above = world
        .market
        .orders
        .values()
        .filter(|order| {
            order.status.is_open()
                && order.sku == sku
                && order.side == engine::market::OrderSide::Buy
                && bot_actors.contains(&order.owner_id)
                && order.price_cents.unwrap_or(0) > cap
        })
        .count();
    let wanted_above = world
        .wanted
        .ads
        .values()
        .filter(|ad| {
            ad.status == engine::wanted::WantedStatus::Open
                && ad.poster_kind == "bot"
                && ad.criteria.sku.as_deref() == Some(sku)
                && ad.price_per_unit_cents > cap
        })
        .count();
    orders_above + wanted_above
}
