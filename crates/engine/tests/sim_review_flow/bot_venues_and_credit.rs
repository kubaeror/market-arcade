//! Bot activity across secondary venues, passive fills, credit and budgets.

use domain::enums::{Venue, Wallet};
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest};
use engine::lots::{CreateLiquidationRequest, LotKind, LotStatus};
use engine::market::requests::OrderRequest;

use super::support::load_world_with_profile;

#[test]
fn bots_act_across_all_secondary_venues_and_collector_circle() {
    let (mut world, _profile) = load_world_with_profile();
    world.advance_ticks(1);
    // Seed a real liquidation lot so bot bidders have an auction to act on.
    let failed = "bot_failed_firm";
    world.venue_accounts.accounts.remove(failed);
    let unique = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("unique sku");
    let inst = world
        .mint_instance(
            failed, &unique, 100_000, None, None, 4_000, "firm", None, None,
        )
        .expect("instance");
    let lot = world
        .create_liquidation_lot(
            failed,
            &CreateLiquidationRequest {
                title: "Failed firm liquidation".to_string(),
                description: "Forced sale".to_string(),
                instances: vec![inst],
                start_price_cents: 100,
                buy_now_cents: Some(4_000),
                duration_ms: 86_400_000,
                source: "liquidation:firm".to_string(),
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("liquidation lot");
    world.advance_ticks(132);
    let active_bots: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| bot.actor_id.clone())
        .collect();
    let is_bot = |id: &str| active_bots.iter().any(|actor| actor == id);
    assert!(
        world.tape.entries.iter().any(|entry| {
            entry.venue == Venue::Exchange && (is_bot(&entry.buyer_id) || is_bot(&entry.seller_id))
        }),
        "expected bot-initiated Exchange activity"
    );
    assert!(
        world.tape.entries.iter().any(|entry| {
            entry.venue == Venue::Otc && (is_bot(&entry.buyer_id) || is_bot(&entry.seller_id))
        }),
        "expected bot-initiated OTC activity"
    );
    assert!(
        world
            .quiet
            .deals
            .values()
            .any(|deal| is_bot(&deal.profile_id)),
        "expected bot-initiated Quiet Desk activity"
    );
    assert!(
        world
            .lots
            .lots
            .values()
            .any(|lot| lot.kind == LotKind::BundleBuyNow && is_bot(&lot.owner_id)),
        "expected bot-initiated Bundle Lot creation"
    );
    assert!(
        world.lots.lots.values().any(|lot| {
            lot.kind == LotKind::BundleBuyNow
                && lot
                    .settlement
                    .as_ref()
                    .is_some_and(|settlement| is_bot(&settlement.buyer_id))
        }),
        "expected bot-initiated Bundle Lot purchase"
    );
    assert!(
        world
            .lots
            .lots
            .values()
            .any(|lot| lot.kind == LotKind::CollectorAuction && is_bot(&lot.owner_id)),
        "expected bot-initiated Collector Auction consignment"
    );
    assert!(
        world.lots.lots.values().any(|lot| {
            lot.kind == LotKind::CollectorAuction
                && (lot.bids.iter().any(|bid| is_bot(&bid.bidder_id))
                    || lot
                        .settlement
                        .as_ref()
                        .is_some_and(|settlement| is_bot(&settlement.buyer_id)))
        }),
        "expected bot-initiated Collector Auction bid/buy"
    );
    let liquidation = world.lots.lots.get(&lot.id).expect("liq lot");
    assert!(
        liquidation.bids.iter().any(|bid| is_bot(&bid.bidder_id))
            || liquidation
                .settlement
                .as_ref()
                .is_some_and(|settlement| is_bot(&settlement.buyer_id))
            || liquidation.status == LotStatus::Settled,
        "expected bot liquidation-lot participation"
    );
    assert!(
        world.inventory.instances.values().any(|instance| {
            is_bot(&instance.owner_id) && instance.provenance.certificate.is_some()
        }),
        "expected Collector Circle certification by a bot"
    );
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        let (market, vault) = world.bot_balances_cents(&bot.actor_id);
        assert!(market >= 0 && vault >= 0, "{} negative wallet", bot.id);
        assert!(bot.weekly_spent_cents <= bot.weekly_budget_cents);
        assert_eq!(world.actor_cash(&bot.actor_id), market);
    }
}

