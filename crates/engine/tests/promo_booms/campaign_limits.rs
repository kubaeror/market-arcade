//! Campaign caps, cooldowns, tie-in atomicity and skipped/tight campaign guards.

use engine::world::{World, initialize_new_world};

use crate::common;

use super::support::*;

fn campaign_tie_in_test_world(seed: u64, with_boomer: bool) -> (World, Option<String>) {
    let mut world = new_world_at(seed, T0);
    clear_booms_for_test(&mut world);
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    world.rules.promos.upcoming_campaigns = 0;
    world.rules.promos.hero_min_active = 1;
    world.rules.promos.hero_target_active = 1;
    world.rules.promos.max_hero_campaigns = 6;
    world.rules.promos.max_concurrent = 32;
    world.rules.booms.max_active = 4;
    let nonboom_id = if with_boomer {
        let templates = world.world_events.content.promo_campaigns.clone();
        world
            .world_events
            .content
            .promo_campaigns
            .retain(|template| template.kind == "boomer");
        world.ensure_vault_campaigns();
        world.world_events.content.promo_campaigns = templates;
        Some(
            world
                .vault
                .promo_campaigns
                .iter()
                .find(|campaign| campaign.kind == "boomer")
                .expect("boomer campaign created")
                .id
                .clone(),
        )
    } else {
        None
    };
    world
        .trigger_boom_template("boom_sticker_boom", "test", world.world_time_ms)
        .expect("sticker boom");
    world
        .trigger_boom_template("boom_capsule_container", "test", world.world_time_ms)
        .expect("capsule boom");
    (world, nonboom_id)
}

fn promo_end_times_for_campaign(world: &World, campaign_id: &str) -> Vec<(String, i64)> {
    let mut ends: Vec<(String, i64)> = world
        .vault
        .promos
        .iter()
        .filter(|promo| promo.campaign_id.as_deref() == Some(campaign_id))
        .map(|promo| (promo.id.clone(), promo.end_at_ms))
        .collect();
    ends.sort();
    ends
}

#[test]
fn campaign_global_promo_cap_hero_min_and_clearance_cap_enforced() {
    let mut world = new_world_at(730, T0);
    clear_booms_for_test(&mut world);
    world.rules.promos.max_concurrent = 12;
    world.rules.promos.max_clearance_concurrent = 8;
    world.rules.promos.hero_min_active = 3;
    world.rules.promos.hero_target_active = 4;
    world.rules.promos.max_hero_campaigns = 5;
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    world.mib.pending.clear();
    world.ensure_vault_campaigns();
    let now = world.world_time_ms;
    let active = world.vault_active_campaign_views(None).expect("views");
    assert!(
        (3..=5).contains(&active.len()),
        "hero_min must be preserved under tight cap, got {}",
        active.len()
    );
    assert!(active.iter().all(|campaign| !campaign.items.is_empty()));
    assert!(world.vault_live_promo_count(now) <= 12);
    assert!(world.vault_active_promo_count(now) <= 12);
    for _ in 0..12 {
        world.advance_ticks(1);
        let now = world.world_time_ms;
        assert!(
            world.vault_live_promo_count(now) <= 12,
            "global promo cap exceeded: {} > 12 (promos {:?})",
            world.vault_live_promo_count(now),
            world
                .vault
                .promos
                .iter()
                .filter(|p| p.end_at_ms > now && p.remaining() > 0)
                .map(|p| (&p.id, &p.kind, p.start_at_ms, p.end_at_ms))
                .collect::<Vec<_>>()
        );
        assert!(world.vault_active_promos_at(now).len() <= 12);
        assert!(
            world
                .vault
                .promos
                .iter()
                .filter(|promo| promo.is_active(now) && promo.kind == "clearance")
                .count()
                <= 8
        );
    }
    // Separate clearance cap with enough global capacity.
    world.rules.promos.max_concurrent = 40;
    world.rules.promos.max_clearance_concurrent = 2;
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    world.ensure_vault_campaigns();
    for _ in 0..12 {
        world.advance_ticks(1);
        let now = world.world_time_ms;
        let clearance_active = world
            .vault
            .promos
            .iter()
            .filter(|promo| promo.is_active(now) && promo.kind == "clearance")
            .count();
        assert!(
            clearance_active <= 2,
            "clearance cap exceeded: {clearance_active}"
        );
        assert!(world.vault_live_promo_count(now) <= 40);
    }
}

