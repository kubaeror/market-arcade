//! Task T45: config-gated index-basket and event-linked derivative instruments.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, Wallet};
use engine::WorldError;
use engine::economy::{ExternalFundingKind, fund_external_contribution, money_supply};
use engine::instruments::{
    InstrumentKind, InstrumentLeg, InstrumentResolution, InstrumentStatus, InstrumentTradeRequest,
    MAX_INSTRUMENT_EVENTS, MAX_INSTRUMENT_PRICE_HISTORY, instrument_basket_value_cents,
};
use engine::ledger::LedgerKind;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let profile = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    (world, profile)
}

fn fund(world: &mut World, actor: &str, cents: i64) {
    fund_external_contribution(
        world,
        actor,
        Wallet::Vault,
        cents,
        ExternalFundingKind::ExternalTopUp,
        None,
        "instrument test funding",
        T0,
    )
    .expect("funded");
}

fn enabled_world() -> World {
    let (mut world, _) = setup("InstEnabled");
    world.rules.simulation.instruments.enabled = true;
    world
}

fn profile(world: &mut World, name: &str, funding_cents: i64) -> String {
    let id = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    fund(world, &id, funding_cents);
    id
}

fn tradable_skus(world: &World, count: usize) -> Vec<String> {
    let mut skus: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.seed_price_cents > 0 && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .collect();
    skus.sort();
    skus.truncate(count.max(1));
    assert_eq!(skus.len(), count, "not enough tradable skus");
    skus
}

fn basket_legs(world: &World) -> Vec<InstrumentLeg> {
    let skus = tradable_skus(world, 2);
    vec![
        InstrumentLeg {
            sku: skus[0].clone(),
            weight_bps: 6_000,
        },
        InstrumentLeg {
            sku: skus[1].clone(),
            weight_bps: 4_000,
        },
    ]
}

fn buy(amount: i64, side: &str) -> InstrumentTradeRequest {
    InstrumentTradeRequest {
        side: side.to_string(),
        action: "buy".to_string(),
        amount_cents: Some(amount),
        ..InstrumentTradeRequest::default()
    }
}

#[test]
fn disabled_instruments_leave_state_snapshot_and_money_supply_clean() {
    let (mut world, actor) = setup("InstDisabled");
    let before_value = world.to_snapshot_value().expect("snapshot");
    assert!(before_value.get("instruments").is_none());
    assert!(world.instruments.is_empty());
    let before_supply = money_supply(&world);
    assert_eq!(before_supply.instrument_pools_cents, 0);

    let legs = basket_legs(&world);
    let err = world
        .create_index_instrument(
            &actor,
            legs.clone(),
            Some(0),
            10_000,
            T0 + 10 * world.rules.tick_ms.max(1),
            T0,
        )
        .expect_err("disabled create must fail");
    assert!(matches!(err, WorldError::InstrumentDisabled));
    let err = world
        .create_event_instrument(&actor, "rumor_confirmed", 10_000, T0 + 10_000, T0)
        .expect_err("disabled event create must fail");
    assert!(matches!(err, WorldError::InstrumentDisabled));
    let err = world
        .preview_instrument_trade(
            &actor,
            &InstrumentTradeRequest {
                instrument_id: "inst_000001".to_string(),
                ..buy(1_000, "yes")
            },
        )
        .expect_err("disabled preview must fail");
    assert!(matches!(err, WorldError::InstrumentDisabled));

    world.on_instruments_tick(T0 + world.rules.tick_ms.max(1));
    let after_value = world.to_snapshot_value().expect("snapshot after");
    assert_eq!(
        after_value, before_value,
        "disabled hook must not change snapshot"
    );
    assert!(after_value.get("instruments").is_none());
    let after_supply = money_supply(&world);
    assert_eq!(after_supply.total_cents, before_supply.total_cents);
    assert_eq!(after_supply.conservation_residual_cents, 0);
    assert_eq!(after_supply.instrument_pools_cents, 0);
    assert!(world.instruments.is_empty());
}

