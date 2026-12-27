//! Stress scenarios: a scripted accumulation/dump (corner/manipulation price
//! impact) and a scripted Vault buyback flood (intake state cycle).
//! These scenarios inject no HTTP and use the same pure engine entry points as
//! the server.

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use engine::market::requests::OrderRequest;
use engine::vault::{BuybackLineRequest, BuybackRequest, IntakeState};
use engine::world::{World, initialize_new_world};

use super::StressMetrics;
use crate::harness::invariants::{
    HARNESS_INVARIANT_SAMPLE_LIMIT, HarnessInvariantMetrics, assert_harness_invariants,
    check_deep_invariants,
};

const T0: i64 = 7 * 86_400_000 * 1000;

fn new_world(catalog: &Catalog, content: &ContentBundle) -> Result<World, String> {
    let config = content.config.clone();
    initialize_new_world(catalog, content, &config, super::HARNESS_SEED, T0)
        .map_err(|err| err.to_string())
}

fn fvm(world: &World, sku: &str) -> i64 {
    world
        .quote(sku, None)
        .map_or(0, |quote| quote.reference_price_cents)
}

fn impact_bps(before: i64, after: i64) -> i64 {
    if before <= 0 {
        0
    } else {
        engine::valuation::mul_div_sat(after.saturating_sub(before), 10_000, before)
    }
}

fn find_ask_sku(world: &World, profile: &str) -> Option<String> {
    let mut candidates: Vec<String> = world.bots.hot_skus.clone();
    if candidates.is_empty() {
        candidates = world.catalog.skus.keys().take(80).cloned().collect();
    }
    for sku in candidates
        .into_iter()
        .chain(world.catalog.skus.keys().cloned())
    {
        let Ok(book) = world.order_book(&sku, Some(profile), 3) else {
            continue;
        };
        if let Some(best_ask) = book.best_ask_cents {
            let price = best_ask.max(1);
            let cash = world.owner_available_cash(profile);
            if price.saturating_mul(2) <= cash {
                return Some(sku);
            }
        }
    }
    None
}

fn run_corner(
    catalog: &Catalog,
    content: &ContentBundle,
    difficulty: Difficulty,
) -> Result<(Option<String>, i64, i64, World), String> {
    let mut world = new_world(catalog, content)?;
    let profile = world
        .create_profile("Corner Script", difficulty, None, T0)
        .map_err(|err| err.to_string())?
        .id;
    world.advance_ticks(24);
    let Some(sku) = find_ask_sku(&world, &profile) else {
        return Ok((None, 0, 0, world));
    };
    let before = fvm(&world, &sku);
    let preview_request = OrderRequest {
        kind: "market".to_string(),
        side: "buy".to_string(),
        sku: sku.clone(),
        qty: 5,
        ..OrderRequest::default()
    };
    let Ok(preview) = world.preview_order(&profile, &preview_request) else {
        return Ok((Some(sku), 0, 0, world));
    };
    let qty = preview.immediate_fill_qty.min(5);
    if qty == 0 {
        return Ok((Some(sku), 0, 0, world));
    }
    let Some(confirm) = preview.confirm_price_cents else {
        return Ok((Some(sku), 0, 0, world));
    };
    let buy_request = OrderRequest {
        qty: i64::try_from(qty).unwrap_or(1),
        max_price_per_unit_cents: Some(confirm),
        ..preview_request
    };
    let Ok(outcome) = world.place_order(&profile, &buy_request, world.world_time_ms) else {
        return Ok((Some(sku), 0, 0, world));
    };
    let after_buy = fvm(&world, &sku);
    let entry_impact = impact_bps(before, after_buy);
    let _ = outcome;
    world.advance_ticks(7);
    let sell_preview_request = OrderRequest {
        kind: "market".to_string(),
        side: "sell".to_string(),
        sku: sku.clone(),
        qty: i64::try_from(qty).unwrap_or(1),
        ..OrderRequest::default()
    };
    let exit_impact = if let Ok(preview) = world.preview_order(&profile, &sell_preview_request)
        && preview.immediate_fill_qty > 0
        && let Some(confirm) = preview.confirm_price_cents
    {
        let sell_request = OrderRequest {
            min_price_per_unit_cents: Some(confirm),
            ..sell_preview_request
        };
        if world
            .place_order(&profile, &sell_request, world.world_time_ms)
            .is_err()
        {
            // Exit failed (e.g. illiquid); report the current mark impact.
        }
        impact_bps(before, fvm(&world, &sku))
    } else {
        impact_bps(before, fvm(&world, &sku))
    };
    Ok((Some(sku), entry_impact, exit_impact, world))
}

