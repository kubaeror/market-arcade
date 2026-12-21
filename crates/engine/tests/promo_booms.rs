//! Batch P: hero promotion campaigns, deals sections and sticker/category
//! boom lifecycle, lifecycle reversion, determinism and scheduler guarantees.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::Difficulty;
use engine::vault::{buyback_guard_cap, sku_quote};
use engine::world::{World, initialize_new_world};
use engine::world_events::BoomView;

const T0: i64 = 7 * 86_400_000 * 1000;

fn load() -> (domain::catalog::Catalog, domain::content::ContentBundle) {
    let data_dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../data");
    common::load_catalog_and_content(&data_dir)
}

fn new_world_at(seed: u64, now_ms: i64) -> World {
    let (catalog, content) = load();
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, seed, now_ms).expect("world initializes")
}

fn new_world() -> World {
    new_world_at(730, T0)
}

fn clear_booms_for_test(world: &mut World) {
    world.world_events.active_booms.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.world_events.boom_history.clear();
    world.world_events.last_boom_started_ms = None;
    world.world_events.next_boom_due_ms = None;
    world.world_events.boom_cooldowns.clear();
    world.world_events.boom_bootstrapped = true;
    world.rules.booms.cadence_ms = 10_000_000_000;
    world.rules.booms.bust_chance_bps = 0;
    world.sync_active_event_kinds(world.world_time_ms);
}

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
fn hero_campaigns_exist_fresh_with_real_discounted_stock() {
    let world = new_world();
    let active = world.vault_active_campaign_views(None).expect("views");
    assert!(
        (4..=6).contains(&active.len()),
        "expected 4-6 active hero campaigns, got {}",
        active.len()
    );
    let upcoming = world.vault_upcoming_campaign_views(None).expect("upcoming");
    assert!(!upcoming.is_empty(), "expected scheduled upcoming campaign");
    assert_eq!(upcoming[0].state, "upcoming");
    assert!(upcoming[0].starts_at_ms > world.world_time_ms);
    let mut kinds = std::collections::BTreeSet::new();
    for campaign in &active {
        assert_eq!(campaign.state, "active");
        assert!(kinds.insert(campaign.kind.clone()), "duplicate active kind");
        assert!(!campaign.title.is_empty());
        assert!(!campaign.eyebrow.is_empty());
        assert!(!campaign.cta.label.is_empty());
        assert!(!campaign.cta.link.is_empty());
        assert!(campaign.cta.filter.promo_only);
        assert!(!campaign.theme.is_empty());
        assert!(campaign.accent.starts_with('#'));
        assert!(campaign.gradient.starts_with("linear-gradient"));
        assert!(campaign.stock_total > 0);
        assert!(campaign.stock_left > 0);
        assert!(campaign.stock_left <= campaign.stock_total);
        assert!(campaign.countdown_ms > 0);
        assert!(!campaign.featured_skus.is_empty());
        assert!(!campaign.items.is_empty());
        assert!(campaign.discount_bps.min_bps >= 1_500);
        assert!(campaign.discount_bps.actual_bps > 0);
        for item in &campaign.items {
            assert!(item.stock_units > 0, "{} featured out of stock", item.sku);
            assert!(item.price_cents > 0);
            assert!(item.sale_price_cents > 0);
            assert!(
                item.sale_price_cents < item.reference_price_cents,
                "{} is not actually discounted: sale {} ref {}",
                item.sku,
                item.sale_price_cents,
                item.reference_price_cents
            );
            assert!(item.discount_bps > 0);
            assert!(item.promo_id.is_some());
            assert!(!item.name.is_empty());
            assert!(!item.image.is_empty());
        }
        // Every campaign maps to real active promo records.
        let promo_count = world
            .vault
            .promos
            .iter()
            .filter(|promo| promo.campaign_id.as_deref() == Some(campaign.id.as_str()))
            .count();
        assert!(promo_count >= campaign.featured_skus.len());
    }
    assert!(kinds.contains("sticker_boom") || kinds.contains("capsule_case_sale"));
    // R14: every active promo quote respects the buyback guard.
    let margin = i64::try_from(world.rules.vault.min_buyback_margin_bps).unwrap_or(300);
    for promo in world.vault_active_promos() {
        let quote = sku_quote(&world, &promo.sku, None).expect("quote");
        assert!(quote.promo.is_some());
        if let Some(buyback) = quote.buyback_cents {
            assert!(buyback <= buyback_guard_cap(quote.sale_cents, margin));
        }
    }
}

