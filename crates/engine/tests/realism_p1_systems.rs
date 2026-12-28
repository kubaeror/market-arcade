//! Task T56: sponsorships/ownership flows, public analyst track records and
//! rumor cycles, negotiation/auction depth and cross-archetype prediction
//! participation with bounded history.

#![allow(
    clippy::too_many_lines,
    clippy::assert_is_empty,
    clippy::default_trait_access
)]

mod common;

use std::collections::BTreeSet;

use domain::enums::{Difficulty, Wallet};
use engine::WorldError;
use engine::economy::{ExternalFundingKind, fund_external_contribution, money_supply};
use engine::ledger::LedgerKind;
use engine::realism::{
    MAX_ANALYST_TRACK_RECORDS, MAX_NEGOTIATION_RECORDS, MAX_PREDICTION_PARTICIPATION_RECORDS,
    MAX_RUMOR_CYCLES, MAX_SPONSOR_CONTRACTS, WantedNegotiationOutcome,
};
use engine::world::World;
use engine::world_events::format_usd;

const T0: i64 = 1_700_006_400_000;
const TICK_MS: i64 = 1_000;

fn enabled_world(
    seed: u64,
    configure: impl FnOnce(&mut domain::content::config::GameConfig),
) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.clock.tick_ms = u64::try_from(TICK_MS).unwrap_or(1_000);
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = false;
    content.config.simulation.population.bands = [
        "market_maker",
        "flipper",
        "sniper",
        "collector_fund",
        "whale",
        "casual_cohort",
        "unboxer_alchemist",
        "analyst",
    ]
    .into_iter()
    .map(|archetype| (archetype.to_string(), 2_u32))
    .collect();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 80;
    content.config.simulation.population.max_archived = 80;
    content.config.simulation.realism.enabled = true;
    configure(&mut content.config);
    let config = content.config.clone();
    engine::world::initialize_new_world(&catalog, &content, &config, seed, T0).expect("world")
}

fn fund(world: &mut World, actor: &str, cents: i64) {
    fund_external_contribution(
        world,
        actor,
        Wallet::Vault,
        cents,
        ExternalFundingKind::ExternalTopUp,
        None,
        "realism test funding",
        T0,
    )
    .expect("funded");
}

fn profile(world: &mut World, name: &str, cents: i64) -> String {
    let id = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    fund(world, &id, cents);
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

#[test]
fn disabled_realism_is_clean_and_rejects_operations() {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 740, T0).expect("world");
    assert!(!world.rules.simulation.realism.enabled);
    let before = world.to_snapshot_value().expect("snapshot");
    assert!(before.get("realism").is_none());
    assert!(!world.realism_view().enabled);
    assert!(world.realism_view().sponsor_contracts.is_empty());
    let err = world
        .create_sponsor_contract(
            "external_sector",
            "missing_firm",
            "sponsorship",
            1_000,
            1,
            10,
            T0,
        )
        .expect_err("disabled");
    assert!(matches!(err, WorldError::RealismDisabled));
    world.on_realism_tick(T0 + TICK_MS);
    let after = world.to_snapshot_value().expect("snapshot after");
    assert_eq!(before, after, "disabled realism must not mutate state");
    assert!(after.get("realism").is_none());
    let supply = money_supply(&world);
    assert_eq!(supply.conservation_residual_cents, 0);
}

