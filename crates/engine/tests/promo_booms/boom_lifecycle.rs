//! Boom lifecycle, scheduler, determinism, bust/collection events and supply wave.

use std::collections::BTreeMap;

use domain::enums::Difficulty;
use engine::world::World;
use engine::world_events::BoomView;

use super::support::*;

fn average_reference(world: &World, targets: &[String]) -> i64 {
    if targets.is_empty() {
        return 0;
    }
    let sum: i64 = targets
        .iter()
        .filter_map(|sku| world.quote(sku, None).ok())
        .map(|quote| quote.reference_price_cents)
        .fold(0i64, i64::saturating_add);
    sum / i64::try_from(targets.len()).unwrap_or(1)
}

fn average_fvm(world: &World, targets: &[String]) -> i64 {
    if targets.is_empty() {
        return 0;
    }
    let sum: i64 = targets
        .iter()
        .filter_map(|sku| world.quote(sku, None).ok())
        .map(|quote| quote.fvm_cents)
        .fold(0i64, i64::saturating_add);
    sum / i64::try_from(targets.len()).unwrap_or(1)
}

fn change_bps(before: i64, after: i64) -> i64 {
    if before <= 0 {
        0
    } else {
        engine::valuation::mul_div_sat(after.saturating_sub(before), 10_000, before)
    }
}