#[allow(clippy::too_many_lines, clippy::type_complexity)]
fn run_flood(
    catalog: &Catalog,
    content: &ContentBundle,
    difficulty: Difficulty,
) -> Result<(Option<String>, u64, bool, Vec<String>, String, World), String> {
    let mut world = new_world(catalog, content)?;
    let profile = world
        .create_profile("Flood Script", difficulty, None, T0)
        .map_err(|err| err.to_string())?
        .id;
    world.advance_ticks(1);
    let is_open = |sku: &str| {
        world
            .vault
            .skus
            .get(sku)
            .is_none_or(|state| state.intake_state == IntakeState::Open)
    };
    let pick = |require_gap: bool| {
        world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| {
                meta.stackable && world.vault_stock_units(sku) > 0 && is_open(sku)
            })
            .filter(|(sku, _)| {
                !require_gap || world.vault_hard_cap_units(sku) > world.vault_stock_units(sku)
            })
            .min_by_key(|(sku, meta)| {
                let stock = world.vault_stock_units(sku);
                let hard = world.vault_hard_cap_units(sku);
                (
                    hard.saturating_sub(stock),
                    stock,
                    meta.seed_price_cents.max(0),
                    (*sku).clone(),
                )
            })
            .map(|(sku, _)| sku.clone())
    };
    let sku = pick(true).or_else(|| pick(false));
    let Some(sku) = sku else {
        return Ok((None, 0, false, Vec::new(), "open".to_string(), world));
    };
    let basis = world
        .catalog
        .sku(&sku)
        .map_or(0, |meta| meta.seed_price_cents.max(0))
        .saturating_mul(120);
    world
        .mint_stack(&profile, &sku, 120, basis, "harness", None, None)
        .map_err(|err| err.to_string())?;
    let mut states: Vec<String> = Vec::new();
    let record = |world: &World, states: &mut Vec<String>| {
        let current = world
            .vault
            .skus
            .get(&sku)
            .map_or(IntakeState::Open, |state| state.intake_state)
            .as_str()
            .to_string();
        if states.last() != Some(&current) {
            states.push(current);
        }
    };
    record(&world, &mut states);
    let mut units_sold = 0u64;
    let mut full_reached = false;
    for _ in 0..10 {
        let request = BuybackRequest {
            items: vec![BuybackLineRequest {
                instance_id: None,
                sku: Some(sku.clone()),
                qty: Some(5),
                stack_id: None,
            }],
        };
        match world.execute_buyback(&profile, &request, world.world_time_ms) {
            Ok(result) => {
                units_sold = units_sold
                    .saturating_add(result.sold_stacks.iter().map(|line| line.qty).sum::<u64>());
            }
            Err(err) => {
                if err.code() == "vault_intake_full" {
                    full_reached = true;
                }
                break;
            }
        }
        world.advance_ticks(1);
        record(&world, &mut states);
        if states.last().is_some_and(|state| state == "full") {
            full_reached = true;
            break;
        }
        if world
            .vault
            .category_states
            .get(
                world
                    .catalog
                    .sku(&sku)
                    .map_or("", |meta| meta.category.as_str()),
            )
            .is_some_and(|state| *state == IntakeState::Full)
        {
            full_reached = true;
            break;
        }
    }
    world.advance_ticks(24);
    record(&world, &mut states);
    let final_state = world
        .vault
        .skus
        .get(&sku)
        .map_or(IntakeState::Open, |state| state.intake_state)
        .as_str()
        .to_string();
    for profile_entry in &world.profiles {
        if profile_entry.balances.market_cents < 0 || profile_entry.balances.vault_cents < 0 {
            return Err("flood scenario produced negative balance".to_string());
        }
    }
    Ok((
        Some(sku),
        units_sold,
        full_reached,
        states,
        final_state,
        world,
    ))
}

/// Runs corner and flood stress scenarios for one difficulty.
///
/// # Errors
///
/// Returns an error when invariants fail or world setup fails.
pub fn run_stress_scenarios(
    catalog: &Catalog,
    content: &ContentBundle,
    difficulty: Difficulty,
    _seed: u64,
) -> Result<StressMetrics, String> {
    let (corner_sku, corner_entry_impact_bps, corner_exit_impact_bps, corner_world) =
        run_corner(catalog, content, difficulty)?;
    let mut invariants: HarnessInvariantMetrics = assert_harness_invariants(
        &corner_world,
        "stress corner",
        HARNESS_INVARIANT_SAMPLE_LIMIT,
    )?;
    let (
        flood_sku,
        flood_units_sold,
        flood_full_reached,
        flood_states_seen,
        flood_final_state,
        flood_world,
    ) = run_flood(catalog, content, difficulty)?;
    let flood_invariants: HarnessInvariantMetrics =
        assert_harness_invariants(&flood_world, "stress flood", HARNESS_INVARIANT_SAMPLE_LIMIT)?;
    invariants.merge(&flood_invariants);
    let _ = check_deep_invariants(&corner_world, "stress corner")?;
    let _ = check_deep_invariants(&flood_world, "stress flood")?;
    Ok(StressMetrics {
        difficulty: difficulty.as_str().to_string(),
        corner_sku,
        corner_entry_impact_bps,
        corner_exit_impact_bps,
        flood_sku,
        flood_units_sold,
        flood_full_reached,
        flood_states_seen,
        flood_final_state,
        invariants,
    })
}
