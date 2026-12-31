//! Armory redemption meta/FVM coupling and bounded restart recovery.

use domain::enums::Wallet;
use engine::mib::MibSignal;
use engine::progression::armory;
use engine::world::World;

use super::support::{T0, TICK, load_world_with_profile};
use crate::common;

#[test]
fn armory_redemption_lowers_theme_fvm_and_meta_for_profile_and_bot() {
    let (mut test_world, profile) = load_world_with_profile();
    let (mut control_world, control_profile) = load_world_with_profile();
    assert_eq!(profile, control_profile);
    let rotation = armory::current_rotation_index(&test_world);
    let offer = armory::armory_offers(&test_world, rotation)
        .into_iter()
        .filter(|offer| offer.cost_credits <= 40)
        .max_by_key(|offer| (test_world.sku_fvm_cents(&offer.sku), offer.id.clone()))
        .expect("affordable armory offer");
    for world in [&mut test_world, &mut control_world] {
        armory::buy_armory_pass(world, &profile, T0).expect("buy pass");
        armory::earn_profile_xp(world, &profile, "quest", 5_000, T0);
    }
    assert!(
        test_world.armory_credits_for(&profile) >= i64::try_from(offer.cost_credits).unwrap_or(0)
    );
    assert!(
        armory::redeem_armory_offer(&mut test_world, &profile, &offer.id, T0).is_ok(),
        "redeem offer"
    );
    let minted_qty = offer.qty.max(1);
    assert!(test_world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::SupplyChange { sku, delta_qty, source, .. }
            if sku == &offer.sku
                && *delta_qty == i64::try_from(minted_qty).unwrap_or(0)
                && source == "armory"
    )));
    test_world.advance_ticks(4);
    control_world.advance_ticks(4);
    let test_fvm = test_world.sku_fvm_cents(&offer.sku);
    let control_fvm = control_world.sku_fvm_cents(&offer.sku);
    assert!(
        test_fvm < control_fvm,
        "armory redemption must lower redemption theme SKU FVM (test {test_fvm} vs control {control_fvm})"
    );
    let test_ref = test_world
        .quote(&offer.sku, None)
        .expect("test quote")
        .reference_price_cents;
    let control_ref = control_world
        .quote(&offer.sku, None)
        .expect("control quote")
        .reference_price_cents;
    assert!(
        test_ref < control_ref,
        "armory redemption must lower Steam reference (test {test_ref} vs control {control_ref})"
    );
    let category_key = World::meta_category_key(&offer.category);
    assert!(
        test_world.vault_popularity_bps(&category_key)
            < control_world.vault_popularity_bps(&category_key),
        "theme category popularity must cool after redemption"
    );
    let test_demand = test_world
        .vault
        .skus
        .get(&offer.sku)
        .map_or(10_000, |state| state.demand_bps);
    let control_demand = control_world
        .vault
        .skus
        .get(&offer.sku)
        .map_or(10_000, |state| state.demand_bps);
    assert!(
        test_demand < control_demand,
        "theme demand score must cool after redemption ({test_demand} vs {control_demand})"
    );
    if let Some(collection) = &offer.collection {
        let collection_key = World::meta_collection_key(collection);
        assert!(
            test_world.vault_popularity_bps(&collection_key)
                < control_world.vault_popularity_bps(&collection_key),
            "theme collection popularity must cool after redemption"
        );
    }

    // Bot actors follow the same redemption -> theme meta/FVM coupling path.
    let (mut bot_world, _) = load_world_with_profile();
    let (mut bot_control, _) = load_world_with_profile();
    let bot = "bot_armory_theme_test";
    for world in [&mut bot_world, &mut bot_control] {
        engine::economy::open_venue_account(world, bot).expect("open bot");
        engine::economy::fund_external_contribution(
            world,
            bot,
            Wallet::Vault,
            5_000,
            engine::economy::ExternalFundingKind::VenueSeed,
            None,
            "explicit bot armory fixture funding",
            T0,
        )
        .expect("explicit bot funding");
        armory::buy_armory_pass(world, bot, T0).expect("bot pass");
        armory::earn_profile_xp(world, bot, "quest", 5_000, T0);
    }
    let bot_offer = armory::armory_offers(&bot_world, rotation)
        .into_iter()
        .filter(|offer| offer.cost_credits <= 40)
        .max_by_key(|offer| (bot_world.sku_fvm_cents(&offer.sku), offer.id.clone()))
        .expect("bot affordable offer");
    armory::redeem_armory_offer(&mut bot_world, bot, &bot_offer.id, T0).expect("bot redeem");
    bot_world.advance_ticks(4);
    bot_control.advance_ticks(4);
    assert!(
        bot_world.sku_fvm_cents(&bot_offer.sku) < bot_control.sku_fvm_cents(&bot_offer.sku),
        "bot armory redemption must lower theme FVM"
    );
    let bot_category_key = World::meta_category_key(&bot_offer.category);
    assert!(
        bot_world.vault_popularity_bps(&bot_category_key)
            < bot_control.vault_popularity_bps(&bot_category_key),
        "bot armory redemption must cool theme meta"
    );
}