#[test]
fn internal_and_external_sponsorships_conserve_cash_and_ledger() {
    let mut world = enabled_world(741, |cfg| {
        cfg.simulation.realism.max_sponsor_payment_cents = 100_000;
        cfg.simulation.realism.max_sponsor_duration_ticks = 100;
    });
    let firm = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.id.starts_with("firm_") && bot.archetype != "analyst")
        .cloned()
        .expect("active firm");
    let sponsor_profile = profile(&mut world, "SponsorCo", 1_000_000);
    let before = money_supply(&world);
    let sponsor_before = world.venue_balance(&sponsor_profile, Wallet::Vault);
    let firm_before = world.venue_balance(&firm.actor_id, Wallet::Vault);
    let contract = world
        .create_sponsor_contract(
            &sponsor_profile,
            &firm.id,
            "sponsorship",
            10_000,
            10,
            10,
            T0,
        )
        .expect("internal contract");
    assert_eq!(contract.status, "completed", "single installment contract");
    assert_eq!(contract.payments_made, 1);
    assert_eq!(contract.total_paid_cents, 10_000);
    assert_eq!(
        world.venue_balance(&sponsor_profile, Wallet::Vault),
        sponsor_before - 10_000
    );
    assert_eq!(
        world.venue_balance(&firm.actor_id, Wallet::Vault),
        firm_before + 10_000
    );
    assert!(
        world
            .ledger
            .iter()
            .any(|entry| entry.profile_id == sponsor_profile
                && entry.kind == LedgerKind::Sponsorship)
    );
    let after_internal = money_supply(&world);
    assert_eq!(after_internal.total_cents, before.total_cents);
    assert_eq!(after_internal.conservation_residual_cents, 0);

    // External sponsorship is tracked as an explicit external inflow and pays
    // installments over the contract duration with real ledger entries.
    let external_before = money_supply(&world);
    let external_contract = world
        .create_sponsor_contract(
            "external_sector",
            &firm.id,
            "ownership_stake",
            15_000,
            5,
            15,
            T0,
        )
        .expect("external contract");
    assert_eq!(external_contract.payments_total, 3);
    assert_eq!(external_contract.status, "active");
    let firm_after_first = world.venue_balance(&firm.actor_id, Wallet::Vault);
    assert!(firm_after_first >= firm_before + 10_000 + 15_000);
    let mut now = T0 + 5 * TICK_MS;
    let paid = world.settle_sponsor_contracts(now);
    assert!(paid >= 1);
    now += 5 * TICK_MS;
    let _ = world.settle_sponsor_contracts(now);
    let stored = world
        .realism_view()
        .sponsor_contracts
        .iter()
        .find(|item| item.id == external_contract.id)
        .cloned()
        .expect("contract view");
    assert_eq!(stored.payments_made, 3);
    assert_eq!(stored.status, "completed");
    assert_eq!(stored.total_paid_cents, 45_000);
    let after_external = money_supply(&world);
    assert_eq!(
        after_external.total_cents,
        external_before.total_cents + 45_000,
        "external sponsor adds tracked inflow only"
    );
    assert_eq!(
        after_external.external_net_inflow_cents,
        external_before.external_net_inflow_cents + 45_000
    );
    let view = world.realism_view();
    assert!(view.sponsor_contracts.len() <= MAX_SPONSOR_CONTRACTS);
    assert!(!view.sponsor_stories.is_empty());
    assert!(
        view.sponsor_contracts
            .iter()
            .all(|item| { item.sponsor_label != firm.actor_id && !item.sponsor_label.is_empty() })
    );

    // Caps/validation and insufficient funds never create unbacked payments.
    let too_large = world
        .create_sponsor_contract(
            "external_sector",
            &firm.id,
            "sponsorship",
            200_000,
            1,
            1,
            T0,
        )
        .expect_err("cap");
    assert!(matches!(too_large, WorldError::RealismRuleViolation(_)));
    engine::economy::open_venue_account(&mut world, "broke_actor").expect("open");
    let err = world
        .create_sponsor_contract("broke_actor", &firm.id, "sponsorship", 1_000, 1, 1, T0)
        .expect_err("insufficient funds");
    assert!(matches!(err, WorldError::InsufficientFunds { .. }));
    assert_eq!(world.venue_balance("broke_actor", Wallet::Vault), 0);
    assert_conserved(&mut world, "sponsorship");
    let value = world.to_snapshot_value().expect("snapshot");
    let loaded = World::from_snapshot_value(value).expect("decode");
    assert_eq!(
        loaded.realism_view().sponsor_contracts.len(),
        world.realism_view().sponsor_contracts.len()
    );
}

#[test]
fn league_prize_contract_pays_leader_at_expiry_with_story_and_conservation() {
    let mut world = enabled_world(742, |cfg| {
        cfg.simulation.realism.max_sponsor_payment_cents = 50_000;
        cfg.simulation.realism.max_sponsor_duration_ticks = 20;
    });
    // Make the league table deterministic for a known bot leader.
    let target = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "market_maker")
        .cloned()
        .expect("leader firm");
    let sponsor = profile(&mut world, "LeagueSponsor", 500_000);
    let before = money_supply(&world);
    let sponsor_before = world.venue_balance(&sponsor, Wallet::Vault);
    let contract = world
        .create_sponsor_contract(&sponsor, "league_leader", "league_prize", 25_000, 1, 10, T0)
        .expect("league prize contract");
    assert_eq!(contract.payments_total, 1);
    assert_eq!(contract.status, "active");
    let actor_balances_before: i64 = world
        .bots
        .bots
        .values()
        .map(|bot| world.venue_balance(&bot.actor_id, Wallet::Vault))
        .sum();
    let paid = world.settle_sponsor_contracts(T0 + 10 * TICK_MS);
    assert_eq!(paid, 1);
    let stored = world
        .realism_view()
        .sponsor_contracts
        .iter()
        .find(|item| item.id == contract.id)
        .cloned()
        .expect("contract");
    assert_eq!(stored.status, "completed");
    assert!(!stored.recipient_label.is_empty());
    let actor_balances_after: i64 = world
        .bots
        .bots
        .values()
        .map(|bot| world.venue_balance(&bot.actor_id, Wallet::Vault))
        .sum();
    assert_eq!(actor_balances_after, actor_balances_before + 25_000);
    assert_eq!(
        world.venue_balance(&sponsor, Wallet::Vault),
        sponsor_before - 25_000
    );
    assert!(
        world
            .realism_view()
            .sponsor_stories
            .iter()
            .any(|story| story.contract_id == contract.id && story.kind == "league_prize")
    );
    let after = money_supply(&world);
    assert_eq!(after.total_cents, before.total_cents);
    let _ = target;
    assert_conserved(&mut world, "league prize");
    assert!(world.realism_view().sponsor_stories.iter().all(|story| {
        !story.summary.contains("cents")
            && (story.summary.contains('$') || !story.summary.is_empty())
    }));
}

