//! Task 7 OTC desk tests: contact gating, quote/execute, trust-based fees and
//! limits, Market/Vault settlement, OTC tape prints and no negative balances.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{ContactId, Difficulty, LockScope, Venue, Wallet};
use engine::WorldError;
use engine::exchange::{OtcQuoteRequest, partner_inventory, resolve_partner};
use engine::tape::TapeFilter;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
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

fn desk_sku(world: &World, actor: &str) -> (String, u64) {
    let mut best: Option<(String, u64, i64)> = None;
    for stack in world.inventory.stacks.values() {
        if stack.owner_id == actor
            && stack.qty >= 50
            && stack.sku.contains("_stack")
            && world.is_sku_tradable(&stack.sku)
        {
            let unit = world
                .catalog
                .sku(&stack.sku)
                .map_or(0, |meta| meta.seed_price_cents)
                .max(1);
            let notional = i64::try_from(stack.qty)
                .unwrap_or(i64::MAX)
                .saturating_mul(unit);
            if best.as_ref().is_none_or(|(sku, _, best_notional)| {
                notional > *best_notional || (notional == *best_notional && stack.sku < *sku)
            }) {
                best = Some((stack.sku.clone(), stack.qty, notional));
            }
        }
    }
    best.map(|(sku, qty, _)| (sku, qty)).expect("desk stack")
}

#[test]
fn otc_gating_quotes_limits_and_price_band() {
    let (mut world, alice) = setup("Alice");
    // Mara is unlocked at level 1 but Liquidity Desk requires level 3.
    let err = world
        .quote_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "liquidity".to_string(),
                side: "buy".to_string(),
                sku: "x".to_string(),
                qty: 1,
                unit_price_cents: None,
            },
        )
        .expect_err("trust too low");
    assert!(matches!(err, WorldError::TrustTooLow { .. }));
    // Viktor is locked for a fresh profile.
    let err = world
        .quote_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "whale".to_string(),
                side: "buy".to_string(),
                sku: "x".to_string(),
                qty: 1,
                unit_price_cents: None,
            },
        )
        .expect_err("contact locked");
    assert!(matches!(err, WorldError::ContactLocked { .. }));
    unlock(&mut world, &alice, ContactId::MaraVoss, 3);
    let (sku, _available) = desk_sku(&world, "contact_mara_voss");
    let quote = world
        .quote_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "liquidity".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                qty: 1,
                unit_price_cents: None,
            },
        )
        .expect("quote");
    assert_eq!(quote.desk.commission_bps, 250);
    assert_eq!(quote.desk.min_ticket_cents, 20_000);
    assert_eq!(quote.desk.wallet, "market");
    assert!(!quote.executable);
    assert!(
        quote
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("below minimum"))
    );
    let err = world
        .execute_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "liquidity".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                qty: 1,
                unit_price_cents: Some(quote.quote_price_cents),
            },
            T0,
        )
        .expect_err("min ticket");
    assert!(matches!(err, WorldError::OtcMinTicket));
    // Unknown desk.
    let err = world
        .quote_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "nope".into(),
                side: "buy".into(),
                sku,
                qty: 1,
                unit_price_cents: None,
            },
        )
        .expect_err("desk");
    assert!(matches!(err, WorldError::OtcDeskNotFound(_)));
}

fn find_executable_quantity(
    world: &World,
    profile: &str,
    desk: &str,
    side: &str,
    sku: &str,
    max_available: u64,
) -> (u64, engine::exchange::OtcQuote) {
    for qty in 1..=max_available.min(400) {
        let Ok(quote) = world.quote_otc(
            profile,
            &OtcQuoteRequest {
                desk: desk.to_string(),
                side: side.to_string(),
                sku: sku.to_string(),
                qty,
                unit_price_cents: None,
            },
        ) else {
            continue;
        };
        if quote.executable {
            return (qty, quote);
        }
    }
    panic!("no executable quantity for {desk} {side} {sku}");
}

