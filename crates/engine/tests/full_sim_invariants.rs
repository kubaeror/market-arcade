//! Task T58 full-simulation invariant matrix, randomized property scenarios,
//! deadline/speed equivalence, disabled-feature cleanliness and all-SKU quote
//! coverage checks.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use domain::content::config::GameConfig;
use domain::enums::{Difficulty, Wallet};
use domain::rng::splitmix64;
use engine::WorldError;
use engine::economy::{ExternalFundingKind, fund_external_contribution, money_supply};
use engine::invariants::{INVARIANT_REGISTRY, InvariantScope, check_world};
use engine::market::requests::OrderRequest;
use engine::sim::{DeadlineStage, bots::BotVenue};
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, sku_quote,
};
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedStatus};
use engine::world::{World, initialize_new_world};

const T0: i64 = 1_700_006_400_000;
const TICK: i64 = 300_000;

fn small_bands() -> BTreeMap<String, u32> {
    [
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
    .collect()
}

fn curated_world(seed: u64, configure: impl FnOnce(&mut GameConfig)) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    configure(&mut content.config);
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, seed, T0).expect("world");
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    world
}

fn populated_world(seed: u64, configure: impl FnOnce(&mut GameConfig)) -> World {
    curated_world(seed, |config| {
        config.simulation.population.enabled = true;
        config.simulation.population.include_founders = false;
        config.simulation.population.bands = small_bands();
        config.simulation.population.stress_multiplier_bps = 10_000;
        config.simulation.population.max_active = 64;
        config.simulation.population.max_archived = 64;
        configure(config);
    })
}

fn funded_profile(world: &mut World, name: &str) -> String {
    let id = world
        .create_profile(name, Difficulty::Standard, None, world.world_time_ms)
        .expect("profile")
        .id;
    for (wallet, label) in [(Wallet::Market, "market"), (Wallet::Vault, "vault")] {
        fund_external_contribution(
            world,
            &id,
            wallet,
            5_000_000,
            ExternalFundingKind::ExternalTopUp,
            Some(format!("property_funding:{label}:{name}")),
            "property test funding",
            world.world_time_ms,
        )
        .expect("fund profile");
    }
    id
}

fn assert_registry(world: &World, label: &str, sample_limit: usize) {
    let scope = InvariantScope::sampled(world, sample_limit);
    let report = check_world(world, &scope);
    if !report.passed() {
        let failures: Vec<String> = report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| {
                format!(
                    "{}: {}",
                    check.id,
                    check.failure.as_deref().unwrap_or("invariant failed")
                )
            })
            .collect();
        panic!("{label}: registry failures: {}", failures.join("; "));
    }
    assert_eq!(report.checks_run, INVARIANT_REGISTRY.len());
    let supply = money_supply(world);
    assert_eq!(
        supply.conservation_residual_cents, 0,
        "{label}: cash conservation residual"
    );
    world
        .validate_supply_ledger()
        .unwrap_or_else(|err| panic!("{label}: supply ledger invalid: {err}"));
}

fn assert_deadline_pipeline(world: &World, expected_ticks: u64) {
    let deadlines = world.deadline_metrics();
    let stage_count = DeadlineStage::ALL.len();
    assert_eq!(deadlines.ticks, expected_ticks);
    assert_eq!(
        deadlines.stage_runs,
        expected_ticks * u64::try_from(stage_count).unwrap_or(0)
    );
    assert_eq!(deadlines.late_skips, 0);
    assert_eq!(deadlines.missed_stage_ticks, 0);
    assert_eq!(world.deadline_last_tick_stats().stages.len(), stage_count);
}