#[test]
fn boom_cooldown_honors_config_and_natural_campaign_activation_marks_last_promo() {
    let mut world = new_world_at(730, T0);
    clear_booms_for_test(&mut world);
    world.rules.booms.cadence_ms = 10_000_000_000;
    world.rules.booms.cooldown_ms = 555_000_000;
    world.world_events.boom_bootstrapped = false;
    world.world_events.last_boom_started_ms = None;
    world.world_events.next_boom_due_ms = None;
    world.world_events.active_booms.clear();
    world.world_events.boom_history.clear();
    world.world_events.boom_cooldowns.clear();
    world.world_events.cooldowns.clear();
    world.ensure_boom_bootstrap();
    let started = world
        .active_boom_views()
        .into_iter()
        .next()
        .expect("bootstrap boom");
    let cooldown_until = world
        .world_events
        .boom_cooldowns
        .get(&started.template_id)
        .copied()
        .expect("cooldown entry");
    assert_eq!(cooldown_until, world.world_time_ms + 555_000_000);
    // Before the effective (max template/config) cooldown expires, scheduler
    // must not restart the same template even after the old boom is cleared.
    world.world_events.active_booms.clear();
    world.world_events.next_boom_due_ms = Some(cooldown_until - 1);
    world.world_time_ms = cooldown_until - 1;
    world.world_events.last_tick_index = None;
    world.on_world_events_tick(world.world_time_ms);
    assert!(
        world
            .active_boom_views()
            .iter()
            .all(|view| view.template_id != started.template_id),
        "template restarted before configured cooldown"
    );

    // Natural activation of the scheduled upcoming campaign sets
    // last_promo_at_ms on its featured SKUs.
    let mut world = new_world_at(730, T0);
    let upcoming = world
        .vault
        .promo_campaigns
        .iter()
        .find(|campaign| world.vault_campaign_state(campaign, world.world_time_ms) == "upcoming")
        .cloned()
        .expect("upcoming campaign");
    let start = upcoming.starts_at_ms;
    for sku in &upcoming.featured_skus {
        let last = world
            .vault
            .skus
            .get(sku)
            .and_then(|state| state.last_promo_at_ms);
        assert!(last.is_none_or(|last| last < start));
    }
    world.world_time_ms = start.saturating_add(1);
    world.ensure_vault_campaigns();
    let stored = world
        .vault
        .promo_campaigns
        .iter()
        .find(|campaign| campaign.id == upcoming.id)
        .cloned()
        .expect("upcoming stored");
    assert_eq!(
        world.vault_campaign_state(&stored, world.world_time_ms),
        "active"
    );
    for sku in &stored.featured_skus {
        assert_eq!(
            world
                .vault
                .skus
                .get(sku)
                .and_then(|state| state.last_promo_at_ms),
            Some(world.world_time_ms),
            "naturally activated promo must set last_promo_at_ms for {sku}"
        );
    }
}