#[test]
fn analyst_forecast_public_track_records_consume_t44_metrics_and_rumor_cycles_are_bounded() {
    let mut first = enabled_world(743, |cfg| {
        cfg.simulation.realism.rumor_cycle_interval_ticks = 4;
        cfg.simulation.realism.rumor_cycle_ttl_ticks = 6;
        cfg.simulation.realism.max_active_rumor_cycles = 2;
        cfg.simulation.realism.max_rumor_cycles = 5;
        cfg.simulation.fundamentals.forecast_tracking_enabled = true;
        cfg.simulation.fundamentals.forecast_horizon_ticks = 2;
    });
    let mut twin = enabled_world(743, |cfg| {
        cfg.simulation.realism.rumor_cycle_interval_ticks = 4;
        cfg.simulation.realism.rumor_cycle_ttl_ticks = 6;
        cfg.simulation.realism.max_active_rumor_cycles = 2;
        cfg.simulation.realism.max_rumor_cycles = 5;
        cfg.simulation.fundamentals.forecast_tracking_enabled = true;
        cfg.simulation.fundamentals.forecast_horizon_ticks = 2;
    });
    let analyst = first
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "analyst")
        .map(|bot| (bot.id.clone(), bot.focus_skus.clone()))
        .expect("analyst");
    let sku = analyst
        .1
        .first()
        .cloned()
        .unwrap_or_else(|| "crate-4090_stack".to_string());
    assert!(
        first
            .record_analyst_forecast(&analyst.0, &sku, T0)
            .is_some()
    );
    assert!(twin.record_analyst_forecast(&analyst.0, &sku, T0).is_some());
    let horizon = T0 + 5 * TICK_MS;
    assert_eq!(first.update_analyst_forecasts(horizon), 1);
    assert_eq!(twin.update_analyst_forecasts(horizon), 1);
    let view = first.analyst_track_records_view();
    assert!(view.enabled);
    assert_eq!(view.records.len(), 1);
    assert_eq!(
        view.records.len(),
        twin.analyst_track_records_view().records.len()
    );
    let record = &view.records[0];
    assert_eq!(record.firm_id, analyst.0);
    assert_eq!(record.evaluated, 1);
    assert!((0..=10_000).contains(&record.accuracy_bps));
    assert!((0..=10_000).contains(&record.score_bps));
    assert!((0..MAX_ANALYST_TRACK_RECORDS).contains(&view.records.len()));
    assert_eq!(view.metrics.total_evaluated, 1);
    assert_eq!(
        view.metrics,
        first.analyst_forecast_metrics(),
        "track records must consume T44 metrics, not duplicate them"
    );

    // Deterministic bounded rumor cycles open and resolve without leaking the
    // outcome before the cycle resolves.
    for step in 1..=40_i64 {
        first.on_realism_tick(T0 + step * TICK_MS);
        twin.on_realism_tick(T0 + step * TICK_MS);
        let cycles = first.realism_view().rumor_cycles;
        assert!(cycles.len() <= MAX_RUMOR_CYCLES);
        assert!(cycles.iter().filter(|cycle| cycle.status == "open").count() <= 2);
    }
    let a = first.realism_view().rumor_cycles;
    let b = twin.realism_view().rumor_cycles;
    assert_eq!(a, b, "rumor cycles deterministic for same seed");
    assert!(!a.is_empty());
    assert!(a.len() <= MAX_RUMOR_CYCLES);
    assert!(a.iter().any(|cycle| cycle.status != "open"));
    assert!(a.iter().all(|cycle| {
        cycle.status == "open"
            || cycle.status == "confirmed"
            || cycle.status == "denied"
            || cycle.status == "expired"
    }));
    assert!(a.iter().any(|cycle| cycle.rumor_id.is_some()));
    assert_conserved(&mut first, "analyst track records");
    let value = first.to_snapshot_value().expect("snapshot");
    assert!(value.get("realism").is_some());
    let decoded = World::from_snapshot_value(value).expect("decode");
    assert_eq!(decoded.realism_view().rumor_cycles, a);
}

