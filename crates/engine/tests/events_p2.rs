//! Task T57 config-gated narrative/regulatory/esports tournament markets,
//! linked prediction/T45 settlement, bounded effects and legacy-hall extension.

#![allow(clippy::too_many_lines, clippy::default_trait_access)]

mod common;

use std::collections::BTreeMap;

use domain::enums::{Difficulty, Wallet};
use engine::WorldError;
use engine::economy::{ExternalFundingKind, fund_external_contribution, money_supply};
use engine::instruments::{InstrumentStatus, InstrumentTradeRequest};
use engine::market_events::{MAX_MARKET_EVENTS_HISTORY, MAX_MARKET_EVENTS_LIVE};
use engine::predictions::{
    OutcomeSide, PredictionMarket, PredictionMarketStatus, PredictionPricePoint,
    PredictionResolveParams, PredictionTradeRequest,
};
use engine::world::World;
use engine::world_events::state::{LeagueSeasonRecord, SeasonChampion};

const T0: i64 = 1_700_006_400_000;
const TICK: i64 = 1_000;

fn disabled_world(seed: u64) -> World {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let config = content.config.clone();
    engine::world::initialize_new_world(&catalog, &content, &config, seed, T0).expect("world")
}

fn market_world(
    seed: u64,
    configure: impl FnOnce(&mut domain::content::config::GameConfig),
) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.clock.tick_ms = u64::try_from(TICK).unwrap_or(1_000);
    content.config.simulation.market_events.enabled = true;
    configure(&mut content.config);
    let config = content.config.clone();
    engine::world::initialize_new_world(&catalog, &content, &config, seed, T0).expect("world")
}

fn profile(world: &mut World, name: &str, cents: i64) -> String {
    let id = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    fund_external_contribution(
        world,
        &id,
        Wallet::Vault,
        cents,
        ExternalFundingKind::ExternalTopUp,
        None,
        "events p2 test funding",
        T0,
    )
    .expect("funded");
    id
}

fn assert_conserved(world: &mut World, label: &str) {
    let supply = money_supply(world);
    assert_eq!(
        supply.conservation_residual_cents, 0,
        "{label}: cash conservation residual"
    );
    assert_eq!(
        supply.total_cents, supply.external_net_inflow_cents,
        "{label}: total cash equals tracked external inflow"
    );
    world
        .validate_supply_ledger()
        .unwrap_or_else(|err| panic!("{label}: supply ledger invalid: {err:?}"));
}

fn insert_fixture_prediction(
    world: &mut World,
    family: &str,
    created_at: i64,
    resolve_at: i64,
) -> String {
    let id = "pred_mevent_fixture".to_string();
    let reserve = 1_000_000_000i64;
    let requested_bankroll = 5_000_000i64;
    let treasury = &world.vault.house.treasury;
    let liquid = treasury
        .reserve_cents
        .saturating_sub(treasury.min_operating_cents)
        .max(0);
    let bankroll = requested_bankroll.min(liquid);
    world.vault.house.treasury.reserve_cents = world
        .vault
        .house
        .treasury
        .reserve_cents
        .saturating_sub(bankroll);
    let market = PredictionMarket {
        id: id.clone(),
        serial: 900_001,
        template_id: format!("pred_{family}_outcome"),
        resolve_kind: "market_event_outcome".to_string(),
        question: format!("Will the {family} event resolve YES?"),
        description: "fixture event market prediction".to_string(),
        rules: "Resolves from persisted deterministic event-market outcomes.".to_string(),
        category: family.to_string(),
        created_at_ms: created_at,
        close_at_ms: created_at + 1,
        resolve_at_ms: resolve_at,
        status: PredictionMarketStatus::Open,
        fee_bps: 100,
        yes_reserve_micro: reserve,
        no_reserve_micro: reserve,
        pool_cash_cents: 0,
        house_bankroll_cents: bankroll,
        price_yes_cents: 50,
        last_price_cents: 50,
        total_volume_cents: 0,
        total_fees_cents: 0,
        trade_count: 0,
        params: PredictionResolveParams {
            event_kind: Some(family.to_string()),
            window_end_ms: Some(resolve_at),
            ..Default::default()
        },
        observed_yes: false,
        saw_full: false,
        resolved_outcome: None,
        resolved_at_ms: None,
        resolution_detail: String::new(),
        total_payout_cents: 0,
        price_history: vec![PredictionPricePoint {
            at_ms: created_at,
            price_yes_cents: 50,
            price_no_cents: 50,
            yes_reserve_micro: reserve,
            no_reserve_micro: reserve,
        }],
        positions: Default::default(),
    };
    world.predictions.markets.insert(id.clone(), market);
    world.predictions.next_market_serial = world.predictions.next_market_serial.max(900_002);
    id
}

