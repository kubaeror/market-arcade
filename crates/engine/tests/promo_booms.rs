//! Batch P: hero promotion campaigns, deals sections and sticker/category
//! boom lifecycle, lifecycle reversion, determinism and scheduler guarantees.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeMap;

use domain::enums::Difficulty;
use engine::inventory::{MoveInventoryRequest, StackMoveRequest};
use engine::mib::MibSignal;
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, buyback_guard_cap,
    sku_quote,
};
use engine::world::{World, initialize_new_world};
use engine::world_events::BoomView;

const T0: i64 = 7 * 86_400_000 * 1000;

fn load() -> (domain::catalog::Catalog, domain::content::ContentBundle) {
    let data_dir = common::curated_data_dir();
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
    assert_eq!(world.revision, 1, "fresh seed must not bump revision");
    assert!(
        world
            .active_event_kinds()
            .iter()
            .any(|kind| kind == "sticker_boom"),
        "fresh world must expose the bootstrap boom kind immediately: {:?}",
        world.active_event_kinds()
    );
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::AttentionSignal { reason, .. } if reason == "boom_sticker_boom"
    )));
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::DemandSignal { source, .. } if source.starts_with("vault_campaign_")
    )));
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
    assert!(
        kinds.contains("sticker_boom") || kinds.contains("capsule_case_sale"),
        "active hero campaign kinds: {kinds:?}"
    );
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
    assert!(sections.iter().any(|s| s.id == "cases_capsules"));
    assert!(sections.iter().any(|s| s.id == "under_5"));
    for section in &sections {
        assert!(section.items.len() <= 5);
        for item in &section.items {
            assert!(item.stock_units > 0);
            assert!(item.sale_price_cents < item.reference_price_cents);
            assert!(item.discount_bps > 0);
            if item.promo_id.is_some() {
                assert!(item.promo_discount_bps.is_some());
                assert!(item.promo_remaining > 0);
            }
        }
    }
    let best = sections
        .iter()
        .find(|s| s.id == "best_deals")
        .expect("best deals");
    assert!(
        !best.items.is_empty(),
        "best_deals must contain promo deals"
    );
    assert!(
        best.items
            .iter()
            .all(|item| item.promo_id.is_some() && item.promo_discount_bps.is_some())
    );
    let generic_with_promo = sections
        .iter()
        .filter(|s| s.campaign_id.is_none() && s.id != "best_deals")
        .flat_map(|s| s.items.iter())
        .filter(|item| item.promo_id.is_some())
        .count();
    assert!(
        generic_with_promo > 0,
        "generic deals rows must carry active promo metadata"
    );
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
    assert!(stickers.cta.link.contains("category=stickers"));
    assert_eq!(stickers.cta.filter.category.as_deref(), Some("stickers"));
    let cases = sections
        .iter()
        .find(|s| s.id == "cases_capsules")
        .expect("cases row");
    assert!(
        cases
            .items
            .iter()
            .all(|item| item.category == "cases_capsules")
    );
    assert!(cases.cta.link.contains("category=cases_capsules"));
    assert_eq!(cases.cta.filter.category.as_deref(), Some("cases_capsules"));
    let knives_row = sections
        .iter()
        .find(|s| s.id == "knives_gloves")
        .expect("knives row");
    assert!(knives_row.cta.link.contains("categories=knives,gloves"));
    assert_eq!(
        knives_row.cta.filter.categories,
        vec!["knives".to_string(), "gloves".to_string()]
    );
    let ceiling_dollars: i64 = knives_row
        .title
        .strip_prefix("Knives below $")
        .expect("knives title prefix")
        .parse()
        .expect("knives ceiling dollars");
    assert!(ceiling_dollars > 0);
    assert!(
        knives_row
            .items
            .iter()
            .all(|item| item.sale_price_cents < ceiling_dollars * 100),
        "title ceiling must be strictly above every returned knife/glove price"
    );
    if let Some(max_cents) = knives_row
        .items
        .iter()
        .map(|item| item.sale_price_cents)
        .max()
    {
        assert_eq!(ceiling_dollars, max_cents / 100 + 1);
    }
    let under = sections
        .iter()
        .find(|s| s.id == "under_5")
        .expect("under 5 row");
    assert!(under.items.iter().all(|item| item.sale_price_cents <= 500));
    assert!(!under.cta.link.contains("category="));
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
    decoded
        .hydrate_legacy_market(&catalog, &config)
        .expect("hydrate");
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
    assert!(
        decoded
            .active_event_kinds()
            .iter()
            .any(|kind| kind == "sticker_boom"),
        "hydrated legacy world must expose the bootstrap boom kind"
    );
    assert_eq!(decoded.world_events.content.promo_campaigns.len(), 13);
    assert_eq!(decoded.world_events.content.boom_events.len(), 9);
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
fn projected_time_views_are_consistent_and_non_mutating() {
    let world = new_world();
    let stored = world.world_time_ms;
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let shown = world
        .vault_active_campaign_views(None)
        .expect("views")
        .into_iter()
        .next()
        .expect("active campaign");
    let future = shown.ends_at_ms + 1;
    let active_future = world
        .vault_active_campaign_views_at(None, future)
        .expect("future views");
    assert!(!active_future.iter().any(|view| view.id == shown.id));
    let all_future = world
        .vault_campaign_views_at(true, None, future)
        .expect("all future");
    let stale = all_future
        .iter()
        .find(|view| view.id == shown.id)
        .expect("campaign history");
    assert_eq!(stale.state, "ended");
    assert_eq!(stale.countdown_ms, 0);
    let later_shown = world
        .vault_campaign_views_at(false, None, stored + 60_000)
        .expect("later")
        .into_iter()
        .find(|view| view.id == shown.id);
    if let Some(later) = later_shown {
        assert!(later.countdown_ms < shown.countdown_ms);
    }
    let boom = world
        .active_boom_views()
        .into_iter()
        .next()
        .expect("active boom");
    let boom_future = boom.ends_at_ms + 1;
    assert!(
        world
            .active_boom_views_at(boom_future)
            .iter()
            .all(|view| view.id != boom.id)
    );
    assert!(!world.active_boom_kinds_at(boom_future).contains(&boom.kind));
    let summary = world.vault_campaign_summary_at(boom_future);
    assert!(
        !summary
            .active_boom_kinds
            .iter()
            .any(|kind| kind == &boom.kind)
    );
    assert_eq!(
        summary.active_campaigns,
        world
            .vault_active_campaign_views_at(None, boom_future)
            .expect("active future")
            .len()
    );
    let deals = world
        .vault_deal_sections_at(None, 4, boom_future)
        .expect("deals future");
    for section in &deals {
        for item in &section.items {
            assert!(item.sale_price_cents < item.reference_price_cents);
            assert!(item.stock_units > 0);
        }
    }
    assert_eq!(
        world.to_snapshot_value().expect("snapshot"),
        snapshot,
        "projected-time reads must not mutate world state"
    );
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

#[test]
fn hydration_preserves_snapshot_rules_and_existing_state() {
    let (catalog, content) = load();
    let config = content.config.clone();
    let mut old = new_world_at(731, T0);
    let now = old.world_time_ms;
    old.vault.promo_campaigns.clear();
    old.vault.promos.clear();
    old.vault.next_campaign_serial = 1;
    old.vault.next_promo_serial = 1;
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
    old.rules.promos.max_concurrent = 17;
    old.rules.promos.hero_min_active = 3;
    old.rules.promos.hero_target_active = 4;
    old.rules.promos.max_hero_campaigns = 5;
    old.rules.promos.max_clearance_concurrent = 4;
    old.rules.booms.cadence_ms = 12_345_678;
    old.rules.booms.cooldown_ms = 555_000_000;
    old.rules.booms.max_active = 1;
    old.progression.active_event_kinds = vec!["major".to_string()];
    old.mib.pending.push(MibSignal::AttentionSignal {
        sku: None,
        score_bps: 1_234,
        reason: "legacy_pending".to_string(),
        related_id: None,
    });
    let revision_before = old.revision;
    let value = old.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value).expect("decode");
    decoded
        .hydrate_legacy_market(&catalog, &config)
        .expect("hydrate");
    decoded.hydrate_world_content(&content);
    assert_eq!(decoded.revision, revision_before);
    assert_eq!(decoded.rules.promos.max_concurrent, 17);
    assert_eq!(decoded.rules.promos.hero_min_active, 3);
    assert_eq!(decoded.rules.promos.hero_target_active, 4);
    assert_eq!(decoded.rules.promos.max_hero_campaigns, 5);
    assert_eq!(decoded.rules.booms.cadence_ms, 12_345_678);
    assert_eq!(decoded.rules.booms.cooldown_ms, 555_000_000);
    assert_eq!(decoded.rules.booms.max_active, 1);
    let kinds = decoded.active_event_kinds();
    assert!(kinds.contains(&"major".to_string()));
    assert!(kinds.contains(&"sticker_boom".to_string()));
    assert!(decoded.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::AttentionSignal { reason, .. } if reason == "legacy_pending"
    )));
    assert!(decoded.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::AttentionSignal { reason, .. } if reason == "boom_sticker_boom"
    )));
    let active = decoded.vault_active_campaign_views(None).expect("views");
    assert!((3..=5).contains(&active.len()));
    assert!(decoded.vault_live_promo_count(now) <= 17);
    assert!(!decoded.active_boom_views().is_empty());
}