#[test]
fn registry_matrix_covers_required_areas_and_all_tradable_quotes() {
    let mut world = populated_world(730, |_| {});
    let profile = funded_profile(&mut world, "Matrix Trader");
    world.advance_ticks(6);
    let _ = world.profile(&profile).expect("profile");
    assert_registry(&world, "matrix sampled", 96);
    assert_deadline_pipeline(&world, 6);

    let scope = InvariantScope::sampled(&world, 96);
    let report = check_world(&world, &scope);
    let ids: BTreeSet<&str> = report
        .checks
        .iter()
        .map(|check| check.id.as_str())
        .collect();
    for required in [
        "non_negative_balances",
        "non_negative_inventory",
        "supply_ledger_consistency",
        "money_conservation",
        "escrow_and_lock_balance",
        "market_book_integrity",
        "vault_pricing_guard",
        "vault_offer_book_integrity",
        "promo_aware_buy_caps",
        "quote_capacity_reservations",
        "cross_venue_no_riskless_cross",
        "self_trade_and_fill_bounds",
        "credit_and_deadline_state",
        "account_isolation_and_eligibility",
        "tape_and_ledger_attribution",
    ] {
        assert!(ids.contains(required), "missing invariant id {required}");
    }
    let serialized = serde_json::to_string(&report).expect("report json");
    assert!(serialized.contains("account_isolation_and_eligibility"));
    assert!(serialized.contains("tape_and_ledger_attribution"));

    // Every tradable catalog SKU has account-owned executable bid/ask coverage
    // via lazy mandate-derived desks; the full scope must pass without
    // materializing unrelated orders upfront.
    let all_tradable = InvariantScope::all_tradable(&world);
    let expected_tradable = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, _)| world.is_sku_tradable(sku))
        .count();
    assert!(expected_tradable > 0);
    assert!(all_tradable.liquidity_skus.len() >= expected_tradable);
    let full_report = check_world(&world, &all_tradable);
    if !full_report.passed() {
        let failures: Vec<String> = full_report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| {
                format!(
                    "{}: {}",
                    check.id,
                    check.failure.as_deref().unwrap_or("invariant failed")
                )
            })
            .collect();
        panic!("all-tradable registry failures: {}", failures.join("; "));
    }
    for sku in world
        .catalog
        .skus
        .keys()
        .filter(|sku| world.is_sku_tradable(sku))
    {
        let book = world.liquidity_book(sku).expect("liquidity book");
        let bid = book
            .bids
            .iter()
            .any(|level| level.executable && level.price_cents > 0 && level.remaining_qty > 0);
        let ask = book
            .asks
            .iter()
            .any(|level| level.executable && level.price_cents > 0 && level.remaining_qty > 0);
        assert!(
            bid && ask,
            "tradable SKU `{sku}` lacks executable bid/ask coverage"
        );
    }
    assert!(
        world
            .tape
            .entries
            .iter()
            .all(|entry| !entry.buyer_id.trim().is_empty()
                && !entry.seller_id.trim().is_empty()
                && entry.buyer_id != entry.seller_id),
        "public tape attribution must cover both sides on every fill"
    );
}

fn pick_liquid_stackable_sku(world: &World) -> String {
    let mut candidates: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .collect();
    candidates.sort();
    let fallback = candidates.first().cloned().expect("stackable tradable sku");
    let liquid = candidates.into_iter().find(|sku| {
        world.vault_active_promo(sku).is_none()
            && !world.vault.promo_overhangs.contains_key(sku)
            && world
                .liquidity_book(sku)
                .is_ok_and(|book| book.executable && !book.bids.is_empty() && !book.asks.is_empty())
    });
    liquid.unwrap_or(fallback)
}

fn assert_property_step(world: &World, label: &str) {
    let mut scope = InvariantScope::explicit(Vec::<String>::new());
    scope.check_ledger_storage = false;
    let report = check_world(world, &scope);
    if !report.passed() {
        let failures: Vec<String> = report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| {
                format!(
                    "{}: {}",
                    check.id,
                    check.failure.as_deref().unwrap_or("invariant failed")
                )
            })
            .collect();
        panic!("{label}: registry failures: {}", failures.join("; "));
    }
    assert_eq!(
        money_supply(world).conservation_residual_cents,
        0,
        "{label}: cash conservation residual"
    );
}