fn buy_prediction(world: &mut World, actor: &str, market_id: &str, side: OutcomeSide, amount: i64) {
    world
        .execute_prediction_trade(
            actor,
            &PredictionTradeRequest {
                market_id: market_id.to_string(),
                side: side.as_str().to_string(),
                action: "buy".to_string(),
                amount_cents: Some(amount),
                ..Default::default()
            },
            T0,
        )
        .expect("prediction buy");
}

fn fixture_config(cfg: &mut domain::content::config::GameConfig) {
    cfg.simulation.market_events.max_active_events = 1;
    cfg.simulation.market_events.max_history_events = 4;
    cfg.simulation.market_events.max_duration_ticks = 20;
    cfg.simulation.market_events.min_duration_ticks = 1;
    cfg.simulation.market_events.schedule_interval_ticks = 100_000;
    cfg.simulation.market_events.max_demand_shock_bps = 400;
    cfg.simulation.market_events.max_supply_shock_bps = 200;
    cfg.simulation.market_events.max_attention_bps = 600;
    cfg.simulation.instruments.enabled = true;
    cfg.simulation.instruments.max_instruments = 8;
    cfg.simulation.instruments.max_position_cents = 100_000;
}

#[test]
fn disabled_market_events_leave_content_state_templates_and_snapshot_clean() {
    let mut world = disabled_world(760);
    assert!(!world.rules.simulation.market_events.enabled);
    assert!(!world.market_events_enabled());
    let before = world.to_snapshot_value().expect("snapshot");
    assert!(before.get("market_events").is_none());
    let view = world.market_events_view();
    assert!(!view.enabled);
    assert!(view.scheduled.is_empty());
    assert!(view.history.is_empty());
    assert_eq!(view.total_scheduled, 0);
    let err = world
        .schedule_market_event("tpl_esports_major_final", T0 + TICK, 2, T0)
        .expect_err("disabled scheduling");
    assert!(matches!(err, WorldError::MarketEventsDisabled));
    // T57 prediction templates are filtered out while disabled.
    assert!(
        world
            .predictions
            .templates
            .iter()
            .all(|template| template.resolve_kind != "market_event_outcome")
    );
    assert!(!world.predictions.templates.is_empty());
    // Content templates exist in the committed content pack (content is not
    // mutated by the runtime flag).
    assert!(!world.world_events.content.tournament_events.is_empty());
    assert!(!world.world_events.content.regulatory_events.is_empty());
    assert!(!world.world_events.content.narrative_events.is_empty());
    for step in 0..20 {
        world.on_market_events_tick(T0 + step * TICK);
    }
    let after = world.to_snapshot_value().expect("snapshot after");
    assert_eq!(before, after, "disabled hook must not mutate snapshot");
    assert_conserved(&mut world, "disabled market events");
}

#[test]
fn reenabling_market_events_restores_filtered_prediction_templates() {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut world = disabled_world(762);
    assert!(
        world
            .predictions
            .templates
            .iter()
            .all(|template| template.resolve_kind != "market_event_outcome")
    );
    world.rules.simulation.market_events.enabled = true;
    world.hydrate_predictions_content(&content);
    assert!(
        world
            .predictions
            .templates
            .iter()
            .any(|template| template.resolve_kind == "market_event_outcome")
    );
    // Disabled hydration filters again; re-enabling restores the content
    // templates from the loaded bundle instead of keeping a stale filtered list.
    world.rules.simulation.market_events.enabled = false;
    world.hydrate_predictions_content(&content);
    assert!(
        world
            .predictions
            .templates
            .iter()
            .all(|template| template.resolve_kind != "market_event_outcome")
    );
    world.rules.simulation.market_events.enabled = true;
    world.hydrate_predictions_content(&content);
    assert!(
        world
            .predictions
            .templates
            .iter()
            .any(|template| template.resolve_kind == "market_event_outcome")
    );
    let _ = (catalog, content);
}