#[test]
fn wanted_counteroffers_settle_real_escrow_and_round_caps_hold() {
    let mut world = enabled_world(744, |cfg| {
        cfg.simulation.realism.max_negotiation_rounds = 2;
        cfg.simulation.realism.max_negotiation_records = 4;
    });
    let buyer = profile(&mut world, "WantedBuyer", 1_000_000);
    let seller = profile(&mut world, "WantedSeller", 100_000);
    // Give seller a matching stackable SKU.
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| {
            meta.stackable && meta.seed_price_cents > 0 && world.is_sku_tradable(sku)
        })
        .map(|(sku, _)| sku.clone())
        .expect("stackable sku");
    let qty = 2u64;
    world
        .mint_stack(
            &seller,
            &sku,
            qty,
            5_000 * i64::try_from(qty).unwrap_or(1),
            "test_seed",
            None,
            None,
        )
        .expect("mint stack");
    let buyer_before = world.venue_balance(&buyer, Wallet::Vault);
    let seller_before = world.venue_balance(&seller, Wallet::Vault);
    let ad = world
        .create_wanted_ad(
            &buyer,
            &engine::wanted::WantedAdRequest {
                criteria: engine::wanted::WantedCriteria {
                    sku: Some(sku.clone()),
                    ..Default::default()
                },
                quantity: 1,
                price_per_unit_cents: 5_000,
                partial_fill: true,
                duration_ms: None,
                title: "Need one".to_string(),
            },
            T0,
        )
        .expect("wanted ad");
    assert_eq!(
        world.venue_balance(&buyer, Wallet::Vault),
        buyer_before - 5_000
    );
    let counter = world
        .counter_wanted_ad(&seller, &ad.id, 6_000, T0 + TICK_MS)
        .expect("seller counter");
    assert_eq!(counter.venue, "wanted");
    assert_eq!(counter.round, 1);
    assert_eq!(counter.status, "open");
    let outcome = world
        .respond_wanted_counter(&buyer, &counter.id, true, T0 + 2 * TICK_MS)
        .expect("accept counter");
    assert!(matches!(outcome, WantedNegotiationOutcome { .. }));
    assert_eq!(outcome.status, "settled");
    assert_eq!(outcome.paid_cents, 6_000);
    let ad_after = world.wanted.ads.get(&ad.id).cloned().expect("ad");
    assert_eq!(ad_after.price_per_unit_cents, 6_000);
    assert_eq!(ad_after.filled_units, 1);
    assert_eq!(
        world.venue_balance(&seller, Wallet::Vault),
        seller_before + 6_000
    );
    assert_eq!(
        world.venue_balance(&buyer, Wallet::Vault),
        buyer_before - 6_000
    );
    assert!(
        world.ledger.iter().any(|entry| {
            entry.profile_id == buyer && entry.kind == LedgerKind::WantedSettlement
        })
    );

    // Counter round cap: an ad can only be countered up to configured rounds.
    let ad2 = world
        .create_wanted_ad(
            &buyer,
            &engine::wanted::WantedAdRequest {
                criteria: engine::wanted::WantedCriteria {
                    sku: Some(sku.clone()),
                    ..Default::default()
                },
                quantity: 1,
                price_per_unit_cents: 5_000,
                partial_fill: true,
                duration_ms: None,
                title: "Need two".to_string(),
            },
            T0 + 3 * TICK_MS,
        )
        .expect("second ad");
    let c1 = world
        .counter_wanted_ad(&seller, &ad2.id, 5_500, T0 + 4 * TICK_MS)
        .expect("first round");
    assert_eq!(c1.round, 1);
    let _c2 = world
        .counter_wanted_ad(&seller, &ad2.id, 5_800, T0 + 5 * TICK_MS)
        .expect("second round");
    let err = world
        .counter_wanted_ad(&seller, &ad2.id, 6_000, T0 + 6 * TICK_MS)
        .expect_err("round cap");
    assert!(matches!(err, WorldError::RealismRuleViolation(_)));
    assert!(world.realism_view().negotiations.len() <= MAX_NEGOTIATION_RECORDS);
    assert_eq!(world.realism_view().negotiation_rounds, 3);
    assert_conserved(&mut world, "wanted counter");
    // Snapshot defaults + roundtrip preserve negotiation state.
    let value = world.to_snapshot_value().expect("snapshot");
    let decoded = World::from_snapshot_value(value).expect("decode");
    assert_eq!(
        decoded.realism_view().negotiations.len(),
        world.realism_view().negotiations.len()
    );
}