#[test]
fn boom_tie_in_capacity_eviction_is_atomic_and_preserves_other_boom_tie_ins() {
    // Success: capacity pressure evicts only the non-boom campaign and leaves
    // both active boom tie-ins untouched.
    let (mut world, nonboom_id) = campaign_tie_in_test_world(730, true);
    let nonboom_id = nonboom_id.expect("boomer campaign id");
    let now = world.world_time_ms;
    let sticker_id = world
        .vault
        .promo_campaigns
        .iter()
        .find(|campaign| campaign.kind == "sticker_boom")
        .expect("sticker boom campaign")
        .id
        .clone();
    let capsule_id = world
        .vault
        .promo_campaigns
        .iter()
        .find(|campaign| campaign.kind == "capsule_case_sale")
        .expect("capsule boom campaign")
        .id
        .clone();
    let sticker_ends_before = promo_end_times_for_campaign(&world, &sticker_id);
    let capsule_ends_before = promo_end_times_for_campaign(&world, &capsule_id);
    let nonboom_live = world
        .vault
        .promos
        .iter()
        .filter(|promo| {
            promo.campaign_id.as_deref() == Some(nonboom_id.as_str())
                && promo.end_at_ms > now
                && promo.remaining() > 0
        })
        .count();
    let live_before = world.vault_live_promo_count(now);
    let min_featured = 4usize;
    let max_after_evict = live_before
        .saturating_sub(nonboom_live)
        .saturating_add(min_featured);
    assert!(live_before.saturating_add(min_featured) > max_after_evict);
    world.rules.promos.max_concurrent =
        u8::try_from(max_after_evict).expect("max_concurrent fits u8");
    world
        .trigger_boom_template("boom_knife_glove_fever", "test", now)
        .expect("knife boom");
    let state_of = |world: &World, campaign_id: &str| -> Option<&'static str> {
        world
            .vault
            .promo_campaigns
            .iter()
            .find(|campaign| campaign.id == campaign_id)
            .map(|campaign| world.vault_campaign_state(campaign, world.world_time_ms))
    };
    assert_eq!(state_of(&world, &sticker_id), Some("active"));
    assert_eq!(state_of(&world, &capsule_id), Some("active"));
    assert_eq!(state_of(&world, &nonboom_id), Some("ended"));
    assert_eq!(
        promo_end_times_for_campaign(&world, &sticker_id),
        sticker_ends_before,
        "other active boom tie-in promo windows must not be shortened"
    );
    assert_eq!(
        promo_end_times_for_campaign(&world, &capsule_id),
        capsule_ends_before,
        "other active boom tie-in promo windows must not be shortened"
    );
    let knife_id = world
        .vault
        .promo_campaigns
        .iter()
        .find(|campaign| campaign.kind == "knife_glove_deals")
        .expect("new knife boom campaign")
        .id
        .clone();
    assert_eq!(state_of(&world, &knife_id), Some("active"));
    assert!(
        world.vault_live_promo_count(world.world_time_ms)
            <= usize::from(world.rules.promos.max_concurrent)
    );

    // Failure: non-active-boom campaigns exist but even evicting them all cannot
    // make room; the call must return None without ending campaigns/promos.
    let (mut world, nonboom_id) = campaign_tie_in_test_world(731, true);
    let nonboom_id = nonboom_id.expect("boomer campaign id");
    let live_before = world.vault_live_promo_count(world.world_time_ms);
    world.rules.promos.max_concurrent =
        u8::try_from(live_before.saturating_sub(4)).expect("max_concurrent fits u8");
    let before = world.clone();
    assert_eq!(
        world.ensure_campaign_for_boom("knife_glove_fever", world.world_time_ms),
        None,
        "insufficient capacity must fail without creating a tie-in"
    );
    assert_eq!(
        world, before,
        "insufficient capacity must not partially evict campaigns/promos"
    );
    assert!(
        world
            .vault
            .promo_campaigns
            .iter()
            .find(|campaign| campaign.id == nonboom_id)
            .is_some_and(|campaign| campaign.ended_early_ms.is_none()),
        "non-boom campaign must stay active on failed creation"
    );

    // Failure: only active-boom tie-ins exist; capacity pressure must not evict
    // another active boom's campaign.
    let (mut world, nonboom_id) = campaign_tie_in_test_world(732, false);
    assert!(nonboom_id.is_none());
    let live_before = world.vault_live_promo_count(world.world_time_ms);
    world.rules.promos.max_concurrent =
        u8::try_from(live_before.saturating_sub(1)).expect("max_concurrent fits u8");
    let before = world.clone();
    assert_eq!(
        world.ensure_campaign_for_boom("knife_glove_fever", world.world_time_ms),
        None,
        "no evictable non-boom campaign means no boom tie-in is created"
    );
    assert_eq!(
        world, before,
        "active boom tie-in campaigns must not be evicted or shortened"
    );
}

#[test]
fn boom_tie_in_creation_failure_restores_world_after_evicting_victims() {
    let (mut world, nonboom_id) = campaign_tie_in_test_world(733, true);
    let nonboom_id = nonboom_id.expect("boomer campaign id");
    let now = world.world_time_ms;
    let nonboom_live = world
        .vault
        .promos
        .iter()
        .filter(|promo| {
            promo.campaign_id.as_deref() == Some(nonboom_id.as_str())
                && promo.end_at_ms > now
                && promo.remaining() > 0
        })
        .count();
    let live_before = world.vault_live_promo_count(now);
    let min_featured = 4usize;
    let max_after_evict = live_before
        .saturating_sub(nonboom_live)
        .saturating_add(min_featured);
    assert!(
        nonboom_live > 0,
        "fixture must have a live evictable victim"
    );
    assert!(
        live_before.saturating_add(min_featured) > max_after_evict,
        "capacity forces eviction of the non-boom victim before creation"
    );
    world.rules.promos.max_concurrent =
        u8::try_from(max_after_evict).expect("max_concurrent fits u8");
    // Keep the eviction plan identical but make post-eviction campaign
    // creation fail: no knives/gloves remain eligible for featured selection.
    let knife_glove_skus: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| matches!(meta.category.as_str(), "knives" | "gloves"))
        .map(|(sku, _)| sku.clone())
        .collect();
    assert!(!knife_glove_skus.is_empty());
    for sku in &knife_glove_skus {
        world.vault.stock_units.insert(sku.clone(), 0);
    }
    let before = world.clone();
    assert_eq!(
        world.ensure_campaign_for_boom("knife_glove_fever", now),
        None,
        "empty knife/glove candidate pool must fail creation after eviction"
    );
    assert_eq!(
        world, before,
        "failed creation after victim eviction must restore the complete pre-call World"
    );
    assert!(
        world
            .vault
            .promo_campaigns
            .iter()
            .find(|campaign| campaign.id == nonboom_id)
            .is_some_and(|campaign| campaign.ended_early_ms.is_none()),
        "evicted victim must be restored active/present after rollback"
    );
}