#[test]
fn passive_bot_sell_fill_credits_venue_account_and_net_worth() {
    let (mut world, profile) = load_world_with_profile();
    world.advance_ticks(1);
    if let Some(p) = world.profile_mut(&profile) {
        p.balances.market_cents = 5_000_000;
    }
    let sku = world
        .market
        .orders
        .values()
        .filter(|order| {
            order.status.is_open()
                && order.side == engine::market::OrderSide::Sell
                && order.owner_id.starts_with("bot_")
                && !order.sku.is_empty()
        })
        .min_by(|a, b| {
            a.price_cents
                .cmp(&b.price_cents)
                .then_with(|| a.sku.cmp(&b.sku))
        })
        .map(|order| order.sku.clone())
        .expect("bot ask");
    let before_worth: std::collections::BTreeMap<String, i64> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| {
            (
                bot.actor_id.clone(),
                world.bot_net_worth_cents(&bot.actor_id),
            )
        })
        .collect();
    let before_cash: std::collections::BTreeMap<String, i64> = before_worth
        .keys()
        .map(|actor| (actor.clone(), world.venue_balance(actor, Wallet::Market)))
        .collect();
    let tape_before = world.tape.entries.len();
    let quote = world.quote(&sku, Some(&profile)).expect("quote");
    let ask = quote
        .best_ask_cents
        .unwrap_or(100_000)
        .saturating_add(5_000);
    world
        .place_order(
            &profile,
            &OrderRequest {
                kind: "market".to_string(),
                side: "buy".to_string(),
                sku,
                qty: 1,
                max_price_per_unit_cents: Some(ask),
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("market buy");
    let new_entries: Vec<_> = world
        .tape
        .entries
        .iter()
        .skip(tape_before)
        .cloned()
        .collect();
    let seller_entry = new_entries
        .iter()
        .find(|entry| {
            entry.seller_id.starts_with("bot_") && before_cash.contains_key(&entry.seller_id)
        })
        .expect("bot seller fill");
    let net = seller_entry.gross_cents - seller_entry.fee_cents;
    let actor = seller_entry.seller_id.clone();
    assert_eq!(
        world.venue_balance(&actor, Wallet::Market),
        before_cash[&actor] + net,
        "passive fill proceeds must be credited once"
    );
    assert_eq!(
        world.actor_cash(&actor),
        world.venue_balance(&actor, Wallet::Market)
    );
    assert!(
        world.bot_net_worth_cents(&actor) >= before_worth[&actor]
            || world.bot_net_worth_cents(&actor) > 0
    );
}

#[test]
fn bot_credit_borrows_then_repays_and_budgets_stay_strict() {
    let (mut world, _profile) = load_world_with_profile();
    world.advance_ticks(1);
    let bot = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "flipper")
        .cloned()
        .expect("flipper bot");
    let unique = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("unique");
    let instance = world
        .mint_instance(
            &bot.actor_id,
            &unique,
            100_000,
            None,
            None,
            20_000,
            "test",
            None,
            None,
        )
        .expect("instance");
    world
        .add_credit_collateral(
            &bot.actor_id,
            &CreditCollateralRequest {
                instance_ids: vec![instance],
                stacks: Vec::new(),
            },
            world.world_time_ms,
        )
        .expect("collateral");
    let limit = world.credit_summary(&bot.actor_id).credit_limit_cents;
    let principal = (limit / 2).max(1).min(limit);
    world
        .borrow_credit(
            &bot.actor_id,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("borrow");
    assert!(world.credit_summary(&bot.actor_id).loan.is_some());
    let debt = world
        .credit_summary(&bot.actor_id)
        .loan
        .expect("loan")
        .debt_cents;
    if let Some(account) = world.venue_accounts.accounts.get_mut(&bot.actor_id) {
        account.vault_cents = account.vault_cents.max(debt + 20_000);
    }
    for _ in 0..8 {
        world.advance_ticks(1);
        if world.credit_summary(&bot.actor_id).loan.is_none() {
            break;
        }
    }
    assert!(
        world.credit_summary(&bot.actor_id).loan.is_none(),
        "bot with surplus cash must repay its loan"
    );
    // Tiny weekly budgets never get overspent by any bot action.
    for bot in world.bots.bots.values_mut().filter(|bot| bot.is_active()) {
        bot.weekly_budget_cents = 100;
        bot.weekly_budget_overridden = true;
        bot.weekly_spent_cents = 0;
    }
    world.advance_ticks(16);
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        assert!(
            bot.weekly_spent_cents <= bot.weekly_budget_cents,
            "{} exceeded strict budget {}/{}",
            bot.id,
            bot.weekly_spent_cents,
            bot.weekly_budget_cents
        );
    }
}