#[test]
fn enabled_index_basket_create_trade_and_settle_conserves_wallets_and_ledger() {
    let mut world = enabled_world();
    let tick_ms = world.rules.tick_ms.max(1);
    let expiry = T0 + 20 * tick_ms;
    let issuer = profile(&mut world, "InstIssuer", 5_000_000);
    let trader = profile(&mut world, "InstTrader", 5_000_000);
    let other = profile(&mut world, "InstOther", 5_000_000);
    let legs = basket_legs(&world);
    let reference = instrument_basket_value_cents(&world, &legs).expect("basket value");
    let before_supply = money_supply(&world);
    let issuer_before = world.venue_balance(&issuer, Wallet::Vault);
    let collateral = 20_000;

    let created = world
        .create_index_instrument(&issuer, legs.clone(), Some(0), collateral, expiry, T0)
        .expect("instrument created");
    assert_eq!(created.id, "inst_000001");
    assert_eq!(created.kind, InstrumentKind::IndexBasket);
    assert_eq!(created.status, InstrumentStatus::Open);
    assert_eq!(created.reference_index_cents, reference);
    assert_eq!(created.strike_cents, 0);
    assert_eq!(created.collateral_cents, collateral);
    assert_eq!(created.pool_cash_cents, 0);
    assert!(created.price_history.len() <= MAX_INSTRUMENT_PRICE_HISTORY);
    assert_eq!(
        world.venue_balance(&issuer, Wallet::Vault),
        issuer_before - collateral
    );
    let after_create = money_supply(&world);
    assert_eq!(after_create.total_cents, before_supply.total_cents);
    assert_eq!(after_create.instrument_pools_cents, collateral);
    assert_eq!(after_create.conservation_residual_cents, 0);
    assert!(
        world
            .ledger
            .iter()
            .any(|entry| entry.profile_id == issuer && entry.kind == LedgerKind::InstrumentEscrow)
    );

    // Buy YES, verify real wallet debit, pool escrow, fee routing and supply.
    let trader_before_buy = world.venue_balance(&trader, Wallet::Vault);
    let fees_before = world.vault.house.treasury.fees_cents;
    let preview = world
        .preview_instrument_trade_at(
            &trader,
            &InstrumentTradeRequest {
                instrument_id: created.id.clone(),
                ..buy(5_000, "yes")
            },
            T0,
        )
        .expect("buy preview");
    assert!(preview.total_debit_cents > 5_000);
    let bought = world
        .execute_instrument_trade(
            &trader,
            &InstrumentTradeRequest {
                instrument_id: created.id.clone(),
                ..buy(5_000, "yes")
            },
            T0,
        )
        .expect("buy executed");
    assert_eq!(bought.preview.total_debit_cents, preview.total_debit_cents);
    assert!(bought.position.yes_micro > 0);
    assert_eq!(bought.position.yes_cost_cents, 5_000);
    assert_eq!(
        world.venue_balance(&trader, Wallet::Vault),
        trader_before_buy - preview.total_debit_cents
    );
    assert_eq!(
        world.vault.house.treasury.fees_cents,
        fees_before.saturating_add(preview.fee_cents)
    );
    let after_buy = money_supply(&world);
    assert_eq!(after_buy.total_cents, before_supply.total_cents);
    assert_eq!(
        after_buy.instrument_pools_cents,
        collateral.saturating_add(5_000)
    );
    assert_eq!(after_buy.conservation_residual_cents, 0);
    assert!(
        world
            .ledger
            .iter()
            .any(|entry| entry.profile_id == trader && entry.kind == LedgerKind::InstrumentTrade)
    );

    // Sell all: no riskless loop (net proceeds < original debit) and conserved.
    let sell = world
        .execute_instrument_trade(
            &trader,
            &InstrumentTradeRequest {
                instrument_id: created.id.clone(),
                side: "yes".to_string(),
                action: "sell".to_string(),
                sell_all: true,
                ..InstrumentTradeRequest::default()
            },
            T0 + tick_ms,
        )
        .expect("sell executed");
    assert!(sell.position.is_empty());
    assert!(sell.preview.net_credit_cents < preview.total_debit_cents);
    assert!(
        world.venue_balance(&trader, Wallet::Vault) < trader_before_buy,
        "round-trip buy+sell must not be riskless"
    );
    let after_sell = money_supply(&world);
    assert_eq!(after_sell.total_cents, before_supply.total_cents);
    assert_eq!(after_sell.conservation_residual_cents, 0);

    // Buy both sides before expiry, then resolve YES at settlement.
    world
        .execute_instrument_trade(
            &trader,
            &InstrumentTradeRequest {
                instrument_id: created.id.clone(),
                ..buy(10_000, "yes")
            },
            T0 + 2 * tick_ms,
        )
        .expect("trader yes");
    world
        .execute_instrument_trade(
            &other,
            &InstrumentTradeRequest {
                instrument_id: created.id.clone(),
                ..buy(10_000, "no")
            },
            T0 + 2 * tick_ms,
        )
        .expect("other no");
    let before_settle = money_supply(&world);
    let trader_before_settle = world.venue_balance(&trader, Wallet::Vault);
    let other_before_settle = world.venue_balance(&other, Wallet::Vault);
    let issuer_before_settle = world.venue_balance(&issuer, Wallet::Vault);
    let instrument_before = world
        .instruments
        .instruments
        .get(&created.id)
        .expect("instrument")
        .clone();
    assert!(instrument_before.collateral_cents + instrument_before.pool_cash_cents > 0);

    let early_err = world
        .settle_instrument(&created.id, T0 + tick_ms)
        .expect_err("cannot settle before expiry");
    assert!(matches!(early_err, WorldError::InstrumentRuleViolation(_)));

    let settled = world
        .settle_instrument(&created.id, expiry)
        .expect("settled");
    assert_eq!(settled.status, InstrumentStatus::Settled);
    assert_eq!(settled.resolved_outcome, Some(true));
    assert_eq!(settled.pool_cash_cents, 0);
    assert_eq!(settled.collateral_cents, 0);
    assert!(settled.total_payout_cents > 0);
    let after_settle = money_supply(&world);
    assert_eq!(after_settle.total_cents, before_settle.total_cents);
    assert_eq!(after_settle.conservation_residual_cents, 0);
    assert_eq!(after_settle.instrument_pools_cents, 0);
    assert!(world.venue_balance(&trader, Wallet::Vault) > trader_before_settle);
    assert_eq!(
        world.venue_balance(&other, Wallet::Vault),
        other_before_settle
    );
    assert!(world.venue_balance(&issuer, Wallet::Vault) > issuer_before_settle);
    let total_pool = instrument_before.collateral_cents + instrument_before.pool_cash_cents;
    let payouts = settled.total_payout_cents;
    assert!(payouts <= total_pool);
    assert_eq!(
        world.venue_balance(&issuer, Wallet::Vault) - issuer_before_settle,
        total_pool - payouts
    );
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == trader && entry.kind == LedgerKind::InstrumentSettlement
    }));

    // Idempotent second settle adds no payout or ledger movement.
    let replay = world
        .settle_instrument(&created.id, expiry + tick_ms)
        .expect("idempotent settle");
    assert_eq!(replay, settled);
    let after_replay = money_supply(&world);
    assert_eq!(after_replay.total_cents, after_settle.total_cents);
    assert_eq!(replay.total_payout_cents, settled.total_payout_cents);
}

