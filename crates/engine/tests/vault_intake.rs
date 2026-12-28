//! Dynamic intake capacity, hysteresis, category caps, quota rollover,
//! prompt step-downs, meta smoothing and MIB state transition signals.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{ContactId, Difficulty};
use engine::mib::MibSignal;
use engine::vault::{IntakeState, sku_quote};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STICKER: &str = "sticker-34_stack";

fn world() -> World {
    common::market_world(T0).0
}

fn profile(world: &mut World, name: &str) -> String {
    world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id
}

#[test]
fn intake_states_follow_hysteresis_and_emit_mib_signals() {
    let mut world = world();
    world.vault.skus.entry(STICKER.to_string()).or_default();
    let min_dur =
        i64::try_from(world.rules.vault.intake.states.state_min_duration_ms).expect("dur");
    let soft = world.vault_soft_cap_units(STICKER);
    let hard = world.vault_hard_cap_units(STICKER);
    assert!(soft >= 1 && hard > soft);
    {
        let state = world.vault.skus.get_mut(STICKER).expect("state");
        state.intake_state = IntakeState::Open;
        state.state_since_ms = T0;
    }
    world.vault.stock_units.insert(STICKER.to_string(), soft);
    world.mib.pending.clear();
    let transition = world
        .refresh_vault_intake_sku(STICKER, T0)
        .expect("open -> limited");
    assert_eq!(transition.from, IntakeState::Open);
    assert_eq!(transition.to, IntakeState::Limited);
    assert!(world
        .mib
        .pending
        .iter()
        .any(|signal| matches!(signal, MibSignal::DemandSignal { source, .. } if source == "vault_intake_limited")));

    // LIMITED -> OPEN requires stock below soft cap AND the cooldown to elapse.
    world
        .vault
        .stock_units
        .insert(STICKER.to_string(), soft.saturating_sub(1));
    assert!(
        world
            .refresh_vault_intake_sku(STICKER, T0 + min_dur - 1)
            .is_none()
    );
    let relaxed = world
        .refresh_vault_intake_sku(STICKER, T0 + min_dur)
        .expect("limited -> open");
    assert_eq!(relaxed.to, IntakeState::Open);

    // OPEN -> FULL is immediate at the hard cap and emits Vault Overflow attention.
    world.vault.stock_units.insert(STICKER.to_string(), hard);
    world.mib.pending.clear();
    let full = world
        .refresh_vault_intake_sku(STICKER, T0 + min_dur)
        .expect("open -> full");
    assert_eq!(full.to, IntakeState::Full);
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::AttentionSignal { reason, .. } if reason == "vault_overflow"
    )));
    // FULL rejects buyback even with attractive stock/price.
    assert_eq!(
        world
            .vault_buyback_availability("p_missing", STICKER)
            .reason
            .as_deref(),
        Some("vault_intake_full")
    );

    // FULL -> REOPENING only below resume threshold and after cooldown.
    world.vault.stock_units.insert(STICKER.to_string(), 0);
    assert!(
        world
            .refresh_vault_intake_sku(STICKER, T0 + min_dur * 2 - 1)
            .is_none()
    );
    let reopening = world
        .refresh_vault_intake_sku(STICKER, T0 + min_dur * 2)
        .expect("full -> reopening");
    assert_eq!(reopening.to, IntakeState::Reopening);
    // REOPENING -> OPEN after another minimum duration.
    world.vault.stock_units.insert(STICKER.to_string(), 0);
    assert!(
        world
            .refresh_vault_intake_sku(STICKER, T0 + min_dur * 3 - 1)
            .is_none()
    );
    let open = world
        .refresh_vault_intake_sku(STICKER, T0 + min_dur * 3)
        .expect("reopening -> open");
    assert_eq!(open.to, IntakeState::Open);
}

#[test]
fn category_caps_mark_category_full_even_when_sku_has_room() {
    let mut world = world();
    let cap = world
        .rules
        .vault
        .intake
        .category_caps
        .get("stickers")
        .expect("stickers cap")
        .clone();
    world
        .vault
        .stock_units
        .insert(STICKER.to_string(), cap.max_units);
    let status = world.vault_category_cap_status("stickers");
    assert!(status.at_cap);
    assert!(status.units >= cap.max_units);
    assert_eq!(status.state, IntakeState::Full);
    assert_eq!(world.vault_category_state("stickers"), IntakeState::Full);
    let _ = world.refresh_vault_category_state("stickers");
    // Quote disables buyback because the category is FULL.
    let quote = sku_quote(&world, STICKER, None).expect("quote");
    assert!(quote.buyback_cents.is_none());
    assert_eq!(quote.category_state, IntakeState::Full);
    // Category statuses fast map agrees with single-category computation.
    let map = world.vault_all_category_statuses();
    assert_eq!(
        map.get("stickers").map(|s| s.state),
        Some(IntakeState::Full)
    );
}