#[test]
fn campaign_rotation_countdown_determinism_and_deals_rows() {
    let mut a = new_world();
    let b = new_world();
    let a_views = a.vault_active_campaign_views(None).expect("views");
    let b_views = b.vault_active_campaign_views(None).expect("views");
    assert_eq!(a_views, b_views, "campaigns must be deterministic by seed");
    let before_ids: Vec<String> = a_views.iter().map(|v| v.id.clone()).collect();
    let earliest_end = a_views
        .iter()
        .map(|v| v.ends_at_ms)
        .min()
        .expect("active campaign");
    let first_countdown = a_views
        .iter()
        .find(|v| v.ends_at_ms == earliest_end)
        .map_or(0, |v| v.countdown_ms);
    a.world_time_ms = earliest_end + 1;
    a.ensure_vault_campaigns();
    let after = a.vault_active_campaign_views(None).expect("rotated");
    assert!((4..=6).contains(&after.len()));
    assert!(
        after.iter().any(|view| !before_ids.contains(&view.id)),
        "expired campaigns must be rotated with new ids"
    );
    assert!(after.iter().all(|view| view.ends_at_ms > earliest_end));
    assert!(first_countdown > 0);
    // Countdown decreases as game time advances inside the window.
    let mut world = new_world();
    let view = world
        .vault_active_campaign_views(None)
        .expect("views")
        .into_iter()
        .next()
        .expect("campaign");
    let before = view.countdown_ms;
    world.world_time_ms += 60_000;
    let after_view = world
        .vault_active_campaign_views(None)
        .expect("views")
        .into_iter()
        .find(|v| v.id == view.id)
        .expect("same campaign");
    assert_eq!(after_view.countdown_ms, before - 60_000);

    // Deals rows: campaign sections plus Best Deals/knives/stickers/under $5,
    // every item a real discount with stock.
    let sections = world.vault_deal_sections(None, 5).expect("deals");
    assert!(sections.iter().any(|s| s.campaign_id.is_some()));
    assert!(sections.iter().any(|s| s.id == "best_deals"));
    assert!(sections.iter().any(|s| s.id == "knives_gloves"));
    assert!(sections.iter().any(|s| s.id == "stickers"));
    assert!(sections.iter().any(|s| s.id == "under_5"));
    for section in &sections {
        assert!(section.items.len() <= 5);
        for item in &section.items {
            assert!(item.stock_units > 0);
            assert!(item.sale_price_cents < item.reference_price_cents);
            assert!(item.discount_bps > 0);
        }
    }
    let stickers = sections
        .iter()
        .find(|s| s.id == "stickers")
        .expect("stickers row");
    assert!(
        stickers
            .items
            .iter()
            .all(|item| item.category == "stickers")
    );
    let under = sections
        .iter()
        .find(|s| s.id == "under_5")
        .expect("under 5 row");
    assert!(under.items.iter().all(|item| item.sale_price_cents <= 500));
}

