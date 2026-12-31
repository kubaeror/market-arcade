use crate::market::state::SkuMarketState;
use crate::vault::supply::SupplyTier;
use crate::world::{World, initialize_new_world};
use crate::world_events::{EventEffects, WorldEvent};

const T0: i64 = 1_700_006_400_000;

fn test_world() -> World {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
}

fn assert_matches_cold(world: &World, skus: &[String]) {
    let cold = world.clone();
    assert!(
        cold.transient_caches
            .derived_fast
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .by_sku
            .is_empty(),
        "world clone must reset the fast derived cache"
    );
    for sku in skus {
        assert_eq!(
            world.derived_market_state(sku),
            cold.derived_market_state(sku),
            "fast derived cache diverged from cold computation for {sku}"
        );
        assert_eq!(
            world.sku_fvm_cents(sku),
            cold.sku_fvm_cents(sku),
            "cached sku fvm diverged from cold computation for {sku}"
        );
    }
}

#[test]
#[allow(clippy::too_many_lines)]
fn fast_derived_cache_matches_cold_and_invalidates_on_state_changes() {
    let mut world = test_world();
    let mut skus: Vec<String> = world.catalog.skus.keys().take(48).cloned().collect();
    skus.extend(world.market.skus.keys().take(16).cloned());
    skus.sort();
    skus.dedup();
    assert!(!skus.is_empty());

    // Warm the fast memo and compare with a cold world clone.
    for sku in &skus {
        let first = world.derived_market_state(sku).expect("derived");
        let second = world.derived_market_state(sku).expect("cached derived");
        assert_eq!(first, second);
    }
    assert_matches_cold(&world, &skus);

    // Unknown SKUs return InvalidSku and are never memoized.
    let missing = "__missing_fast_derived_sku__";
    assert!(world.derived_market_state(missing).is_err());
    assert!(
        !world
            .transient_caches
            .derived_fast
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .by_sku
            .contains_key(missing)
    );

    // World time change invalidates the epoch.
    world.world_time_ms = world.world_time_ms.saturating_add(1_234_567);
    assert_matches_cold(&world, &skus);

    // Dynamics phase mutation invalidates the non-touched memo.
    world.market.make_mut().dynamics_speed_time_ms =
        world.market.dynamics_speed_time_ms.saturating_add(300_000);
    assert_matches_cold(&world, &skus);

    // Touched market state is deterministic, non-empty, bypasses the
    // non-touched memo, and still invalidates the sku_fvm memo when mutated.
    let touched_sku = world
        .catalog
        .skus
        .keys()
        .find(|sku| !skus.contains(sku))
        .cloned()
        .expect("non-touched fixture sku");
    world
        .market
        .make_mut()
        .skus
        .insert(touched_sku.clone(), SkuMarketState::seeded(12_345));
    let touched = world
        .derived_market_state(&touched_sku)
        .expect("touched derived");
    assert_eq!(touched.fvm_cents, 12_345);
    assert!(
        !world
            .transient_caches
            .derived_fast
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .by_sku
            .contains_key(&touched_sku),
        "touched SKU must bypass the non-touched derived memo"
    );
    assert_eq!(world.sku_fvm_cents(&touched_sku), 12_345);
    assert_matches_cold(&world, std::slice::from_ref(&touched_sku));
    {
        let market = world.market.make_mut();
        let state = market.skus.get_mut(&touched_sku).expect("touched state");
        state.fvm_cents = state.fvm_cents.saturating_add(777_777);
        state.reference_price_cents = state.reference_price_cents.saturating_add(111_111);
    }
    assert_matches_cold(&world, std::slice::from_ref(&touched_sku));

    // Supply-tier, supply-ledger, fundamental, event, speed and seed
    // mutations each invalidate the relevant valuation epoch inputs.
    // Keep min_price low during these checks so anchor clamping cannot mask
    // a stale cache result; assert the derived state actually changed
    // before comparing against a cold world clone.
    let target_sku = skus[0].clone();
    let before = world
        .derived_market_state(&target_sku)
        .expect("derived before supply-tier mutation");
    let next_tier = match world.market.supply_tiers.get(&target_sku).copied() {
        Some(SupplyTier::Finite | SupplyTier::Scarce | SupplyTier::Thin) => SupplyTier::Abundant,
        _ => SupplyTier::Finite,
    };
    world
        .market
        .make_mut()
        .supply_tiers
        .insert(target_sku.clone(), next_tier);
    let after = world
        .derived_market_state(&target_sku)
        .expect("derived after supply-tier mutation");
    assert_ne!(
        before, after,
        "supply-tier mutation must change the derived state"
    );
    assert_matches_cold(&world, &skus);

    let before = world
        .derived_market_state(&target_sku)
        .expect("derived before ledger mutation");
    world
        .supply_ledger
        .make_mut()
        .skus
        .entry(target_sku.clone())
        .or_default()
        .lazy_house_issued_units = 10;
    let after = world
        .derived_market_state(&target_sku)
        .expect("derived after ledger mutation");
    assert_ne!(
        before, after,
        "supply-ledger mutation must change the derived state"
    );
    assert_matches_cold(&world, &skus);

    let before = world
        .derived_market_state(&target_sku)
        .expect("derived before fundamental mutation");
    world
        .fundamentals
        .make_mut()
        .skus
        .entry(target_sku.clone())
        .or_default()
        .burned_units = 1_000;
    let after = world
        .derived_market_state(&target_sku)
        .expect("derived after fundamental mutation");
    assert_ne!(
        before, after,
        "fundamental pressure mutation must change the derived state"
    );
    assert_matches_cold(&world, &skus);

    let before = world
        .derived_market_state(&target_sku)
        .expect("derived before event mutation");
    let now = world.world_time_ms;
    world.world_events.make_mut().events.push(WorldEvent {
        id: "epoch-event".to_string(),
        template_id: "epoch-event".to_string(),
        kind: "flash".to_string(),
        name: "Epoch Event".to_string(),
        description: String::new(),
        tier: "flash".to_string(),
        source: "manual".to_string(),
        start_at_ms: now - 1,
        end_at_ms: now + 86_400_000,
        announced_at_ms: now - 1,
        params: serde_json::Value::Null,
        targets: vec![target_sku.clone()],
        categories: Vec::new(),
        summary: String::new(),
        headline: String::new(),
        effects: EventEffects {
            reference_shock_bps: 800,
            ..EventEffects::default()
        },
        news_id: None,
        finalized: false,
        boom_id: None,
    });
    let after = world
        .derived_market_state(&target_sku)
        .expect("derived after event mutation");
    assert_ne!(
        before, after,
        "event mutation must change the derived state"
    );
    assert_matches_cold(&world, &skus);

    let before = world
        .derived_market_state(&target_sku)
        .expect("derived before speed mutation");
    world.speed = world.speed.saturating_add(4);
    let after = world
        .derived_market_state(&target_sku)
        .expect("derived after speed mutation");
    assert_ne!(
        before, after,
        "speed mutation must change the derived state"
    );
    assert_matches_cold(&world, &skus);

    let before = world
        .derived_market_state(&target_sku)
        .expect("derived before seed mutation");
    {
        let market = world.market.make_mut();
        let seed = market
            .seeds
            .get_mut(&target_sku)
            .expect("target sku seed row");
        seed.seed_price_cents = seed.seed_price_cents.saturating_add(10_000);
    }
    let after = world
        .derived_market_state(&target_sku)
        .expect("derived after seed mutation");
    assert_ne!(
        before, after,
        "seed price mutation above min_price must change the derived state"
    );
    assert_matches_cold(&world, &skus);

    // Rules mutation invalidates the epoch.
    let before = world
        .derived_market_state(&target_sku)
        .expect("derived before rules mutation");
    let next_min_price = world
        .rules
        .valuation
        .reference
        .min_price_cents
        .saturating_add(500_000);
    world.rules.make_mut().valuation.reference.min_price_cents = next_min_price;
    let after = world
        .derived_market_state(&target_sku)
        .expect("derived after rules mutation");
    assert_ne!(
        before, after,
        "rules mutation must change the derived state"
    );
    assert_matches_cold(&world, &skus);

    // Transient caches remain excluded from clone/equality semantics.
    let clone = world.clone();
    assert_eq!(world, clone);
    assert!(
        clone
            .transient_caches
            .derived_fast
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .epoch
            .is_none()
    );
    assert!(clone.transient_caches.derived_markets.lock().is_ok());
}