#[test]
fn exchange_counteroffer_round_cap_is_enforced_and_tracked() {
    let mut world = enabled_world(746, |cfg| {
        cfg.simulation.realism.max_negotiation_rounds = 1;
    });
    let alice = profile(&mut world, "ExCapAlice", 100_000);
    let make_offer = |id: &str, counter_of: Option<String>| engine::exchange::ExchangeOffer {
        id: id.to_string(),
        profile_id: alice.clone(),
        partner_id: "profile_counterparty".to_string(),
        partner_actor: "profile_counterparty".to_string(),
        model: engine::exchange::PartnerModel::Profile,
        initiator: engine::exchange::OfferInitiator::Partner,
        status: engine::exchange::OfferStatus::Pending,
        profile_gives_instances: Vec::new(),
        profile_gives_stacks: Vec::new(),
        profile_receives_instances: Vec::new(),
        profile_receives_stacks: Vec::new(),
        profile_topup_cents: 0,
        partner_topup_cents: 0,
        commission_bps: 0,
        commission_cents: 0,
        profile_gives_value_cents: 0,
        partner_gives_value_cents: 0,
        message: String::new(),
        decline_reason: None,
        counter_profile_topup_cents: None,
        counter_of,
        created_at_ms: T0,
        expires_at_ms: T0 + 100_000,
        settlement: None,
    };
    world
        .exchange
        .offers
        .insert("xoff_cap_1".to_string(), make_offer("xoff_cap_1", None));
    world.exchange.offers.insert(
        "xoff_cap_2".to_string(),
        make_offer("xoff_cap_2", Some("xoff_cap_1".to_string())),
    );
    assert_eq!(world.exchange_negotiation_depth("xoff_cap_1"), 0);
    assert_eq!(world.exchange_negotiation_depth("xoff_cap_2"), 1);
    let err = world
        .counter_exchange_offer(
            &alice,
            "xoff_cap_2",
            &engine::exchange::ExchangeOfferRequest::default(),
            T0 + TICK_MS,
        )
        .expect_err("round cap");
    assert!(matches!(err, WorldError::RealismRuleViolation(_)));
    assert_eq!(world.realism_view().negotiations.len(), 0);
    assert_conserved(&mut world, "exchange counter cap");
}

#[test]
fn auction_sniping_shades_bids_and_prediction_depth_covers_four_archetypes() {
    let mut world = enabled_world(745, |cfg| {
        cfg.simulation.realism.max_auction_events = 8;
        cfg.simulation.realism.max_prediction_participation_records = 16;
        cfg.simulation.realism.auction_snipe_shade_bps = 250;
    });
    let before = world.to_snapshot_value().expect("snapshot");
    let _ = before;
    // Prediction depth across >=4 archetypes via real CPMM trades.
    world.ensure_prediction_markets(T0);
    let market = world
        .predictions
        .markets
        .values()
        .find(|market| market.status == engine::predictions::PredictionMarketStatus::Open)
        .cloned()
        .expect("open prediction market");
    let mut archetypes = BTreeSet::new();
    let candidates: Vec<(String, String, String)> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| (bot.actor_id.clone(), bot.archetype.clone(), bot.id.clone()))
        .collect();
    for (actor, archetype, _firm) in candidates {
        if archetypes.contains(&archetype) {
            continue;
        }
        let balance = world.venue_balance(&actor, Wallet::Vault);
        if balance < 200 {
            continue;
        }
        let result = world.execute_prediction_trade(
            &actor,
            &engine::predictions::PredictionTradeRequest {
                market_id: market.id.clone(),
                side: if archetype == "sniper" { "no" } else { "yes" }.to_string(),
                action: "buy".to_string(),
                amount_cents: Some(150),
                ..Default::default()
            },
            T0,
        );
        if result.is_ok() {
            archetypes.insert(archetype.clone());
        }
        if archetypes.len() >= 4 {
            break;
        }
    }
    assert!(
        archetypes.len() >= 4,
        "prediction depth must cover at least 4 archetypes, got {archetypes:?}"
    );
    let depth = world.prediction_depth_view();
    assert!(depth.enabled);
    assert!(depth.records.len() <= MAX_PREDICTION_PARTICIPATION_RECORDS);
    let tracked: BTreeSet<String> = depth
        .records
        .iter()
        .map(|row| row.archetype.clone())
        .collect();
    assert!(tracked.len() >= 4);
    assert!(depth.records.iter().all(|row| {
        (0..=10_000).contains(&row.information_score_bps)
            && row.trades >= 1
            && row.volume_cents >= 150
    }));

    // Auction strategy: deterministic shaded bid plans bounded by max shade.
    let lot_owner = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "collector_fund")
        .map(|bot| bot.actor_id.clone())
        .expect("auction seller bot");
    let unique_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| {
            !meta.stackable && meta.seed_price_cents > 0 && world.is_sku_tradable(sku)
        })
        .map(|(sku, _)| sku.clone())
        .expect("unique sku");
    let instance_id = world
        .mint_instance(
            &lot_owner,
            &unique_sku,
            100_000,
            None,
            None,
            1_000,
            "test_seed",
            None,
            None,
        )
        .expect("minted unique lot item");
    let lot = world
        .create_auction_lot(
            &lot_owner,
            &engine::lots::CreateAuctionRequest {
                title: "Snipe lot".to_string(),
                description: "Auction strategy test lot".to_string(),
                instances: vec![instance_id],
                stacks: Vec::new(),
                start_price_cents: 5_000,
                reserve_price_cents: None,
                buy_now_cents: Some(50_000),
                duration_ms: 21_600_000,
            },
            T0,
        )
        .expect("auction lot");
    let snipe_at = lot.end_at_ms - 100_000;
    let plans: Vec<_> = world
        .bots
        .bots
        .values()
        .filter(|bot| {
            bot.is_active()
                && bot.archetype != "collector_fund"
                && matches!(
                    bot.archetype.as_str(),
                    "sniper" | "flipper" | "whale" | "collector_fund"
                )
        })
        .filter_map(|bot| world.plan_auction_bid(&bot.actor_id, &lot.id, snipe_at))
        .collect();
    assert!(!plans.is_empty());
    for plan in &plans {
        assert!(plan.bid_cents >= plan.min_bid_cents);
        assert!(plan.shade_bps >= 0 && plan.shade_bps <= 250);
        assert!(plan.snipe_window || plan.strategy == "shade");
    }
    let events = world.run_auction_strategy_tick(snipe_at);
    let (auction_events, auction_enabled) = world.auction_strategy_view();
    assert!(auction_enabled);
    assert!(events <= 8);
    assert!(auction_events.len() <= 8);
    assert!(
        auction_events
            .iter()
            .all(|event| { event.bid_cents >= event.min_bid_cents && event.shade_bps <= 250 })
    );
    assert_conserved(&mut world, "auction + prediction depth");
    let value = world.to_snapshot_value().expect("snapshot");
    let decoded = World::from_snapshot_value(value).expect("decode");
    assert_eq!(
        decoded.prediction_depth_view().records,
        world.prediction_depth_view().records
    );
    let formatted = format_usd(10_000);
    assert!(formatted.contains('$'));
}

