//! Tick hook idempotency, regime wiring, league thresholds and container locks.

use engine::WorldError;
use engine::credit::CreditCollateralRequest;
use engine::venues::StackLine;

use super::support::{DAY, T0, TICK, load_world_with_profile};

#[test]
fn tick_hooks_are_idempotent_and_watchlist_prunes_ended_promos() {
    let (mut world, profile) = load_world_with_profile();
    world.advance_ticks(1);
    let tick_ms = world.rules.tick_ms;
    let next_tick_end = world.world_time_ms + 2 * tick_ms;
    let mut once = world.clone();
    once.on_sim_bots_actions(next_tick_end);
    let snapshot = once.to_snapshot_value().expect("snap");
    once.on_sim_bots_actions(next_tick_end);
    assert_eq!(once.to_snapshot_value().expect("snap"), snapshot);

    let maintenance_tick = ((next_tick_end / tick_ms) / 72 + 1) * 72;
    let maintenance_end = maintenance_tick * tick_ms;
    let mut maint = world.clone();
    maint.on_sim_bots_maintenance(maintenance_end);
    let maint_snapshot = maint.to_snapshot_value().expect("snap");
    maint.on_sim_bots_maintenance(maintenance_end);
    assert_eq!(maint.to_snapshot_value().expect("snap"), maint_snapshot);

    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| meta.stackable)
        .map(|(sku, _)| sku.clone())
        .expect("sku");
    if let Some(p) = world.profile_mut(&profile) {
        p.watchlist.insert(sku.clone());
        p.watchlist_last_price_cents.insert(sku.clone(), 1);
    }
    let promo = world
        .create_vault_promo(&sku, "clearance", 2_000, 5, T0, T0 + 10 * DAY)
        .expect("promo");
    let watch_end = world.world_time_ms + 2 * tick_ms;
    world.on_sim_watchlist_tick(watch_end);
    let alert_count = world
        .profile(&profile)
        .expect("profile")
        .notifications
        .len();
    let snapshot = world.to_snapshot_value().expect("snap");
    world.on_sim_watchlist_tick(watch_end);
    assert_eq!(world.to_snapshot_value().expect("snap"), snapshot);
    assert_eq!(
        world
            .profile(&profile)
            .expect("profile")
            .notifications
            .len(),
        alert_count
    );
    {
        let p = world.profile_mut(&profile).expect("profile");
        assert!(p.watchlist_seen_promos.contains(&promo.id));
        for index in 0..100 {
            p.watchlist_seen_promos.insert(format!("ended_{index:04}"));
        }
    }
    world.on_sim_watchlist_tick(watch_end + tick_ms);
    let p = world.profile(&profile).expect("profile");
    assert!(p.watchlist_seen_promos.contains(&promo.id));
    assert!(!p.watchlist_seen_promos.contains("ended_0000"));
    assert!(p.watchlist_seen_promos.len() <= 65);
}

#[test]
fn regime_state_feeds_event_weights_promos_and_news_tone() {
    let (mut world, _profile) = load_world_with_profile();
    world.bots.regime.current = "calm".to_string();
    let calm_tone = world.sim_news_tone().to_string();
    let calm_macro =
        engine::world_events::director::macro_weight_for_regime("liquidity_squeeze", "calm");
    let fear_macro =
        engine::world_events::director::macro_weight_for_regime("liquidity_squeeze", "fear");
    assert!(fear_macro > calm_macro, "regime must change macro weights");
    let flash = world
        .world_events
        .content
        .flash("evt_streamer_hype")
        .cloned()
        .expect("flash template");
    let crash_flash = engine::world_events::director::flash_weight_for_regime(&flash, "crash");
    let bull_flash = engine::world_events::director::flash_weight_for_regime(&flash, "bull");
    assert!(bull_flash > crash_flash, "regime must change flash weights");
    world.bots.regime.current = "crash".to_string();
    let crash_tone = world.sim_news_tone().to_string();
    assert_ne!(calm_tone, crash_tone);
    let article = world.insert_news_article(
        engine::world_events::news::ArticleDraft {
            category: "market".to_string(),
            channel: "newsroom_headlines".to_string(),
            headline: "Test tone article".to_string(),
            lead: "Lead".to_string(),
            body: "Body".to_string(),
            author_desk: "desk_market".to_string(),
            ..Default::default()
        },
        T0 + TICK,
    );
    assert_eq!(article.tone, crash_tone);

    let low = engine::vault::meta::ClearanceCandidate {
        sku: "a".to_string(),
        category: "rifles".to_string(),
        reason: "overstock".to_string(),
        days_of_supply: 1,
        stock_units: 10,
        soft_cap_units: 5,
        suggested_discount_bps: 2_000,
    };
    let high = engine::vault::meta::ClearanceCandidate {
        sku: "b".to_string(),
        category: "rifles".to_string(),
        reason: "flood".to_string(),
        days_of_supply: 120,
        stock_units: 5_000,
        soft_cap_units: 5,
        suggested_discount_bps: 2_000,
    };
    let fear_low = world.vault_promo_regime_weight_bps(&low, "fear");
    let fear_high = world.vault_promo_regime_weight_bps(&high, "fear");
    let bull_low = world.vault_promo_regime_weight_bps(&low, "bull");
    let bull_high = world.vault_promo_regime_weight_bps(&high, "bull");
    assert!(fear_high > fear_low);
    assert!(bull_low > bull_high);
    assert!(
        world.vault_promo_regime_discount_bps(2_000, "crash")
            > world.vault_promo_regime_discount_bps(2_000, "calm")
    );
    assert!(
        world.vault_promo_regime_discount_bps(2_000, "euphoria")
            < world.vault_promo_regime_discount_bps(2_000, "calm")
    );
}

