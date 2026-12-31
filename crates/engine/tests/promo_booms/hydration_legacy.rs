//! Legacy snapshot hydration and migration for campaigns and booms.

use domain::enums::Difficulty;
use engine::mib::MibSignal;
use engine::world::World;

use super::support::*;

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