#[test]
fn scheduled_fixture_event_applies_bounded_effects_and_resolves_linked_contracts() {
    let mut world = market_world(761, fixture_config);
    assert!(
        world
            .predictions
            .templates
            .iter()
            .any(|template| template.resolve_kind == "market_event_outcome")
    );
    let starts_at = T0 + 2 * TICK;
    let resolve_at = starts_at + 4 * TICK;
    let event = world
        .schedule_market_event("tpl_esports_major_final", starts_at, 4, T0)
        .expect("scheduled");
    assert_eq!(event.status, "scheduled");
    assert!(event.outcome_yes.is_none());
    assert!(event.demand_shock_bps <= 400 && event.demand_shock_bps >= -400);
    assert!(event.supply_shock_bps.abs() <= 200);
    assert!(event.attention_bps <= 600);
    assert!(!event.targets.is_empty());

    let issuer = profile(&mut world, "EventIssuer", 5_000_000);
    let yes_holder = profile(&mut world, "EventYes", 5_000_000);
    let no_holder = profile(&mut world, "EventNo", 5_000_000);
    let prediction_id = insert_fixture_prediction(&mut world, "tournament", T0, resolve_at);
    buy_prediction(
        &mut world,
        &yes_holder,
        &prediction_id,
        OutcomeSide::Yes,
        2_000,
    );
    buy_prediction(
        &mut world,
        &no_holder,
        &prediction_id,
        OutcomeSide::No,
        2_000,
    );
    let instrument = world
        .create_event_instrument(
            &issuer,
            "esports_major_final_resolved",
            20_000,
            resolve_at,
            T0,
        )
        .expect("event instrument");
    world
        .execute_instrument_trade(
            &yes_holder,
            &InstrumentTradeRequest {
                instrument_id: instrument.id.clone(),
                side: "yes".to_string(),
                action: "buy".to_string(),
                amount_cents: Some(3_000),
                ..Default::default()
            },
            T0,
        )
        .expect("instrument yes");
    world
        .execute_instrument_trade(
            &no_holder,
            &InstrumentTradeRequest {
                instrument_id: instrument.id.clone(),
                side: "no".to_string(),
                action: "buy".to_string(),
                amount_cents: Some(3_000),
                ..Default::default()
            },
            T0,
        )
        .expect("instrument no");

    let supply_before = money_supply(&world);
    let target_refs_before: Vec<(String, Option<i64>)> = event
        .targets
        .iter()
        .map(|sku| {
            (
                sku.clone(),
                world
                    .market
                    .skus
                    .get(sku)
                    .map(|state| state.reference_price_cents),
            )
        })
        .collect();

    // Activation tick: effects apply once, outcome is not leaked.
    world.world_time_ms = starts_at;
    world.on_market_events_tick(starts_at);
    let active = world.market_events_view();
    assert_eq!(active.scheduled.len(), 1);
    let row = &active.scheduled[0];
    assert_eq!(row.status, "active");
    assert!(row.effects_applied);
    assert!(row.outcome_yes.is_none());
    assert!(row.demand_shock_bps.abs() <= 400);
    assert!(row.supply_shock_bps.abs() <= 200);
    assert!(row.attention_bps <= 600);
    assert!(
        world
            .world_events
            .events
            .iter()
            .all(|ev| ev.kind != "esports_major_final_resolved"),
        "outcome event must not exist before scheduled resolution"
    );
    // Effects are idempotent on repeated ticks before resolution.
    world.on_market_events_tick(starts_at + TICK);
    assert_eq!(world.market_events_view().history.len(), 0);
    assert_eq!(
        world.market_events_view().effects_applied_count,
        active.effects_applied_count
    );
    let changed = target_refs_before.iter().any(|(sku, before)| {
        world
            .market
            .skus
            .get(sku)
            .map(|state| state.reference_price_cents)
            != *before
    });
    assert!(
        changed,
        "bounded supply/reference shock should move targets"
    );
    assert_conserved(&mut world, "event activation");

    // Resolution tick: outcome becomes public, linked contracts settle.
    world.world_time_ms = resolve_at;
    world.on_market_events_tick(resolve_at);
    let resolved_view = world.market_events_view();
    assert_eq!(resolved_view.history.len(), 1);
    let resolved = &resolved_view.history[0];
    assert_eq!(resolved.status, "resolved");
    assert_eq!(resolved.resolved_at_ms, Some(resolve_at));
    let outcome_yes = resolved.outcome_yes.expect("outcome");
    assert_eq!(resolved_view.total_resolved, 1);
    assert_eq!(resolved_view.total_yes + resolved_view.total_no, 1);
    world.on_market_events_tick(resolve_at + TICK);
    let replay_view = world.market_events_view();
    assert_eq!(replay_view.history.len(), 1, "resolution is idempotent");

    world.on_instruments_tick(resolve_at);
    let settled_instrument = world
        .instruments
        .instruments
        .get(&instrument.id)
        .expect("instrument")
        .clone();
    assert_eq!(settled_instrument.status, InstrumentStatus::Settled);
    assert_eq!(settled_instrument.resolved_outcome, Some(outcome_yes));
    world.settle_prediction_market(&prediction_id, resolve_at);
    let market = world
        .predictions
        .markets
        .get(&prediction_id)
        .expect("prediction market")
        .clone();
    assert_eq!(market.status, PredictionMarketStatus::Resolved);
    assert_eq!(market.resolved_outcome, Some(outcome_yes));
    assert_eq!(market.pool_cash_cents, 0);
    assert_conserved(&mut world, "fixture resolution");
    let after = money_supply(&world);
    assert_eq!(after.total_cents, supply_before.total_cents);
    assert_eq!(after.instrument_pools_cents, 0);

    // Same seed schedule/tick sequence gives identical resolution outcome.
    let mut twin = market_world(761, fixture_config);
    twin.schedule_market_event("tpl_esports_major_final", starts_at, 4, T0)
        .expect("twin scheduled");
    twin.world_time_ms = starts_at;
    twin.on_market_events_tick(starts_at);
    twin.world_time_ms = resolve_at;
    twin.on_market_events_tick(resolve_at);
    let twin_view = twin.market_events_view();
    assert_eq!(twin_view.history.len(), 1);
    assert_eq!(twin_view.history[0].outcome_yes, Some(outcome_yes));
    assert_eq!(twin_view.history[0].id, resolved.id);
}