#[test]
fn legacy_default_promos_migrate_but_custom_rules_are_preserved() {
    let (catalog, content) = load();
    let config = content.config.clone();
    let mut old = new_world_at(732, T0);
    old.vault.promo_campaigns.clear();
    old.vault.promos.clear();
    old.world_events.content.promo_campaigns.clear();
    old.world_events.content.boom_events.clear();
    old.world_events.active_booms.clear();
    old.world_events.boom_history.clear();
    old.world_events.last_boom_started_ms = None;
    old.world_events.next_boom_due_ms = None;
    old.world_events.boom_bootstrapped = false;
    old.rules.promos.max_concurrent = 6;
    old.rules.promos.max_clearance_concurrent = config.promos.max_clearance_concurrent;
    old.rules.promos.duration_range_ms = vec![3_600_000, 259_200_000];
    old.rules.promos.stock_limit_range = vec![5, 200];
    old.rules.promos.min_discount_bps = 1_000;
    old.rules.promos.max_discount_bps = config.promos.max_discount_bps;
    old.rules.promos.clearance_discount_bps = 2_500;
    let value = old.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value).expect("decode");
    decoded
        .hydrate_legacy_market(&catalog, &config)
        .expect("hydrate");
    assert_eq!(
        decoded.rules.promos.max_concurrent, config.promos.max_concurrent,
        "pre-Batch-P default promo config migrates to shipped config"
    );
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
fn r14_promo_purchase_marker_survives_locker_move_and_caps_buyback() {
    let mut world = new_world_at(730, T0);
    let alice = world
        .create_profile("Promo Marker", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    let campaign = world
        .vault_active_campaign_views(Some(&alice))
        .expect("campaigns")
        .into_iter()
        .find(|campaign| {
            campaign.items.iter().any(|item| {
                item.stackable && item.stock_units > 0 && item.sale_price_cents <= 20_000
            })
        })
        .expect("campaign with affordable stackable");
    let item = campaign
        .items
        .iter()
        .find(|item| item.stackable && item.stock_units > 0 && item.sale_price_cents <= 20_000)
        .expect("item");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(item.sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: Some(item.sale_price_cents),
        }],
        expected_total_cents: Some(item.sale_price_cents),
        accept_changed: true,
    };
    let purchased = world
        .execute_checkout(&alice, &request, world.world_time_ms)
        .expect("promo checkout");
    let stack = purchased.purchased_stacks[0].clone();
    assert_eq!(purchased.total_cents, item.sale_price_cents);
    assert!(
        world
            .inventory
            .stacks
            .get(&stack.stack_id)
            .is_some_and(|stack| stack.promo_purchase),
        "promo purchase must set promo_purchase marker"
    );
    world
        .move_inventory(
            &alice,
            &MoveInventoryRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackMoveRequest {
                    stack_id: stack.stack_id.clone(),
                    qty: None,
                }],
                locker_id: Some("locker_2".to_string()),
            },
        )
        .expect("move stack to locker");
    let moved = world
        .inventory
        .stacks
        .get(&stack.stack_id)
        .expect("moved stack");
    assert_eq!(moved.locker_id.as_deref(), Some("locker_2"));
    assert!(moved.promo_purchase, "marker must survive locker move");
    let margin = i64::try_from(world.rules.vault.min_buyback_margin_bps).unwrap_or(300);
    world.advance_ticks(7);
    let buyback_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(item.sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let preview = world
        .preview_buyback(&alice, &buyback_request)
        .expect("buyback preview");
    assert!(
        preview.total_cents <= buyback_guard_cap(purchased.total_cents, margin),
        "promo-purchased stack payout must be capped by purchase basis guard"
    );
    assert!(
        preview.total_cents < purchased.total_cents,
        "promo-buy then buyback must lose money"
    );
}