#[test]
fn otc_liquidity_desk_buy_settles_market_wallet_and_prints_otc() {
    let (mut world, alice) = setup("Alice");
    unlock(&mut world, &alice, ContactId::MaraVoss, 3);
    let (sku, available) = desk_sku(&world, "contact_mara_voss");
    let (qty, quote) =
        find_executable_quantity(&world, &alice, "liquidity", "buy", &sku, available);
    let market_before = world.profile(&alice).expect("alice").balances.market_cents;
    let vault_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let desk_before = world.venue_balance("contact_mara_voss", Wallet::Market);

    let result = world
        .execute_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "liquidity".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                qty,
                unit_price_cents: Some(quote.quote_price_cents),
            },
            T0,
        )
        .expect("execute buy");
    assert_eq!(result.trade.side, "buy");
    assert_eq!(result.trade.fee_bps, 250);
    assert_eq!(
        result.balance_after_cents,
        market_before - quote.gross_cents - quote.fee_cents
    );
    assert!(result.balance_after_cents >= 0);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        vault_before
    );
    assert_eq!(
        world.venue_balance("contact_mara_voss", Wallet::Market),
        desk_before + quote.gross_cents
    );
    let stack = world
        .owned_stacks(&alice)
        .into_iter()
        .find(|stack| stack.sku == sku && stack.qty == qty)
        .expect("received stack");
    assert_eq!(
        stack.cost_basis_total_cents,
        quote.gross_cents + quote.fee_cents
    );
    assert!(stack.unlock_at_ms.unwrap_or(0) > world.world_time_ms);
    assert_eq!(stack.lock_kind, Some(domain::enums::LockKind::Purchase));
    assert_eq!(stack.lock_scope, LockScope::Market);
    let tape = world.tape_query(&TapeFilter {
        venue: Some(Venue::Otc),
        ..TapeFilter::default()
    });
    assert_eq!(tape.total, 1);
    assert_eq!(tape.items[0].sku, sku);
    assert_eq!(tape.items[0].qty, qty);
    assert_eq!(tape.items[0].gross_cents, quote.gross_cents);
    assert_eq!(tape.items[0].buyer_id, alice);
    assert_eq!(tape.items[0].seller_id, "contact_mara_voss");
    assert_eq!(result.trade.tape_ids, vec![tape.items[0].id]);
    assert!(world.vault.house.treasury.fees_cents >= quote.fee_cents);
    // Price outside negotiated band is rejected.
    let err = world
        .execute_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "liquidity".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                qty,
                unit_price_cents: Some(quote.quote_price_cents * 2),
            },
            T0,
        )
        .expect_err("band");
    assert!(matches!(err, WorldError::OtcPriceOutOfRange), "err={err:?}");
}