#[test]
fn bounded_restart_recovery_matches_full_and_resumes_exactly_once() {
    use engine::sim::catchup::CatchupOrigin;

    let (mut base, profile) = load_world_with_profile();
    base.world_time_ms = T0;
    base.last_clock_real_ms = T0;
    let select_at = T0 + 15 * TICK;
    let (start, _) = base
        .select_session_deferred(&profile, false, select_at)
        .expect("deferred session");
    assert!(start.session.catching_up);
    assert_eq!(start.offline.ticks, 15);
    let _ = base.advance_catchup_step(3);
    let restart_at = select_at + 8 * TICK;

    let mut full = base.clone();
    let ended_full = full
        .recover_after_restart_with_budget(restart_at, u64::MAX)
        .expect("full recovery ended session");
    assert!(full.catchup_progress.is_none());
    assert!(full.active_session.is_none());

    let mut split = base.clone();
    let ended_split = split
        .recover_after_restart_with_budget(restart_at, 4)
        .expect("bounded recovery ended session");
    assert_eq!(ended_full, ended_split);
    assert!(split.active_session.is_none());
    assert!(split.restart_catchup_pending());
    assert_eq!(
        split.catchup_progress.as_ref().expect("progress").origin,
        CatchupOrigin::RestartDeferred
    );
    assert_eq!(
        split
            .catchup_progress
            .as_ref()
            .expect("progress")
            .processed_ticks,
        7
    );
    assert_eq!(split.world_time_ms, T0 + 7 * TICK);

    let mut chunk = 5u64;
    let mut steps = 0usize;
    while let Some(progress) = split.catchup_progress.clone() {
        let step = split.advance_catchup_step(chunk);
        if step.done {
            let _ = split.finish_deferred_catchup(progress.target_real_ms);
        }
        chunk = (chunk % 7) + 1;
        steps += 1;
        assert!(steps < 1_000, "drain loop did not converge");
    }
    assert_eq!(full.world_time_ms, split.world_time_ms);
    assert_eq!(full.ticks_processed, split.ticks_processed);
    assert_eq!(full.revision, split.revision);
    assert_eq!(
        full.to_snapshot_value().expect("full snapshot"),
        split.to_snapshot_value().expect("split snapshot")
    );

    // Persist mid-recovery progress and resume from the saved snapshot.
    let mut mid = base.clone();
    let _ = mid
        .recover_after_restart_with_budget(restart_at, 4)
        .expect("mid recovery ended session");
    let saved = mid.to_snapshot_value().expect("mid snapshot");
    let mut resumed = World::from_snapshot_value(saved).expect("decode snapshot");
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    resumed
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate snapshot");
    assert!(
        resumed
            .recover_after_restart_with_budget(restart_at, u64::MAX)
            .is_none()
    );
    assert!(resumed.catchup_progress.is_none());
    assert!(resumed.active_session.is_none());
    assert_eq!(
        resumed.to_snapshot_value().expect("resumed snapshot"),
        full.to_snapshot_value().expect("full snapshot")
    );
}

#[test]
fn bounded_restart_offline_recovery_resumes_and_extends_to_new_boot_time() {
    use engine::sim::catchup::CatchupOrigin;

    let (mut base, profile) = load_world_with_profile();
    base.world_time_ms = T0;
    base.last_clock_real_ms = T0;
    let _ = base
        .select_session(&profile, false, T0)
        .expect("active session");
    let restart_at = T0 + 12 * TICK;
    let mut full = base.clone();
    let _ = full
        .recover_after_restart_with_budget(restart_at, u64::MAX)
        .expect("full recovery ended session");

    let mut split = base.clone();
    let _ = split
        .recover_after_restart_with_budget(restart_at, 5)
        .expect("bounded recovery ended session");
    let progress = split.catchup_progress.as_ref().expect("progress");
    assert_eq!(progress.origin, CatchupOrigin::RestartOffline);
    assert_eq!(progress.processed_ticks, 5);
    assert_eq!(progress.total_ticks, 12);
    assert_eq!(split.world_time_ms, T0 + 5 * TICK);

    let later = restart_at + 4 * TICK;
    let saved = split.to_snapshot_value().expect("mid offline snapshot");
    let mut resumed = World::from_snapshot_value(saved).expect("decode snapshot");
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    resumed
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate snapshot");
    assert!(
        resumed
            .recover_after_restart_with_budget(later, u64::MAX)
            .is_none()
    );
    assert!(resumed.catchup_progress.is_none());
    assert_eq!(resumed.world_time_ms, T0 + 16 * TICK);
    assert_eq!(resumed.ticks_processed, 16);

    let mut fresh = base.clone();
    let _ = fresh
        .recover_after_restart_with_budget(later, u64::MAX)
        .expect("fresh recovery ended session");
    assert_eq!(resumed.world_time_ms, fresh.world_time_ms);
    assert_eq!(resumed.ticks_processed, fresh.ticks_processed);
    assert_eq!(resumed.last_catchup, fresh.last_catchup);
    assert_eq!(
        resumed.to_snapshot_value().expect("resumed snapshot"),
        fresh.to_snapshot_value().expect("fresh snapshot")
    );
    assert_eq!(full.ticks_processed, 12);
}