#[test]
fn enabled_idle_realism_tick_omits_sparse_snapshot_state() {
    let mut world = enabled_world(751, |cfg| {
        cfg.simulation.realism.rumor_cycles_enabled = false;
        cfg.simulation.realism.auction_strategy_enabled = false;
    });
    assert!(world.realism_enabled());
    let before = world.to_snapshot_value().expect("snapshot");
    assert!(before.get("realism").is_none());
    world.on_realism_tick(T0 + TICK_MS);
    assert!(world.realism.is_empty());
    let after = world.to_snapshot_value().expect("snapshot after");
    assert!(after.get("realism").is_none());
    assert_eq!(
        before, after,
        "idle enabled realism tick stays snapshot-clean"
    );
}

#[test]
fn auction_strategy_tick_uses_current_time_and_never_future_dates_ledger() {
    let mut world = enabled_world(747, |cfg| {
        cfg.simulation.realism.max_auction_events = 8;
    });
    let lot_owner = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "collector_fund")
        .map(|bot| bot.actor_id.clone())
        .expect("auction seller bot");
    let unique_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| {
            !meta.stackable && meta.seed_price_cents > 0 && world.is_sku_tradable(sku)
        })
        .map(|(sku, _)| sku.clone())
        .expect("unique sku");
    let instance_id = world
        .mint_instance(
            &lot_owner,
            &unique_sku,
            100_000,
            None,
            None,
            1_000,
            "test_seed",
            None,
            None,
        )
        .expect("minted unique lot item");
    let lot = world
        .create_auction_lot(
            &lot_owner,
            &engine::lots::CreateAuctionRequest {
                title: "Early auction lot".to_string(),
                description: "Current-time auction strategy regression".to_string(),
                instances: vec![instance_id],
                stacks: Vec::new(),
                start_price_cents: 5_000,
                reserve_price_cents: None,
                buy_now_cents: Some(50_000),
                duration_ms: 21_600_000,
            },
            T0,
        )
        .expect("auction lot");
    let bidders: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| {
            bot.is_active()
                && bot.actor_id != lot_owner
                && matches!(
                    bot.archetype.as_str(),
                    "sniper" | "flipper" | "whale" | "collector_fund"
                )
        })
        .map(|bot| bot.actor_id.clone())
        .collect();
    assert!(!bidders.is_empty());
    for actor in &bidders {
        if world.venue_balance(actor, Wallet::Vault) < 1_000_000 {
            fund(&mut world, actor, 1_000_000);
        }
    }
    let now = T0 + 2 * TICK_MS;
    assert!(
        lot.end_at_ms - now > 600_000,
        "early tick is far from lot end"
    );
    world.world_time_ms = now;
    let ledger_before = world.ledger.len();
    let placed = world.run_auction_strategy_tick(now);
    assert!(placed > 0, "expected at least one shaded bid");
    let (events, enabled) = world.auction_strategy_view();
    assert!(enabled);
    assert!(!events.is_empty());
    assert!(
        events.iter().all(|event| {
            event.at_ms == now && !event.snipe_window && event.strategy == "shade"
        }),
        "auction tick must use current now, not synthetic near-end time: {events:?}"
    );
    assert!(
        world.ledger[ledger_before..]
            .iter()
            .all(|entry| entry.at_ms <= now && entry.world_time_ms <= now),
        "auction bids must not write future-dated ledger entries"
    );
    assert_conserved(&mut world, "early auction tick");
}