#[test]
fn otc_whale_desk_sell_settles_vault_and_capitals_never_negative() {
    let (mut world, alice) = setup("Alice");
    unlock(&mut world, &alice, ContactId::ViktorOrlov, 4);
    let (sku, _) = desk_sku(&world, "contact_viktor_orlov");
    world
        .mint_stack(&alice, &sku, 400, 100, "test", None, None)
        .expect("mint");
    let available = world.available_units(&alice, &sku, true);
    let (qty, quote) = find_executable_quantity(&world, &alice, "whale", "sell", &sku, available);
    assert_eq!(quote.desk.wallet, "vault");
    assert_eq!(quote.desk.commission_bps, 200);
    // Perk min volume for Viktor L3 is $500 (50000 cents).
    assert!(quote.gross_cents >= 50_000);
    let vault_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let desk_vault_before = world.venue_balance("contact_viktor_orlov", Wallet::Vault);
    let result = world
        .execute_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "whale".to_string(),
                side: "sell".to_string(),
                sku: sku.clone(),
                qty,
                unit_price_cents: Some(quote.quote_price_cents),
            },
            T0,
        )
        .expect("execute sell");
    let desk_received = world
        .inventory
        .stacks
        .values()
        .find(|stack| stack.owner_id == "contact_viktor_orlov" && stack.source == "otc")
        .expect("desk received OTC stack");
    assert_eq!(desk_received.lock_scope, LockScope::Market);
    assert_eq!(
        desk_received.lock_kind,
        Some(domain::enums::LockKind::Purchase)
    );
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        vault_before + quote.gross_cents - quote.fee_cents
    );
    assert_eq!(
        world.venue_balance("contact_viktor_orlov", Wallet::Vault),
        desk_vault_before - quote.gross_cents
    );
    assert!(result.desk_balance_after_cents >= 0);
    assert_eq!(result.trade.wallet, "vault");
    let basis_removed =
        domain::money::mul_div_half_up(100, i64::try_from(qty).unwrap_or(1), 400).unwrap_or(0);
    assert_eq!(
        result.realized_pnl_cents,
        quote.gross_cents - quote.fee_cents - basis_removed
    );
    let tape = world.tape_query(&TapeFilter {
        venue: Some(Venue::Otc),
        ..TapeFilter::default()
    });
    assert_eq!(tape.total, 1);
    assert_eq!(tape.items[0].buyer_id, "contact_viktor_orlov");
    assert_eq!(tape.items[0].seller_id, alice);
    // Oversized ticket beyond trust cap rejected.
    let err = world
        .execute_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "whale".to_string(),
                side: "buy".to_string(),
                sku,
                qty: 1000,
                unit_price_cents: None,
            },
            T0,
        )
        .expect_err("limit or ticket");
    assert!(
        matches!(
            err,
            WorldError::OtcLimit(_)
                | WorldError::OtcMinTicket
                | WorldError::InsufficientFunds { .. }
        ),
        "err={err:?}"
    );
    assert!(world.profile(&alice).expect("alice").balances.vault_cents >= 0);
    let _ = resolve_partner(&world, "contact_viktor_orlov", Some(&alice));
    let _ = partner_inventory(
        &world,
        &resolve_partner(&world, "contact_viktor_orlov", Some(&alice)).expect("partner"),
    );
}

