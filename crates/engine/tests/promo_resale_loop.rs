//! Batch P fix round 2: promo-aware bot buy-price caps across every channel
//! plus persisted post-promo cooling, ensuring promo-bought items cannot be
//! flipped to bots for guaranteed profit while a promo is active or cooling.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{ContactId, Difficulty, Wallet};
use engine::exchange::OtcQuoteRequest;
use engine::market::requests::OrderRequest;
use engine::quiet::{
    QuietIndication, QuietIndicationRequest, QuietIndicationSide, QuietQuotePreview,
};
use engine::vault::{CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR, Promo, sku_quote};
use engine::venues::StackLine;
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;
const TICK: i64 = 300_000;
const DAY: i64 = 86_400_000;

fn base_world() -> World {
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

fn advance_ticks_by(world: &mut World, ticks: i64) {
    world.advance_ticks(u64::try_from(ticks.max(0)).unwrap_or(0));
}

fn unlock(world: &mut World, profile: &str, contact: ContactId, level: u8) {
    let state = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    state.unlocked = true;
    state.level = level;
}

fn ensure_house_stack(world: &mut World, sku: &str, qty: u64) {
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

fn create_promo(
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

fn buy_stack(world: &mut World, profile: &str, sku: &str, qty: u64) -> (i64, i64) {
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

fn sell_market_once(world: &mut World, profile: &str, sku: &str) -> (i64, u64) {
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

fn bot_quotes_above_cap_count(world: &World, sku: &str) -> usize {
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

#[test]
fn promo_overhang_persists_and_cools_linearly() {
    let mut world = base_world();
    let sku = "sticker-103_stack";
    ensure_house_stack(&mut world, sku, 30);
    let reference = world
        .quote(sku, None)
        .expect("quote")
        .reference_price_cents
        .max(1);
    world.rules.promos.promo_overhang_ms = 200_000;
    let desired = world.sku_fvm_cents(sku).max(1).saturating_mul(2);
    // Exhausted early: cooling starts at consumption time.
    let promo = create_promo(&mut world, sku, 6_000, 1, 2);
    let original_end = promo.end_at_ms;
    let expected_sale = engine::vault::pricing::round_bps(reference, 4_000).max(1);
    assert_eq!(
        world.promo_aware_max_buy_price_at(sku, desired, world.world_time_ms),
        desired.min(expected_sale)
    );
    world.consume_vault_promo(&promo.id, 1);
    let overhang_start = world.world_time_ms;
    let exhausted_promo = world
        .vault
        .promos
        .iter()
        .find(|p| p.id == promo.id)
        .expect("exhausted promo");
    assert!(
        exhausted_promo.end_at_ms <= overhang_start,
        "early exhaustion must clamp the promo record end"
    );
    assert_eq!(
        world.promo_aware_max_buy_price_at(sku, desired, overhang_start),
        desired.min(expected_sale),
        "at exhaustion cap equals the promo sale price"
    );
    let mid = overhang_start + 100_000;
    let mid_cap = world.promo_aware_max_buy_price_at(sku, desired, mid);
    let expected_mid = expected_sale.saturating_add(engine::valuation::mul_div_sat(
        desired.saturating_sub(expected_sale),
        100_000,
        200_000,
    ));
    assert_eq!(mid_cap, desired.min(expected_mid));
    assert!(mid_cap > expected_sale && mid_cap < desired);
    assert_eq!(
        world.promo_aware_max_buy_price_at(sku, desired, overhang_start + 200_000),
        desired,
        "after cooling window normal bot caps resume"
    );
    assert_eq!(
        world.promo_aware_max_buy_price_at(sku, desired, original_end + 1),
        desired,
        "early exhaustion must not restart cooling at the original promo end"
    );
    let mut synced = world.clone();
    synced.sync_promo_overhangs_tick(original_end + 1);
    assert_eq!(
        synced.promo_aware_max_buy_price_at(sku, desired, original_end + 2),
        desired,
        "tick sync must not resurrect a cooling window at the original end"
    );
    // Persisted serde-default state survives snapshot decode.
    let overhang = world
        .vault
        .promo_overhangs
        .get(sku)
        .cloned()
        .expect("persisted overhang");
    assert_eq!(overhang.discount_bps, 6_000);
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let decoded = World::from_snapshot_value(snapshot).expect("decode");
    assert_eq!(decoded.vault.promo_overhangs.get(sku), Some(&overhang));
    // Legacy snapshot without the map deserializes with an empty default.
    let mut legacy = world.to_snapshot_value().expect("snapshot");
    legacy["vault"]
        .as_object_mut()
        .expect("vault object")
        .remove("promo_overhangs");
    let decoded_legacy = World::from_snapshot_value(legacy).expect("legacy decode");
    assert!(decoded_legacy.vault.promo_overhangs.is_empty());
    // Partially sold promo expiring naturally: cap is sale at expiry and ramps.
    let mut world = base_world();
    ensure_house_stack(&mut world, sku, 10);
    let promo2 = create_promo(&mut world, sku, 5_000, 5, 1);
    let buyer = world
        .create_profile("Buyer", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let sold = world.execute_checkout(
        &buyer,
        &CheckoutRequest {
            items: vec![CheckoutLineRequest {
                instance_id: None,
                sku: Some(sku.to_string()),
                qty: Some(1),
                expected_unit_price_cents: None,
            }],
            expected_total_cents: None,
            accept_changed: true,
        },
        T0,
    );
    let _ = sold;
    let expiry = promo2.end_at_ms;
    let partial_cap = world.promo_aware_max_buy_price_at(sku, desired, expiry);
    let sale2 = sku_quote(&world, sku, None).expect("quote").sale_cents;
    assert!(
        partial_cap <= sale2,
        "at promo expiry bot cap must be <= promo sale ({partial_cap} vs {sale2})"
    );
    let window = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
    assert_eq!(
        world.promo_aware_max_buy_price_at(sku, desired, expiry + window),
        desired
    );
    // Legacy snapshot without the persisted map still derives cooling from the
    // promo history record at natural expiry.
    let mut legacy = world.to_snapshot_value().expect("snapshot");
    legacy["vault"]
        .as_object_mut()
        .expect("vault object")
        .remove("promo_overhangs");
    let mut decoded_legacy = World::from_snapshot_value(legacy).expect("legacy decode");
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    decoded_legacy
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate legacy snapshot");
    assert!(
        decoded_legacy.promo_aware_max_buy_price_at(sku, desired, expiry + 1) <= sale2.max(1),
        "fallback promo history must still cool legacy snapshots"
    );
}

#[test]
fn otc_negotiated_sell_band_preserves_cooling_headroom_within_cap() {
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
    unlock(&mut world, &alice, ContactId::MaraVoss, 3);
    // Keep the promo allocation above the available stock so bot promo buying
    // under the lower price-aware stock scale cannot exhaust it before expiry.
    let promo = create_promo(&mut world, sku, 5_000, 200, 2);
    let (cost, sale) = buy_stack(&mut world, &alice, sku, 40);
    assert_eq!(cost, sale.saturating_mul(40));
    // This test isolates the promo-aware cooling ramp from the permanent A-1
    // promo-purchase cost-basis guard (covered by dedicated tradability tests).
    for stack in world.inventory.stacks.values_mut() {
        if stack.owner_id == alice && stack.sku == sku {
            stack.promo_purchase = false;
        }
    }
    advance_ticks_by(&mut world, 16);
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
    let request = OtcQuoteRequest {
        desk: "liquidity".to_string(),
        side: "sell".to_string(),
        sku: sku.to_string(),
        qty: min_qty,
        unit_price_cents: None,
    };
    let window = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
    assert!(window > 0);
    world.world_time_ms = promo.end_at_ms.saturating_add(window / 2);
    assert!(
        world
            .vault_active_promo_at(sku, world.world_time_ms)
            .is_none(),
        "promo must be expired at the cooling midpoint"
    );
    let mut uncapped = world.clone();
    uncapped.vault.promos.clear();
    uncapped.vault.promo_overhangs.clear();
    let normal = uncapped
        .quote_otc(&alice, &request)
        .expect("normal otc quote");
    assert!(
        normal.quote_price_cents > sale,
        "test expects normal desk bid above promo sale"
    );

    let quote = world
        .quote_otc(&alice, &request)
        .expect("cooling otc quote");
    let expected_quote = world
        .promo_aware_max_buy_price(sku, normal.quote_price_cents)
        .max(1);
    let expected_max = world
        .promo_aware_max_buy_price(sku, normal.max_unit_price_cents)
        .max(expected_quote);
    assert_eq!(quote.quote_price_cents, expected_quote);
    assert_eq!(quote.max_unit_price_cents, expected_max);
    assert!(
        quote.max_unit_price_cents > quote.quote_price_cents,
        "cooling must preserve partial +5% negotiated headroom: max {} quote {}",
        quote.max_unit_price_cents,
        quote.quote_price_cents
    );
    assert!(
        quote.max_unit_price_cents < normal.max_unit_price_cents,
        "cooling cap {} must stay below normal negotiated band {}",
        quote.max_unit_price_cents,
        normal.max_unit_price_cents
    );

    let negotiated = world
        .quote_otc(
            &alice,
            &OtcQuoteRequest {
                unit_price_cents: Some(quote.max_unit_price_cents),
                ..request.clone()
            },
        )
        .expect("negotiated cooling quote");
    assert!(
        negotiated.executable,
        "negotiated cooling top-of-band must execute: {:?}",
        negotiated.reason
    );
    let balance_before = match wallet {
        Wallet::Market => {
            world
                .profile(&alice)
                .expect("profile")
                .balances
                .market_cents
        }
        Wallet::Vault => world.profile(&alice).expect("profile").balances.vault_cents,
    };
    world
        .execute_otc(
            &alice,
            &OtcQuoteRequest {
                unit_price_cents: Some(quote.max_unit_price_cents),
                ..request.clone()
            },
            world.world_time_ms,
        )
        .expect("negotiated cooling execute");
    let balance_after = match wallet {
        Wallet::Market => {
            world
                .profile(&alice)
                .expect("profile")
                .balances
                .market_cents
        }
        Wallet::Vault => world.profile(&alice).expect("profile").balances.vault_cents,
    };
    let delta = balance_after.saturating_sub(balance_before);
    assert_eq!(
        delta, negotiated.sell_credit_cents,
        "cooling OTC settlement must pay exactly the negotiated top-of-band net credit"
    );

    let over = world
        .quote_otc(
            &alice,
            &OtcQuoteRequest {
                unit_price_cents: Some(quote.max_unit_price_cents.saturating_add(1)),
                ..request
            },
        )
        .expect("over-band quote");
    assert!(!over.executable);
    assert!(
        over.reason
            .as_deref()
            .is_some_and(|reason| reason.contains("outside negotiated band"))
    );
}

#[test]
fn promo_vault_checkout_print_does_not_drag_reference() {
    let mut world = base_world();
    let sku = "sticker-103_stack";
    ensure_house_stack(&mut world, sku, 10);
    let alice = world
        .create_profile("Promo Buyer", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world
        .profile_mut(&alice)
        .expect("profile")
        .balances
        .vault_cents = 5_000_000;
    let promo = create_promo(&mut world, sku, 5_000, 10, 1);
    let before = world
        .quote(sku, None)
        .expect("quote before")
        .reference_price_cents;
    let (_, sale) = buy_stack(&mut world, &alice, sku, 1);
    assert!(
        sale < before,
        "promo sale {sale} must be below reference {before}"
    );
    let after = world
        .quote(sku, None)
        .expect("quote after")
        .reference_price_cents;
    assert_eq!(
        after, before,
        "reference-derived promo checkout print must not move reference ({before} -> {after})"
    );
    assert!(
        world.tape.entries.iter().any(|entry| {
            entry.venue == domain::enums::Venue::VaultRetail
                && entry.related_ids.contains(&promo.id)
        }),
        "promo tape print must remain recorded"
    );
}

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
