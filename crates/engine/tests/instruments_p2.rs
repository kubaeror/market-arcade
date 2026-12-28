//! Task T45: config-gated index-basket and event-linked derivative instruments.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, Wallet};
use engine::WorldError;
use engine::economy::{
    ExternalFundingKind, fund_external_contribution, money_supply, open_venue_account,
};
use engine::instruments::{
    InstrumentKind, InstrumentLeg, InstrumentPosition, InstrumentResolution, InstrumentStatus,
    InstrumentTradeRequest, MAX_INSTRUMENT_EVENTS, MAX_INSTRUMENT_PRICE_HISTORY,
    instrument_basket_value_cents,
};
use engine::ledger::LedgerKind;
use engine::sim::advance_ticks;
use engine::world::World;
use serde_json::json;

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
    assert!(
        world.ledger.iter().any(|entry| entry.profile_id == trader
            && entry.kind == LedgerKind::InstrumentTrade
            && entry.amount_cents > 0),
        "instrument sell proceeds use the trade ledger kind"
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

#[test]
fn advance_ticks_wires_instrument_observe_and_expiry_settlement() {
    let mut world = enabled_world();
    let tick_ms = world.rules.tick_ms.max(1);
    let issuer = profile(&mut world, "TickIssuer", 5_000_000);
    let trader = profile(&mut world, "TickTrader", 5_000_000);
    let now_tick = world.world_time_ms.div_euclid(tick_ms);
    let event_start = (now_tick + 1).saturating_mul(tick_ms);
    let event_end = (now_tick + 10).saturating_mul(tick_ms);
    let event_expiry = (now_tick + 3).saturating_mul(tick_ms);
    let index_expiry = (now_tick + 2).saturating_mul(tick_ms);
    world
        .world_events
        .events
        .push(engine::world_events::WorldEvent {
            id: "inst_observe_event_1".to_string(),
            template_id: "inst_observe_event".to_string(),
            kind: "inst_observe_event".to_string(),
            name: "Instrument observe test event".to_string(),
            description: "Test event kind".to_string(),
            tier: "flash".to_string(),
            source: "manual".to_string(),
            start_at_ms: event_start,
            end_at_ms: event_end,
            announced_at_ms: event_start,
            params: json!({}),
            targets: Vec::new(),
            categories: Vec::new(),
            summary: String::new(),
            headline: String::new(),
            effects: engine::world_events::EventEffects::default(),
            news_id: None,
            finalized: false,
            boom_id: None,
        });
    let event_inst = world
        .create_event_instrument(&issuer, "inst_observe_event", 20_000, event_expiry, T0)
        .expect("event instrument");
    world
        .execute_instrument_trade(
            &trader,
            &InstrumentTradeRequest {
                instrument_id: event_inst.id.clone(),
                ..buy(4_000, "yes")
            },
            T0,
        )
        .expect("event buy");
    let index_inst = world
        .create_index_instrument(
            &issuer,
            basket_legs(&world),
            Some(0),
            20_000,
            index_expiry,
            T0,
        )
        .expect("index instrument");
    world
        .execute_instrument_trade(
            &trader,
            &InstrumentTradeRequest {
                instrument_id: index_inst.id.clone(),
                ..buy(2_000, "yes")
            },
            T0,
        )
        .expect("index buy");
    let before = money_supply(&world);
    assert_eq!(before.conservation_residual_cents, 0);

    world.world_time_ms = (now_tick + 4).saturating_mul(tick_ms);
    advance_ticks(&mut world, 4);

    let event_after = world
        .instruments
        .instruments
        .get(&event_inst.id)
        .expect("event stored")
        .clone();
    assert!(
        event_after.observed_yes,
        "tick hook must observe active event"
    );
    assert_eq!(event_after.status, InstrumentStatus::Settled);
    assert_eq!(event_after.resolved_outcome, Some(true));
    assert!(event_after.total_payout_cents > 0);
    let index_after = world
        .instruments
        .instruments
        .get(&index_inst.id)
        .expect("index stored")
        .clone();
    assert_eq!(index_after.status, InstrumentStatus::Settled);
    assert_eq!(index_after.resolved_outcome, Some(true));
    let after = money_supply(&world);
    assert_eq!(after.conservation_residual_cents, 0);
    assert_eq!(after.instrument_pools_cents, 0);
}

#[test]
fn hydrated_disabled_config_preserves_instrument_escrow_and_allows_settlement() {
    let mut world = enabled_world();
    let tick_ms = world.rules.tick_ms.max(1);
    let expiry = T0 + 20 * tick_ms;
    let issuer = profile(&mut world, "HydrateIssuer", 5_000_000);
    let trader = profile(&mut world, "HydrateTrader", 5_000_000);
    let inst = world
        .create_event_instrument(&issuer, "hydrate_event", 20_000, expiry, T0)
        .expect("instrument");
    world
        .execute_instrument_trade(
            &trader,
            &InstrumentTradeRequest {
                instrument_id: inst.id.clone(),
                ..buy(5_000, "yes")
            },
            T0,
        )
        .expect("buy");
    let before_supply = money_supply(&world);
    assert_eq!(before_supply.conservation_residual_cents, 0);
    assert!(before_supply.instrument_pools_cents > 0);
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let mut disabled_value = snapshot;
    disabled_value["rules"]["simulation"]["instruments"]["enabled"] = json!(false);
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut loaded = World::from_snapshot_value(disabled_value).expect("decode disabled snapshot");
    loaded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate disabled snapshot");
    assert!(!loaded.rules.simulation.instruments.enabled);
    assert_eq!(loaded.instruments, world.instruments);
    let after_hydrate = money_supply(&loaded);
    assert_eq!(after_hydrate.total_cents, before_supply.total_cents);
    assert_eq!(after_hydrate.conservation_residual_cents, 0);
    assert_eq!(
        after_hydrate.instrument_pools_cents,
        before_supply.instrument_pools_cents
    );
    assert!(matches!(
        loaded.create_event_instrument(&issuer, "blocked", 1_000, expiry, T0),
        Err(WorldError::InstrumentDisabled)
    ));
    let settled = loaded
        .settle_instrument(&inst.id, expiry)
        .expect("existing instrument may settle under disabled rules");
    assert_eq!(settled.status, InstrumentStatus::Settled);
    let after_settle = money_supply(&loaded);
    assert_eq!(after_settle.total_cents, before_supply.total_cents);
    assert_eq!(after_settle.conservation_residual_cents, 0);
    assert_eq!(after_settle.instrument_pools_cents, 0);
    let reserialized = loaded.to_snapshot_value().expect("reencode");
    assert!(reserialized.get("instruments").is_some());
}

#[test]
fn venue_actors_can_issue_and_trade_instruments_conserving_supply() {
    let mut world = enabled_world();
    let tick_ms = world.rules.tick_ms.max(1);
    let expiry = T0 + 20 * tick_ms;
    open_venue_account(&mut world, "venue_inst_issuer").expect("issuer venue account");
    open_venue_account(&mut world, "venue_inst_trader").expect("trader venue account");
    fund(&mut world, "venue_inst_issuer", 1_000_000);
    fund(&mut world, "venue_inst_trader", 1_000_000);
    let before_supply = money_supply(&world);
    assert_eq!(before_supply.conservation_residual_cents, 0);
    let inst = world
        .create_event_instrument("venue_inst_issuer", "venue_event", 20_000, expiry, T0)
        .expect("venue-issued instrument");
    world
        .execute_instrument_trade(
            "venue_inst_trader",
            &InstrumentTradeRequest {
                instrument_id: inst.id.clone(),
                ..buy(5_000, "yes")
            },
            T0,
        )
        .expect("venue-trader buy");
    world
        .set_instrument_oracle_outcome(&inst.id, Some(true))
        .expect("oracle");
    let issuer_before = world.venue_balance("venue_inst_issuer", Wallet::Vault);
    let trader_before = world.venue_balance("venue_inst_trader", Wallet::Vault);
    let settled = world.settle_instrument(&inst.id, expiry).expect("settled");
    assert_eq!(settled.status, InstrumentStatus::Settled);
    assert!(world.venue_balance("venue_inst_issuer", Wallet::Vault) > issuer_before);
    assert!(world.venue_balance("venue_inst_trader", Wallet::Vault) > trader_before);
    let after_supply = money_supply(&world);
    assert_eq!(after_supply.total_cents, before_supply.total_cents);
    assert_eq!(after_supply.conservation_residual_cents, 0);
    assert_eq!(after_supply.instrument_pools_cents, 0);
}

#[test]
fn hydration_removes_empty_positions_and_rejects_oversized_positions() {
    let mut world = enabled_world();
    let tick_ms = world.rules.tick_ms.max(1);
    let expiry = T0 + 20 * tick_ms;
    let issuer = profile(&mut world, "PosIssuer", 5_000_000);
    let inst = world
        .create_event_instrument(&issuer, "pos_event", 20_000, expiry, T0)
        .expect("instrument");
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    {
        let stored = world
            .instruments
            .instruments
            .get_mut(&inst.id)
            .expect("stored");
        stored
            .positions
            .insert("empty_holder".to_string(), InstrumentPosition::default());
    }
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let loaded = World::from_snapshot_value(snapshot.clone()).expect("decode");
    let mut loaded = loaded;
    loaded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate removes empty position");
    assert!(
        !loaded
            .instruments
            .instruments
            .get(&inst.id)
            .expect("instrument")
            .positions
            .contains_key("empty_holder")
    );

    // >128 non-empty positions fail closed instead of silently deleting
    // escrow liabilities during hydration.
    let mut oversized = snapshot;
    if let Some(positions) =
        oversized["instruments"]["instruments"][&inst.id]["positions"].as_object_mut()
    {
        for index in 0..=engine::instruments::MAX_INSTRUMENT_POSITIONS {
            positions.insert(
                format!("holder_{index:04}"),
                json!({
                    "yes_micro": 10_000,
                    "no_micro": 0,
                    "yes_cost_cents": 1,
                    "no_cost_cents": 0,
                    "realized_pnl_cents": 0
                }),
            );
        }
    }
    let loaded = World::from_snapshot_value(oversized).expect("decode oversized");
    let mut loaded = loaded;
    let err = loaded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect_err("oversized non-empty positions must reject hydration");
    assert!(err.to_string().contains("positions exceeding cap"));
}

#[test]
fn shortfall_settlement_distributes_dust_and_never_loses_uncredited_payouts() {
    let mut world = enabled_world();
    let tick_ms = world.rules.tick_ms.max(1);
    let expiry = T0 + 20 * tick_ms;
    let issuer = profile(&mut world, "ShortIssuer", 5_000_000);
    let trader = profile(&mut world, "ShortTrader", 5_000_000);
    let second = profile(&mut world, "ShortSecond", 5_000_000);
    let inst = world
        .create_event_instrument(&issuer, "short_event", 20_000, expiry, T0)
        .expect("instrument");
    for actor in [&trader, &second] {
        world
            .execute_instrument_trade(
                actor,
                &InstrumentTradeRequest {
                    instrument_id: inst.id.clone(),
                    ..buy(3_000, "yes")
                },
                T0,
            )
            .expect("buy");
    }
    {
        let stored = world
            .instruments
            .instruments
            .get_mut(&inst.id)
            .expect("stored");
        // Simulate a corrupted/defaulted issuer escrow and a missing holder
        // account so shortfall scaling, dust distribution and fallback credit
        // are all exercised deterministically.
        stored.pool_cash_cents = 100;
        stored.collateral_cents = 0;
        stored.positions.insert(
            "ghost_holder".to_string(),
            InstrumentPosition {
                yes_micro: 5_000_000,
                no_micro: 0,
                yes_cost_cents: 100,
                no_cost_cents: 0,
                realized_pnl_cents: 0,
            },
        );
    }
    world
        .set_instrument_oracle_outcome(&inst.id, Some(true))
        .expect("oracle");
    let before_supply = money_supply(&world);
    // The synthetic escrow corruption changed escrow without a tracked cash
    // movement, so conservation residual is constant (not necessarily zero);
    // settlement itself must not change total money supply or the residual.
    assert_eq!(before_supply.instrument_pools_cents, 100);
    let before = (
        world.venue_balance(&issuer, Wallet::Vault),
        world.venue_balance(&trader, Wallet::Vault),
        world.venue_balance(&second, Wallet::Vault),
    );
    let settled = world.settle_instrument(&inst.id, expiry).expect("settled");
    assert_eq!(settled.status, InstrumentStatus::Settled);
    assert_eq!(settled.total_payout_cents, 100);
    assert!(!settled.positions.contains_key("ghost_holder"));
    assert!(world.instruments.total_unpaid_cents > 0);
    assert_eq!(world.instruments.total_issuer_refunds_cents, 0);
    assert!(world.venue_balance(&issuer, Wallet::Vault) > before.0);
    assert!(world.venue_balance(&trader, Wallet::Vault) > before.1);
    assert!(world.venue_balance(&second, Wallet::Vault) > before.2);
    let after_supply = money_supply(&world);
    assert_eq!(after_supply.total_cents, before_supply.total_cents);
    assert_eq!(
        after_supply.conservation_residual_cents,
        before_supply.conservation_residual_cents
    );
    assert_eq!(after_supply.instrument_pools_cents, 0);
}
