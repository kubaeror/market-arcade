//! Promo-aware caps for bot buy channels: lots, wanted ads and exchange.

use domain::enums::{ContactId, Difficulty, Wallet};
use engine::vault::{CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR, sku_quote};
use engine::venues::StackLine;

use super::support::{
    DAY, T0, advance_ticks_by, base_world, buy_stack, create_promo, ensure_house_stack, unlock,
};

#[test]
fn promo_buy_lot_channels_never_pay_above_promo_aware_cap() {
    let mut world = base_world();
    let sku = "sticker-103_stack";
    ensure_house_stack(&mut world, sku, 80);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    {
        let profile = world.profile_mut(&alice).expect("profile");
        profile.balances.vault_cents = 50_000_000;
        profile.balances.market_cents = 5_000_000;
    }
    world.ensure_bots_initialized(T0);
    let _promo = create_promo(&mut world, sku, 5_000, 80, 2);
    let (cost, sale) = buy_stack(&mut world, &alice, sku, 6);
    advance_ticks_by(&mut world, 16);
    assert_eq!(cost, sale.saturating_mul(6));
    let fvm = world.venue_unit_fvm_cents(sku, None).max(1);
    let bundle_cap = world.promo_aware_max_buy_price(
        sku,
        engine::valuation::mul_div_sat(fvm, 11_000, 10_000).max(1),
    );
    assert!(bundle_cap <= sale);
    // Overpriced bundle lot must never be bought by bots.
    let bundle = world
        .create_bundle_lot(
            &alice,
            &engine::lots::CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: sku.to_string(),
                    qty: 1,
                }],
                price_cents: bundle_cap.saturating_add(1),
                duration_days: 2,
                title: "Overpriced promo bundle".to_string(),
                ..engine::lots::CreateBundleRequest::default()
            },
            world.world_time_ms,
        )
        .expect("bundle");
    // An affordable bundle exercises real bot BundleBuyNow participation;
    // proceeds after commission still cannot exceed the promo cost.
    let affordable_price = (sale / 2).max(1);
    let at_cap_bundle = world
        .create_bundle_lot(
            &alice,
            &engine::lots::CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: sku.to_string(),
                    qty: 1,
                }],
                price_cents: affordable_price,
                duration_days: 2,
                title: "Affordable promo bundle".to_string(),
                ..engine::lots::CreateBundleRequest::default()
            },
            world.world_time_ms,
        )
        .expect("affordable bundle");
    // Multi-item bundle of promo units: the whole-lot cap is the sum of
    // promo-aware components, not 110% of unadjusted FVM.
    let multi_bundle_cap = bundle_cap.saturating_mul(2);
    let multi_bundle = world
        .create_bundle_lot(
            &alice,
            &engine::lots::CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: sku.to_string(),
                    qty: 2,
                }],
                price_cents: multi_bundle_cap.saturating_add(1),
                duration_days: 2,
                title: "Overpriced multi promo bundle".to_string(),
                ..engine::lots::CreateBundleRequest::default()
            },
            world.world_time_ms,
        )
        .expect("multi bundle");
    // Auction with buy_now above the promo-aware 110% cap; bids must stay at
    // or below the 95% cap and settle proceeds below cost after commission.
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    let auction_bid_cap = world.promo_aware_max_buy_price(
        sku,
        engine::valuation::mul_div_sat(fvm, 9_500, 10_000).max(1),
    );
    let auction = world
        .create_auction_lot(
            &alice,
            &engine::lots::CreateAuctionRequest {
                title: "Promo auction".to_string(),
                stacks: vec![StackLine {
                    sku: sku.to_string(),
                    qty: 1,
                }],
                start_price_cents: 1,
                buy_now_cents: Some(bundle_cap.saturating_add(50)),
                duration_ms: 6 * 3_600_000,
                ..engine::lots::CreateAuctionRequest::default()
            },
            world.world_time_ms,
        )
        .expect("auction");
    // Liquidation lot with the same promo SKU: bids/buy-now capped at 85%/90%.
    let failed = "firm_promo_failed";
    world
        .mint_stack(failed, sku, 1, 100, "firm", None, None)
        .expect("mint failed firm");
    let liq_bid_cap = world.promo_aware_max_buy_price(
        sku,
        engine::valuation::mul_div_sat(fvm, 8_500, 10_000).max(1),
    );
    let liquidation = world
        .create_liquidation_lot(
            failed,
            &engine::lots::CreateLiquidationRequest {
                title: "Promo liquidation".to_string(),
                description: "Forced sale".to_string(),
                stacks: vec![StackLine {
                    sku: sku.to_string(),
                    qty: 1,
                }],
                start_price_cents: 1,
                buy_now_cents: Some(bundle_cap.saturating_add(50)),
                duration_ms: 6 * 3_600_000,
                source: "liquidation:firm_promo_failed".to_string(),
                ..engine::lots::CreateLiquidationRequest::default()
            },
            world.world_time_ms,
        )
        .expect("liquidation lot");
    let starting_balance = world.profile(&alice).expect("profile").balances.vault_cents;
    // Let bots cycle all Lot House venues.
    advance_ticks_by(&mut world, 90);
    assert_eq!(
        world.lots.lots.get(&bundle.id).map(|lot| lot.status),
        Some(engine::lots::LotStatus::Live),
        "overpriced promo bundle must not be bought by bots"
    );
    assert_eq!(
        world.lots.lots.get(&multi_bundle.id).map(|lot| lot.status),
        Some(engine::lots::LotStatus::Live),
        "multi-item overpriced promo bundle must not be bought by bots"
    );
    let at_cap_lot = world
        .lots
        .lots
        .get(&at_cap_bundle.id)
        .expect("at-cap bundle stored");
    let at_cap_settlement = at_cap_lot
        .settlement
        .as_ref()
        .expect("bots should buy the at-cap promo bundle as a real BundleBuyNow case");
    assert!(at_cap_settlement.hammer_cents <= bundle_cap.max(1));
    assert!(at_cap_settlement.hammer_cents <= affordable_price);
    assert!(
        at_cap_settlement.seller_proceeds_cents <= sale,
        "bundle sale proceeds {} must not beat promo cost {sale}",
        at_cap_settlement.seller_proceeds_cents
    );
    let auction_lot = world.lots.lots.get(&auction.id).expect("auction stored");
    assert!(
        !auction_lot.bids.is_empty() || auction_lot.settlement.is_some(),
        "bots should participate in the promo auction"
    );
    assert!(
        auction_lot
            .bids
            .iter()
            .all(|bid| bid.amount_cents <= auction_bid_cap.max(1)),
        "auction bids must stay under promo-aware cap {auction_bid_cap}"
    );
    if let Some(settlement) = &auction_lot.settlement {
        assert!(settlement.hammer_cents <= auction_bid_cap.max(1));
        assert!(
            settlement.seller_proceeds_cents <= sale,
            "auction proceeds must not beat promo cost"
        );
    }
    let liq_lot = world
        .lots
        .lots
        .get(&liquidation.id)
        .expect("liquidation stored");
    assert!(
        !liq_lot.bids.is_empty() || liq_lot.settlement.is_some(),
        "bots should participate in the promo liquidation"
    );
    assert!(
        liq_lot
            .bids
            .iter()
            .all(|bid| bid.amount_cents <= liq_bid_cap.max(1)),
        "liquidation bids must stay under promo-aware cap {liq_bid_cap}"
    );
    let settled_user_units = i64::try_from(
        [&bundle, &at_cap_bundle, &auction]
            .iter()
            .filter(|lot| {
                world
                    .lots
                    .lots
                    .get(&lot.id)
                    .and_then(|stored| stored.settlement.as_ref())
                    .is_some()
            })
            .count(),
    )
    .unwrap_or(0);
    let end_balance = world.profile(&alice).expect("profile").balances.vault_cents;
    assert!(
        end_balance.saturating_sub(starting_balance)
            <= sale.saturating_mul(settled_user_units.max(0)),
        "seller promo proceeds must not exceed promo cost per settled unit"
    );
}