#[test]
fn bounded_auto_scheduling_effects_history_and_snapshot_roundtrip() {
    let configure = |cfg: &mut domain::content::config::GameConfig| {
        cfg.simulation.market_events.max_active_events = 2;
        cfg.simulation.market_events.max_history_events = 3;
        cfg.simulation.market_events.schedule_interval_ticks = 1;
        cfg.simulation.market_events.lead_ticks = 0;
        cfg.simulation.market_events.min_duration_ticks = 1;
        cfg.simulation.market_events.max_duration_ticks = 2;
        cfg.simulation.market_events.max_target_skus = 2;
        cfg.simulation.market_events.max_demand_shock_bps = 300;
        cfg.simulation.market_events.max_supply_shock_bps = 100;
        cfg.simulation.market_events.max_attention_bps = 500;
    };
    let mut world = market_world(762, configure);
    let money_before = money_supply(&world).total_cents;
    let ledger_before = world.ledger.clone();
    let accounts_before = world.venue_accounts.accounts.clone();
    let mut twin = market_world(762, configure);
    for step in 1..=40_i64 {
        let now = T0 + step * TICK;
        world.world_time_ms = now;
        world.on_market_events_tick(now);
        twin.world_time_ms = now;
        twin.on_market_events_tick(now);
        let view = world.market_events_view();
        assert!(view.scheduled.len() <= 2);
        assert!(view.scheduled.len() <= MAX_MARKET_EVENTS_LIVE);
        assert!(view.history.len() <= 3);
        assert!(view.history.len() <= MAX_MARKET_EVENTS_HISTORY);
        for event in view.scheduled.iter().chain(view.history.iter()) {
            assert!(event.demand_shock_bps.abs() <= 300);
            assert!(event.supply_shock_bps.abs() <= 100);
            assert!(event.attention_bps <= 500);
            assert!(event.targets.len() <= 2);
            if event.status != "resolved" {
                assert!(event.outcome_yes.is_none());
                assert!(event.resolved_at_ms.is_none());
            }
        }
        assert_eq!(view, twin.market_events_view(), "deterministic tick {step}");
    }
    let final_view = world.market_events_view();
    assert!(final_view.enabled);
    assert!(final_view.total_scheduled > 0);
    assert!(final_view.total_resolved > u64::try_from(final_view.history.len()).unwrap_or(0));
    assert_eq!(
        final_view.total_yes + final_view.total_no,
        final_view.total_resolved
    );
    assert!(final_view.effects_applied_count > 0);
    assert_eq!(money_supply(&world).total_cents, money_before);
    assert_eq!(world.ledger, ledger_before);
    assert_eq!(world.venue_accounts.accounts, accounts_before);
    assert_conserved(&mut world, "bounded auto events");

    let value = world.to_snapshot_value().expect("snapshot");
    assert!(value.get("market_events").is_some());
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut decoded = World::from_snapshot_value(value).expect("decode");
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    assert_eq!(decoded.market_events_view(), final_view);
    assert_conserved(&mut decoded, "event market snapshot decode");
}