#[test]
fn skipped_campaign_does_not_top_up_stock_or_mutate_ledger_without_virtual_stock() {
    let data_dir = common::curated_data_dir();
    let (mut catalog, content) = common::load_catalog_and_content(&data_dir);
    let container_skus: std::collections::BTreeSet<String> = catalog
        .containers
        .iter()
        .map(|container| container.sku.clone())
        .collect();
    for sku in &mut catalog.skus {
        if container_skus.contains(&sku.id) {
            // Reference 1c makes the EV acquisition floor exceed the reference,
            // so no positive container promo discount is safe.
            sku.seed_price_cents = 1;
        }
    }
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    assert!(
        !world.vault_virtual_stock_enabled(),
        "fixture must exercise the curated/non-virtual stock path"
    );
    clear_booms_for_test(&mut world);
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    world.rules.promos.upcoming_campaigns = 0;
    world.rules.promos.hero_min_active = 1;
    world.rules.promos.hero_target_active = 1;
    world.rules.promos.max_hero_campaigns = 1;
    world.rules.promos.max_concurrent = 32;
    world.rules.promos.featured_skus_range = vec![4, 5];
    world
        .world_events
        .content
        .promo_campaigns
        .retain(|template| template.kind == "capsule_case_sale");
    assert!(
        world.catalog.skus.iter().any(|(sku, meta)| {
            meta.category == "cases_capsules"
                && world.catalog.container_by_sku(sku).is_some()
                && world.vault_stock_units(sku) > 0
        }),
        "fixture requires stocked curated containers in the campaign candidate pool"
    );
    let stock_before = world.vault.stock_units.clone();
    let vault_skus_before = world.vault.skus.clone();
    let inventory_before = world.inventory.clone();
    let ledger_before = world.supply_ledger.clone();
    let serial_before = world.vault.next_campaign_serial;
    world.ensure_vault_campaigns();
    assert!(
        world.vault.promo_campaigns.is_empty(),
        "campaign below featured minimum must be skipped"
    );
    assert!(world.vault.promos.is_empty());
    assert_eq!(world.vault.next_campaign_serial, serial_before);
    assert_eq!(
        world.vault.stock_units, stock_before,
        "skipped campaign must not leave orphan stock top-ups"
    );
    assert_eq!(world.vault.skus, vault_skus_before);
    assert_eq!(world.inventory, inventory_before);
    assert_eq!(world.supply_ledger, ledger_before);
}

#[test]
fn tight_cap_never_truncates_campaign_below_featured_minimum() {
    let mut world = new_world_at(730, T0);
    clear_booms_for_test(&mut world);
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.next_campaign_serial = 1;
    world.vault.next_promo_serial = 1;
    world.rules.promos.max_concurrent = 3;
    world.rules.promos.max_clearance_concurrent = 1;
    world.rules.promos.hero_min_active = 1;
    world.rules.promos.hero_target_active = 1;
    world.rules.promos.max_hero_campaigns = 1;
    world.rules.promos.upcoming_campaigns = 0;
    world.rules.promos.featured_skus_range = vec![4, 5];
    world.ensure_vault_campaigns();
    assert!(
        world.vault.promo_campaigns.is_empty(),
        "cap below featured minimum must not create a truncated campaign"
    );

    world.rules.promos.max_concurrent = 4;
    world.ensure_vault_campaigns();
    let active = world.vault_active_campaign_views(None).expect("campaigns");
    assert_eq!(active.len(), 1);
    assert!(
        active[0].featured_skus.len() >= 4,
        "campaign must keep featured minimum, got {}",
        active[0].featured_skus.len()
    );
    assert!(world.vault_live_promo_count(world.world_time_ms) <= 4);
}