#[test]
fn league_inactivity_threshold_honors_action_counts_and_server_session_log() {
    let (mut world, profile) = load_world_with_profile();
    world.rules.leagues.inactivity_action_threshold = 2;
    world.join_league(&profile, T0).expect("join");
    world.record_profile_action(&profile, "test_one");
    let record = world
        .league_settle_week(engine::progression::time::week_index(T0), T0 + 7 * DAY)
        .expect("settle");
    let row = record
        .divisions
        .get("bronze")
        .expect("division")
        .rows
        .iter()
        .find(|row| row.participant_id == profile)
        .expect("row");
    assert_eq!(row.actions, 1);
    assert_eq!(row.status, "inactive");

    let (mut world2, profile2) = load_world_with_profile();
    world2.rules.leagues.inactivity_action_threshold = 2;
    let start = world2
        .select_session(&profile2, false, T0)
        .expect("session");
    world2.join_league(&profile2, T0).expect("join");
    world2.record_profile_action(&profile2, "one");
    world2.record_profile_action(&profile2, "two");
    assert_eq!(
        world2
            .active_session
            .as_ref()
            .map(|session| session.action_count),
        Some(2)
    );
    assert_eq!(world2.profile(&profile2).expect("profile").action_total, 2);
    let record = world2
        .league_settle_week(engine::progression::time::week_index(T0), T0 + 7 * DAY)
        .expect("settle");
    let row = record
        .divisions
        .get("bronze")
        .expect("division")
        .rows
        .iter()
        .find(|row| row.participant_id == profile2)
        .expect("row");
    assert_eq!(row.actions, 2);
    assert_eq!(row.status, "active");
    assert!(start.session.id.starts_with("s_000001_"));
}

#[test]
fn conservation_lock_blocks_credit_collateral_with_specific_errors_in_containers() {
    let (mut world, profile) = load_world_with_profile();
    let container = world
        .catalog
        .skus
        .keys()
        .find(|sku| world.catalog.container_by_sku(sku).is_some())
        .cloned()
        .expect("container");
    let stack_id = world
        .mint_stack(&profile, &container, 2, 100, "test", None, None)
        .expect("stack");
    world
        .add_credit_collateral(
            &profile,
            &CreditCollateralRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: container.clone(),
                    qty: 2,
                }],
            },
            T0,
        )
        .expect("collateral");
    assert!(
        world
            .inventory
            .stacks
            .values()
            .any(|stack| stack.sku == container && stack.is_collateral())
    );
    let _ = stack_id;
    let open_err = world
        .open_containers(
            &profile,
            &engine::items::containers::ContainerOpenRequest {
                sku: container.clone(),
                qty: Some(1),
                all_possible: None,
            },
            T0,
        )
        .expect_err("collateral container blocked");
    assert!(
        matches!(open_err, WorldError::CollateralLocked { .. }),
        "{open_err:?}"
    );
    let preview = world
        .preview_container_open(
            &profile,
            &engine::items::containers::ContainerOpenRequest {
                sku: container,
                qty: Some(1),
                all_possible: None,
            },
        )
        .expect("preview");
    assert!(!preview.can_open);
    assert_eq!(preview.reason.as_deref(), Some("collateral_locked"));
}