#[test]
fn disabling_market_events_clears_state_snapshot_and_preserves_accounts() {
    let mut world = market_world(763, fixture_config);
    world
        .schedule_market_event("tpl_scandal_whale_audit", T0 + TICK, 4, T0)
        .expect("scheduled");
    world.world_time_ms = T0 + TICK;
    world.on_market_events_tick(T0 + TICK);
    assert_eq!(world.market_events_view().scheduled.len(), 1);
    let ledger_before = world.ledger.clone();
    let accounts_before = world.venue_accounts.accounts.clone();
    let revision_before = world.revision;
    world.rules.simulation.market_events.enabled = false;
    // Snapshot omits T57 state immediately when flag is off.
    let disabled_snapshot = world.to_snapshot_value().expect("disabled snapshot");
    assert!(disabled_snapshot.get("market_events").is_none());
    world.world_time_ms = T0 + 2 * TICK;
    world.on_market_events_tick(T0 + 2 * TICK);
    assert!(world.market_events.is_empty());
    assert_eq!(world.revision, revision_before.saturating_add(1));
    let view = world.market_events_view();
    assert!(!view.enabled);
    assert!(view.scheduled.is_empty());
    assert!(view.history.is_empty());
    assert_eq!(world.ledger, ledger_before);
    assert_eq!(world.venue_accounts.accounts, accounts_before);
    // Disabled tick on already-clean state is mutation-free.
    let clean_revision = world.revision;
    world.on_market_events_tick(T0 + 3 * TICK);
    assert_eq!(world.revision, clean_revision);
    // Content is still present and unmodified.
    assert!(!world.world_events.content.tournament_events.is_empty());
    assert_conserved(&mut world, "disabled after populated");
}

#[test]
fn legacy_hall_extends_with_season_champions_and_narrative_event_history() {
    let mut world = market_world(764, |cfg| {
        fixture_config(cfg);
        cfg.simulation.narratives_enabled = true;
    });
    let starts_at = T0 + TICK;
    let resolve_at = starts_at + 2 * TICK;
    world
        .schedule_market_event("tpl_regulatory_trade_review", starts_at, 2, T0)
        .expect("scheduled");
    world.world_time_ms = starts_at;
    world.on_market_events_tick(starts_at);
    world.world_time_ms = resolve_at;
    world.on_market_events_tick(resolve_at);
    let resolved = world
        .market_events_view()
        .history
        .first()
        .cloned()
        .expect("resolved event");
    let mut champions = BTreeMap::new();
    champions.insert(
        "bronze".to_string(),
        SeasonChampion {
            division_id: "bronze".to_string(),
            profile_id: None,
            bot_id: Some("firm_aurora".to_string()),
            name: "Aurora Capital".to_string(),
            points_cents: 123_456,
        },
    );
    world.leagues.league.seasons.push(LeagueSeasonRecord {
        season_index: 7,
        start_week: 56,
        end_week: 64,
        completed: true,
        completed_at_ms: Some(T0),
        champions,
        standings: BTreeMap::new(),
        rewards_granted: true,
        weeks_counted: vec![56, 57],
        title: "Season 8 Rotation".to_string(),
        rotation: "Winter Circuit".to_string(),
        theme: "Storm".to_string(),
        campaign: "Operation Storm".to_string(),
    });
    let now = resolve_at + TICK;
    world.refresh_narratives(now);
    let hall = world.legacy_hall_view(now);
    assert!(hall.enabled);
    let champion = hall
        .season_champions
        .iter()
        .find(|row| row.season_index == 7)
        .expect("season champion");
    assert_eq!(champion.name, "Aurora Capital");
    assert_eq!(champion.season_title, "Season 8 Rotation");
    assert_eq!(champion.points_cents, 123_456);
    assert_eq!(champion.participant_id, "firm_aurora");
    assert!(!hall.narrative_event_history.is_empty());
    assert_eq!(hall.narrative_event_history[0].id, resolved.id);
    assert_eq!(hall.narrative_event_history[0].family, "regulatory");
    assert!(hall.narrative_event_history.len() <= 16);
    assert!(hall.season_champions.len() <= 24);
    // T33 arcs and existing legacy hall behavior remain intact (no duplicate hall).
    assert!(!hall.seasonal_arcs.is_empty());
    assert!(hall.seasonal_arcs.len() <= 32);
    assert_conserved(&mut world, "legacy hall extension");
    // With market events disabled, the hall extension history is empty while
    // T33 data stays intact.
    world.rules.simulation.market_events.enabled = false;
    let disabled_hall = world.legacy_hall_view(now);
    assert!(disabled_hall.enabled);
    assert!(disabled_hall.narrative_event_history.is_empty());
    assert_eq!(
        disabled_hall.season_champions.len(),
        hall.season_champions.len()
    );
    assert_eq!(disabled_hall.seasonal_arcs.len(), hall.seasonal_arcs.len());
}