#[test]
fn otc_unique_instance_settlement_records_supply_transfer_and_failure_is_atomic() {
    const HIGH_UNIQUE: &str = "skin-6dbefc59c1b9_fn_stattrak";
    let (mut world, alice) = setup("Alice");
    unlock(&mut world, &alice, ContactId::MaraVoss, 3);
    let desk = world
        .otc_desks(Some(&alice))
        .into_iter()
        .find(|desk| desk.desk == "liquidity")
        .expect("liquidity desk");
    let instance_id = world
        .mint_instance(
            &desk.actor_id,
            HIGH_UNIQUE,
            100_000,
            None,
            None,
            30_000,
            "desk_seed",
            None,
            None,
        )
        .expect("desk unique instance");
    let request = OtcQuoteRequest {
        desk: "liquidity".into(),
        side: "buy".into(),
        sku: HIGH_UNIQUE.into(),
        qty: 1,
        unit_price_cents: None,
    };
    let quote = world.quote_otc(&alice, &request).expect("unique otc quote");
    assert!(quote.executable, "quote not executable: {:?}", quote.reason);
    world
        .validate_supply_ledger()
        .expect("ledger valid before unique OTC");
    let market_before = world.profile(&alice).expect("alice").balances.market_cents;
    let desk_before = world.venue_balance(&desk.actor_id, Wallet::Market);
    let result = world
        .execute_otc(
            &alice,
            &OtcQuoteRequest {
                unit_price_cents: Some(quote.quote_price_cents),
                ..request.clone()
            },
            T0,
        )
        .expect("unique otc settlement");
    assert_eq!(result.received_instance_ids, vec![instance_id.clone()]);
    assert_eq!(
        world
            .inventory
            .instances
            .get(&instance_id)
            .expect("received unique")
            .owner_id,
        alice
    );
    assert_eq!(
        world.profile(&alice).expect("alice").balances.market_cents,
        market_before - quote.gross_cents - quote.fee_cents
    );
    assert_eq!(
        world.venue_balance(&desk.actor_id, Wallet::Market),
        desk_before + quote.gross_cents
    );
    world
        .validate_supply_ledger()
        .expect("unique OTC settlement must record a supply transfer");

    // Failed unique OTC execution must leave ownership, balances and history
    // unchanged and preserve ledger conservation.
    let failed_id = world
        .mint_instance(
            &desk.actor_id,
            HIGH_UNIQUE,
            200_000,
            None,
            None,
            30_000,
            "desk_seed",
            None,
            None,
        )
        .expect("second desk unique");
    let profile_before = world.profile(&alice).expect("alice").balances;
    let desk_before = world.venue_balance(&desk.actor_id, Wallet::Market);
    let tape_before = world.tape.entries.len();
    let history_before = world.otc_history(&alice).len();
    let err = world
        .execute_otc(
            &alice,
            &OtcQuoteRequest {
                unit_price_cents: Some(quote.quote_price_cents.saturating_mul(3)),
                ..request
            },
            T0,
        )
        .expect_err("out-of-band unique otc must fail");
    assert!(matches!(err, WorldError::OtcPriceOutOfRange));
    assert_eq!(
        world
            .inventory
            .instances
            .get(&failed_id)
            .expect("failed unique")
            .owner_id,
        desk.actor_id
    );
    assert_eq!(
        world.profile(&alice).expect("alice").balances,
        profile_before
    );
    assert_eq!(
        world.venue_balance(&desk.actor_id, Wallet::Market),
        desk_before
    );
    assert_eq!(world.tape.entries.len(), tape_before);
    assert_eq!(world.otc_history(&alice).len(), history_before);
    world
        .validate_supply_ledger()
        .expect("failed unique OTC must not corrupt ledger transfers");
}

#[test]
fn otc_execution_is_atomic_on_late_print_failure() {
    let (mut world, alice) = setup("Alice");
    unlock(&mut world, &alice, ContactId::MaraVoss, 3);
    let (sku, available) = desk_sku(&world, "contact_mara_voss");
    world
        .market
        .skus
        .insert(sku.clone(), engine::market::SkuMarketState::seeded(500));
    let (qty, quote) =
        find_executable_quantity(&world, &alice, "liquidity", "buy", &sku, available);
    assert!(quote.executable);
    world.market.seeds.remove(&sku);
    let profile_before = world.profile(&alice).expect("alice").balances;
    let desk_before = world.venue_balance("contact_mara_voss", Wallet::Market);
    let desk_units_before = world.available_units("contact_mara_voss", &sku, true);
    let profile_units_before = world.available_units(&alice, &sku, true);
    let tape_before = world.tape.entries.len();
    let err = world
        .execute_otc(
            &alice,
            &OtcQuoteRequest {
                desk: "liquidity".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                qty,
                unit_price_cents: Some(quote.quote_price_cents),
            },
            T0,
        )
        .expect_err("seedless execution must fail");
    assert!(
        matches!(
            err,
            WorldError::InvalidSku(_) | WorldError::OtcMinTicket | WorldError::OtcPriceOutOfRange
        ),
        "err={err:?}"
    );
    assert_eq!(
        world.profile(&alice).expect("alice").balances,
        profile_before
    );
    assert_eq!(
        world.venue_balance("contact_mara_voss", Wallet::Market),
        desk_before
    );
    assert_eq!(
        world.available_units("contact_mara_voss", &sku, true),
        desk_units_before
    );
    assert_eq!(
        world.available_units(&alice, &sku, true),
        profile_units_before
    );
    assert_eq!(world.tape.entries.len(), tape_before);
    assert_eq!(world.otc_history(&alice).len(), 0);
}