#[test]
fn promo_to_market_and_wanted_loop_is_not_guaranteed_profit() {
    let mut world = new_world_at(730, T0);
    let alice = world
        .create_profile("Promo Loop", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let _ = world.advance_ticks(12);
    // Pick the deepest active stackable campaign promo within balance.
    let balance = world.profile(&alice).expect("profile").balances.vault_cents;
    let mut chosen: Option<(String, String, i64, u64)> = None;
    for promo in world.vault_active_promos_at(world.world_time_ms) {
        let Some(meta) = world.catalog.sku(&promo.sku) else {
            continue;
        };
        if !meta.stackable
            || promo.campaign_id.is_none()
            || world.vault_stock_units(&promo.sku) == 0
        {
            continue;
        }
        let Ok(quote) = sku_quote(&world, &promo.sku, Some(&alice)) else {
            continue;
        };
        if quote.sale_cents <= balance / 2
            && quote.sale_cents > 0
            && chosen
                .as_ref()
                .is_none_or(|(_, _, _, disc)| promo.discount_bps > *disc)
        {
            chosen = Some((
                promo.sku.clone(),
                promo.id.clone(),
                quote.sale_cents,
                promo.discount_bps,
            ));
        }
    }
    let (sku, promo_id, sale_price, discount_bps) = chosen.expect("promo candidate");
    assert!(discount_bps >= 2_000);
    // Invariant: no resting bot buy order / bot wanted ad on active promo SKUs
    // is priced above the Vault promo sale quote.
    for promo in world.vault_active_promos_at(world.world_time_ms) {
        let Ok(quote) = sku_quote(&world, &promo.sku, None) else {
            continue;
        };
        for order in world.market.orders.values().filter(|order| {
            order.status.is_open()
                && order.sku == promo.sku
                && order.side == engine::market::OrderSide::Buy
        }) {
            assert!(
                order.price_cents.unwrap_or(0) <= quote.sale_cents,
                "bot buy order {} above promo sale on {}",
                order.id,
                promo.sku
            );
        }
        for ad in world.wanted.ads.values().filter(|ad| {
            ad.status == engine::wanted::WantedStatus::Open
                && ad.poster_kind == "bot"
                && ad.criteria.sku.as_deref() == Some(promo.sku.as_str())
        }) {
            assert!(
                ad.price_per_unit_cents <= quote.sale_cents,
                "bot wanted ad {} above promo sale on {}",
                ad.id,
                promo.sku
            );
        }
    }
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: Some(sale_price),
        }],
        expected_total_cents: Some(sale_price),
        accept_changed: true,
    };
    let purchased = world
        .execute_checkout(&alice, &request, world.world_time_ms)
        .expect("promo checkout");
    assert_eq!(purchased.total_cents, sale_price);
    let market_before = world
        .profile(&alice)
        .expect("profile")
        .balances
        .market_cents;
    world.advance_ticks(7);
    let still_active = world
        .vault_active_promo_at(&sku, world.world_time_ms)
        .is_some_and(|promo| promo.id == promo_id);
    if still_active {
        let sell_request = engine::market::requests::OrderRequest {
            kind: "market".to_string(),
            side: "sell".to_string(),
            sku: sku.clone(),
            qty: 1,
            ..Default::default()
        };
        if let Ok(preview) = world.preview_order(&alice, &sell_request)
            && preview.immediate_fill_qty > 0
            && let Some(confirm) = preview.confirm_price_cents
        {
            let sell_request = engine::market::requests::OrderRequest {
                min_price_per_unit_cents: Some(confirm),
                ..sell_request
            };
            let _ = world.place_order(&alice, &sell_request, world.world_time_ms);
        }
        let market_net = world
            .profile(&alice)
            .expect("profile")
            .balances
            .market_cents
            - market_before;
        assert!(
            market_net <= 0,
            "immediate market resale of active promo must not be guaranteed profit (sale {sale_price}, net {market_net})"
        );
    }
    let buyback_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    if let Ok(preview) = world.preview_buyback(&alice, &buyback_request) {
        assert!(
            preview.total_cents < purchased.total_cents,
            "buyback after promo purchase must lose money"
        );
    }
}