fn run_property_sequence(seed: u64, steps: usize) -> (World, BTreeMap<String, u64>) {
    let mut world = populated_world(seed, |config| {
        config.simulation.scheduler.agent_actions_per_tick = 32;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 32;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 32;
        config.simulation.scheduler.fairness_window_ticks = 20;
    });
    let profile = funded_profile(&mut world, &format!("Property {seed}"));
    let sku = pick_liquid_stackable_sku(&world);
    let meta = world.catalog.sku(&sku).expect("sku meta").clone();
    world
        .mint_stack(
            &profile,
            &sku,
            20,
            meta.seed_price_cents.saturating_mul(20).max(100),
            "property_fixture",
            None,
            None,
        )
        .expect("mint fixture stack");
    let mut counts: BTreeMap<String, u64> = BTreeMap::new();
    for step in 0..steps {
        let roll = splitmix64(seed ^ (step as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15));
        let op = roll % 5;
        let now = world.world_time_ms;
        let outcome = match op {
            0 => sku_quote(&world, &sku, Some(&profile))
                .and_then(|quote| {
                    world.execute_checkout(
                        &profile,
                        &CheckoutRequest {
                            items: vec![CheckoutLineRequest {
                                instance_id: None,
                                sku: Some(sku.clone()),
                                qty: Some(1),
                                expected_unit_price_cents: Some(quote.sale_cents),
                            }],
                            expected_total_cents: Some(quote.sale_cents),
                            accept_changed: false,
                        },
                        now,
                    )
                })
                .map(|_| "vault_checkout"),
            1 => world
                .execute_buyback(
                    &profile,
                    &BuybackRequest {
                        items: vec![BuybackLineRequest {
                            instance_id: None,
                            sku: Some(sku.clone()),
                            qty: Some(1),
                            stack_id: None,
                        }],
                    },
                    now,
                )
                .map(|_| "vault_buyback"),
            2 => {
                let book = world.quote(&sku, Some(&profile)).ok();
                let max_price = book
                    .and_then(|quote| quote.best_ask_cents)
                    .map_or(100_000_000, |ask| ask.saturating_mul(2).max(1));
                let preview = world.preview_order(
                    &profile,
                    &OrderRequest {
                        kind: "market".to_string(),
                        side: "buy".to_string(),
                        sku: sku.clone(),
                        qty: 1,
                        max_price_per_unit_cents: Some(max_price),
                        ..OrderRequest::default()
                    },
                );
                match preview {
                    Ok(preview)
                        if preview.immediate_fill_qty > 0
                            && preview.confirm_price_cents.is_some() =>
                    {
                        let confirm = preview.confirm_price_cents.unwrap_or(1);
                        world
                            .place_order(
                                &profile,
                                &OrderRequest {
                                    kind: "market".to_string(),
                                    side: "buy".to_string(),
                                    sku: sku.clone(),
                                    qty: 1,
                                    max_price_per_unit_cents: Some(confirm),
                                    ..OrderRequest::default()
                                },
                                now,
                            )
                            .map(|_| "market_buy")
                    }
                    _ => Err(WorldError::InvalidPrice("no market buy fill".to_string())),
                }
            }
            3 => {
                let preview = world.preview_order(
                    &profile,
                    &OrderRequest {
                        kind: "market".to_string(),
                        side: "sell".to_string(),
                        sku: sku.clone(),
                        qty: 1,
                        min_price_per_unit_cents: Some(1),
                        ..OrderRequest::default()
                    },
                );
                match preview {
                    Ok(preview)
                        if preview.immediate_fill_qty > 0
                            && preview.confirm_price_cents.is_some() =>
                    {
                        let confirm = preview.confirm_price_cents.unwrap_or(1);
                        world
                            .place_order(
                                &profile,
                                &OrderRequest {
                                    kind: "market".to_string(),
                                    side: "sell".to_string(),
                                    sku: sku.clone(),
                                    qty: 1,
                                    min_price_per_unit_cents: Some(confirm),
                                    ..OrderRequest::default()
                                },
                                now,
                            )
                            .map(|_| "market_sell")
                    }
                    _ => Err(WorldError::InvalidPrice("no market sell fill".to_string())),
                }
            }
            _ => {
                let price =
                    sku_quote(&world, &sku, Some(&profile)).map_or(10, |q| q.sale_cents.max(1));
                world
                    .create_wanted_ad(
                        &profile,
                        &WantedAdRequest {
                            criteria: WantedCriteria {
                                sku: Some(sku.clone()),
                                ..WantedCriteria::default()
                            },
                            quantity: 1,
                            price_per_unit_cents: price,
                            partial_fill: false,
                            duration_ms: Some(3 * TICK),
                            title: "Property wanted".to_string(),
                        },
                        now,
                    )
                    .and_then(|ad| world.cancel_wanted_ad(&profile, &ad.id, now).map(|_| ad))
                    .map(|_| "wanted_roundtrip")
            }
        };
        match outcome {
            Ok(kind) => {
                let entry = counts.entry(kind.to_string()).or_insert(0);
                *entry = entry.saturating_add(1);
            }
            Err(err) => {
                let key = format!("error:{err:?}");
                let entry = counts.entry(key).or_insert(0);
                *entry = entry.saturating_add(1);
            }
        }
        world.advance_ticks(1);
        assert_property_step(&world, &format!("property seed {seed} step {step}"));
        if step % 8 == 7 {
            assert_registry(&world, &format!("property seed {seed} step {step}"), 16);
        }
    }
    assert_registry(&world, &format!("property final seed {seed}"), 48);
    (world, counts)
}