#[test]
#[allow(clippy::too_many_lines)]
fn container_floor_cache_reuses_and_invalidates_every_epoch_input() {
    use std::sync::Arc;

    let mut world = test_world();
    let sku = world
        .catalog
        .containers_by_sku
        .keys()
        .next()
        .cloned()
        .expect("curated container sku");
    let target = world.catalog.skus.keys().next().cloned().expect("sku");
    let calls = std::cell::Cell::new(0_u64);
    let compute = |world: &World| {
        world.cached_container_sale_floor_cents(&sku, || {
            let next = calls.get() + 1;
            calls.set(next);
            Some(i64::try_from(next).unwrap_or(i64::MAX))
        })
    };
    let _ = compute(&world);
    let _ = compute(&world);
    assert_eq!(
        calls.get(),
        1,
        "unchanged epoch must reuse the cached floor"
    );
    assert_eq!(world, world.clone(), "cache must be excluded from equality");
    {
        let clone = world.clone();
        assert!(
            clone
                .transient_caches
                .container_floors
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .epoch
                .is_none(),
            "clone must reset the container floor cache"
        );
        let _ = compute(&clone);
        assert_eq!(
            calls.get(),
            2,
            "clone must recompute instead of sharing cache"
        );
    }

    let next_edge = world
        .rules
        .crafting
        .containers
        .ev_house_edge_bps
        .saturating_add(1);
    world.rules.make_mut().crafting.containers.ev_house_edge_bps = next_edge;
    let _ = compute(&world);
    assert_eq!(calls.get(), 3, "rules mutation must invalidate the epoch");

    world.world_time_ms = world.world_time_ms.saturating_add(1);
    let _ = compute(&world);
    assert_eq!(
        calls.get(),
        4,
        "world time mutation must invalidate the epoch"
    );

    world.seed = world.seed.wrapping_add(1);
    let _ = compute(&world);
    assert_eq!(calls.get(), 5, "seed mutation must invalidate the epoch");

    let next_speed_time = world.market.dynamics_speed_time_ms.saturating_add(1);
    world.market.make_mut().dynamics_speed_time_ms = next_speed_time;
    let _ = compute(&world);
    assert_eq!(
        calls.get(),
        6,
        "market slot mutation must invalidate the epoch"
    );

    world
        .market
        .make_mut()
        .supply_tiers
        .insert(target.clone(), SupplyTier::Abundant);
    let _ = compute(&world);
    assert_eq!(
        calls.get(),
        7,
        "supply tier mutation must invalidate the epoch"
    );

    let next_reference = world
        .market
        .pricebook_references
        .get(&target)
        .copied()
        .unwrap_or(123)
        + 1;
    world
        .market
        .make_mut()
        .pricebook_references
        .insert(target.clone(), next_reference);
    let _ = compute(&world);
    assert_eq!(
        calls.get(),
        8,
        "market reference mutation must invalidate the epoch"
    );

    world.catalog = Arc::new((*world.catalog).clone());
    let _ = compute(&world);
    assert_eq!(
        calls.get(),
        9,
        "catalog replacement must invalidate the epoch"
    );
    let cached = world
        .transient_caches
        .container_floors
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    assert_eq!(cached.by_sku.get(&sku).copied(), Some(Some(9)));
}