#[test]
fn upcoming_campaign_activation_cancels_overpriced_bot_wanted_ads() {
    use engine::wanted::{WantedAdRequest, WantedCriteria, WantedStatus};

    let mut world = new_world_at(730, T0);
    let upcoming = world
        .vault
        .promo_campaigns
        .iter()
        .find(|campaign| world.vault_campaign_state(campaign, world.world_time_ms) == "upcoming")
        .cloned()
        .expect("upcoming campaign");
    let sku = upcoming
        .featured_skus
        .first()
        .cloned()
        .expect("featured sku");
    let reference = world
        .quote(&sku, None)
        .expect("quote")
        .reference_price_cents;
    let poster = "bot_promo_poster";
    engine::economy::open_venue_account(&mut world, poster).expect("explicit poster account");
    engine::economy::fund_external_contribution(
        &mut world,
        poster,
        domain::enums::Wallet::Vault,
        reference.saturating_mul(4),
        engine::economy::ExternalFundingKind::Other,
        Some("test_promo_poster_funding".to_string()),
        "test funding",
        T0,
    )
    .expect("tracked poster funding");
    let ad = world
        .create_actor_wanted_ad(
            poster,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 2,
                price_per_unit_cents: reference.max(1),
                partial_fill: true,
                duration_ms: Some(86_400_000),
                title: "Bot over promo".to_string(),
            },
            world.world_time_ms,
        )
        .expect("bot wanted ad");
    assert_eq!(ad.poster_kind, "bot");
    assert_eq!(ad.status, WantedStatus::Open);
    world.world_time_ms = upcoming.starts_at_ms.saturating_add(1);
    world.ensure_vault_campaigns();
    let stored = world.wanted.ads.get(&ad.id).expect("ad stored");
    assert_eq!(
        stored.status,
        WantedStatus::Cancelled,
        "activation must cancel bot wanted ads priced above the promo sale"
    );
    assert_eq!(stored.escrow_remaining_cents, 0);
}