#[test]
fn seeded_randomized_command_property_scenarios_conserve_and_determinize() {
    let mut aggregate: BTreeMap<String, u64> = BTreeMap::new();
    for seed in [730_u64, 731, 732] {
        let (world, counts) = run_property_sequence(seed, 16);
        for (kind, count) in counts {
            let entry = aggregate.entry(kind).or_insert(0);
            *entry = entry.saturating_add(count);
        }
        assert_registry(&world, &format!("property final {seed}"), 48);
        assert_deadline_pipeline(&world, 16);
        assert!(
            world
                .profiles
                .iter()
                .any(|profile| profile.name == format!("Property {seed}")),
            "profile retained"
        );
    }
    for required in [
        "vault_checkout",
        "vault_buyback",
        "market_buy",
        "market_sell",
        "wanted_roundtrip",
    ] {
        assert!(
            aggregate.get(required).copied().unwrap_or(0) > 0,
            "randomized property scenarios never succeeded at {required}: {aggregate:?}"
        );
    }
    let (first, _) = run_property_sequence(777, 12);
    let (second, _) = run_property_sequence(777, 12);
    assert_eq!(
        first.to_snapshot_value().expect("first snapshot"),
        second.to_snapshot_value().expect("second snapshot"),
        "seeded randomized commands must be deterministic"
    );
    // Reload equality on the deterministic property world.
    let value = first.to_snapshot_value().expect("snapshot");
    let reloaded = World::from_snapshot_value(value.clone()).expect("reload");
    assert_eq!(
        reloaded.to_snapshot_value().expect("reloaded"),
        value,
        "snapshot reload must be byte-identical"
    );
}

#[test]
fn deadlines_fire_exactly_across_x1_x1000_and_catchup_invariants() {
    fn run_mode(seed: u64, mode: &str) -> Vec<(bool, bool)> {
        let mut world = curated_world(seed, |config| {
            config.simulation.population.enabled = false;
        });
        let profile = funded_profile(&mut world, "Deadline Trader");
        let deadline_ms = T0 + 5 * TICK;
        let promo_id = world
            .create_vault_promo(
                "sticker-103_stack",
                "deadline_probe",
                1_500,
                10,
                T0,
                deadline_ms,
            )
            .expect("promo")
            .id;
        world
            .create_wanted_ad(
                &profile,
                &WantedAdRequest {
                    criteria: WantedCriteria {
                        sku: Some("sticker-103_stack".to_string()),
                        ..WantedCriteria::default()
                    },
                    quantity: 1,
                    price_per_unit_cents: 100,
                    partial_fill: false,
                    duration_ms: Some(deadline_ms - T0),
                    title: "Deadline wanted".to_string(),
                },
                T0,
            )
            .expect("wanted");
        let observe = |world: &World| {
            let now = world.world_time_ms;
            let promo = world
                .vault
                .promos
                .iter()
                .find(|promo| promo.id == promo_id)
                .is_some_and(|promo| promo.is_active(now));
            let wanted = world
                .wanted
                .ads
                .values()
                .find(|ad| ad.title == "Deadline wanted")
                .is_some_and(|ad| ad.status == WantedStatus::Open);
            (promo, wanted)
        };
        let mut observations = Vec::new();
        match mode {
            "x1" => {
                world.speed = 1;
                for _ in 0..6 {
                    world.advance_ticks(1);
                    observations.push(observe(&world));
                }
            }
            "x1000" => {
                world.speed = 1000;
                for _ in 0..6 {
                    world.advance_ticks(1);
                    observations.push(observe(&world));
                }
            }
            "catchup" => {
                let target = T0 + 6 * TICK;
                world
                    .select_session_deferred(&profile, false, target)
                    .expect("deferred session");
                for index in 0..6u64 {
                    let step = world.advance_catchup_step(1);
                    assert_eq!(step.processed_ticks, index + 1);
                    observations.push(observe(&world));
                }
            }
            other => panic!("unknown mode {other}"),
        }
        assert_deadline_pipeline(&world, 6);
        observations
    }
    let x1 = run_mode(730, "x1");
    let x1000 = run_mode(730, "x1000");
    let catchup = run_mode(730, "catchup");
    assert_eq!(x1, x1000, "x1 and x1000 deadline observations must match");
    assert_eq!(
        x1, catchup,
        "x1 and catchup deadline observations must match"
    );
    assert_eq!(
        x1[3],
        (true, true),
        "deadlines must still be open at tick 4"
    );
    assert_eq!(
        x1[4],
        (false, false),
        "deadlines must fire exactly at tick 5"
    );
    assert_eq!(
        x1[5],
        (false, false),
        "deadlines must stay expired/resolved"
    );
}