#[test]
fn sticker_boom_lifecycle_rises_promotes_and_reverts() {
    let mut world = new_world_at(730, T0);
    let profile = world
        .create_profile("Boom Watcher", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    clear_booms_for_test(&mut world);
    // Give bots a couple of ticks to warm up before the boom.
    world.advance_ticks(12);
    let tape_before = world.tape.entries.len();
    let actions_before = world.bots.total_actions;
    let boom_event = world
        .trigger_boom_template("boom_sticker_boom", "test", world.world_time_ms)
        .expect("sticker boom");
    assert_eq!(boom_event.kind, "sticker_boom");
    assert_eq!(boom_event.tier, "boom");
    let runtime = world
        .world_events
        .active_booms
        .iter()
        .find(|boom| boom.kind == "sticker_boom")
        .cloned()
        .expect("runtime");
    let targets = runtime.targets.clone();
    assert!(targets.len() >= 10, "sticker boom should cover stickers");
    // Deep sticker stock starts at the fallback target ceiling (baseline + 1)
    // and warmup demand smoothing can lower the target to match stock; clear
    // one unit of room per target so the boom-end supply wave can inject.
    for sku in &targets {
        world.vault_adjust_stock(sku, -1);
    }
    assert!(
        world
            .active_event_kinds()
            .contains(&"sticker_boom".to_string())
    );
    assert!(
        world
            .world_events
            .articles
            .iter()
            .any(|article| article.event_id.as_deref() == Some(boom_event.id.as_str()))
    );
    let pre_ref = average_reference(&world, &targets);
    let pre_fvm = average_fvm(&world, &targets);
    let pre_category_pop = world.vault_popularity_bps("category:stickers");
    let pre_demand: i64 = targets
        .iter()
        .filter_map(|sku| world.vault.skus.get(sku).map(|state| state.demand_bps))
        .sum::<i64>()
        / i64::try_from(targets.len()).unwrap_or(1);
    // Promo tie-in: Sticker Boom campaign is live with real sticker promos.
    let active = world.vault_active_campaign_views(None).expect("campaigns");
    let sticker_campaign = active
        .iter()
        .find(|campaign| campaign.kind == "sticker_boom")
        .expect("sticker boom campaign tie-in");
    assert!(
        sticker_campaign
            .items
            .iter()
            .all(|item| item.category == "stickers")
    );
    assert!(world.boom_fomo_bps_for_sku(&targets[0]) > 0);
    assert!(world.active_boom_for_sku(&targets[0]).is_some());

    let duration = runtime.ends_at_ms - runtime.started_at_ms;
    let mid_ticks = u64::try_from(duration / 2 / world.rules.tick_ms)
        .unwrap_or(24)
        .max(2);
    world.advance_ticks(mid_ticks);
    let peak_ref = average_reference(&world, &targets);
    let peak_fvm = average_fvm(&world, &targets);
    let peak_category_pop = world.vault_popularity_bps("category:stickers");
    let peak_demand: i64 = targets
        .iter()
        .filter_map(|sku| world.vault.skus.get(sku).map(|state| state.demand_bps))
        .sum::<i64>()
        / i64::try_from(targets.len()).unwrap_or(1);
    let ref_rise = change_bps(pre_ref, peak_ref);
    let fvm_rise = change_bps(pre_fvm, peak_fvm);
    assert!(
        ref_rise >= 1_000,
        "sticker boom reference rise {ref_rise} bps too small (pre {pre_ref}, peak {peak_ref})"
    );
    assert!(
        ref_rise <= 9_000,
        "sticker boom reference rise {ref_rise} bps unbounded"
    );
    assert!(fvm_rise >= 800, "FVM rise {fvm_rise} bps too small");
    assert!(
        peak_category_pop >= pre_category_pop + 1_000,
        "category popularity must climb: pre {pre_category_pop} peak {peak_category_pop}"
    );
    assert!(
        peak_demand >= pre_demand + 300,
        "demand score must climb: pre {pre_demand} peak {peak_demand}"
    );
    // Volume and bot participation rise during the boom.
    let tape_mid = world.tape.entries.len();
    let actions_mid = world.bots.total_actions;
    assert!(
        tape_mid > tape_before,
        "public tape volume must rise during boom"
    );
    assert!(
        actions_mid > actions_before,
        "bot activity must rise during boom"
    );
    let promo = world.vault_active_promos();
    assert!(
        promo
            .iter()
            .any(|promo| promo.campaign_kind.as_deref() == Some("sticker_boom"))
    );
    let _ = profile;
    // Advance past the end: boom finalizes, supply wave hits, prices revert.
    let remaining_ticks =
        u64::try_from((runtime.ends_at_ms - world.world_time_ms) / world.rules.tick_ms)
            .unwrap_or(0)
            .max(1)
            + 2;
    world.advance_ticks(remaining_ticks);
    assert!(
        !world
            .active_boom_kinds()
            .iter()
            .any(|kind| kind == "sticker_boom"),
        "boom must end after its window"
    );
    let record = world
        .world_events
        .boom_history
        .iter()
        .find(|record| record.kind == "sticker_boom")
        .expect("boom history record");
    assert!(record.supply_injected_qty > 0, "supply wave must inject");
    let end_ref = average_reference(&world, &targets);
    let end_fvm = average_fvm(&world, &targets);
    assert!(
        end_ref < peak_ref,
        "reference must revert below peak: peak {peak_ref} end {end_ref}"
    );
    assert!(
        end_fvm < peak_fvm,
        "FVM must revert below peak: peak {peak_fvm} end {end_fvm}"
    );
    assert!(
        change_bps(pre_ref, end_ref) <= 4_000,
        "post-boom residual move must stay bounded (pre {pre_ref}, end {end_ref})"
    );
    // Active event kind cleared and event finalized.
    assert!(
        !world
            .active_event_kinds()
            .iter()
            .any(|kind| kind == "sticker_boom")
    );
    let stored_event = world
        .world_events
        .events
        .iter()
        .find(|event| event.id == boom_event.id)
        .expect("event stored");
    assert!(stored_event.finalized);
}

#[test]
fn boom_pipeline_is_deterministic_idempotent_and_catches_up() {
    fn run(steps: &[u64]) -> World {
        let mut world = new_world_at(4242, T0);
        let _ = world
            .create_profile("Determinism", Difficulty::Standard, None, T0)
            .expect("profile");
        clear_booms_for_test(&mut world);
        world
            .trigger_boom_template("boom_capsule_container", "test", world.world_time_ms)
            .expect("capsule boom");
        for &ticks in steps {
            let tick_ms = world.rules.tick_ms.max(1);
            world.world_time_ms = world
                .world_time_ms
                .saturating_add(i64::try_from(ticks).unwrap_or(0).saturating_mul(tick_ms));
            engine::sim::advance_ticks(&mut world, ticks);
        }
        world
    }
    let batch = run(&[36]);
    let chunked = run(&[12, 12, 12]);
    assert_eq!(
        batch.to_snapshot_value().expect("snapshot"),
        chunked.to_snapshot_value().expect("snapshot"),
        "boom catch-up must equal chunked ticks"
    );
    let mut world = new_world_at(4242, T0);
    clear_booms_for_test(&mut world);
    world
        .trigger_boom_template("boom_capsule_container", "test", world.world_time_ms)
        .expect("capsule boom");
    world.advance_ticks(6);
    let before = world.to_snapshot_value().expect("snapshot");
    let now = world.world_time_ms;
    world.process_booms_tick(now);
    world.process_booms_tick(now);
    assert_eq!(
        world.to_snapshot_value().expect("snapshot"),
        before,
        "process_booms_tick must be idempotent per tick"
    );
}

#[test]
fn boom_scheduler_guarantees_regular_sticker_capsule_case_booms() {
    let mut world = new_world_at(730, T0);
    let initial = world.active_boom_views();
    assert!(
        initial
            .iter()
            .any(|view| view.kind == "sticker_boom" || view.kind == "capsule_boom"),
        "world load must bootstrap a sticker/capsule boom: {initial:?}"
    );
    let mut kinds: Vec<String> = world
        .world_events
        .boom_history
        .iter()
        .map(|r| r.kind.clone())
        .chain(world.active_boom_views().iter().map(|v| v.kind.clone()))
        .collect();
    // Step event ticks every 30 game minutes for 5 game days (fast, no bots).
    let step_ms = 30 * 60_000i64;
    let mut now = world.world_time_ms;
    let end = now + 5 * 86_400_000i64;
    while now < end {
        now += step_ms;
        world.world_time_ms = now;
        world.on_world_events_tick(now);
    }
    kinds.extend(
        world
            .world_events
            .boom_history
            .iter()
            .map(|r| r.kind.clone()),
    );
    kinds.extend(world.active_boom_views().iter().map(|v| v.kind.clone()));
    kinds.sort();
    kinds.dedup();
    let core = kinds
        .iter()
        .filter(|kind| {
            matches!(
                kind.as_str(),
                "sticker_boom" | "capsule_boom" | "case_opening_frenzy"
            )
        })
        .count();
    assert!(
        core >= 2,
        "expected regular sticker/capsule/case booms, saw {kinds:?}"
    );
    assert!(
        kinds.len() >= 3,
        "expected variety across scheduler, saw {kinds:?}"
    );
    // Deterministic scheduler: same seed/timeline produces same history.
    let mut other = new_world_at(730, T0);
    let mut now = other.world_time_ms;
    while now < end {
        now += step_ms;
        other.world_time_ms = now;
        other.on_world_events_tick(now);
    }
    assert_eq!(
        world.world_events.boom_history,
        other.world_events.boom_history
    );
}

#[test]
fn bust_correction_event_negative_rise_and_no_forced_upward_shock() {
    let mut world = new_world_at(900, T0);
    clear_booms_for_test(&mut world);
    let event = world
        .trigger_boom_template("boom_sticker_bust", "test", world.world_time_ms)
        .expect("sticker bust");
    assert_eq!(event.kind, "sticker_bust");
    let runtime = world
        .world_events
        .active_booms
        .iter()
        .find(|boom| boom.kind == "sticker_bust")
        .cloned()
        .expect("bust runtime");
    assert!(runtime.is_bust);
    let targets = runtime.targets.clone();
    let pre = average_reference(&world, &targets);
    let duration = runtime.ends_at_ms - runtime.started_at_ms;
    let rise_ticks = u64::try_from(duration * 55 / 100 / world.rules.tick_ms)
        .unwrap_or(12)
        .max(1);
    world.advance_ticks(rise_ticks);
    let low = average_reference(&world, &targets);
    assert!(
        low < pre,
        "bust must pull reference down: pre {pre} low {low}"
    );
    let posted_mid = world
        .world_events
        .active_booms
        .iter()
        .find(|boom| boom.kind == "sticker_bust")
        .map_or(0, |boom| boom.posted_reference_bps);
    assert!(
        posted_mid < 0,
        "bust applied reference shock must be negative"
    );
    let rest = u64::try_from((runtime.ends_at_ms - world.world_time_ms) / world.rules.tick_ms)
        .unwrap_or(1)
        .max(1)
        + 1;
    world.advance_ticks(rest);
    let record = world
        .world_events
        .boom_history
        .iter()
        .find(|record| record.kind == "sticker_bust")
        .expect("bust record");
    assert!(
        record.reference_applied_bps <= posted_mid,
        "bust unwind must not force reference up: mid {posted_mid} final {}",
        record.reference_applied_bps
    );
    let end_ref = average_reference(&world, &targets);
    assert!(
        end_ref < pre,
        "net correction remains after bust: pre {pre} end {end_ref}"
    );
    let view = BoomView {
        kind: "sticker_bust".to_string(),
        is_bust: true,
        ..BoomView::default()
    };
    assert!(view.is_bust);
}

#[test]
fn collection_rally_scopes_meta_fomo_and_opening_to_collection_only() {
    let mut world = new_world_at(830, T0);
    clear_booms_for_test(&mut world);
    world.mib.pending.clear();
    world
        .trigger_boom_template("boom_collection_rally", "test", world.world_time_ms)
        .expect("collection rally");
    let runtime = world
        .world_events
        .active_booms
        .iter()
        .find(|boom| boom.kind == "collection_rally")
        .cloned()
        .expect("runtime");
    assert_eq!(runtime.target_mode, "collection");
    assert!(!runtime.collections.is_empty());
    let collection = runtime.collections[0].clone();
    let inside = runtime
        .targets
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(sku)
                .and_then(|meta| meta.collection.as_ref())
                == Some(&collection)
        })
        .cloned()
        .expect("inside target");
    let inside_meta = world.catalog.sku(&inside).cloned().expect("meta");
    let outside = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| {
            meta.category == inside_meta.category
                && meta.collection.as_deref() != Some(collection.as_str())
                && !runtime.targets.contains(sku)
        })
        .map(|(sku, _)| sku.clone())
        .expect("same-category outside SKU");
    let now = world.world_time_ms;
    assert_eq!(world.boom_fomo_bps_for_sku_at(&outside, now), 0);
    assert!(world.active_boom_for_sku_at(&outside, now).is_none());
    assert!(!world.boom_opening_frenzy_for_at(&outside, now));
    assert!(world.boom_fomo_bps_for_sku_at(&inside, now) > 0);
    assert!(world.active_boom_for_sku_at(&inside, now).is_some());
    let outside_keys = world.vault_meta_keys_for_sku(&outside);
    let outside_before: Vec<(String, i64)> = outside_keys
        .iter()
        .map(|key| (key.clone(), world.vault_popularity_bps(key)))
        .collect();
    let category_key = format!("category:{}", inside_meta.category);
    let category_before = world.vault_popularity_bps(&category_key);
    let collection_before = world.vault_popularity_bps(&format!("collection:{collection}"));
    world.advance_ticks(36);
    let outside_after: Vec<(String, i64)> = outside_keys
        .iter()
        .map(|key| (key.clone(), world.vault_popularity_bps(key)))
        .collect();
    assert_eq!(
        outside_after, outside_before,
        "collection boom must not bump meta keys of SKUs outside the collection"
    );
    assert_eq!(
        world.vault_popularity_bps(&category_key),
        category_before,
        "collection boom must not bump the whole category popularity"
    );
    assert!(
        world.vault_popularity_bps(&format!("collection:{collection}")) > collection_before,
        "inside collection popularity must rise"
    );
    assert_eq!(
        world.boom_fomo_bps_for_sku_at(&outside, world.world_time_ms),
        0
    );
    assert!(
        world
            .active_boom_for_sku_at(&outside, world.world_time_ms)
            .is_none()
    );
    assert!(world.boom_fomo_bps_for_sku_at(&inside, world.world_time_ms) > 0);
}