#[test]
fn profile_quota_rolls_and_mina_priority_multiplier_applies() {
    let mut world = world();
    let id = profile(&mut world, "Quota");
    let base = world.vault_quota_limits(&id);
    assert_eq!(base.limit_units, 100);
    assert_eq!(base.used_units, 0);
    assert!(base.reset_at_ms.is_none());
    world.record_vault_quota(&id, STICKER, 3, 99);
    let used = world.vault_quota_limits(&id);
    assert_eq!(used.used_units, 3);
    assert_eq!(used.used_value_cents, 99);
    assert_eq!(used.used_sku_units.get(STICKER), Some(&3));
    let window = used.window_ms;
    assert_eq!(used.reset_at_ms, Some(T0 + window));
    // Rolling window resets when time passes.
    world.world_time_ms = T0 + window + 1;
    let rolled = world.vault_quota_limits(&id);
    assert_eq!(rolled.used_units, 0);
    assert!(rolled.reset_at_ms.is_none());
    // Mina Park Intake Priority hooks at trust 2 (+25%) and trust 4 (+50%).
    {
        let profile = world.profile_mut(&id).expect("profile");
        let mina = profile
            .contacts
            .get_mut(&ContactId::MinaPark)
            .expect("mina");
        mina.unlocked = true;
        mina.level = 2;
    }
    let trust2 = world.vault_quota_limits(&id);
    assert_eq!(trust2.mina_bonus_bps, 2_500);
    assert_eq!(trust2.limit_units, 125);
    world
        .profile_mut(&id)
        .expect("profile")
        .contacts
        .get_mut(&ContactId::MinaPark)
        .expect("mina")
        .level = 4;
    let trust4 = world.vault_quota_limits(&id);
    assert_eq!(trust4.mina_bonus_bps, 5_000);
    assert_eq!(trust4.limit_units, 150);
    // Per-SKU quota and overall quota errors are typed.
    world.record_vault_quota(&id, STICKER, 150, 1_000);
    let err = world
        .check_vault_quota(&id, STICKER, 1, 1)
        .expect_err("quota exceeded");
    assert_eq!(err.code(), "vault_quota_exceeded");
}

#[test]
fn prompt_stepdown_tiers_and_reserve_multipliers_are_monotonic() {
    let mut world = world();
    let soft = world.vault_soft_cap_units(STICKER);
    let hard = world.vault_hard_cap_units(STICKER);
    {
        let state = world.vault.skus.get_mut(STICKER).expect("state");
        state.intake_state = IntakeState::Limited;
        state.state_since_ms = T0;
    }
    world.vault.stock_units.insert(STICKER.to_string(), soft);
    let first = world.vault_limited_tier_multiplier_bps(STICKER);
    world
        .vault
        .stock_units
        .insert(STICKER.to_string(), hard.saturating_sub(1).max(soft));
    let last = world.vault_limited_tier_multiplier_bps(STICKER);
    assert_eq!(first, 9_500);
    assert_eq!(last, 8_000);
    let quote_limited = sku_quote(&world, STICKER, None).expect("limited quote");
    assert_eq!(quote_limited.tier_multiplier_bps, 8_000);
    assert!(
        quote_limited.buyback_cents.unwrap_or(0) <= quote_limited.normal_buyback_cents.unwrap_or(0)
    );
    // Reserve step-down multipliers fall as reserve drains through warning tiers.
    let target = world.vault.house.treasury.target_cents;
    world.vault.house.treasury.reserve_cents = target;
    let full = world.vault_reserve_multiplier_bps();
    world.vault.house.treasury.reserve_cents = target * 45 / 100;
    let warning = world.vault_reserve_multiplier_bps();
    world.vault.house.treasury.reserve_cents = target * 25 / 100;
    let deep = world.vault_reserve_multiplier_bps();
    assert_eq!(full, 10_000);
    assert!(warning < full && warning >= 9_400);
    assert!(deep <= warning && deep >= 9_000);
}

