//! Deterministic randomized command harness and replay invariants.

use domain::rng::StreamRng;
use engine::invariants::{InvariantScope, check_world};
use engine::market::requests::OrderRequest;
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, sku_quote,
};
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedFulfillRequest};
use engine::world::World;

use super::support::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
struct RandomHarnessStats {
    operations: u64,
    market_fills: u64,
    orders_placed: u64,
    cancels: u64,
    checkouts: u64,
    buybacks: u64,
    wanted_fills: u64,
    invariant_checks: u64,
    invariant_samples: u64,
}

fn run_randomized_command_harness(world: &mut World) -> RandomHarnessStats {
    let sku = "sticker-103_stack".to_string();
    ensure_house_stack(world, &sku, 4);
    let alice = funded_profile(world, "Random Alice");
    let bob = funded_profile(world, "Random Bob");
    let carol = funded_profile(world, "Random Carol");
    for (owner, qty) in [(&alice, 30), (&bob, 30), (&carol, 20)] {
        world
            .mint_stack(owner, &sku, qty, 100, "test_seed", None, None)
            .expect("random seed stack");
    }
    world
        .create_vault_promo(
            &sku,
            "scheduled",
            5_000,
            500,
            world.world_time_ms,
            world.world_time_ms + DAY,
        )
        .expect("random promo");
    let actors = [alice, bob, carol];
    let mut rng = StreamRng::from_seed(0xC0FF_EE37);
    let mut stats = RandomHarnessStats::default();
    for op_index in 0..24_u64 {
        let actor = actors[rng.pick_index(actors.len()).expect("actor")].clone();
        let ticks = rng.below(3);
        if ticks > 0 {
            world.advance_ticks(ticks);
        }
        let mut choice = rng.below(14);
        if op_index == 5 {
            choice = 12;
        }
        let now = world.world_time_ms;
        match choice {
            0..=2 => {
                let reference = world
                    .quote(&sku, None)
                    .map_or(1_000, |quote| quote.reference_price_cents.max(1));
                let request = OrderRequest {
                    kind: "market".to_string(),
                    side: "buy".to_string(),
                    sku: sku.clone(),
                    qty: 1,
                    max_price_per_unit_cents: Some(reference.saturating_mul(2).max(1)),
                    ..OrderRequest::default()
                };
                if let Ok(preview) = world.preview_order(&actor, &request)
                    && preview.immediate_fill_qty > 0
                    && let Some(confirm) = preview.confirm_price_cents
                {
                    let filled = world.place_order(
                        &actor,
                        &OrderRequest {
                            max_price_per_unit_cents: Some(confirm),
                            ..request
                        },
                        now,
                    );
                    if filled.is_ok_and(|outcome| !outcome.trades.is_empty()) {
                        stats.market_fills += 1;
                    }
                }
            }
            3..=4 => {
                let reference = world
                    .quote(&sku, None)
                    .map_or(1_000, |quote| quote.reference_price_cents.max(1));
                let request = OrderRequest {
                    kind: "market".to_string(),
                    side: "sell".to_string(),
                    sku: sku.clone(),
                    qty: 1,
                    min_price_per_unit_cents: Some(1),
                    ..OrderRequest::default()
                };
                if let Ok(preview) = world.preview_order(&actor, &request)
                    && preview.immediate_fill_qty > 0
                    && let Some(confirm) = preview.confirm_price_cents
                {
                    let filled = world.place_order(
                        &actor,
                        &OrderRequest {
                            min_price_per_unit_cents: Some(confirm.min(reference.max(1))),
                            ..request
                        },
                        now,
                    );
                    if filled.is_ok_and(|outcome| !outcome.trades.is_empty()) {
                        stats.market_fills += 1;
                    }
                }
            }
            5..=6 => {
                let reference = world
                    .quote(&sku, None)
                    .map_or(1_000, |quote| quote.reference_price_cents.max(1));
                let price = reference.saturating_mul(2).max(2);
                if world
                    .place_order(
                        &actor,
                        &OrderRequest {
                            kind: "limit".to_string(),
                            side: "sell".to_string(),
                            sku: sku.clone(),
                            price_cents: Some(price),
                            qty: 1,
                            ..OrderRequest::default()
                        },
                        now,
                    )
                    .is_ok()
                {
                    stats.orders_placed += 1;
                }
            }
            7..=8 => {
                let reference = world
                    .quote(&sku, None)
                    .map_or(1_000, |quote| quote.reference_price_cents.max(1));
                let price = (reference / 4).max(1);
                if world
                    .place_order(
                        &actor,
                        &OrderRequest {
                            kind: "limit".to_string(),
                            side: "buy".to_string(),
                            sku: sku.clone(),
                            price_cents: Some(price),
                            qty: 1,
                            ..OrderRequest::default()
                        },
                        now,
                    )
                    .is_ok()
                {
                    stats.orders_placed += 1;
                }
            }
            9 => {
                let owned: Vec<String> = world
                    .market
                    .orders
                    .values()
                    .filter(|order| order.owner_id == actor && order.status.is_open())
                    .map(|order| order.id.clone())
                    .collect();
                if let Some(index) = rng.pick_index(owned.len())
                    && world.cancel_order(&actor, &owned[index], now).is_ok()
                {
                    stats.cancels += 1;
                }
            }
            10..=11 => {
                if let Ok(quote) = sku_quote(world, &sku, Some(&actor))
                    && quote.sale_cents > 0
                {
                    let request = CheckoutRequest {
                        items: vec![CheckoutLineRequest {
                            instance_id: None,
                            sku: Some(sku.clone()),
                            qty: Some(1),
                            expected_unit_price_cents: Some(quote.sale_cents),
                        }],
                        expected_total_cents: Some(quote.sale_cents),
                        accept_changed: true,
                    };
                    if world.execute_checkout(&actor, &request, now).is_ok() {
                        stats.checkouts += 1;
                    }
                }
            }
            12 => {
                let owned: Vec<(String, String)> = world
                    .owned_stacks(&actor)
                    .into_iter()
                    .filter(|stack| stack.qty > 0 && stack.unlock_at_ms.is_none_or(|ts| ts <= now))
                    .map(|stack| (stack.id.clone(), stack.sku.clone()))
                    .collect();
                if let Some(index) = rng.pick_index(owned.len()) {
                    let (stack_id, sku) = owned[index].clone();
                    let request = BuybackRequest {
                        items: vec![BuybackLineRequest {
                            instance_id: None,
                            sku: Some(sku),
                            qty: Some(1),
                            stack_id: Some(stack_id),
                        }],
                    };
                    if let Ok(executed) = world.execute_buyback(&actor, &request, now)
                        && executed
                            .sold_stacks
                            .iter()
                            .map(|line| line.qty)
                            .sum::<u64>()
                            > 0
                    {
                        stats.buybacks += 1;
                    }
                }
            }
            _ => {
                let reference = world
                    .quote(&sku, None)
                    .map_or(1_000, |quote| quote.reference_price_cents.max(1));
                if let Ok(ad) = world.create_wanted_ad(
                    &actor,
                    &WantedAdRequest {
                        criteria: WantedCriteria {
                            sku: Some(sku.clone()),
                            ..WantedCriteria::default()
                        },
                        quantity: 1,
                        price_per_unit_cents: reference.saturating_mul(2).max(1),
                        partial_fill: false,
                        duration_ms: Some(DAY),
                        title: "Random wanted".to_string(),
                    },
                    now,
                ) {
                    let seller = actors
                        .iter()
                        .find(|candidate| **candidate != actor)
                        .expect("other actor")
                        .clone();
                    if world
                        .fulfill_wanted_ad(
                            &seller,
                            &ad.id,
                            &WantedFulfillRequest {
                                instance_ids: Vec::new(),
                                stacks: vec![StackLine {
                                    sku: sku.clone(),
                                    qty: 1,
                                }],
                            },
                            now,
                        )
                        .is_ok()
                    {
                        stats.wanted_fills += 1;
                    }
                }
            }
        }
        stats.operations += 1;
        if !op_index.is_multiple_of(2) || op_index + 1 == 24 {
            let mut scope = InvariantScope::explicit([sku.clone()]);
            scope.check_ledger_storage = false;
            let report = check_world(world, &scope);
            if !report.passed() {
                let failures: Vec<String> = report
                    .checks
                    .iter()
                    .filter(|check| !check.passed)
                    .map(|check| format!("{}: {:?}", check.id, check.failure))
                    .collect();
                panic!(
                    "random operation {op_index} choice {choice} failed invariants: {failures:?}"
                );
            }
            stats.invariant_checks += 1;
            stats.invariant_samples = stats.invariant_samples.saturating_add(report.total_samples);
        }
    }
    stats
}