#[test]
fn boom_supply_wave_respects_hard_and_category_caps_without_new_full() {
    let mut world = new_world_at(730, T0);
    clear_booms_for_test(&mut world);
    let event = world
        .trigger_boom_template("boom_sticker_boom", "test", world.world_time_ms)
        .expect("sticker boom");
    let runtime = world
        .world_events
        .active_booms
        .iter()
        .find(|boom| boom.kind == "sticker_boom")
        .cloned()
        .expect("runtime");
    let targets = runtime.targets.clone();
    // Pre-load one target far over its hard cap to verify the wave leaves it
    // untouched even as demand-driven targets grow during the boom.
    let near_cap_sku = targets[0].clone();
    let near_hard = world.vault_hard_cap_units(&near_cap_sku);
    let near_pre = near_hard.saturating_mul(4).max(1);
    world
        .vault
        .stock_units
        .insert(near_cap_sku.clone(), near_pre);
    // Keep the remaining targets at a low, controlled baseline so the test
    // exercises supply-wave caps rather than pre-existing near-cap stock
    // (the expanded catalog seeds varying stack sizes across SKUs).
    for sku in &targets {
        if sku != &near_cap_sku {
            world.vault.stock_units.insert(sku.clone(), 1);
        }
        let _ = world.refresh_vault_intake_sku(sku, world.world_time_ms);
    }
    let pre_stocks: BTreeMap<String, u64> = targets
        .iter()
        .map(|sku| (sku.clone(), world.vault_stock_units(sku)))
        .collect();
    let pre_states: BTreeMap<String, engine::vault::IntakeState> = targets
        .iter()
        .filter_map(|sku| {
            world
                .vault
                .skus
                .get(sku)
                .map(|state| (sku.clone(), state.intake_state))
        })
        .collect();
    let pre_category = world
        .catalog
        .sku(&targets[0])
        .map(|meta| world.vault_category_cap_status(&meta.category));
    let duration = runtime.ends_at_ms - runtime.started_at_ms;
    let ticks = u64::try_from(duration / world.rules.tick_ms.max(1)).unwrap_or(1) + 2;
    world.advance_ticks(ticks);
    let record = world
        .world_events
        .boom_history
        .iter()
        .find(|record| record.kind == "sticker_boom")
        .expect("boom record");
    assert!(
        record.supply_injected_qty > 0,
        "wave should inject where room exists"
    );
    assert_eq!(
        world.vault_stock_units(&near_cap_sku),
        near_pre,
        "over-cap SKU must not receive supply"
    );
    for sku in &targets {
        let after = world.vault_stock_units(sku);
        let hard = world.vault_hard_cap_units(sku);
        let before = pre_stocks.get(sku).copied().unwrap_or(0);
        if after > before {
            assert!(
                after <= hard.saturating_sub(1),
                "{sku} supply wave pushed stock {after} to/over hard cap {hard}"
            );
        } else {
            assert_eq!(after, before, "{sku} unexpected stock change");
        }
        if let (Some(pre), Some(state)) = (
            pre_states.get(sku),
            world.vault.skus.get(sku).map(|s| s.intake_state),
        ) && *pre != engine::vault::IntakeState::Full
        {
            assert_ne!(
                state,
                engine::vault::IntakeState::Full,
                "{sku} supply wave created a new FULL state (pre {pre:?}, after {state:?}, stock {before}->{after}, hard {hard}, target {}, cat {:?})",
                world.vault_target_units_micro(sku),
                world.vault_category_cap_status(&world.catalog.sku(sku).expect("meta").category)
            );
        }
    }
    if let Some(pre) = pre_category {
        let after = world.vault_category_cap_status(&pre.category);
        if !pre.at_cap {
            assert!(
                !after.at_cap,
                "supply wave pushed category {} to cap",
                pre.category
            );
        }
    }
    let stored = world
        .world_events
        .events
        .iter()
        .find(|evt| evt.id == event.id)
        .expect("event");
    assert!(stored.effects.supply_injected_qty <= record.supply_injected_qty);
}