#[test]
fn promo_buy_wanted_and_exchange_pay_at_most_promo_aware_value() {
    use engine::exchange::{
        ExchangeOfferRequest, PartnerDecision, PartnerItemSide, PartnerModel,
        partner_line_value_cents,
    };
    use engine::wanted::{WantedFulfillRequest, WantedStatus};

    let mut world = base_world();
    let unique = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 5_000)
        .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
        .map(|(sku, _)| sku.clone())
        .expect("unique sku");
    let meta = world.catalog.sku(&unique).expect("meta").clone();
    let mut house_instances = Vec::new();
    for _ in 0..2 {
        house_instances.push(
            world
                .mint_instance(
                    HOUSE_RETAIL_ACTOR,
                    &unique,
                    meta.min_float_micro.unwrap_or(50_000),
                    meta.wear.clone(),
                    meta.edition.clone(),
                    meta.seed_price_cents.max(1),
                    "test_house_instance",
                    None,
                    None,
                )
                .expect("mint house instance"),
        );
    }
    world.vault_adjust_stock(&unique, 2);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    {
        let profile = world.profile_mut(&alice).expect("profile");
        profile.balances.vault_cents = 50_000_000;
        profile.balances.market_cents = 5_000_000;
    }
    world.ensure_bots_initialized(T0);
    // Reset wanted board and focus collector funds on the promo unique SKU.
    world.wanted.ads.clear();
    let collector_actors: Vec<String> = world
        .bots
        .bots
        .values_mut()
        .filter(|bot| bot.archetype == "collector_fund" && bot.is_active())
        .map(|bot| {
            bot.focus_skus = vec![unique.clone()];
            bot.weekly_spent_cents = 0;
            bot.actor_id.clone()
        })
        .collect();
    assert!(!collector_actors.is_empty());
    for actor in &collector_actors {
        world.credit_venue_wallet(
            actor,
            Wallet::Vault,
            50_000_000,
            engine::ledger::LedgerKind::ExternalFlow,
            None,
            "test collector funding",
            T0,
        );
    }
    let promo = create_promo(&mut world, &unique, 6_000, 4, 2);
    let sale = sku_quote(&world, &unique, Some(&alice))
        .expect("quote")
        .sale_cents;
    let request = CheckoutRequest {
        items: house_instances
            .iter()
            .map(|instance_id| CheckoutLineRequest {
                instance_id: Some(instance_id.clone()),
                sku: None,
                qty: Some(1),
                expected_unit_price_cents: None,
            })
            .collect(),
        expected_total_cents: None,
        accept_changed: true,
    };
    let purchased = world
        .execute_checkout(&alice, &request, world.world_time_ms)
        .expect("unique promo checkout");
    let cost = purchased.total_cents;
    assert!(cost >= sale.saturating_mul(2));
    assert_eq!(purchased.purchased_instances.len(), 2);
    let bought_instance = purchased.purchased_instances[0].clone();
    let second_instance = purchased.purchased_instances[1].clone();
    let per_instance_basis: Vec<i64> = purchased
        .purchased_instances
        .iter()
        .map(|id| {
            world
                .inventory
                .instances
                .get(id)
                .map_or(sale, |instance| instance.cost_basis_cents)
        })
        .collect();
    assert_eq!(per_instance_basis.len(), 2);
    advance_ticks_by(&mut world, 60);
    assert!(
        world
            .vault_active_promo_at(&unique, world.world_time_ms)
            .is_some()
    );
    let current_sale = sku_quote(&world, &unique, Some(&alice))
        .expect("current promo quote")
        .sale_cents;
    assert!(
        world.wanted.ads.values().all(|ad| {
            ad.criteria.sku.as_deref() != Some(unique.as_str())
                || ad.price_per_unit_cents <= current_sale
        }),
        "bot wanted ads must respect the current active promo sale"
    );
    let ad = world
        .wanted
        .ads
        .values()
        .find(|ad| {
            ad.status == WantedStatus::Open
                && ad.poster_kind == "bot"
                && ad.criteria.sku.as_deref() == Some(unique.as_str())
        })
        .cloned()
        .expect("collector bot wanted ad on promo SKU");
    assert!(
        ad.price_per_unit_cents <= cost,
        "bot wanted bid {} must be <= promo cost {}",
        ad.price_per_unit_cents,
        cost
    );
    assert!(
        ad.price_per_unit_cents
            <= world.promo_aware_max_buy_price(&unique, world.sku_fvm_cents(&unique).max(1))
    );
    let fill = world
        .fulfill_wanted_ad(
            &alice,
            &ad.id,
            &WantedFulfillRequest {
                instance_ids: vec![bought_instance],
                stacks: Vec::new(),
            },
            world.world_time_ms,
        )
        .expect("fulfill bot wanted ad");
    assert!(
        fill.payout_cents <= per_instance_basis[0].max(sale),
        "wanted resale payout {} must not beat promo unit cost",
        fill.payout_cents
    );

    // After expiry the collector recreates a wanted ad under the cooling cap.
    world.wanted.ads.clear();
    for bot in world.bots.bots.values_mut() {
        if bot.archetype == "collector_fund" {
            bot.weekly_spent_cents = 0;
        }
    }
    // Keep this long collector-cycle probe close to the promo price by using
    // a long configured cooling window (default 2-day formula is tested in
    // the dedicated overhang and market/OTC/Quiet tests).
    world.rules.promos.promo_overhang_ms = 1_000 * u64::try_from(DAY).unwrap_or(86_400_000);
    let tick_ms = world.rules.tick_ms.max(1);
    let expiry = promo.end_at_ms;
    let target_time = ((expiry.div_euclid(tick_ms) + 1) * tick_ms) + 9 * tick_ms;
    world.world_time_ms = target_time - 9 * tick_ms;
    world.advance_ticks(69);
    assert!(
        world
            .vault_active_promo_at(&unique, world.world_time_ms)
            .is_none_or(|active| active.id != promo.id),
        "promo must be expired in the wanted cooling probe"
    );
    let cooling_cap = world.promo_aware_max_buy_price(&unique, world.sku_fvm_cents(&unique).max(1));
    // T40 reference moves over time, so the cooling promo-aware cap tracks the
    // current reference-based promo sale plus the bounded overhang ramp toward
    // desired demand (not the original purchase-time sale).
    let promo_pay_bps =
        10_000i64.saturating_sub(i64::try_from(promo.discount_bps).unwrap_or(6_000));
    let cooling_sale = engine::vault::pricing::round_bps(
        world
            .market_reference_price(&unique)
            .expect("reference")
            .max(1),
        promo_pay_bps.max(1),
    )
    .max(1);
    let desired = world.sku_fvm_cents(&unique).max(1);
    let window = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
    let elapsed = world.world_time_ms.saturating_sub(promo.end_at_ms).max(0);
    let ramp = if window > 0 {
        engine::valuation::mul_div_sat(desired.saturating_sub(cooling_sale), elapsed, window)
    } else {
        desired.saturating_sub(cooling_sale)
    };
    let expected_cooling_cap = desired.min(cooling_sale.saturating_add(ramp));
    assert_eq!(
        cooling_cap, expected_cooling_cap,
        "cooling wanted cap must equal current reference promo sale + bounded ramp"
    );
    let ad_after = world
        .wanted
        .ads
        .values()
        .find(|ad| {
            ad.status == WantedStatus::Open
                && ad.poster_kind == "bot"
                && ad.criteria.sku.as_deref() == Some(unique.as_str())
        })
        .cloned()
        .expect("collector bot wanted ad during post-promo cooling");
    assert!(
        ad_after.price_per_unit_cents <= cooling_cap.max(1),
        "cooling wanted bid {} must be <= cap {}",
        ad_after.price_per_unit_cents,
        cooling_cap
    );
    assert!(ad_after.price_per_unit_cents <= cooling_sale.saturating_add(ramp).max(1));
    let fill_after = world
        .fulfill_wanted_ad(
            &alice,
            &ad_after.id,
            &WantedFulfillRequest {
                instance_ids: vec![second_instance],
                stacks: Vec::new(),
            },
            world.world_time_ms,
        )
        .expect("fulfill cooling wanted ad");
    assert!(
        fill_after.payout_cents <= per_instance_basis[1].max(sale),
        "cooling payout {} must not beat paid basis {}",
        fill_after.payout_cents,
        per_instance_basis[1]
    );

    // Exchange partner valuation of a promo-bought stack is capped too.
    let mut world = base_world();
    let sku = "sticker-103_stack";
    ensure_house_stack(&mut world, sku, 10);
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world
        .profile_mut(&bob)
        .expect("profile")
        .balances
        .vault_cents = 50_000_000;
    let _ = create_promo(&mut world, sku, 5_000, 10, 2);
    let (cost, sale) = buy_stack(&mut world, &bob, sku, 1);
    assert_eq!(cost, sale);
    advance_ticks_by(&mut world, 7);
    let normal = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        sku,
        None,
        1,
        PartnerItemSide::PartnerReceives,
    );
    let current_sale = sku_quote(&world, sku, Some(&bob))
        .expect("current promo quote")
        .sale_cents;
    assert!(
        normal <= current_sale,
        "exchange partner valuation {normal} must be capped at current sale {current_sale} (purchase cost {sale})"
    );
    let request = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        give_stacks: vec![StackLine {
            sku: sku.to_string(),
            qty: 1,
        }],
        partner_topup_cents: cost,
        ..ExchangeOfferRequest::default()
    };
    let preview = world
        .preview_exchange_offer(&bob, &request)
        .expect("exchange preview");
    assert!(
        preview.profile_gives_value_cents <= sale,
        "exchange value {} must be <= promo cost {sale}",
        preview.profile_gives_value_cents
    );
    assert_ne!(
        preview.decision,
        PartnerDecision::Accept,
        "partner must not accept paying promo cost without margin on capped value"
    );
}