#[test]
fn wealth_inflation_activity_and_account_bounds_hold_for_populated_run() {
    let mut world = populated_world(730, |config| {
        config.simulation.scheduler.agent_actions_per_tick = 64;
        config.simulation.scheduler.max_actions_per_agent_per_tick = 1;
        config
            .simulation
            .scheduler
            .max_actions_per_archetype_per_tick = 64;
        config.simulation.scheduler.max_actions_per_venue_per_tick = 64;
        config.simulation.scheduler.fairness_window_ticks = 20;
    });
    let start_supply = money_supply(&world);
    for _ in 0..24 {
        world.advance_ticks(1);
    }
    let end_supply = money_supply(&world);
    assert_eq!(start_supply.conservation_residual_cents, 0);
    assert_eq!(end_supply.conservation_residual_cents, 0);
    assert_eq!(
        end_supply.total_cents, end_supply.external_net_inflow_cents,
        "supply must equal tracked external inflow"
    );
    let supply_growth_bps = if start_supply.total_cents > 0 {
        engine::valuation::mul_div_sat(
            end_supply
                .total_cents
                .saturating_sub(start_supply.total_cents),
            10_000,
            start_supply.total_cents,
        )
    } else {
        0
    };
    assert!(
        supply_growth_bps.abs() <= 1_000,
        "supply growth {supply_growth_bps} bps exceeds inflation bound"
    );
    assert_registry(&world, "populated 24-tick run", 96);
    assert_deadline_pipeline(&world, 24);

    // Wealth concentration bounds over non-retired profiles + active agents.
    let mut wealths = Vec::new();
    for profile in world.profiles.iter().filter(|profile| !profile.retired) {
        if let Some(fin) = world.agent_financials(&profile.id) {
            wealths.push(fin.net_worth_cents.max(0));
        }
    }
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        if let Some(fin) = world.agent_financials(&bot.actor_id) {
            wealths.push(fin.net_worth_cents.max(0));
        }
    }
    wealths.sort_unstable();
    let positive_sum: i128 = wealths.iter().map(|value| i128::from(*value)).sum();
    assert!(positive_sum > 0 && !wealths.is_empty());
    let count = i128::try_from(wealths.len()).unwrap_or(1);
    let gini_numerator: i128 = wealths
        .iter()
        .enumerate()
        .map(|(index, value)| {
            let i = i128::try_from(index).unwrap_or(0);
            (2 * i - count + 1) * i128::from(*value)
        })
        .sum();
    let gini_bps = i64::try_from(gini_numerator.saturating_mul(10_000) / (count * positive_sum))
        .unwrap_or(0)
        .clamp(0, 10_000);
    let top1 = i64::try_from(
        i128::from(*wealths.last().unwrap_or(&0)).saturating_mul(10_000) / positive_sum,
    )
    .unwrap_or(0)
    .clamp(0, 10_000);
    assert!(
        gini_bps <= 9_500,
        "wealth gini {gini_bps} bps exceeds bound"
    );
    assert!(top1 <= 8_000, "wealth top-1 share {top1} bps exceeds bound");

    // No stuck/starved agents: fairness counters and all archetypes/venues.
    let counters = world.bot_scheduler_counters();
    assert!(counters.total_actions > 0);
    assert_eq!(counters.starved, 0, "starvation slots present");
    assert_eq!(counters.late_skips, 0);
    assert_eq!(counters.fairness_violations, 0);
    assert!(counters.max_fairness_gap_ticks <= 20);
    for archetype in [
        "market_maker",
        "flipper",
        "sniper",
        "collector_fund",
        "whale",
        "casual_cohort",
        "unboxer_alchemist",
        "analyst",
    ] {
        assert!(
            world
                .bot_scheduler_metrics()
                .archetype_totals(archetype)
                .successful
                > 0,
            "archetype {archetype} made no successful progress"
        );
    }
    for venue in [
        BotVenue::Market,
        BotVenue::Vault,
        BotVenue::Exchange,
        BotVenue::Otc,
        BotVenue::Quiet,
        BotVenue::Wanted,
        BotVenue::Lots,
        BotVenue::Predictions,
        BotVenue::Circle,
        BotVenue::Craft,
        BotVenue::Armory,
    ] {
        assert!(
            world.bot_scheduler_metrics().venue_totals(venue).successful > 0,
            "venue {} made no successful progress",
            venue.as_str()
        );
    }
    let active_actors: BTreeSet<&str> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| bot.actor_id.as_str())
        .collect();
    assert_eq!(
        active_actors.len(),
        world
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active())
            .count(),
        "active agents must own isolated actor accounts"
    );
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        assert!(
            world.venue_accounts.accounts.contains_key(&bot.actor_id),
            "active bot `{}` lacks isolated venue account",
            bot.id
        );
    }
    assert!(
        world
            .market
            .orders
            .values()
            .filter(|order| order.status.is_open())
            .all(|order| !world.firm_actor_is_inactive(&order.owner_id)),
        "inactive actors must hold no open orders"
    );
    assert!(
        world
            .credit
            .accounts
            .iter()
            .all(|(actor, account)| account.loan.is_none() || !world.firm_actor_is_inactive(actor)),
        "inactive actors must hold no open credit loans"
    );
}