#[test]
fn legacy_snapshot_hydrates_campaigns_and_boom_without_reset() {
    let (catalog, content) = load();
    let config = content.config.clone();
    let mut old = new_world();
    // Simulate the old production snapshot: six generic clearance promos, no
    // campaign records/templates, no booms, low featured stock on some SKUs.
    let now = old.world_time_ms;
    old.vault.promo_campaigns.clear();
    old.vault.promos.clear();
    let mut clearance_skus: Vec<String> = old
        .catalog
        .skus
        .values()
        .filter(|meta| meta.category == "stickers")
        .map(|meta| meta.base_id.clone())
        .collect();
    clearance_skus.sort();
    clearance_skus.dedup();
    let mut added = 0;
    for sku in old.catalog.skus.keys() {
        if old
            .catalog
            .sku(sku)
            .is_some_and(|m| m.category == "stickers")
            && added < 6
        {
            old.vault.promos.push(engine::vault::Promo {
                id: format!("promo_{:08}", added + 1),
                kind: "clearance".to_string(),
                sku: sku.clone(),
                discount_bps: 2_500,
                qty_limit: 12,
                qty_sold: 0,
                start_at_ms: now,
                end_at_ms: now + 86_400_000,
                created_at_ms: now,
                campaign_id: None,
                campaign_kind: None,
            });
            added += 1;
        }
    }
    old.vault.next_promo_serial = 7;
    old.vault.next_campaign_serial = 1;
    old.world_events.content.promo_campaigns.clear();
    old.world_events.content.boom_events.clear();
    old.world_events.active_booms.clear();
    old.world_events.boom_history.clear();
    old.world_events.next_boom_serial = 1;
    old.world_events.last_boom_started_ms = None;
    old.world_events.next_boom_due_ms = None;
    old.world_events.boom_cooldowns.clear();
    old.world_events.boom_bootstrapped = false;
    old.world_events.events.retain(|event| event.tier != "boom");
    // Drain featured stock on a sticker SKU to simulate the low-stock live world.
    let low_sku = old
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| meta.category == "stickers")
        .map(|(sku, _)| sku.clone())
        .expect("sticker sku");
    old.vault.stock_units.insert(low_sku.clone(), 0);
    let revision_before = old.revision;
    let value = old.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value).expect("decode");
    decoded.hydrate_legacy_market(&catalog, &config);
    decoded.hydrate_world_content(&content);
    assert_eq!(
        decoded.revision, revision_before,
        "hydration must not break the persisted row revision"
    );
    assert_eq!(
        decoded.rules.promos.max_concurrent,
        config.promos.max_concurrent
    );
    let active = decoded
        .vault_active_campaign_views(None)
        .expect("hydrated campaigns");
    assert!(
        (4..=6).contains(&active.len()),
        "legacy world must hydrate 4-6 hero campaigns, got {}",
        active.len()
    );
    assert!(!decoded.active_boom_views().is_empty());
    assert!(
        decoded
            .active_boom_kinds()
            .iter()
            .any(|kind| kind == "sticker_boom")
    );
    assert_eq!(decoded.world_events.content.promo_campaigns.len(), 9);
    assert_eq!(decoded.world_events.content.boom_events.len(), 7);
    // Existing clearance promos are preserved alongside campaign promos.
    assert!(
        decoded
            .vault
            .promos
            .iter()
            .any(|promo| promo.kind == "clearance" && promo.campaign_id.is_none())
    );
    // Featured stock was topped up through normal House supply.
    let restored = decoded.vault_active_campaign_views(None).expect("views");
    let any_low_featured = restored
        .iter()
        .flat_map(|view| view.featured_skus.iter())
        .any(|sku| sku == &low_sku);
    if any_low_featured {
        assert!(decoded.vault_stock_units(&low_sku) > 0);
    }
    assert!(
        restored
            .iter()
            .all(|view| view.stock_left > 0 && !view.items.is_empty())
    );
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
fn bust_correction_event_negative_rise_and_partial_recovery() {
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
    let rest = u64::try_from((runtime.ends_at_ms - world.world_time_ms) / world.rules.tick_ms)
        .unwrap_or(1)
        .max(1)
        + 1;
    world.advance_ticks(rest);
    let recovered = average_reference(&world, &targets);
    assert!(
        recovered > low,
        "bust unwind should partially recover: low {low} recovered {recovered}"
    );
    assert!(recovered < pre, "net correction remains after unwind");
    let view = BoomView {
        kind: "sticker_bust".to_string(),
        is_bust: true,
        ..BoomView::default()
    };
    assert!(view.is_bust);
}