#[test]
fn event_linked_instruments_oracle_settlement_and_void_refund_conserve() {
    let mut world = enabled_world();
    let tick_ms = world.rules.tick_ms.max(1);
    let expiry = T0 + 20 * tick_ms;
    let issuer = profile(&mut world, "EventIssuer", 5_000_000);
    let yes_buyer = profile(&mut world, "EventYes", 5_000_000);
    let no_buyer = profile(&mut world, "EventNo", 5_000_000);
    let collateral = 20_000;

    let invalid_kind = world
        .create_event_instrument(&issuer, "bad kind!", collateral, expiry, T0)
        .expect_err("invalid event kind");
    assert!(matches!(
        invalid_kind,
        WorldError::InstrumentRuleViolation(_)
    ));
    let invalid_expiry = world
        .create_event_instrument(&issuer, "rumor_confirmed", collateral, T0, T0)
        .expect_err("expired creation");
    assert!(matches!(
        invalid_expiry,
        WorldError::InstrumentRuleViolation(_)
    ));

    let before_supply = money_supply(&world);
    let event = world
        .create_event_instrument(&issuer, "rumor_confirmed", collateral, expiry, T0)
        .expect("event instrument");
    assert_eq!(event.kind, InstrumentKind::EventLinked);
    assert_eq!(event.event_kind.as_deref(), Some("rumor_confirmed"));
    assert_eq!(event.collateral_cents, collateral);
    world
        .execute_instrument_trade(
            &yes_buyer,
            &InstrumentTradeRequest {
                instrument_id: event.id.clone(),
                ..buy(4_000, "yes")
            },
            T0,
        )
        .expect("yes buy");
    world
        .execute_instrument_trade(
            &no_buyer,
            &InstrumentTradeRequest {
                instrument_id: event.id.clone(),
                ..buy(4_000, "no")
            },
            T0,
        )
        .expect("no buy");
    assert_eq!(
        world.resolve_instrument_outcome(
            world
                .instruments
                .instruments
                .get(&event.id)
                .expect("instrument")
        ),
        InstrumentResolution::No
    );
    world
        .set_instrument_oracle_outcome(&event.id, Some(true))
        .expect("oracle hook");
    assert_eq!(
        world.resolve_instrument_outcome(
            world
                .instruments
                .instruments
                .get(&event.id)
                .expect("instrument")
        ),
        InstrumentResolution::Yes
    );
    let yes_before = world.venue_balance(&yes_buyer, Wallet::Vault);
    let no_before = world.venue_balance(&no_buyer, Wallet::Vault);
    let issuer_before = world.venue_balance(&issuer, Wallet::Vault);
    let settled = world
        .settle_instrument(&event.id, expiry)
        .expect("settled event");
    assert_eq!(settled.resolved_outcome, Some(true));
    assert_eq!(settled.status, InstrumentStatus::Settled);
    assert!(world.venue_balance(&yes_buyer, Wallet::Vault) > yes_before);
    assert_eq!(world.venue_balance(&no_buyer, Wallet::Vault), no_before);
    assert!(world.venue_balance(&issuer, Wallet::Vault) > issuer_before);
    let after_event = money_supply(&world);
    assert_eq!(after_event.total_cents, before_supply.total_cents);
    assert_eq!(after_event.conservation_residual_cents, 0);
    assert_eq!(after_event.instrument_pools_cents, 0);

    // Tick hook auto-settles a second event contract via oracle.
    let auto = world
        .create_event_instrument(&issuer, "major_win", collateral, expiry, T0)
        .expect("auto event");
    world
        .execute_instrument_trade(
            &yes_buyer,
            &InstrumentTradeRequest {
                instrument_id: auto.id.clone(),
                ..buy(3_000, "yes")
            },
            T0,
        )
        .expect("auto buy");
    world
        .set_instrument_oracle_outcome(&auto.id, Some(false))
        .expect("oracle false");
    world.on_instruments_tick(expiry);
    let auto_after = world
        .instruments
        .instruments
        .get(&auto.id)
        .expect("auto instrument")
        .clone();
    assert_eq!(auto_after.status, InstrumentStatus::Settled);
    assert_eq!(auto_after.resolved_outcome, Some(false));
    assert_eq!(auto_after.total_payout_cents, 0);
    let after_auto = money_supply(&world);
    assert_eq!(after_auto.total_cents, before_supply.total_cents);

    // Void refunds cost basis and returns residual collateral to issuer.
    let v = world
        .create_event_instrument(&issuer, "rain_delay", collateral, expiry + 10 * tick_ms, T0)
        .expect("void event");
    world
        .execute_instrument_trade(
            &yes_buyer,
            &InstrumentTradeRequest {
                instrument_id: v.id.clone(),
                ..buy(2_500, "yes")
            },
            T0,
        )
        .expect("void buy");
    let yes_before_void = world.venue_balance(&yes_buyer, Wallet::Vault);
    let issuer_before_void = world.venue_balance(&issuer, Wallet::Vault);
    let before_void_supply = money_supply(&world);
    let voided = world
        .void_instrument(&v.id, "oracle unavailable", T0 + tick_ms)
        .expect("voided");
    assert_eq!(voided.status, InstrumentStatus::Void);
    assert_eq!(voided.resolved_outcome, None);
    assert_eq!(voided.collateral_cents, 0);
    assert_eq!(voided.pool_cash_cents, 0);
    assert_eq!(voided.total_payout_cents, 2_500);
    assert_eq!(
        world.venue_balance(&yes_buyer, Wallet::Vault),
        yes_before_void + 2_500
    );
    assert_eq!(
        world.venue_balance(&issuer, Wallet::Vault),
        issuer_before_void + collateral
    );
    let after_void = money_supply(&world);
    assert_eq!(after_void.total_cents, before_void_supply.total_cents);
    assert_eq!(after_void.conservation_residual_cents, 0);
    assert_eq!(after_void.instrument_pools_cents, 0);
    assert!(world.instruments.void_count >= 1);
}