#[test]
fn randomized_command_harness_preserves_invariants_and_replays_deterministically() {
    let (mut world_a, catalog_a, content_a) = enabled_world_with(738, small_population_config);
    let (mut world_b, _, _) = enabled_world_with(738, small_population_config);
    let stats_a = run_randomized_command_harness(&mut world_a);
    let stats_b = run_randomized_command_harness(&mut world_b);
    assert_eq!(stats_a, stats_b, "replay must execute identical commands");
    assert_eq!(stats_a.operations, 24);
    assert!(
        stats_a.market_fills > 0
            && stats_a.orders_placed > 0
            && stats_a.cancels > 0
            && stats_a.checkouts > 0
            && stats_a.buybacks > 0
            && stats_a.wanted_fills > 0,
        "random harness must exercise fills/orders/cancels/vault/buyback/wanted: {stats_a:?}"
    );
    let snapshot_a = world_a.to_snapshot_value().expect("snapshot a");
    let snapshot_b = world_b.to_snapshot_value().expect("snapshot b");
    assert_eq!(
        snapshot_a, snapshot_b,
        "deterministic replay snapshots match"
    );
    let decoded = World::from_snapshot_value(snapshot_a.clone()).expect("decode snapshot");
    assert_eq!(
        decoded.to_snapshot_value().expect("re-encode decoded"),
        snapshot_a,
        "snapshot round-trip must preserve state"
    );
    let mut loaded = decoded;
    loaded
        .hydrate_loaded_snapshot(&catalog_a, &content_a)
        .expect("hydrate snapshot");
    assert_eq!(loaded.economy, world_a.economy);
    assert_eq!(loaded.supply_ledger, world_a.supply_ledger);
    assert_eq!(loaded.market.orders, world_a.market.orders);
    assert_eq!(loaded.inventory.instances, world_a.inventory.instances);
    assert_eq!(loaded.inventory.stacks, world_a.inventory.stacks);
    assert_eq!(loaded.vault.promos, world_a.vault.promos);
    assert_eq!(loaded.credit, world_a.credit);
    assert_eq!(loaded.wanted, world_a.wanted);
    assert_eq!(loaded.lots, world_a.lots);
    assert_eq!(loaded.tape, world_a.tape);
    assert_scope_ok_with(&loaded, "snapshot roundtrip", 8);
    assert_scope_ok_with(&world_a, "random final world", 8);
    eprintln!(
        "randomized account-liquidity harness: ops={} fills={} orders={} cancels={} checkouts={} buybacks={} wanted_fills={} invariant_checks={} samples={}",
        stats_a.operations,
        stats_a.market_fills,
        stats_a.orders_placed,
        stats_a.cancels,
        stats_a.checkouts,
        stats_a.buybacks,
        stats_a.wanted_fills,
        stats_a.invariant_checks,
        stats_a.invariant_samples
    );
}