#[test]
fn quiet_stackables_cache_reuses_catalog_and_resets_on_clone_or_replacement() {
    use std::sync::Arc;

    let world = test_world();
    let expected: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(id, meta)| {
            meta.stackable && world.is_sku_tradable(id) && meta.seed_price_cents <= 5_000
        })
        .map(|(id, _)| id.clone())
        .collect();
    assert!(!expected.is_empty());
    let first = world.quiet_indication_stackables();
    assert_eq!(first.as_ref(), &expected);
    let second = world.quiet_indication_stackables();
    assert!(
        Arc::ptr_eq(&first, &second),
        "unchanged catalog identity must reuse the cached stackable pool"
    );
    let clone = world.clone();
    let clone_list = clone.quiet_indication_stackables();
    assert!(
        !Arc::ptr_eq(&first, &clone_list),
        "world clone must reset the transient quiet stackable cache"
    );
    assert_eq!(clone_list.as_ref(), first.as_ref());
    let mut replaced = world;
    replaced.catalog = Arc::new((*replaced.catalog).clone());
    let replaced_list = replaced.quiet_indication_stackables();
    assert!(
        !Arc::ptr_eq(&first, &replaced_list),
        "catalog replacement must rebuild the cached stackable pool"
    );
    assert_eq!(replaced_list.as_ref(), first.as_ref());
    assert_eq!(replaced, replaced.clone());
}

#[test]
fn fast_derived_with_seed_memo_keys_seed_inputs() {
    let world = test_world();
    let sku = world
        .market
        .seeds
        .keys()
        .find(|sku| !world.market.skus.contains_key(*sku))
        .cloned()
        .expect("non-touched seeded sku");
    let seed_a = world.market.seeds.get(&sku).cloned().expect("catalog seed");
    let mut seed_b = seed_a.clone();
    seed_b.seed_price_cents = seed_a
        .seed_price_cents
        .saturating_mul(2)
        .saturating_add(100);
    seed_b.liquidity_tier = if seed_a.liquidity_tier == "high" {
        "low".to_string()
    } else {
        "high".to_string()
    };
    let cold = world.clone();
    let expected_a = cold.derived_market_state_with_seed(&sku, &seed_a);
    let expected_b = cold.derived_market_state_with_seed(&sku, &seed_b);
    assert_ne!(expected_a, expected_b);

    assert_eq!(
        world.derived_market_state_with_seed(&sku, &seed_a),
        expected_a
    );
    assert_eq!(
        world.derived_market_state_with_seed(&sku, &seed_b),
        expected_b
    );
    // Alternating memo hits keep the two seed rows distinct.
    assert_eq!(
        world.derived_market_state_with_seed(&sku, &seed_a),
        expected_a
    );
    assert_eq!(
        world.derived_market_state_with_seed(&sku, &seed_b),
        expected_b
    );

    // Same price, different liquidity tier; and same tier, different price.
    let mut seed_tier = seed_a.clone();
    seed_tier.liquidity_tier = if seed_a.liquidity_tier == "high" {
        "low".to_string()
    } else {
        "high".to_string()
    };
    assert_eq!(
        world.derived_market_state_with_seed(&sku, &seed_tier),
        cold.derived_market_state_with_seed(&sku, &seed_tier)
    );
    let mut seed_price = seed_a.clone();
    seed_price.seed_price_cents = seed_a.seed_price_cents.saturating_add(50_000);
    assert_eq!(
        world.derived_market_state_with_seed(&sku, &seed_price),
        cold.derived_market_state_with_seed(&sku, &seed_price)
    );
}
