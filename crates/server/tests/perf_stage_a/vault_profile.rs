use std::collections::BTreeMap;
use std::hint::black_box;
use std::time::{Duration, Instant};

use domain::enums::{Difficulty, TradePlatform};

use super::support::*;

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn perf_stage_a_vault_components_200_ticks() {
    const VAULT_TICKS: usize = 200;
    const QUOTE_CALLS: usize = 500;
    const PREVIEW_CALLS: usize = 200;
    const BUYBACK_CALLS: usize = 100;

    let overall_start = Instant::now();
    let mut world = load_world();
    let active_agents = world.active_agent_count();
    assert!(
        active_agents >= 1_000,
        "seed 730 full config should seed at least 1000 active agents, got {active_agents}"
    );
    let profile = world
        .create_profile("Stage A Trader", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    println!("perf_stage_a_vault: seed=730 active_agents={active_agents} ticks={VAULT_TICKS}");

    let ticks_before = world.ticks_processed;
    for tick in 0..VAULT_TICKS {
        let summary = world.advance_ticks(1);
        assert_eq!(summary.ticks, 1, "tick {tick}");
    }
    assert_eq!(
        world.ticks_processed,
        ticks_before.saturating_add(u64::try_from(VAULT_TICKS).unwrap_or(u64::MAX)),
        "all {VAULT_TICKS} ticks must be processed"
    );

    let (bot_id, actor_id) = world
        .bots
        .bots
        .iter()
        .find(|(_, bot)| bot.is_active())
        .map(|(bot_id, bot)| (bot_id.clone(), bot.actor_id.clone()))
        .expect("expected at least one active bot");
    let sku = world
        .catalog
        .skus
        .iter()
        .find_map(|(sku, meta)| {
            if !meta.stackable
                || meta.category == "cases_capsules"
                || meta.category == "keys"
                || !world.is_sku_tradable(sku)
            {
                return None;
            }
            let quote = engine::vault::pricing::sku_quote(&world, sku, None).ok()?;
            (quote.sale_cents > 0).then(|| sku.clone())
        })
        .expect("expected at least one tradable stackable SKU with a positive quote");
    println!(
        "perf_stage_a_vault: selected_bot_id={bot_id} selected_actor_id={actor_id} selected_sku={sku}"
    );

    for _ in 0..10 {
        let warm = engine::vault::pricing::sku_quote(&world, &sku, None);
        black_box(warm.expect("sku_quote warmup"));
    }
    let mut quote_durations: Vec<Duration> = Vec::with_capacity(QUOTE_CALLS);
    let mut last_quote_sale_cents = 0_i64;
    for call in 0..QUOTE_CALLS {
        let start = Instant::now();
        let result = engine::vault::pricing::sku_quote(&world, &sku, None);
        let elapsed = start.elapsed();
        let quote = black_box(result)
            .unwrap_or_else(|err| panic!("sku_quote failed for {sku} call {call}: {err:?}"));
        last_quote_sale_cents = quote.sale_cents;
        quote_durations.push(elapsed);
    }
    assert!(
        last_quote_sale_cents > 0,
        "sku_quote sale_cents must stay positive for {sku}"
    );
    report_component_times("sku_quote", &quote_durations, &format!("sku={sku}"));

    let checkout_request = engine::vault::CheckoutRequest {
        items: vec![engine::vault::CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: true,
    };
    for _ in 0..5 {
        let warm = world.preview_checkout(&actor_id, &checkout_request);
        let _ = black_box(warm);
    }
    let mut preview_durations: Vec<Duration> = Vec::with_capacity(PREVIEW_CALLS);
    let mut preview_ok = 0_usize;
    let mut preview_errors = 0_usize;
    let mut preview_error: Option<String> = None;
    for _call in 0..PREVIEW_CALLS {
        let start = Instant::now();
        let result = world.preview_checkout(&actor_id, &checkout_request);
        let elapsed = start.elapsed();
        match black_box(result) {
            Ok(preview) => {
                preview_ok += 1;
                black_box(preview);
                preview_durations.push(elapsed);
            }
            Err(err) => {
                preview_errors += 1;
                if preview_error.is_none() {
                    preview_error = Some(format!("{err:?}"));
                }
            }
        }
    }
    assert!(
        preview_ok > 0,
        "preview_checkout returned Err for all {PREVIEW_CALLS} calls: {}",
        preview_error.unwrap_or_default()
    );
    report_component_times(
        "preview_checkout",
        &preview_durations,
        &format!("actor={actor_id} sku={sku} ok_count={preview_ok} error_count={preview_errors}"),
    );

    let buyback_stack_sku = world
        .inventory
        .stacks
        .values()
        .find(|stack| {
            stack.owner_id == actor_id
                && stack.qty > 0
                && !stack.is_collateral()
                && !stack.is_locked_for(world.world_time_ms, TradePlatform::NonMarket)
        })
        .map(|stack| stack.sku.clone());
    if let Some(stack_sku) = buyback_stack_sku {
        let buyback_request = engine::vault::BuybackRequest {
            items: vec![engine::vault::BuybackLineRequest {
                instance_id: None,
                sku: Some(stack_sku.clone()),
                qty: Some(1),
                stack_id: None,
            }],
        };
        for _ in 0..5 {
            let warm = world.preview_buyback(&actor_id, &buyback_request);
            let _ = black_box(warm);
        }
        let mut buyback_durations: Vec<Duration> = Vec::with_capacity(BUYBACK_CALLS);
        let mut buyback_ok = 0_usize;
        let mut buyback_errors = 0_usize;
        let mut buyback_error: Option<String> = None;
        for _call in 0..BUYBACK_CALLS {
            let start = Instant::now();
            let result = world.preview_buyback(&actor_id, &buyback_request);
            let elapsed = start.elapsed();
            match black_box(result) {
                Ok(preview) => {
                    buyback_ok += 1;
                    black_box(preview);
                    buyback_durations.push(elapsed);
                }
                Err(err) => {
                    buyback_errors += 1;
                    if buyback_error.is_none() {
                        buyback_error = Some(format!("{err:?}"));
                    }
                }
            }
        }
        assert!(
            buyback_ok > 0,
            "preview_buyback returned Err for all {BUYBACK_CALLS} calls: {}",
            buyback_error.as_deref().unwrap_or("none")
        );
        report_component_times(
            "preview_buyback",
            &buyback_durations,
            &format!(
                "actor={actor_id} stack_sku={stack_sku} ok_count={buyback_ok} error_count={buyback_errors} first_err={}",
                buyback_error.as_deref().unwrap_or("none")
            ),
        );
    } else {
        println!(
            "perf_stage_a_vault: component=preview_buyback skipped=no_owned_unlocked_stack actor={actor_id}"
        );
    }

    let elapsed = overall_start.elapsed();
    println!("perf_stage_a_vault: total_elapsed_ms={:.3}", to_ms(elapsed));
}

#[test]
#[ignore = "release performance benchmark; run with --ignored --nocapture"]
#[allow(clippy::too_many_lines)]
fn perf_stage_a_vault_inner_profile_200_ticks() {
    use std::collections::BTreeSet;

    use domain::enums::{Venue, Wallet};
    use engine::economy::post_transfer;
    use engine::ledger::LedgerKind;
    use engine::market::OrderSide;

    const PROFILE_TICKS: usize = 200;
    const READS: usize = 100;
    const CLONES: usize = 50;
    const MUTS: usize = 50;
    const EXECUTIONS: usize = 20;

    let overall_start = Instant::now();
    let mut world = load_world();
    let active_agents = world.active_agent_count();
    assert!(
        active_agents >= 1_000,
        "seed 730 full config should seed at least 1000 active agents, got {active_agents}"
    );
    let profile = world
        .create_profile("Stage A Audit Trader", Difficulty::Standard, None, T0)
        .expect("profile");
    world.last_clock_real_ms = T0;
    world
        .select_session(&profile.id, false, T0)
        .expect("active session");
    let ticks_before = world.ticks_processed;
    for tick in 0..PROFILE_TICKS {
        let summary = world.advance_ticks(1);
        assert_eq!(summary.ticks, 1, "tick {tick}");
    }
    assert_eq!(
        world.ticks_processed,
        ticks_before.saturating_add(u64::try_from(PROFILE_TICKS).unwrap_or(u64::MAX))
    );
    let now_ms = world.world_time_ms;
    println!(
        "perf_stage_a_profile: seed=730 active_agents={active_agents} ticks={PROFILE_TICKS} catalog_skus={} market_seeds={} market_skus={} market_orders={} vault_skus={} vault_stock_units={} vault_category_states={} inv_instances={} inv_stacks={} ledger_skus={} ledger_unique={} tape_entries={} bots={}",
        world.catalog.skus.len(),
        world.market.seeds.len(),
        world.market.skus.len(),
        world.market.orders.len(),
        world.vault.skus.len(),
        world.vault.stock_units.len(),
        world.vault.category_states.len(),
        world.inventory.instances.len(),
        world.inventory.stacks.len(),
        world.supply_ledger.skus.len(),
        world.supply_ledger.unique_instances.len(),
        world.tape.entries.len(),
        world.bots.bots.len(),
    );

    let (bot_id, actor_id) = world
        .bots
        .bots
        .iter()
        .find(|(_, bot)| bot.is_active())
        .map(|(bot_id, bot)| (bot_id.clone(), bot.actor_id.clone()))
        .expect("expected at least one active bot");
    let sku = world
        .catalog
        .skus
        .iter()
        .find_map(|(sku, meta)| {
            if !meta.stackable
                || meta.category == "cases_capsules"
                || meta.category == "keys"
                || !world.is_sku_tradable(sku)
            {
                return None;
            }
            let quote = engine::vault::pricing::sku_quote(&world, sku, None).ok()?;
            (quote.sale_cents > 0).then(|| sku.clone())
        })
        .expect("expected at least one tradable stackable SKU with a positive quote");
    let category = world
        .catalog
        .sku(&sku)
        .expect("selected SKU exists")
        .category
        .clone();
    let sale_cents = engine::vault::pricing::sku_quote(&world, &sku, None)
        .expect("selected quote")
        .sale_cents;
    println!(
        "perf_stage_a_profile: selected_bot_id={bot_id} selected_actor_id={actor_id} selected_sku={sku} category={category} sale_cents={sale_cents}"
    );

    let checkout_request = engine::vault::CheckoutRequest {
        items: vec![engine::vault::CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: true,
    };

    bench_profile_call("vault_all_category_statuses", READS, "", || {
        world.vault_all_category_statuses()
    });
    bench_profile_call(
        "vault_category_cap_status",
        READS,
        &format!("category={category}"),
        || world.vault_category_cap_status(&category),
    );
    bench_profile_call(
        "vault_category_state",
        READS,
        &format!("category={category}"),
        || world.vault_category_state(&category),
    );
    bench_profile_call(
        "supply_owner_bucket_agent",
        READS,
        &format!("actor={actor_id}"),
        || world.supply_owner_bucket(&actor_id),
    );
    bench_profile_call(
        "supply_ledger_clone",
        CLONES,
        &format!(
            "skus={} unique={}",
            world.supply_ledger.skus.len(),
            world.supply_ledger.unique_instances.len()
        ),
        || world.supply_ledger.clone(),
    );
    bench_profile_call(
        "supply_ledger_deep_copy",
        CLONES,
        &format!(
            "skus={} unique={}",
            world.supply_ledger.skus.len(),
            world.supply_ledger.unique_instances.len()
        ),
        || {
            let mut ledger = world.supply_ledger.clone();
            ledger.make_mut().skus.len()
        },
    );
    bench_profile_call(
        "supply_ledger_deep_transfer",
        CLONES,
        &format!("sku={sku}"),
        || {
            let mut ledger = world.supply_ledger.clone();
            ledger.record_transfer(
                &sku,
                1,
                engine::inventory::SupplyOwnerBucket::House,
                engine::inventory::SupplyOwnerBucket::House,
                None,
            )
        },
    );
    bench_profile_call(
        "inventory_stacks_clone",
        20,
        &format!("stacks={}", world.inventory.stacks.len()),
        || world.inventory.stacks.clone(),
    );
    bench_profile_call(
        "inventory_stacks_clone_drop",
        20,
        &format!("stacks={}", world.inventory.stacks.len()),
        || {
            let backup = world.inventory.stacks.clone();
            let len = backup.len();
            black_box(&backup);
            len
        },
    );
    bench_profile_call("world_clone", CLONES, "", || world.clone());

    let mut inv_counts: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for instance in world.inventory.instances.values() {
        inv_counts.entry(instance.owner_id.clone()).or_default().0 += 1;
    }
    for stack in world.inventory.stacks.values() {
        inv_counts.entry(stack.owner_id.clone()).or_default().1 += 1;
    }
    let mut top_owners: Vec<(String, usize, usize)> = inv_counts
        .iter()
        .map(|(owner, (instances, stacks))| (owner.clone(), *instances, *stacks))
        .collect();
    top_owners.sort_by(|left, right| {
        (right.1 + right.2)
            .cmp(&(left.1 + left.2))
            .then_with(|| left.0.cmp(&right.0))
    });
    for (rank, (owner, instances, stacks)) in top_owners.iter().take(10).enumerate() {
        println!(
            "perf_stage_a_profile: inventory_owner_rank={} owner={owner} instances={instances} stacks={stacks}",
            rank + 1
        );
    }
    let mut sample_by_archetype: BTreeMap<String, String> = BTreeMap::new();
    for bot in world.bots.bots.values() {
        if bot.is_active() {
            sample_by_archetype
                .entry(bot.archetype.clone())
                .or_insert_with(|| bot.actor_id.clone());
        }
    }
    for (archetype, sample_actor) in &sample_by_archetype {
        let (instances, stacks) = inv_counts.get(sample_actor).copied().unwrap_or_default();
        bench_profile_call(
            "refresh_profile_inventory_fvm_sample",
            10,
            &format!(
                "archetype={archetype} actor={sample_actor} instances={instances} stacks={stacks}"
            ),
            || world.refresh_profile_inventory_fvm(sample_actor),
        );
    }
    bench_profile_call(
        "inventory_snapshot_actor",
        CLONES,
        &format!("actor={actor_id}"),
        || world.inventory_snapshot(&actor_id),
    );
    bench_profile_call(
        "refresh_profile_inventory_fvm_actor",
        CLONES,
        &format!("actor={actor_id}"),
        || world.refresh_profile_inventory_fvm(&actor_id),
    );
    bench_profile_call(
        "preview_checkout",
        READS,
        &format!("actor={actor_id} sku={sku}"),
        || world.preview_checkout(&actor_id, &checkout_request),
    );
    let buyback_stack_sku = world
        .inventory
        .stacks
        .values()
        .find(|stack| {
            stack.owner_id == actor_id
                && stack.qty > 0
                && !stack.is_collateral()
                && !stack.is_locked_for(world.world_time_ms, TradePlatform::NonMarket)
        })
        .map(|stack| stack.sku.clone());
    if let Some(stack_sku) = buyback_stack_sku {
        let buyback_request = engine::vault::BuybackRequest {
            items: vec![engine::vault::BuybackLineRequest {
                instance_id: None,
                sku: Some(stack_sku.clone()),
                qty: Some(1),
                stack_id: None,
            }],
        };
        bench_profile_call(
            "preview_buyback",
            READS,
            &format!("actor={actor_id} stack_sku={stack_sku}"),
            || world.preview_buyback(&actor_id, &buyback_request),
        );
    }
    let _ = world.ensure_vault_house_supply(&sku);
    bench_profile_call(
        "ensure_vault_house_supply",
        MUTS,
        &format!("sku={sku}"),
        || world.ensure_vault_house_supply(&sku),
    );
    let _ = world.refresh_vault_intake_sku(&sku, now_ms);
    bench_profile_call(
        "refresh_vault_intake_sku",
        MUTS,
        &format!("sku={sku}"),
        || world.refresh_vault_intake_sku(&sku, now_ms),
    );
    bench_profile_call(
        "refresh_vault_category_state",
        MUTS,
        &format!("category={category}"),
        || world.refresh_vault_category_state(&category),
    );
    bench_profile_call("record_venue_print", MUTS, &format!("sku={sku}"), || {
        world.record_venue_print(
            &sku,
            1,
            sale_cents,
            sale_cents,
            Venue::VaultBuyback,
            &actor_id,
            engine::vault::HOUSE_RETAIL_ACTOR,
            OrderSide::Sell,
            Vec::new(),
            0,
            now_ms,
        )
    });

    let checkout_actor = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .max_by_key(|bot| world.venue_balance(&bot.actor_id, Wallet::Vault))
        .map(|bot| bot.actor_id.clone())
        .expect("expected at least one active bot");
    let (checkout_actor_instances, checkout_actor_stacks) =
        inv_counts.get(&checkout_actor).copied().unwrap_or_default();
    println!(
        "perf_stage_a_profile: checkout_actor={checkout_actor} instances={checkout_actor_instances} stacks={checkout_actor_stacks}"
    );
    bench_profile_call(
        "refresh_profile_inventory_fvm_checkout_actor",
        10,
        &format!(
            "actor={checkout_actor} instances={checkout_actor_instances} stacks={checkout_actor_stacks}"
        ),
        || world.refresh_profile_inventory_fvm(&checkout_actor),
    );
    let mut checkout_balance = world.venue_balance(&checkout_actor, Wallet::Vault);
    if checkout_balance < 1_000_000_000 {
        checkout_balance = world.credit_venue_wallet(
            &checkout_actor,
            Wallet::Vault,
            10_000_000_000,
            LedgerKind::VaultPurchase,
            None,
            "Stage A audit top-up",
            now_ms,
        );
    }
    bench_profile_call(
        "stack_linear_find_nonmatch",
        20,
        &format!("stacks={}", world.inventory.stacks.len()),
        || {
            world
                .inventory
                .stacks
                .values()
                .find(|stack| {
                    stack.owner_id == checkout_actor
                        && stack.sku == sku
                        && stack.source == "vault"
                        && stack.effective_origin_source() == "vault"
                })
                .map(|stack| stack.id.clone())
        },
    );
    let mut checkout_choice: Option<(String, engine::vault::CheckoutRequest)> = None;
    let mut candidate_skus: Vec<(String, i64)> = Vec::new();
    for (candidate_sku, meta) in &world.catalog.skus {
        if !meta.stackable
            || meta.category == "cases_capsules"
            || meta.category == "keys"
            || !world.is_sku_tradable(candidate_sku)
        {
            continue;
        }
        let Ok(quote) = engine::vault::pricing::sku_quote(&world, candidate_sku, None) else {
            continue;
        };
        if quote.sale_cents <= 0
            || quote.sale_cents.saturating_mul(30) > checkout_balance
            || world.vault_purchasable_stock_units(candidate_sku) < 30
        {
            continue;
        }
        candidate_skus.push((candidate_sku.clone(), quote.sale_cents));
        if candidate_skus.len() >= 10 {
            break;
        }
    }
    for (candidate_sku, _) in &candidate_skus {
        let request = engine::vault::CheckoutRequest {
            items: vec![engine::vault::CheckoutLineRequest {
                instance_id: None,
                sku: Some(candidate_sku.clone()),
                qty: Some(1),
                expected_unit_price_cents: None,
            }],
            expected_total_cents: None,
            accept_changed: true,
        };
        let Ok(preview) = world.preview_checkout(&checkout_actor, &request) else {
            continue;
        };
        if preview.all_available && preview.sufficient && preview.total_cents > 0 {
            checkout_choice = Some((candidate_sku.clone(), request));
            break;
        }
    }
    if let Some((checkout_sku, request)) = checkout_choice {
        let warmup_ok = world
            .execute_checkout(&checkout_actor, &request, now_ms)
            .is_ok();
        if warmup_ok {
            let mut durations: Vec<Duration> = Vec::with_capacity(EXECUTIONS);
            let mut ok_count = 0_usize;
            let mut first_error: Option<String> = None;
            for _ in 0..EXECUTIONS {
                let start = Instant::now();
                let result = world.execute_checkout(&checkout_actor, &request, now_ms);
                let elapsed = start.elapsed();
                match result {
                    Ok(result) => {
                        ok_count += 1;
                        black_box(result);
                        durations.push(elapsed);
                    }
                    Err(err) => {
                        if first_error.is_none() {
                            first_error = Some(format!("{err:?}"));
                        }
                    }
                }
            }
            assert!(
                ok_count > 0,
                "checkout execution produced no successes: {first_error:?}"
            );
            report_component_times(
                "execute_checkout_stack",
                &durations,
                &format!(
                    "actor={checkout_actor} sku={checkout_sku} ok_count={ok_count} attempts={EXECUTIONS} first_err={}",
                    first_error.as_deref().unwrap_or("none")
                ),
            );
        } else {
            println!(
                "perf_stage_a_profile: execute_checkout_stack skipped warmup_failed actor={checkout_actor} sku={checkout_sku}"
            );
        }
    } else {
        println!(
            "perf_stage_a_profile: execute_checkout_stack skipped=no_candidate actor={checkout_actor}"
        );
    }

    let active_actors: BTreeSet<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active())
        .map(|bot| bot.actor_id.clone())
        .collect();
    let mut buyback_totals: BTreeMap<(String, String), u64> = BTreeMap::new();
    for stack in world.inventory.stacks.values() {
        if stack.qty == 0
            || stack.is_collateral()
            || !active_actors.contains(&stack.owner_id)
            || stack.is_locked_for(now_ms, TradePlatform::NonMarket)
        {
            continue;
        }
        let entry = buyback_totals
            .entry((stack.owner_id.clone(), stack.sku.clone()))
            .or_insert(0);
        *entry = entry.saturating_add(stack.qty);
    }
    let mut buyback_candidates: Vec<(String, String, u64)> = buyback_totals
        .into_iter()
        .filter(|(_, qty)| *qty >= 2)
        .map(|((actor, sku), qty)| (actor, sku, qty))
        .collect();
    buyback_candidates.sort_by(|left, right| {
        right
            .2
            .cmp(&left.2)
            .then_with(|| left.0.cmp(&right.0))
            .then_with(|| left.1.cmp(&right.1))
    });
    println!(
        "perf_stage_a_profile: buyback_candidates={} top={:?}",
        buyback_candidates.len(),
        buyback_candidates.first()
    );
    let mut buyback_choice: Option<(String, String, u64)> = None;
    for (actor, sku, qty) in buyback_candidates.into_iter().take(10) {
        let request = engine::vault::BuybackRequest {
            items: vec![engine::vault::BuybackLineRequest {
                instance_id: None,
                sku: Some(sku.clone()),
                qty: Some(1),
                stack_id: None,
            }],
        };
        if let Ok(preview) = world.preview_buyback(&actor, &request)
            && preview.total_cents > 0
        {
            buyback_choice = Some((actor, sku, qty));
            break;
        }
    }
    if let Some((buyback_actor, buyback_sku, stack_qty)) = buyback_choice {
        let request = engine::vault::BuybackRequest {
            items: vec![engine::vault::BuybackLineRequest {
                instance_id: None,
                sku: Some(buyback_sku.clone()),
                qty: Some(1),
                stack_id: None,
            }],
        };
        let attempts = usize::try_from(stack_qty.saturating_sub(1))
            .unwrap_or(0)
            .min(EXECUTIONS);
        let warmup_ok = world
            .execute_buyback(&buyback_actor, &request, now_ms)
            .is_ok();
        if warmup_ok && attempts > 0 {
            let mut durations: Vec<Duration> = Vec::with_capacity(attempts);
            let mut ok_count = 0_usize;
            let mut first_error: Option<String> = None;
            for _ in 0..attempts {
                let start = Instant::now();
                let result = world.execute_buyback(&buyback_actor, &request, now_ms);
                let elapsed = start.elapsed();
                match result {
                    Ok(result) => {
                        ok_count += 1;
                        black_box(result);
                        durations.push(elapsed);
                    }
                    Err(err) => {
                        if first_error.is_none() {
                            first_error = Some(format!("{err:?}"));
                        }
                    }
                }
            }
            assert!(
                ok_count > 0,
                "buyback execution produced no successes: {first_error:?}"
            );
            report_component_times(
                "execute_buyback_stack",
                &durations,
                &format!(
                    "actor={buyback_actor} sku={buyback_sku} stack_qty={stack_qty} ok_count={ok_count} attempts={attempts} first_err={}",
                    first_error.as_deref().unwrap_or("none")
                ),
            );
        } else {
            println!(
                "perf_stage_a_profile: execute_buyback_stack skipped warmup_ok={warmup_ok} attempts={attempts} actor={buyback_actor} sku={buyback_sku}"
            );
        }
    } else {
        println!("perf_stage_a_profile: execute_buyback_stack skipped=no_candidate");
    }

    bench_profile_call(
        "post_transfer_1c",
        MUTS,
        &format!("from={checkout_actor}"),
        || {
            post_transfer(
                &mut world,
                &checkout_actor,
                engine::vault::HOUSE_TREASURY_ACTOR,
                Wallet::Vault,
                1,
                LedgerKind::VaultPurchase,
                Some("stage_a_audit".to_string()),
                "Stage A audit transfer",
                now_ms,
            )
        },
    );

    let elapsed = overall_start.elapsed();
    println!(
        "perf_stage_a_profile: total_elapsed_ms={:.3}",
        to_ms(elapsed)
    );
}