#[test]
fn instruments_respect_caps_expiry_and_are_bounded_and_snapshot_roundtrip() {
    let mut world = enabled_world();
    let tick_ms = world.rules.tick_ms.max(1);
    let expiry = T0 + 10 * tick_ms;
    let issuer = profile(&mut world, "CapIssuer", 5_000_000);
    let trader = profile(&mut world, "CapTrader", 5_000_000);
    let legs = basket_legs(&world);

    // Validation: weights must sum to 10 000 and legs must be unique/tradable.
    let bad_weights = vec![
        InstrumentLeg {
            sku: legs[0].sku.clone(),
            weight_bps: 6_000,
        },
        InstrumentLeg {
            sku: legs[1].sku.clone(),
            weight_bps: 3_000,
        },
    ];
    assert!(matches!(
        world.create_index_instrument(&issuer, bad_weights, Some(0), 10_000, expiry, T0),
        Err(WorldError::InstrumentRuleViolation(_))
    ));
    let duplicate = vec![
        InstrumentLeg {
            sku: legs[0].sku.clone(),
            weight_bps: 5_000,
        },
        InstrumentLeg {
            sku: legs[0].sku.clone(),
            weight_bps: 5_000,
        },
    ];
    assert!(matches!(
        world.create_index_instrument(&issuer, duplicate, Some(0), 10_000, expiry, T0),
        Err(WorldError::InstrumentRuleViolation(_))
    ));

    let inst = world
        .create_index_instrument(&issuer, legs, Some(0), 10_000, expiry, T0)
        .expect("instrument");
    world.rules.simulation.instruments.max_position_cents = 1_000;
    let cap_err = world
        .preview_instrument_trade_at(
            &trader,
            &InstrumentTradeRequest {
                instrument_id: inst.id.clone(),
                ..buy(2_000, "yes")
            },
            T0,
        )
        .expect_err("position cap");
    assert!(matches!(cap_err, WorldError::InstrumentCapExceeded(_)));
    let expiry_err = world
        .preview_instrument_trade_at(
            &trader,
            &InstrumentTradeRequest {
                instrument_id: inst.id.clone(),
                ..buy(100, "yes")
            },
            expiry,
        )
        .expect_err("expired instrument");
    assert!(matches!(expiry_err, WorldError::MarketClosed));

    // Max instruments cap rejects new creations.
    world.rules.simulation.instruments.max_instruments = 1;
    let max_err = world
        .create_event_instrument(&issuer, "capped", 1_000, expiry, T0)
        .expect_err("instrument count cap");
    assert!(matches!(max_err, WorldError::InstrumentCapExceeded(_)));

    // Many trades keep history/event state bounded.
    world.rules.simulation.instruments.max_position_cents = 1_000_000;
    for index in 0..(MAX_INSTRUMENT_EVENTS + 20) {
        let amount = 10 + i64::try_from(index % 7).unwrap_or(0);
        world
            .execute_instrument_trade(
                &trader,
                &InstrumentTradeRequest {
                    instrument_id: inst.id.clone(),
                    ..buy(amount, if index % 2 == 0 { "yes" } else { "no" })
                },
                T0,
            )
            .expect("bounded trade");
    }
    let stored = world.instruments.instruments.get(&inst.id).expect("stored");
    assert!(stored.price_history.len() <= MAX_INSTRUMENT_PRICE_HISTORY);
    assert!(world.instruments.events.len() <= MAX_INSTRUMENT_EVENTS);

    // Snapshot roundtrip preserves instrument state exactly.
    let value = world.to_snapshot_value().expect("snapshot");
    assert!(value.get("instruments").is_some());
    let loaded = World::from_snapshot_value(value.clone()).expect("decode snapshot");
    assert_eq!(loaded.instruments, world.instruments);
    assert_eq!(loaded.to_snapshot_value().expect("reencode"), value);
    let supply_before = money_supply(&loaded);
    assert!(supply_before.instrument_pools_cents > 0);
    assert_eq!(supply_before.conservation_residual_cents, 0);
}