#[test]
fn enabled_idle_market_events_tick_omits_sparse_snapshot_state() {
    let mut world = market_world(767, |cfg| {
        fixture_config(cfg);
        cfg.simulation.market_events.tournament_enabled = false;
        cfg.simulation.market_events.regulatory_enabled = false;
        cfg.simulation.market_events.narrative_enabled = false;
    });
    world.world_time_ms = T0 + TICK;
    let before = world.to_snapshot_value().expect("snapshot");
    assert!(before.get("market_events").is_none());
    world.on_market_events_tick(T0 + TICK);
    assert!(world.market_events.initialized);
    assert!(world.market_events.is_empty());
    let after = world.to_snapshot_value().expect("snapshot after");
    assert!(after.get("market_events").is_none());
    assert_eq!(
        before, after,
        "idle enabled event-market tick stays snapshot-clean"
    );
}

#[test]
fn weighted_auto_scheduling_is_deterministic_and_weight_aware() {
    let configure = |cfg: &mut domain::content::config::GameConfig| {
        fixture_config(cfg);
        cfg.simulation.market_events.max_active_events = 2;
        cfg.simulation.market_events.max_history_events = 128;
        cfg.simulation.market_events.schedule_interval_ticks = 1;
        cfg.simulation.market_events.lead_ticks = 0;
        cfg.simulation.market_events.min_duration_ticks = 1;
        cfg.simulation.market_events.max_duration_ticks = 1;
    };
    let mut world = market_world(768, configure);
    let mut twin = market_world(768, configure);
    for step in 1..=64_i64 {
        let now = T0 + step * TICK;
        world.world_time_ms = now;
        world.on_market_events_tick(now);
        twin.world_time_ms = now;
        twin.on_market_events_tick(now);
        assert_eq!(
            world.market_events_view(),
            twin.market_events_view(),
            "deterministic weighted scheduling tick {step}"
        );
    }
    let mut by_serial: BTreeMap<u64, String> = BTreeMap::new();
    for event in world
        .market_events
        .history
        .iter()
        .chain(world.market_events.scheduled.iter())
    {
        by_serial.insert(event.serial, event.template_id.clone());
    }
    assert_eq!(by_serial.len(), 64);
    let count = |template_id: &str| {
        by_serial
            .values()
            .filter(|id| id.as_str() == template_id)
            .count()
    };
    let major_count = count("tpl_esports_major_final");
    let age_gate_count = count("tpl_regulatory_age_gate");
    assert!(
        major_count > age_gate_count,
        "weight_bps=1000 template should be scheduled more than weight_bps=500: {by_serial:?}"
    );
    let rotation = [
        "tpl_narrative_vault_anniversary",
        "tpl_scandal_whale_audit",
        "tpl_regulatory_age_gate",
        "tpl_regulatory_trade_review",
        "tpl_esports_major_final",
        "tpl_esports_underdog_run",
    ];
    assert!(
        by_serial.iter().any(|(serial, chosen)| {
            let index = usize::try_from(*serial).unwrap_or(0) % rotation.len();
            *chosen != rotation[index]
        }),
        "weighted selection must not be a plain serial modulo rotation"
    );
}

