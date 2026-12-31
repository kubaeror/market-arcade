//! Retirement settlement across all open venue obligations.

use domain::enums::Difficulty;
use engine::credit::CreditBorrowRequest;
use engine::exchange::ExchangeOfferRequest;
use engine::lots::{CreateAuctionRequest, CreateBundleRequest, LotBidStatus, LotStatus};
use engine::market::IcebergStatus;
use engine::market::requests::{LadderRequest, OrderRequest};
use engine::quiet::{QuietDealRequest, QuietDealStatus};
use engine::sim::bots::BotFirm;
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedStatus};
use engine::world::World;

use super::support::{
    T0, assert_conserved, enabled_world, small_enabled_config, stackable_tradable_sku,
};

fn active_generated_bots(world: &World) -> Vec<BotFirm> {
    let mut bots: Vec<BotFirm> = world
        .bots
        .bots
        .values()
        .filter(|bot| {
            bot.is_active()
                && bot.id.starts_with("firm_")
                && world.bot_balances_cents(&bot.actor_id).0 > 0
                && world.bot_balances_cents(&bot.actor_id).1 > 0
        })
        .cloned()
        .collect();
    bots.sort_by(|a, b| a.id.cmp(&b.id));
    bots
}

#[test]
fn retire_settles_all_open_venue_obligations_and_conserves() {
    let (mut world, _catalog, _content) = enabled_world(730, small_enabled_config);
    let bots = active_generated_bots(&world);
    assert!(bots.len() >= 2, "two funded generated bots");
    let bot_a = bots[0].clone();
    let bot_b = bots[1].clone();
    let firm_a = bot_a.id.clone();
    let actor_a = bot_a.actor_id.clone();
    let actor_b = bot_b.actor_id.clone();
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;

    let stack_sku = stackable_tradable_sku(&world);
    // Ensure both actors own tradable stacks for lots/quiet/exchange/collateral.
    world
        .mint_stack(
            &actor_a,
            &stack_sku,
            10,
            1_000,
            "test_obligation",
            None,
            None,
        )
        .expect("mint A stack");
    world
        .mint_stack(&actor_b, &stack_sku, 4, 400, "test_obligation", None, None)
        .expect("mint B stack");
    let collateral_sku = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .max_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("high-value stackable tradable sku");
    world
        .mint_stack(
            &actor_a,
            &collateral_sku,
            5,
            5_000,
            "test_collateral",
            None,
            None,
        )
        .expect("mint collateral");

    // Market: limit order, iceberg and ladder all resting below market.
    world
        .place_order(
            &actor_a,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: stack_sku.clone(),
                price_cents: Some(1),
                qty: 2,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("limit order");
    world
        .place_order(
            &actor_a,
            &OrderRequest {
                kind: "iceberg".to_string(),
                side: "buy".to_string(),
                sku: stack_sku.clone(),
                price_cents: Some(1),
                qty: 2,
                tip_qty: Some(1),
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("iceberg order");
    world
        .create_ladder(
            &actor_a,
            &LadderRequest {
                side: "buy".to_string(),
                sku: stack_sku.clone(),
                total_qty: 2,
                start_price_cents: Some(1),
                end_price_cents: Some(2),
                steps: 2,
                distribution: "equal".to_string(),
                ..LadderRequest::default()
            },
            T0,
        )
        .expect("buy ladder");

    // Wanted ad with Vault escrow.
    let ad = world
        .create_actor_wanted_ad(
            &actor_a,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 5,
                partial_fill: false,
                duration_ms: None,
                title: "bot wanted".to_string(),
            },
            T0,
        )
        .expect("wanted ad");

    // Lots: owned live bundle lot + bid on a foreign live auction.
    let owned_lot = world
        .create_bundle_lot(
            &actor_a,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                price_cents: 500,
                duration_days: 1,
                title: "bot bundle".to_string(),
                description: String::new(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("owned bundle lot");
    let auction_duration = world
        .rules
        .lot_house
        .auction_durations_ms
        .first()
        .copied()
        .and_then(|value| i64::try_from(value).ok())
        .unwrap_or(21_600_000);
    let foreign_lot = world
        .create_auction_lot(
            &actor_b,
            &CreateAuctionRequest {
                title: "foreign auction".to_string(),
                description: "auction".to_string(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                start_price_cents: 100,
                duration_ms: auction_duration,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("foreign auction lot");
    world
        .place_lot_bid(&actor_a, &foreign_lot.id, 100, T0)
        .expect("foreign lot bid");

    // Quiet Desk: countered deal with locked Vault escrow.
    let _ = world.quiet_indications(&actor_a).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("quiet counterparty")
        .clone();
    let holdings = world.quiet_counterparty_holdings(&cp.id);
    let (quiet_sku, _) = holdings
        .iter()
        .find(|(sku, qty)| **qty >= 1 && sku.ends_with("_stack"))
        .map(|(sku, qty)| (sku.clone(), *qty))
        .expect("quiet counterparty stack");
    let receive_fvm = world.venue_unit_fvm_cents(&quiet_sku, None);
    let receive_value =
        engine::valuation::mul_div_sat(receive_fvm, cp.archetype.default_receive_pct_bps(), 10_000);
    let required =
        engine::valuation::mul_div_sat(receive_value, 10_000 + cp.archetype.margin_bps(), 10_000);
    let low_topup = required * 80 / 100;
    let quiet_deal = world
        .create_quiet_deal(
            &actor_a,
            &QuietDealRequest {
                counterparty_id: Some(cp.id.clone()),
                receive_stacks: vec![StackLine {
                    sku: quiet_sku,
                    qty: 1,
                }],
                profile_topup_cents: low_topup,
                ..QuietDealRequest::default()
            },
            T0,
        )
        .expect("quiet deal");
    assert_eq!(quiet_deal.status, QuietDealStatus::Countered);
    assert!(quiet_deal.escrow.is_some());

    // Exchange: pending actor offer to a manual local profile.
    let exchange_offer = world
        .create_actor_exchange_offer(
            &actor_a,
            &ExchangeOfferRequest {
                partner_id: format!("profile_{alice}"),
                give_stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                partner_topup_cents: 100,
                ..ExchangeOfferRequest::default()
            },
            T0,
        )
        .expect("pending exchange offer");
    assert_eq!(
        exchange_offer.status,
        engine::exchange::OfferStatus::Pending
    );

    // Credit loan + pledged collateral.
    let borrow = world
        .borrow_credit(
            &actor_a,
            &CreditBorrowRequest {
                principal_cents: 500,
                stacks: vec![StackLine {
                    sku: collateral_sku,
                    qty: 5,
                }],
                ..CreditBorrowRequest::default()
            },
            T0,
        )
        .expect("credit borrow");
    assert!(borrow.principal_cents > 0);
    assert_conserved(&mut world, "before retire all obligations");

    assert!(world.retire_agent(&firm_a, T0 + 1_000));

    assert!(
        !world
            .market
            .orders
            .values()
            .any(|order| order.owner_id == actor_a && order.status.is_open()),
        "all market orders/icebergs cancelled"
    );
    assert!(
        !world
            .market
            .icebergs
            .values()
            .any(|group| group.owner_id == actor_a && group.status == IcebergStatus::Open),
        "all iceberg groups closed"
    );
    assert!(
        world
            .market
            .ladders
            .values()
            .filter(|ladder| ladder.owner_id == actor_a)
            .all(|ladder| ladder.cancelled),
        "all ladders cancelled"
    );
    assert_eq!(
        world.wanted.ads.get(&ad.id).map(|ad| ad.status),
        Some(WantedStatus::Cancelled)
    );
    assert_eq!(
        world
            .wanted
            .ads
            .get(&ad.id)
            .map(|ad| ad.escrow_remaining_cents),
        Some(0)
    );
    assert_eq!(
        world.lots.lots.get(&owned_lot.id).map(|lot| lot.status),
        Some(LotStatus::Cancelled)
    );
    let foreign = world
        .lots
        .lots
        .get(&foreign_lot.id)
        .expect("foreign lot stays live");
    assert_eq!(foreign.status, LotStatus::Live);
    assert!(foreign.highest_bid_id.is_none());
    assert!(
        foreign
            .bids
            .iter()
            .all(|bid| bid.bidder_id != actor_a || bid.status != LotBidStatus::Active)
    );
    let quiet_now = world.quiet.deals.get(&quiet_deal.id).expect("quiet deal");
    assert!(!quiet_now.status.is_open());
    assert!(quiet_now.escrow.is_none());
    let exchange_now = world
        .exchange
        .offers
        .get(&exchange_offer.id)
        .expect("exchange offer retained");
    assert_eq!(
        exchange_now.status,
        engine::exchange::OfferStatus::Cancelled
    );
    let credit_summary = world.credit_summary(&actor_a);
    assert!(credit_summary.loan.is_none(), "loan closed");
    assert_eq!(world.credit_account_collateral_values(&actor_a).0, 0);
    assert_eq!(
        world.agent_financials(&actor_a).map(|f| f.escrowed_cents),
        Some(0)
    );
    assert_conserved(&mut world, "after retire all obligations");
}