#[test]
fn routine_supply_meta_pressure_is_capped_per_key_and_tick() {
    let mut world = world();
    world.ensure_vault_meta_initialized();
    world.mib.pending.clear();
    let stickers: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.category == "stickers")
        .map(|(id, _)| id.clone())
        .take(3)
        .collect();
    assert_eq!(stickers.len(), 3, "fixture needs three sticker SKUs");
    let category_before = world.vault_popularity_bps("category:stickers");
    assert_eq!(category_before, 10_000);
    for sku in &stickers {
        world.mib.pending.push(MibSignal::SupplyChange {
            sku: sku.clone(),
            delta_qty: 1,
            source: "container_open".to_string(),
            related_id: None,
        });
    }
    let applied = world.apply_vault_meta_events();
    assert_eq!(applied, 3);
    let after_routine = world.vault_popularity_bps("category:stickers");
    assert_eq!(
        after_routine,
        category_before - 20,
        "routine supply meta pressure must be capped per key per tick"
    );
    // Event-driven supply keeps its stronger per-signal weight.
    world.mib.pending.clear();
    world.mib.pending.push(MibSignal::SupplyChange {
        sku: stickers[0].clone(),
        delta_qty: 1,
        source: "armory_reward".to_string(),
        related_id: None,
    });
    world.apply_vault_meta_events();
    let after_armory = world.vault_popularity_bps("category:stickers");
    assert_eq!(after_armory, after_routine - 160);
    world.mib.pending.clear();
    for sku in &stickers[..2] {
        world.mib.pending.push(MibSignal::SupplyChange {
            sku: sku.clone(),
            delta_qty: 1,
            source: "boom_supply_wave".to_string(),
            related_id: None,
        });
    }
    world.apply_vault_meta_events();
    let after_wave = world.vault_popularity_bps("category:stickers");
    assert_eq!(after_wave, after_armory - 160);
    world.mib.pending.clear();
}

#[test]
fn meta_popularity_mean_reverts_and_demand_smooths_with_event_hooks() {
    let mut world = world();
    world.ensure_vault_meta_initialized();
    // Fresh worlds legitimately queue bootstrap boom/campaign MIB signals
    // (asserted here and covered in promo_booms). Clear only after verifying
    // them so this test's controlled meta delta sequence is deterministic.
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::AttentionSignal { reason, .. } if reason == "boom_sticker_boom"
    )));
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::DemandSignal { source, .. } if source.starts_with("vault_campaign_")
    )));
    world.mib.pending.clear();
    let initial_demand = world
        .vault
        .skus
        .get(STICKER)
        .map_or(10_000, |state| state.demand_bps);
    assert_eq!(initial_demand, 10_000);
    world
        .vault
        .meta
        .category_bps
        .insert("stickers".to_string(), 15_000);
    world.update_vault_meta_tick(1);
    let after_one = world
        .vault
        .skus
        .get(STICKER)
        .map_or(10_000, |state| state.demand_bps);
    assert!(after_one > initial_demand);
    assert!(after_one < 14_500, "demand must smooth, got {after_one}");
    let pop_one = world
        .vault
        .meta
        .category_bps
        .get("stickers")
        .copied()
        .unwrap_or(0);
    assert!(pop_one < 15_000 && pop_one > 14_000);
    world.update_vault_meta_tick(2);
    let pop_two = world
        .vault
        .meta
        .category_bps
        .get("stickers")
        .copied()
        .unwrap_or(0);
    assert!(pop_two < pop_one && pop_two > 10_000);
    // Event hooks (AttentionSignal) bump popularity via pending MIB.
    let before_event = world
        .vault
        .meta
        .category_bps
        .get("stickers")
        .copied()
        .unwrap_or(10_000);
    world.mib.pending.push(MibSignal::AttentionSignal {
        sku: Some(STICKER.to_string()),
        score_bps: 8_000,
        reason: "test_hype".to_string(),
        related_id: None,
    });
    world.update_vault_meta_tick(3);
    let after_event = world
        .vault
        .meta
        .category_bps
        .get("stickers")
        .copied()
        .unwrap_or(0);
    assert!(after_event > before_event);
    world.mib.pending.clear();
    // Target stock smooths toward demand-driven desired target instead of jumping.
    let before_target = world.vault_target_units_micro(STICKER);
    let desired = world.desired_vault_target_micro(STICKER);
    let next = world.refresh_vault_target(STICKER, desired.max(before_target + 6_000_000));
    assert!(next > before_target);
    assert!(next < before_target + 6_000_000);
}