#[test]
fn disabled_config_flags_leave_clean_snapshot_and_state() {
    let mut world = populated_world(730, |config| {
        config.simulation.agent_business.enabled = false;
        config.credit.interbank.enabled = false;
        config.credit.insurance.enabled = false;
        config.simulation.game_demand.enabled = false;
        config.simulation.narratives_enabled = false;
        config.simulation.rfq.enabled = false;
        config.simulation.stream.enabled = false;
        config.simulation.telemetry.enabled = false;
        config.simulation.scenario.enabled = false;
        config.simulation.order_profile.advanced_orders_enabled = false;
        config.simulation.order_profile.pegged_orders_enabled = false;
        config.simulation.order_profile.stop_orders_enabled = false;
        config.simulation.order_profile.trailing_stop_enabled = false;
    });
    let profile = funded_profile(&mut world, "Disabled Flags");
    let before = money_supply(&world);
    for _ in 0..6 {
        world.advance_ticks(1);
    }
    let after = money_supply(&world);
    assert_eq!(after.conservation_residual_cents, 0);
    assert_eq!(before.total_cents, after.total_cents, "no faucet bleed");
    assert_registry(&world, "disabled flags", 96);
    let snapshot = world.to_snapshot_value().expect("snapshot");
    assert!(
        snapshot["credit"].get("interbank").is_none(),
        "disabled interbank persisted state: {}",
        snapshot["credit"]
    );
    assert!(
        snapshot["credit"].get("insurance").is_none(),
        "disabled insurance persisted state"
    );
    assert!(
        snapshot
            .get("economy")
            .and_then(|economy| economy.get("business"))
            .is_none(),
        "disabled business persisted state"
    );
    assert!(
        snapshot["leagues"].get("narratives").is_none(),
        "disabled narratives persisted state"
    );
    assert!(
        snapshot.get("games").is_none(),
        "disabled game demand persisted state"
    );
    assert!(world.credit.interbank.is_empty());
    assert!(world.credit.insurance.is_empty());
    assert!(world.economy.business.is_empty());
    // Disabled command surfaces reject without mutating tracked state.
    let bot = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active())
        .cloned()
        .expect("active bot");
    let attempted = world.charge_agent_operating_cost(&bot.actor_id, world.world_time_ms);
    assert!(matches!(attempted, Err(WorldError::BusinessDisabled)));
    assert_eq!(money_supply(&world).total_cents, after.total_cents);
    assert!(
        world.profile(&profile).is_some(),
        "profile retained under disabled config"
    );
}