#[test]
#[allow(clippy::too_many_lines)]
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

#[test]
fn legacy_hydration_defers_bot_cancel_and_wallet_side_effects_to_tick() {
    use domain::Wallet;
    use engine::market::requests::OrderRequest;
    use engine::wanted::{WantedAdRequest, WantedCriteria, WantedStatus};

    let (catalog, content) = load();
    let config = content.config.clone();
    let stripping = |world: &mut World| {
        let now = world.world_time_ms;
        world.vault.promo_campaigns.clear();
        world.vault.promos.clear();
        world.vault.promo_overhangs.clear();
        world.vault.next_campaign_serial = 1;
        world.vault.next_promo_serial = 1;
        world.world_events.content.promo_campaigns.clear();
        world.world_events.content.boom_events.clear();
        world.world_events.active_booms.clear();
        world.world_events.boom_history.clear();
        world.world_events.next_boom_serial = 1;
        world.world_events.last_boom_started_ms = None;
        world.world_events.next_boom_due_ms = None;
        world.world_events.boom_cooldowns.clear();
        world.world_events.boom_bootstrapped = false;
        world
            .world_events
            .events
            .retain(|event| event.tier != "boom");
        // Keep one old-style clearance promo as in production snapshots.
        let sku = world
            .catalog
            .skus
            .iter()
            .find(|(_, meta)| meta.category == "stickers")
            .map(|(sku, _)| sku.clone())
            .expect("sticker sku");
        world.vault.promos.push(engine::vault::Promo {
            id: "promo_00000001".to_string(),
            kind: "clearance".to_string(),
            sku,
            discount_bps: 2_500,
            qty_limit: 12,
            qty_sold: 0,
            start_at_ms: now,
            end_at_ms: now + 86_400_000,
            created_at_ms: now,
            campaign_id: None,
            campaign_kind: None,
        });
        world.vault.next_promo_serial = 2;
    };
    let mut probe = new_world_at(733, T0);
    let alice = probe
        .create_profile("Hydration", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let _ = alice;
    probe.ensure_bots_initialized(T0);
    stripping(&mut probe);
    probe.hydrate_world_content(&content);
    let target_sku = probe
        .vault
        .promos
        .iter()
        .find(|promo| {
            promo.is_active(probe.world_time_ms)
                && promo.campaign_id.is_some()
                && promo.discount_bps >= 2_000
        })
        .map(|promo| promo.sku.clone())
        .expect("hydrated active campaign promo");
    let promo_sale = {
        let promo = probe.vault_active_promo(&target_sku).expect("promo");
        let reference = probe
            .quote(&target_sku, None)
            .expect("quote")
            .reference_price_cents;
        engine::vault::pricing::round_bps(
            reference,
            10_000 - i64::try_from(promo.discount_bps).unwrap_or(0),
        )
        .max(1)
    };
    let overpriced = promo_sale.saturating_mul(2).max(100);

    let mut old = new_world_at(733, T0);
    let _ = old
        .create_profile("Hydration", Difficulty::Standard, None, T0)
        .expect("profile");
    old.ensure_bots_initialized(T0);
    stripping(&mut old);
    old.world_events.active_booms.clear();
    old.world_events.events.retain(|event| event.tier != "boom");
    old.world_events.boom_bootstrapped = true;
    let bot_actor = old
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype == "market_maker")
        .map(|bot| bot.actor_id.clone())
        .expect("bot");
    // Fund the bot for both escrows and place overpriced wanted + buy order.
    for wallet in [Wallet::Vault, Wallet::Market] {
        engine::economy::fund_external_contribution(
            &mut old,
            &bot_actor,
            wallet,
            overpriced.saturating_mul(4),
            engine::economy::ExternalFundingKind::EntrantCapital,
            Some("promo_booms_hydration_test_funding".to_string()),
            "test funding",
            T0,
        )
        .expect("fund bot");
    }
    let ad = old
        .create_actor_wanted_ad(
            &bot_actor,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(target_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: overpriced,
                partial_fill: false,
                duration_ms: Some(86_400_000),
                title: "Legacy overpriced wanted".to_string(),
            },
            T0,
        )
        .expect("wanted ad");
    let order = old
        .place_order(
            &bot_actor,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: target_sku.clone(),
                price_cents: Some(overpriced),
                qty: 1,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("buy order");
    assert!(order.order.status.is_open());
    let vault_before = old.venue_balance(&bot_actor, Wallet::Vault);
    let market_before = old.venue_balance(&bot_actor, Wallet::Market);
    let revision_before = old.revision;
    let value = old.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value).expect("decode");
    decoded
        .hydrate_legacy_market(&catalog, &config)
        .expect("hydrate");
    decoded.hydrate_world_content(&content);
    assert_eq!(decoded.revision, revision_before);
    assert_eq!(
        decoded.wanted.ads.get(&ad.id).map(|stored| stored.status),
        Some(WantedStatus::Open),
        "hydration must not cancel wanted ads or credit wallets"
    );
    assert!(
        decoded
            .market
            .orders
            .get(&order.order.id)
            .is_some_and(|stored| stored.status.is_open()),
        "hydration must not cancel bot buy orders"
    );
    assert_eq!(
        decoded.venue_balance(&bot_actor, Wallet::Vault),
        vault_before,
        "hydration must not credit refunded wanted escrow"
    );
    assert_eq!(
        decoded.venue_balance(&bot_actor, Wallet::Market),
        market_before,
        "hydration must not credit refunded order escrow"
    );
    // The first real tick performs the deferred promo-aware cancellations.
    decoded.world_time_ms = T0 + decoded.rules.tick_ms;
    decoded.advance_ticks(1);
    assert_eq!(
        decoded.wanted.ads.get(&ad.id).map(|stored| stored.status),
        Some(WantedStatus::Cancelled),
        "tick must cancel overpriced bot wanted ads for active promo SKUs"
    );
    assert!(
        decoded
            .market
            .orders
            .get(&order.order.id)
            .is_none_or(|stored| !stored.status.is_open()),
        "tick must cancel overpriced bot buy orders for active promo SKUs"
    );
    assert!(
        decoded.venue_balance(&bot_actor, Wallet::Vault) >= vault_before,
        "wanted escrow should be refunded by the tick cancellation"
    );
}