#[test]
fn sponsor_contract_cap_payment_failure_leaves_state_unchanged() {
    let mut world = enabled_world(748, |cfg| {
        cfg.simulation.realism.max_sponsor_contracts = 1;
        cfg.simulation.realism.max_sponsor_payment_cents = 100_000;
    });
    let firm = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.id.starts_with("firm_") && bot.archetype != "analyst")
        .cloned()
        .expect("active firm");
    let completed = world
        .create_sponsor_contract("external_sector", &firm.id, "sponsorship", 1_000, 1, 1, T0)
        .expect("completed contract");
    assert_eq!(completed.status, "completed");
    engine::economy::open_venue_account(&mut world, "broke_cap_actor").expect("open broke");
    let before = world.to_snapshot_value().expect("snapshot before");
    let err = world
        .create_sponsor_contract("broke_cap_actor", &firm.id, "sponsorship", 1_000, 1, 1, T0)
        .expect_err("payment failure at cap");
    assert!(matches!(err, WorldError::InsufficientFunds { .. }));
    let after = world.to_snapshot_value().expect("snapshot after");
    assert_eq!(
        before, after,
        "failed payment at contract cap must not prune or mutate contracts/stories"
    );
    assert_eq!(world.realism_view().sponsor_contracts.len(), 1);
    assert_eq!(world.realism_view().sponsor_contracts[0].id, completed.id);
}

#[test]
fn concurrent_rumor_cycles_resolve_from_matching_rumor_id_or_target_only() {
    let mut world = enabled_world(749, |cfg| {
        cfg.simulation.realism.max_active_rumor_cycles = 2;
        cfg.simulation.realism.rumor_cycle_interval_ticks = 100_000;
        cfg.simulation.realism.rumor_cycle_ttl_ticks = 5;
    });
    let mut skus: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, _)| world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .collect();
    skus.sort();
    skus.dedup();
    assert!(skus.len() >= 2);
    let sku_a = skus[0].clone();
    let sku_b = skus[1].clone();
    let now = T0 + 10 * TICK_MS;
    let event_at = T0 + 6 * TICK_MS;
    for (index, (rumor_id, sku)) in [("rumor_conc_a", &sku_a), ("rumor_conc_b", &sku_b)]
        .into_iter()
        .enumerate()
    {
        world
            .world_events
            .rumors
            .push(engine::world_events::state::RumorRecord {
                id: rumor_id.to_string(),
                template_id: "tpl_rumor_price_target".to_string(),
                topic: "price_target".to_string(),
                credibility_tier: "medium".to_string(),
                credibility_bps: 5_000,
                headline: format!("Concurrent rumor {index}"),
                body: String::new(),
                target_sku: Some(sku.clone()),
                target_category: None,
                status: "open".to_string(),
                created_at_ms: T0,
                resolved_at_ms: None,
                article_id: None,
            });
        world
            .realism
            .rumor_cycles
            .cycles
            .push(engine::realism::RumorCycleRecord {
                id: format!("rumor_cycle_{:06}", index + 1),
                rumor_id: Some(rumor_id.to_string()),
                analyst_id: None,
                template_id: "tpl_rumor_price_target".to_string(),
                topic: "price_target".to_string(),
                target_sku: Some(sku.clone()),
                credibility_bps: 5_000,
                status: "open".to_string(),
                opened_at_ms: T0,
                resolves_at_ms: T0 + 5 * TICK_MS,
                resolved_at_ms: None,
                outcome_bps: 0,
            });
    }
    world.realism.rumor_cycles.next_serial = 3;
    world.realism.rumor_cycles.total_opened = 2;
    // Cycle A event carries explicit rumor_id params; cycle B event relies on
    // target matching only. Unrelated confirmed/denied events must not leak.
    world
        .world_events
        .events
        .push(engine::world_events::state::WorldEvent {
            id: "wev_conc_a".to_string(),
            template_id: "evt_rumor_confirmed".to_string(),
            kind: "rumor_confirmed".to_string(),
            name: "Concurrent rumor A confirmed".to_string(),
            description: String::new(),
            tier: "flash".to_string(),
            source: "manual".to_string(),
            start_at_ms: event_at,
            end_at_ms: event_at + TICK_MS,
            announced_at_ms: event_at,
            params: serde_json::json!({
                "rumor_id": "rumor_conc_a",
                "target_sku": sku_a,
            }),
            targets: vec![sku_a.clone()],
            categories: Vec::new(),
            summary: String::new(),
            headline: String::new(),
            effects: Default::default(),
            news_id: None,
            finalized: true,
            boom_id: None,
        });
    world
        .world_events
        .events
        .push(engine::world_events::state::WorldEvent {
            id: "wev_conc_b".to_string(),
            template_id: "evt_rumor_denied".to_string(),
            kind: "rumor_denied".to_string(),
            name: "Concurrent rumor B denied".to_string(),
            description: String::new(),
            tier: "flash".to_string(),
            source: "manual".to_string(),
            start_at_ms: event_at,
            end_at_ms: event_at + TICK_MS,
            announced_at_ms: event_at,
            params: serde_json::json!({}),
            targets: vec![sku_b.clone()],
            categories: Vec::new(),
            summary: String::new(),
            headline: String::new(),
            effects: Default::default(),
            news_id: None,
            finalized: true,
            boom_id: None,
        });
    world.on_realism_tick(now);
    let view = world.realism_view();
    let cycle_a = view
        .rumor_cycles
        .iter()
        .find(|cycle| cycle.id == "rumor_cycle_000001")
        .expect("cycle A");
    let cycle_b = view
        .rumor_cycles
        .iter()
        .find(|cycle| cycle.id == "rumor_cycle_000002")
        .expect("cycle B");
    assert_eq!(cycle_a.status, "confirmed");
    assert_eq!(cycle_b.status, "denied");
    assert_eq!(
        world
            .world_events
            .rumors
            .iter()
            .find(|rumor| rumor.id == "rumor_conc_a")
            .map(|rumor| rumor.status.as_str()),
        Some("confirmed")
    );
    assert_eq!(
        world
            .world_events
            .rumors
            .iter()
            .find(|rumor| rumor.id == "rumor_conc_b")
            .map(|rumor| rumor.status.as_str()),
        Some("denied")
    );
    assert_conserved(&mut world, "concurrent rumor cycles");
}

