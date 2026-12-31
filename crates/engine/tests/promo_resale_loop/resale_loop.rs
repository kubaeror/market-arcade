//! Promo resale loop across Market, OTC and Quiet Desk channels.

use domain::enums::{ContactId, Difficulty, Wallet};
use engine::exchange::OtcQuoteRequest;
use engine::quiet::{
    QuietIndication, QuietIndicationRequest, QuietIndicationSide, QuietQuotePreview,
};
use engine::venues::StackLine;

use super::support::{
    DAY, T0, TICK, advance_ticks_by, base_world, bot_quotes_above_cap_count, buy_stack,
    create_promo, ensure_house_stack, sell_market_once, unlock,
};

#[test]
fn promo_market_otc_and_quiet_resale_not_profitable_active_and_after_expiry() {
    let mut world = base_world();
    let sku = "sticker-103_stack";
    ensure_house_stack(&mut world, sku, 80);
    world
        .vault
        .skus
        .entry(sku.to_string())
        .or_default()
        .target_units_micro = i64::try_from(world.vault_stock_units(sku).saturating_add(200))
        .expect("target fits i64")
        .saturating_mul(1_000_000);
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
    for bot in world.bots.bots.values_mut() {
        if bot.archetype == "market_maker" {
            bot.focus_skus = vec![sku.to_string()];
        }
    }
    let promo = create_promo(&mut world, sku, 5_000, 200, 2);
    let (cost, sale) = buy_stack(&mut world, &alice, sku, 40);
    assert_eq!(cost, sale.saturating_mul(40));
    advance_ticks_by(&mut world, 16);
    assert!(
        world
            .vault_active_promo_at(sku, world.world_time_ms)
            .is_some(),
        "promo should remain active after lock"
    );
    assert_eq!(bot_quotes_above_cap_count(&world, sku), 0);

    // A-1 permanent guard: promo-tagged taker sells skip all automated Market
    // bids (bots/market maker), so there is no automated resale at all while
    // the promo is active.
    let (market_net, market_filled) = sell_market_once(&mut world, &alice, sku);
    assert_eq!(
        market_filled, 0,
        "promo-tagged taker sells must skip automated Market bids"
    );
    assert!(
        market_net <= sale,
        "active promo market resale cannot beat promo cost: net {market_net} cost {sale}"
    );
    // One tick refreshes stale resting quotes after the reference moved.
    advance_ticks_by(&mut world, 1);
    assert_eq!(bot_quotes_above_cap_count(&world, sku), 0);

    // OTC desk sell is capped at the promo-aware bid.
    unlock(&mut world, &alice, ContactId::MaraVoss, 3);
    let desk = world
        .otc_desks(Some(&alice))
        .into_iter()
        .find(|desk| desk.desk == "liquidity")
        .expect("liquidity desk");
    let wallet = if desk.wallet == "market" {
        Wallet::Market
    } else {
        Wallet::Vault
    };
    world.credit_venue_wallet(
        &desk.actor_id,
        wallet,
        100_000_000,
        engine::ledger::LedgerKind::ExternalFlow,
        None,
        "test desk funding",
        world.world_time_ms,
    );
    let min_qty = u64::try_from(
        desk.min_ticket_cents
            .saturating_add(sale.saturating_sub(1))
            .saturating_div(sale.max(1))
            .max(1),
    )
    .unwrap_or(1);
    let otc_promo_cap = world.promo_aware_max_buy_price(sku, world.sku_fvm_cents(sku).max(1));
    let quote = world
        .quote_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "liquidity".to_string(),
                side: "sell".to_string(),
                sku: sku.to_string(),
                qty: min_qty,
                unit_price_cents: None,
            },
        )
        .expect("otc quote");
    assert!(
        quote.unit_price_cents <= otc_promo_cap,
        "OTC desk bid {} must be <= promo-aware cap {}",
        quote.unit_price_cents,
        otc_promo_cap
    );
    assert!(quote.unit_price_cents <= sale);
    assert!(
        quote.max_unit_price_cents <= sale,
        "negotiated OTC sell band max {} must be <= promo sale {}",
        quote.max_unit_price_cents,
        sale
    );
    assert!(quote.min_unit_price_cents <= quote.max_unit_price_cents);
    // Negotiating up to the top of the band must still respect the cap.
    let negotiated = world
        .quote_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "liquidity".to_string(),
                side: "sell".to_string(),
                sku: sku.to_string(),
                qty: min_qty,
                unit_price_cents: Some(quote.max_unit_price_cents),
            },
        )
        .expect("negotiated otc quote");
    assert!(
        negotiated.unit_price_cents <= sale,
        "negotiated OTC unit price {} must be <= promo sale {}",
        negotiated.unit_price_cents,
        sale
    );
    if negotiated.executable {
        let vault_before_negotiated = world.profile(&alice).expect("profile").balances.vault_cents;
        world
            .execute_otc(
                &alice,
                &OtcQuoteRequest {
                    desk: "liquidity".to_string(),
                    side: "sell".to_string(),
                    sku: sku.to_string(),
                    qty: min_qty,
                    unit_price_cents: Some(quote.max_unit_price_cents),
                },
                world.world_time_ms,
            )
            .expect("negotiated otc execute");
        let negotiated_delta = world
            .profile(&alice)
            .expect("profile")
            .balances
            .vault_cents
            .saturating_sub(vault_before_negotiated);
        assert!(
            negotiated_delta <= sale.saturating_mul(i64::try_from(min_qty).unwrap_or(1)),
            "negotiated OTC promo resale must not beat cost: delta {negotiated_delta}"
        );
    }
    let quote = world
        .quote_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "liquidity".to_string(),
                side: "sell".to_string(),
                sku: sku.to_string(),
                qty: min_qty,
                unit_price_cents: None,
            },
        )
        .expect("otc quote after negotiated");
    let vault_before_otc = world.profile(&alice).expect("profile").balances.vault_cents;
    if quote.executable {
        world
            .execute_otc(
                &alice,
                &OtcQuoteRequest {
                    desk: "liquidity".to_string(),
                    side: "sell".to_string(),
                    sku: sku.to_string(),
                    qty: min_qty,
                    unit_price_cents: None,
                },
                world.world_time_ms,
            )
            .expect("otc execute");
        let vault_delta = world
            .profile(&alice)
            .expect("profile")
            .balances
            .vault_cents
            .saturating_sub(vault_before_otc);
        assert!(
            vault_delta <= sale.saturating_mul(i64::try_from(min_qty).unwrap_or(1)),
            "OTC promo resale must not beat cost: delta {vault_delta}"
        );
    }

    // Quiet counterparty Bid indication pays capped promo-aware value.
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    let indication_id = "qind_promo_test".to_string();
    world.quiet.indications.insert(
        indication_id.clone(),
        QuietIndication {
            id: indication_id.clone(),
            counterparty_id: cp.id.clone(),
            label: cp.label.clone(),
            side: QuietIndicationSide::Bid,
            sku: sku.to_string(),
            display_name: None,
            stackable: true,
            qty_total: 1,
            qty_remaining: 1,
            pct_bps: 12_000,
            created_at_ms: world.world_time_ms,
            expires_at_ms: world.world_time_ms + 3 * DAY,
        },
    );
    let quiet_preview: QuietQuotePreview = world
        .preview_quiet_indication(
            &alice,
            &QuietIndicationRequest {
                indication_id: indication_id.clone(),
                qty: 1,
                give_instances: Vec::new(),
                give_stacks: vec![StackLine {
                    sku: sku.to_string(),
                    qty: 1,
                }],
            },
        )
        .expect("quiet preview");
    assert!(
        quiet_preview.counterparty_topup_cents <= sale,
        "Quiet Bid payout {} must be <= promo cost {}",
        quiet_preview.counterparty_topup_cents,
        sale
    );
    // Stale resting bot quotes after the negotiated OTC print are refreshed by
    // the next simulation tick, re-establishing the promo-aware cap invariant.
    advance_ticks_by(&mut world, 1);
    assert_eq!(bot_quotes_above_cap_count(&world, sku), 0);

    // Linear overhang cap and real post-expiry market resale.
    let desired = world.sku_fvm_cents(sku).max(1);
    let expiry = promo.end_at_ms;
    let promo_sale_at_expiry = world.promo_aware_max_buy_price_at(sku, desired, expiry);
    assert!(promo_sale_at_expiry <= sale.max(1));
    // Jump just past expiry + one market-maker cycle (promo remains cooling),
    // simulating only the final 9 ticks around the target timestamp.
    let target_time = ((expiry / TICK) + 1) * TICK + 9 * TICK;
    world.world_time_ms = target_time - 9 * TICK;
    advance_ticks_by(&mut world, 9);
    assert!(
        world
            .vault_active_promo_at(sku, world.world_time_ms)
            .is_none(),
        "promo must be expired in the cooling test"
    );
    let cap_after = world.promo_aware_max_buy_price(sku, desired);
    assert!(
        cap_after < desired,
        "post-promo cooling cap must stay below normal cap"
    );
    assert_eq!(bot_quotes_above_cap_count(&world, sku), 0);
    // OTC and Quiet valuations also respect the post-expiry cooling cap.
    let otc_after = world
        .quote_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "liquidity".to_string(),
                side: "sell".to_string(),
                sku: sku.to_string(),
                qty: 1,
                unit_price_cents: None,
            },
        )
        .expect("post-expiry otc quote");
    assert!(
        otc_after.unit_price_cents <= cap_after.max(1),
        "post-expiry OTC bid {} must be <= cooling cap {cap_after}",
        otc_after.unit_price_cents
    );
    // Re-seed the custom private indication at the post-expiry timestamp so
    // bot activity during the jump cannot consume the fixture.
    world.quiet.indications.insert(
        indication_id.clone(),
        QuietIndication {
            id: indication_id.clone(),
            counterparty_id: cp.id.clone(),
            label: cp.label.clone(),
            side: QuietIndicationSide::Bid,
            sku: sku.to_string(),
            display_name: None,
            stackable: true,
            qty_total: 1,
            qty_remaining: 1,
            pct_bps: 12_000,
            created_at_ms: world.world_time_ms,
            expires_at_ms: world.world_time_ms + 3 * DAY,
        },
    );
    let quiet_after = world
        .preview_quiet_indication(
            &alice,
            &QuietIndicationRequest {
                indication_id: indication_id.clone(),
                qty: 1,
                give_instances: Vec::new(),
                give_stacks: vec![StackLine {
                    sku: sku.to_string(),
                    qty: 1,
                }],
            },
        )
        .expect("post-expiry quiet preview");
    let quiet_desired = engine::valuation::mul_div_sat(desired, 12_000, 10_000).max(1);
    let quiet_cooling_cap = world.promo_aware_max_buy_price(sku, quiet_desired);
    assert!(
        quiet_after.counterparty_topup_cents <= quiet_cooling_cap.max(1),
        "post-expiry Quiet Bid payout {} must be <= cooling cap {quiet_cooling_cap}",
        quiet_after.counterparty_topup_cents
    );
    assert!(
        quiet_after.counterparty_topup_cents <= sale,
        "post-expiry Quiet Bid payout {} must be <= promo cost {sale}",
        quiet_after.counterparty_topup_cents
    );
    let (market_net_after, market_filled_after) = sell_market_once(&mut world, &alice, sku);
    assert_eq!(
        market_filled_after, 0,
        "promo-tagged taker sells must skip automated Market bids during cooling"
    );
    assert!(
        market_net_after <= sale,
        "post-expiry cooling resale must not guarantee profit: net {market_net_after} cost {sale} cap {cap_after}"
    );
    let buyback = world
        .preview_buyback(
            &alice,
            &engine::vault::BuybackRequest {
                items: vec![engine::vault::BuybackLineRequest {
                    instance_id: None,
                    sku: Some(sku.to_string()),
                    qty: Some(1),
                    stack_id: None,
                }],
            },
        )
        .expect("buyback preview");
    assert!(
        buyback.total_cents <= sale,
        "R14 buyback after promo purchase stays below promo cost"
    );
}