#[test]
fn late_settlement_after_history_eviction_uses_durable_resolution_index() {
    let mut world = market_world(766, |cfg| {
        fixture_config(cfg);
        cfg.simulation.market_events.max_history_events = 1;
    });
    // Keep explicit scheduling deterministic; no background auto schedule.
    world.market_events.last_schedule_tick = Some(u64::MAX / 2);
    // Force the tournament event to resolve NO, which has no linked
    // WorldEvent fallback; only the durable resolution record proves outcome.
    if let Some(template) = world
        .world_events
        .content
        .tournament_events
        .iter_mut()
        .find(|template| template.id == "tpl_esports_major_final")
    {
        template.outcome_yes_weight_bps = 1;
    }
    let starts_at = T0 + 2 * TICK;
    let duration_ticks = 2u64;
    let duration_ms = i64::try_from(duration_ticks).unwrap_or(0) * TICK;
    let resolve1_time = starts_at + duration_ms;
    let event1 = world
        .schedule_market_event("tpl_esports_major_final", starts_at, duration_ticks, T0)
        .expect("event 1");
    let issuer = profile(&mut world, "LateSettleIssuer", 5_000_000);
    let instrument = world
        .create_event_instrument(
            &issuer,
            "esports_major_final_resolved",
            20_000,
            resolve1_time,
            T0,
        )
        .expect("event instrument");
    let prediction_id = insert_fixture_prediction(&mut world, "tournament", T0, resolve1_time);

    world.world_time_ms = resolve1_time;
    world.on_market_events_tick(resolve1_time);
    let resolved1 = world
        .market_events_view()
        .history
        .iter()
        .find(|event| event.id == event1.id)
        .cloned()
        .expect("event 1 resolved");
    assert_eq!(resolved1.outcome_yes, Some(false));

    let starts2 = resolve1_time + TICK;
    let event2 = world
        .schedule_market_event(
            "tpl_scandal_whale_audit",
            starts2,
            duration_ticks,
            resolve1_time,
        )
        .expect("event 2");
    let resolve2_time = starts2 + duration_ms;
    world.world_time_ms = resolve2_time;
    world.on_market_events_tick(resolve2_time);
    let view = world.market_events_view();
    assert_eq!(view.history.len(), 1, "bounded history evicts event 1");
    assert_eq!(view.history[0].id, event2.id);
    assert!(view.history.iter().all(|event| event.id != event1.id));
    assert!(
        world.market_events.resolutions.contains_key(&event1.id),
        "durable resolution index retains evicted event"
    );
    assert_eq!(
        world.market_event_outcome_for_kind("esports_major_final_resolved", T0, resolve1_time),
        Some(false)
    );
    assert_eq!(
        world.market_event_family_outcome("tournament", T0, resolve1_time),
        Some(false)
    );
    let settled = world
        .settle_instrument(&instrument.id, resolve2_time)
        .expect("late instrument settlement");
    assert_eq!(settled.status, InstrumentStatus::Settled);
    assert_eq!(settled.resolved_outcome, Some(false));
    world.world_time_ms = resolve2_time;
    world.settle_prediction_market(&prediction_id, resolve2_time);
    let market = world
        .predictions
        .markets
        .get(&prediction_id)
        .expect("prediction market")
        .clone();
    assert_eq!(market.status, PredictionMarketStatus::Resolved);
    assert_eq!(market.resolved_outcome, Some(false));

    let value = world.to_snapshot_value().expect("snapshot");
    let decoded = World::from_snapshot_value(value).expect("snapshot decode");
    assert_eq!(decoded.market_events.history.len(), 1);
    assert_eq!(
        decoded.market_event_family_outcome("tournament", T0, resolve1_time),
        Some(false),
        "durable resolutions survive snapshot roundtrip after history eviction"
    );
    assert_conserved(&mut world, "late settlement after eviction");
}