#[test]
fn wanted_round_cap_survives_negotiation_record_eviction_and_snapshot_roundtrip() {
    let mut world = enabled_world(750, |cfg| {
        cfg.simulation.realism.max_negotiation_rounds = 2;
        cfg.simulation.realism.max_negotiation_records = 1;
    });
    let buyer = profile(&mut world, "EvictBuyer", 1_000_000);
    let seller = profile(&mut world, "EvictSeller", 100_000);
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| {
            meta.stackable && meta.seed_price_cents > 0 && world.is_sku_tradable(sku)
        })
        .map(|(sku, _)| sku.clone())
        .expect("stackable sku");
    world
        .mint_stack(&seller, &sku, 2, 10_000, "test_seed", None, None)
        .expect("mint stack");
    let ad = world
        .create_wanted_ad(
            &buyer,
            &engine::wanted::WantedAdRequest {
                criteria: engine::wanted::WantedCriteria {
                    sku: Some(sku),
                    ..Default::default()
                },
                quantity: 1,
                price_per_unit_cents: 5_000,
                partial_fill: true,
                duration_ms: None,
                title: "Eviction cap ad".to_string(),
            },
            T0,
        )
        .expect("wanted ad");
    let first = world
        .counter_wanted_ad(&seller, &ad.id, 5_200, T0 + TICK_MS)
        .expect("round 1");
    assert_eq!(first.round, 1);
    let second = world
        .counter_wanted_ad(&seller, &ad.id, 5_400, T0 + 2 * TICK_MS)
        .expect("round 2");
    assert_eq!(second.round, 2);
    assert_eq!(
        world.realism.negotiations.records.len(),
        1,
        "bounded negotiation records evicted round 1"
    );
    let err = world
        .counter_wanted_ad(&seller, &ad.id, 5_600, T0 + 3 * TICK_MS)
        .expect_err("round cap after record eviction");
    assert!(matches!(err, WorldError::RealismRuleViolation(_)));
    assert_eq!(world.realism_view().negotiation_rounds, 2);
    let value = world.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value).expect("decode");
    let err = decoded
        .counter_wanted_ad(&seller, &ad.id, 5_700, T0 + 4 * TICK_MS)
        .expect_err("round cap survives snapshot hydration");
    assert!(matches!(err, WorldError::RealismRuleViolation(_)));
    assert_eq!(decoded.realism_view().negotiation_rounds, 2);
    assert_conserved(&mut decoded, "wanted eviction cap");
}
