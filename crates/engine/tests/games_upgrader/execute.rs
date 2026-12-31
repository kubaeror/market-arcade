//! Single-execute win/loss audit, exact delivery, notifications, and
//! non-tradable rejections.

use domain::games::{
    GAME_FEED_LIMIT, GAME_HISTORY_LIMIT, GAME_HISTORY_RECORD_MAX_BYTES, GAME_SEASON_DAYS,
};
use engine::WorldError;
use engine::games::{
    GameRecord, OutcomeKind, SeasonProgress, UpgradeRequest, UpgradeStackInput,
    UpgraderTargetRequest, world_intrinsic_instance_value_cents,
};
use engine::mib::MibSignal;
use engine::profile::{MAX_JOURNAL_ENTRIES, MAX_NOTIFICATIONS};
use engine::progression::time::day_index;
use engine::vault::floats::resolve_float_bounds;
use engine::vault::unique::pattern_for;

use super::support::*;

#[test]
fn single_execute_win_and_loss_rolls_once_and_persists_audit() {
    // Deterministic win path.
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    let stake_stack_id = mint_stake_stack(&mut world, &profile, 1, 1_234);
    let serial = world.games.next_serial;
    assert_eq!(serial, 1);
    let (seed, rolls) = find_seed_for_pattern(serial, &[4_750], &[true]);
    world.seed = seed;
    let rng_before = world.rng;
    let revision_before = world.revision;
    let notifications_before = world
        .profile(&profile)
        .expect("profile")
        .notifications
        .len();
    let journal_before = world.profile(&profile).expect("profile").journal.len();
    world.mib.pending.clear();
    let now_ms = T0 + 123_456;
    let result = world
        .execute_upgrade(&profile, &single_request(1, TARGET_STACK_A), now_ms)
        .expect("upgrade win executes");
    let world_time_ms = world.world_time_ms;
    assert!(result.won);
    assert_eq!(result.record_id, "game_000001");
    assert_eq!(result.serial, serial);
    assert_eq!(result.stake_value_cents, 10_000);
    assert_eq!(result.expected_basis_cents, 1_234);
    assert_eq!(result.consumed_basis_cents, 1_234);
    assert_eq!(result.terminal_step, Some(1));
    assert_eq!(result.steps.len(), 1);
    let step = &result.steps[0];
    assert_eq!(step.step, 1);
    assert_eq!(step.target_sku, TARGET_STACK_A);
    assert_eq!(step.stake_value_cents, 10_000);
    assert_eq!(step.target_expected_value_cents, 20_000);
    assert_eq!(step.raw_chance_bps, 4_750);
    assert_eq!(step.chance_bps, 4_750);
    assert_eq!(step.expected_prize_value_cents, 9_500);
    assert_eq!(step.roll_bps, Some(rolls[0]));
    assert_eq!(step.won, Some(true));
    assert_eq!(result.input_summaries.len(), 1);
    assert_eq!(result.input_summaries[0].kind, OutcomeKind::Stack);
    assert_eq!(
        result.input_summaries[0].stack_id.as_deref(),
        Some(stake_stack_id.as_str())
    );
    assert_eq!(result.input_summaries[0].sku, STAKE_STACK);
    assert_eq!(result.input_summaries[0].qty, 1);
    assert_eq!(result.input_summaries[0].unit_intrinsic_value_cents, 10_000);
    assert_eq!(
        result.input_summaries[0].total_intrinsic_value_cents,
        10_000
    );
    assert_eq!(result.input_summaries[0].cost_basis_cents, 1_234);
    assert_eq!(result.delivered_expected_value_cents, Some(20_000));
    assert_eq!(result.delivered_actual_intrinsic_value_cents, Some(20_000));
    let delivered = result.delivered.as_ref().expect("delivered wire");
    assert_eq!(delivered.kind, OutcomeKind::Stack);
    assert_eq!(delivered.sku, TARGET_STACK_A);
    assert_eq!(delivered.estimated_value_cents, 20_000);
    assert_eq!(delivered.roll_bps, rolls[0]);
    assert_eq!(delivered.float_micro, None);
    assert_eq!(delivered.pattern_tier, None);
    assert_eq!(delivered.pattern_seed, None);
    assert_eq!(world.games.next_serial, serial + 1);
    assert_eq!(world.revision, revision_before + 1);
    assert_eq!(world.rng, rng_before, "execution must not touch world.rng");
    assert!(!world.inventory.stacks.contains_key(&stake_stack_id));
    let minted = world
        .inventory
        .stacks
        .get(&delivered.item_id)
        .expect("delivered stack");
    assert_eq!(minted.owner_id, profile);
    assert_eq!(minted.sku, TARGET_STACK_A);
    assert_eq!(minted.qty, 1);
    assert_eq!(minted.cost_basis_total_cents, 1_234);
    assert_eq!(minted.source, "upgrader");
    assert_eq!(minted.origin_source, "upgrader");
    assert!(!minted.promo_purchase);
    assert_eq!(minted.unlock_at_ms, None);
    assert_eq!(minted.lock_kind, None);
    assert!(
        world.mib.pending.iter().any(|signal| matches!(
            signal,
            MibSignal::SupplyChange { sku, delta_qty, source, related_id }
                if sku == STAKE_STACK
                    && *delta_qty == -1
                    && source == "game_upgrade_consume"
                    && related_id.as_deref() == Some(stake_stack_id.as_str())
        )),
        "missing negative stake MIB signal"
    );
    assert!(
        world.mib.pending.iter().any(|signal| matches!(
            signal,
            MibSignal::SupplyChange { sku, delta_qty, source, related_id }
                if sku == TARGET_STACK_A
                    && *delta_qty == 1
                    && source == "upgrader"
                    && related_id.as_deref() == Some(delivered.item_id.as_str())
        )),
        "missing prize delivery MIB signal"
    );

    // History record audit fields and compact budget.
    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(games_profile.history.len(), 1);
    let record = &games_profile.history[0];
    assert_eq!(record.id(), "game_000001");
    assert_eq!(record.serial(), serial);
    assert!(record.serialized_len() <= GAME_HISTORY_RECORD_MAX_BYTES);
    let GameRecord::Upgrade {
        id,
        serial: record_serial,
        at_ms,
        world_time_ms: record_world_time_ms,
        input_summaries,
        stake_value_cents,
        consumed_basis_cents,
        steps,
        won,
        terminal_step,
        delivered: record_delivered,
        delivered_expected_value_cents,
        delivered_actual_value_cents,
    } = record
    else {
        panic!("expected Upgrade record");
    };
    assert_eq!(id, "game_000001");
    assert_eq!(*record_serial, serial);
    assert_eq!(*at_ms, now_ms);
    assert_eq!(*record_world_time_ms, world_time_ms);
    assert_eq!(input_summaries.len(), 1);
    assert_eq!(input_summaries[0].kind, OutcomeKind::Stack);
    assert_eq!(
        input_summaries[0].stack_id.as_deref(),
        Some(stake_stack_id.as_str())
    );
    assert_eq!(input_summaries[0].sku, STAKE_STACK);
    assert_eq!(input_summaries[0].qty, 1);
    assert_eq!(input_summaries[0].total_intrinsic_value_cents, 10_000);
    assert_eq!(input_summaries[0].cost_basis_cents, 1_234);
    assert_eq!(*stake_value_cents, 10_000);
    assert_eq!(*consumed_basis_cents, 1_234);
    assert_eq!(steps.len(), 1);
    assert_eq!(steps[0].step, 1);
    assert_eq!(steps[0].target_sku, TARGET_STACK_A);
    assert_eq!(steps[0].stake_value_cents, 10_000);
    assert_eq!(steps[0].target_expected_value_cents, 20_000);
    assert_eq!(steps[0].raw_chance_bps, 4_750);
    assert_eq!(steps[0].chance_bps, 4_750);
    assert_eq!(steps[0].roll_bps, Some(rolls[0]));
    assert_eq!(steps[0].won, Some(true));
    assert!(*won);
    assert_eq!(*terminal_step, Some(1));
    let compact = record_delivered.as_ref().expect("compact delivered");
    assert_eq!(compact.kind, OutcomeKind::Stack);
    assert_eq!(compact.item_id, delivered.item_id);
    assert_eq!(compact.sku, TARGET_STACK_A);
    assert_eq!(compact.estimated_value_cents, 20_000);
    assert_eq!(compact.roll_bps, rolls[0]);
    assert_eq!(*delivered_expected_value_cents, Some(20_000));
    assert_eq!(*delivered_actual_value_cents, Some(20_000));

    // Lifetime + season stats, timestamps and best fields.
    let season_number = day_index(world_time_ms) / GAME_SEASON_DAYS;
    let stats = &games_profile.stats;
    assert_eq!(stats.upgrade_attempts, 1);
    assert_eq!(stats.upgrade_wins, 1);
    assert_eq!(stats.upgrade_plan_wins, 0);
    assert_eq!(stats.upgrade_staked_value_cents, 10_000);
    assert_eq!(stats.upgrade_target_expected_value_cents, 20_000);
    assert_eq!(stats.upgrade_delivered_value_cents, 20_000);
    assert_eq!(stats.largest_single_pull_value_cents, 20_000);
    assert_eq!(stats.largest_single_pull_at_ms, world_time_ms);
    assert_eq!(stats.largest_upgrade_value_cents, 20_000);
    assert_eq!(stats.largest_upgrade_value_at_ms, world_time_ms);
    assert_eq!(stats.best_upgrade_multiplier_bps, 20_000);
    assert_eq!(stats.best_upgrade_multiplier_at_ms, world_time_ms);
    let season = &games_profile.season;
    assert_eq!(season.season_number, season_number);
    assert_eq!(
        season.season_index,
        u32::try_from(season_number % 4).unwrap()
    );
    assert_eq!(season.xp, 5);
    assert_eq!(season.xp_at_ms, world_time_ms);
    assert_eq!(season.upgrade_wins, 1);
    assert_eq!(season.last_upgrade_win_at_ms, world_time_ms);
    assert_eq!(season.largest_upgrade_value_cents, 20_000);
    assert_eq!(season.largest_upgrade_multiplier_bps, 20_000);
    assert_eq!(season.largest_upgrade_at_ms, world_time_ms);
    assert_eq!(season.largest_pull_value_cents, 20_000);
    assert_eq!(season.largest_pull_at_ms, world_time_ms);

    // Notifications/journal/feed.
    let profile_data = world.profile(&profile).expect("profile");
    assert_eq!(profile_data.notifications.len(), notifications_before + 1);
    let notification = profile_data.notifications.last().expect("notification");
    assert_eq!(notification.kind, "game_upgrade_win");
    assert!(
        notification.message.contains("$200.00"),
        "{}",
        notification.message
    );
    assert!(
        notification.message.contains("$12.34"),
        "{}",
        notification.message
    );
    assert!(!notification.message.to_ascii_lowercase().contains("cents"));
    assert_eq!(profile_data.journal.len(), journal_before + 1);
    let journal = profile_data.journal.last().expect("journal");
    assert_eq!(journal.kind, "game_upgrade_win");
    assert!(journal.text.contains("$200.00"));
    assert!(journal.text.contains("$12.34"));
    assert!(!journal.text.to_ascii_lowercase().contains("cents"));
    assert_eq!(world.games.feed.len(), 1);
    let feed = &world.games.feed[0];
    assert_eq!(feed.id, "game_feed_1_0");
    assert_eq!(feed.at_ms, now_ms);
    assert_eq!(feed.world_time_ms, world_time_ms);
    assert_eq!(feed.kind, "upgrader_win");
    assert_eq!(feed.actor_id, profile);
    assert_eq!(feed.actor_kind, "profile");
    assert_eq!(feed.actor_name, profile_data.name);
    assert_eq!(feed.case_id, None);
    assert_eq!(feed.case_rarity, None);
    assert_eq!(feed.pool_type, None);
    assert_eq!(feed.sku.as_deref(), Some(TARGET_STACK_A));
    assert_eq!(feed.value_cents, 20_000);
    assert_eq!(feed.mode, None);
    assert_eq!(
        feed.big_pull,
        20_000 >= world.rules.crafting.containers.big_pull_threshold_cents
    );

    // Loss path: same prices/stake, roll >= chance.
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    let stake_stack_id = mint_stake_stack(&mut world, &profile, 1, 1_234);
    let season_number = day_index(world.world_time_ms) / GAME_SEASON_DAYS;
    let seeded_season = SeasonProgress {
        season_number,
        season_index: u32::try_from(season_number % 4).unwrap(),
        xp: 7,
        xp_at_ms: 111,
        upgrade_wins: 2,
        last_upgrade_win_at_ms: 222,
        largest_upgrade_value_cents: 3_000,
        largest_upgrade_multiplier_bps: 4_000,
        largest_upgrade_at_ms: 333,
        largest_pull_value_cents: 500,
        largest_pull_at_ms: 444,
        ..SeasonProgress::default()
    };
    world.games.profile_mut_or_insert(&profile).season = seeded_season.clone();
    let serial = world.games.next_serial;
    let (seed, rolls) = find_seed_for_pattern(serial, &[4_750], &[false]);
    world.seed = seed;
    let rng_before = world.rng;
    let revision_before = world.revision;
    let stack_keys_before: std::collections::BTreeSet<String> =
        world.inventory.stacks.keys().cloned().collect();
    let instance_keys_before: std::collections::BTreeSet<String> =
        world.inventory.instances.keys().cloned().collect();
    world.mib.pending.clear();
    let loss = world
        .execute_upgrade(&profile, &single_request(1, TARGET_STACK_A), T0 + 777)
        .expect("upgrade loss executes");
    assert!(!loss.won);
    assert_eq!(loss.terminal_step, None);
    assert!(loss.delivered.is_none());
    assert!(loss.delivered_expected_value_cents.is_none());
    assert!(loss.delivered_actual_intrinsic_value_cents.is_none());
    assert_eq!(loss.steps[0].roll_bps, Some(rolls[0]));
    assert_eq!(loss.steps[0].won, Some(false));
    assert_eq!(loss.steps[0].chance_bps, 4_750);
    assert_eq!(loss.steps[0].expected_prize_value_cents, 9_500);
    assert_eq!(world.games.next_serial, serial + 1);
    assert_eq!(world.revision, revision_before + 1);
    assert_eq!(world.rng, rng_before);
    assert!(!world.inventory.stacks.contains_key(&stake_stack_id));
    assert!(
        world
            .inventory
            .stacks
            .keys()
            .all(|id| stack_keys_before.contains(id))
    );
    assert!(
        world
            .inventory
            .instances
            .keys()
            .all(|id| instance_keys_before.contains(id))
    );
    assert!(world.games.feed.is_empty());
    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(games_profile.history.len(), 1);
    let GameRecord::Upgrade {
        won,
        terminal_step,
        delivered,
        delivered_expected_value_cents,
        delivered_actual_value_cents,
        steps,
        ..
    } = &games_profile.history[0]
    else {
        panic!("expected Upgrade record");
    };
    assert!(!*won);
    assert_eq!(*terminal_step, None);
    assert!(delivered.is_none());
    assert!(delivered_expected_value_cents.is_none());
    assert!(delivered_actual_value_cents.is_none());
    assert_eq!(steps[0].roll_bps, Some(rolls[0]));
    assert_eq!(steps[0].won, Some(false));
    let stats = &games_profile.stats;
    assert_eq!(stats.upgrade_attempts, 1);
    assert_eq!(stats.upgrade_wins, 0);
    assert_eq!(stats.upgrade_plan_wins, 0);
    assert_eq!(stats.upgrade_staked_value_cents, 10_000);
    assert_eq!(stats.upgrade_target_expected_value_cents, 0);
    assert_eq!(stats.upgrade_delivered_value_cents, 0);
    assert_eq!(stats.largest_single_pull_value_cents, 0);
    assert_eq!(stats.largest_upgrade_value_cents, 0);
    assert_eq!(stats.best_upgrade_multiplier_bps, 0);
    assert_eq!(
        games_profile.season, seeded_season,
        "loss must not touch season XP/timestamps/best fields"
    );
    let profile_data = world.profile(&profile).expect("profile");
    let notification = profile_data.notifications.last().expect("notification");
    assert_eq!(notification.kind, "game_upgrade_loss");
    assert!(notification.message.contains("$100.00"));
    assert!(notification.message.contains("$12.34"));
    assert!(!notification.message.to_ascii_lowercase().contains("cents"));
    let journal = profile_data.journal.last().expect("journal");
    assert_eq!(journal.kind, "game_upgrade_loss");
    assert!(journal.text.contains("$100.00"));
    assert!(journal.text.contains("$12.34"));
}

#[test]
fn exact_target_delivery_unique_bounds_and_stackable_target_qty_one() {
    // Unique target delivery clamps to bounds ∩ wear, uses pattern_for and records
    // both expected and actual values.
    let mut world = raw_world();
    let unique_target = "upg_unique_delivery";
    insert_synthetic_sku(
        &mut world,
        unique_target,
        "Test Doppler Skin",
        "knives",
        false,
        Some(10_000),
        Some(60_000),
    );
    let profile = attach_and_profile(&mut world);
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, unique_target, 20_000);
    let stake_stack_id = mint_stake_stack(&mut world, &profile, 1, 777);
    let request = single_request(1, unique_target);
    let preview = world
        .preview_upgrade(&profile, &request)
        .expect("preview unique");
    assert!(preview.valid, "{:?}", preview.errors);
    let preview_data = preview.preview.expect("preview data");
    let chance = preview_data.steps[0].chance_bps;
    let expected_value = preview_data.steps[0].target_expected_value_cents;
    let serial = world.games.next_serial;
    let (seed, rolls) = find_seed_for_pattern(serial, &[chance], &[true]);
    world.seed = seed;
    let now_ms = T0 + 555;
    let result = world
        .execute_upgrade(&profile, &request, now_ms)
        .expect("unique execute");
    assert!(result.won, "{result:?}");
    assert_eq!(result.terminal_step, Some(1));
    assert_eq!(result.consumed_basis_cents, 777);
    assert_eq!(result.delivered_expected_value_cents, Some(expected_value));
    let delivered = result.delivered.as_ref().expect("delivered");
    assert_eq!(delivered.kind, OutcomeKind::Instance);
    assert_eq!(delivered.sku, unique_target);
    assert_eq!(delivered.roll_bps, rolls[0]);
    let instance = world
        .inventory
        .instances
        .get(&delivered.item_id)
        .expect("delivered instance");
    let (lo, hi) = resolve_float_bounds(Some(10_000), Some(60_000), Some("fn"));
    assert!(instance.float_micro >= lo && instance.float_micro <= hi);
    assert_eq!(delivered.float_micro, Some(instance.float_micro));
    let pattern_seed = instance.pattern_seed.expect("pattern seed");
    assert_eq!(delivered.pattern_seed, Some(pattern_seed));
    let (expected_tier, expected_label) = pattern_for(&world, unique_target, pattern_seed);
    assert_eq!(instance.pattern_tier, expected_tier);
    assert_eq!(instance.pattern_label, expected_label);
    assert_eq!(delivered.pattern_tier, expected_tier);
    assert_eq!(instance.owner_id, profile);
    assert_eq!(instance.sku, unique_target);
    assert_eq!(instance.wear.as_deref(), Some("fn"));
    assert_eq!(instance.edition.as_deref(), Some("normal"));
    assert_eq!(instance.cost_basis_cents, 777);
    assert_eq!(instance.source, "upgrader");
    assert_eq!(instance.origin_source, "upgrader");
    assert!(!instance.promo_purchase);
    assert_eq!(instance.unlock_at_ms, None);
    assert_eq!(instance.lock_kind, None);
    assert!(instance.stickers.is_empty());
    let actual_value = world_intrinsic_instance_value_cents(&world, instance);
    assert_eq!(delivered.estimated_value_cents, actual_value);
    assert_eq!(
        result.delivered_actual_intrinsic_value_cents,
        Some(actual_value)
    );
    assert!(!world.inventory.stacks.contains_key(&stake_stack_id));
    let games_profile = world.games.profile(&profile).expect("games profile");
    let GameRecord::Upgrade {
        delivered_expected_value_cents,
        delivered_actual_value_cents,
        delivered: record_delivered,
        ..
    } = &games_profile.history[0]
    else {
        panic!("expected Upgrade record");
    };
    assert_eq!(*delivered_expected_value_cents, Some(expected_value));
    assert_eq!(*delivered_actual_value_cents, Some(actual_value));
    assert_eq!(
        record_delivered.as_ref().expect("record delivered").item_id,
        delivered.item_id
    );

    // Stackable target mints exactly qty 1 stack with initial basis and records
    // equal expected/actual values.
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    let _stake = mint_stake_stack(&mut world, &profile, 1, 777);
    let serial = world.games.next_serial;
    let (seed, rolls) = find_seed_for_pattern(serial, &[4_750], &[true]);
    world.seed = seed;
    let stack_keys_before: std::collections::BTreeSet<String> =
        world.inventory.stacks.keys().cloned().collect();
    let result = world
        .execute_upgrade(&profile, &single_request(1, TARGET_STACK_A), T0 + 556)
        .expect("stackable execute");
    assert!(result.won);
    assert_eq!(result.steps[0].roll_bps, Some(rolls[0]));
    assert_eq!(result.delivered_expected_value_cents, Some(20_000));
    assert_eq!(result.delivered_actual_intrinsic_value_cents, Some(20_000));
    let delivered = result.delivered.as_ref().expect("delivered");
    assert_eq!(delivered.kind, OutcomeKind::Stack);
    assert_eq!(delivered.sku, TARGET_STACK_A);
    let new_stacks: Vec<&String> = world
        .inventory
        .stacks
        .keys()
        .filter(|id| !stack_keys_before.contains(*id))
        .collect();
    assert_eq!(new_stacks.len(), 1);
    assert_eq!(new_stacks[0], &delivered.item_id);
    let minted = world
        .inventory
        .stacks
        .get(&delivered.item_id)
        .expect("stackable delivered");
    assert_eq!(minted.sku, TARGET_STACK_A);
    assert_eq!(minted.qty, 1);
    assert_eq!(minted.cost_basis_total_cents, 777);
    assert_eq!(minted.source, "upgrader");
    assert!(!minted.promo_purchase);
    assert_eq!(minted.unlock_at_ms, None);
    let games_profile = world.games.profile(&profile).expect("games profile");
    let GameRecord::Upgrade {
        delivered_expected_value_cents,
        delivered_actual_value_cents,
        ..
    } = &games_profile.history[0]
    else {
        panic!("expected Upgrade record");
    };
    assert_eq!(*delivered_expected_value_cents, Some(20_000));
    assert_eq!(*delivered_actual_value_cents, Some(20_000));
}

#[test]
fn notifications_and_feed_bounded_on_wins() {
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 100);
    set_price(&mut world, TARGET_STACK_A, 110);
    let _stake = mint_stake_stack(&mut world, &profile, 105, 1_050);
    let request = single_request(1, TARGET_STACK_A);
    for index in 0..105_u64 {
        let serial = world.games.next_serial;
        let (seed, _) = find_seed_for_pattern(serial, &[8_000], &[true]);
        world.seed = seed;
        let result = world
            .execute_upgrade(&profile, &request, T0 + i64::try_from(index).unwrap())
            .expect("win executes");
        assert!(result.won, "iteration {index}");
        assert_eq!(result.steps[0].chance_bps, 8_000);
        assert_eq!(result.delivered_actual_intrinsic_value_cents, Some(110));
    }
    assert_eq!(world.games.next_serial, 106);
    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(games_profile.history.len(), GAME_HISTORY_LIMIT);
    assert!(
        games_profile
            .history
            .iter()
            .all(|record| record.kind_str() == "upgrade")
    );
    assert_eq!(games_profile.stats.upgrade_attempts, 105);
    assert_eq!(games_profile.stats.upgrade_wins, 105);
    assert_eq!(games_profile.stats.upgrade_staked_value_cents, 10_500);
    assert_eq!(
        games_profile.stats.upgrade_target_expected_value_cents,
        11_550
    );
    assert_eq!(games_profile.stats.upgrade_delivered_value_cents, 11_550);
    assert_eq!(games_profile.stats.largest_single_pull_value_cents, 110);
    assert_eq!(games_profile.stats.best_upgrade_multiplier_bps, 11_000);
    assert_eq!(games_profile.season.xp, 525);
    assert_eq!(world.games.feed.len(), GAME_FEED_LIMIT);
    assert!(world.games.feed.iter().all(|entry| {
        entry.kind == "upgrader_win"
            && entry.value_cents == 110
            && entry.value_cents < 500
            && entry.actor_id == profile
            && entry.actor_kind == "profile"
            && entry.sku.as_deref() == Some(TARGET_STACK_A)
            && entry.case_id.is_none()
            && entry.case_rarity.is_none()
            && entry.pool_type.is_none()
            && entry.mode.is_none()
    }));
    assert_eq!(world.games.feed[0].at_ms, T0 + 104);
    let feed_ids: std::collections::BTreeSet<&str> = world
        .games
        .feed
        .iter()
        .map(|entry| entry.id.as_str())
        .collect();
    assert_eq!(feed_ids.len(), GAME_FEED_LIMIT);
    let profile_data = world.profile(&profile).expect("profile");
    assert_eq!(profile_data.notifications.len(), MAX_NOTIFICATIONS);
    assert!(
        profile_data
            .notifications
            .iter()
            .all(|entry| entry.kind == "game_upgrade_win")
    );
    assert_eq!(
        profile_data
            .journal
            .iter()
            .filter(|entry| entry.kind == "game_upgrade_win")
            .count(),
        105
    );
    assert!(profile_data.journal.len() <= MAX_JOURNAL_ENTRIES);
    let delivered: Vec<_> = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == profile)
        .collect();
    assert_eq!(delivered.len(), 1);
    assert_eq!(delivered[0].sku, TARGET_STACK_A);
    assert_eq!(delivered[0].qty, 105);
}

#[test]
fn non_tradable_items_are_rejected_as_stakes_targets_and_search_rows() {
    let (mut world, profile) = full_world_at(T0);
    let hidden = "collectible-1331_stack";
    let key = "key-1385_stack";
    let target = "sticker-103_stack";
    set_price(&mut world, target, 100_000);
    world
        .mint_stack(&profile, hidden, 1, 1_000, "market", None, None)
        .expect("mint collectible");
    world
        .mint_stack(&profile, key, 1, 1_000, "market", None, None)
        .expect("mint key");
    world
        .mint_stack(&profile, STAKE_STACK, 1, 1_000, "market", None, None)
        .expect("mint stake");

    let request = |stake: &str, target: &str| UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: stake.to_string(),
            qty: 1,
        }],
        target_sku: Some(target.to_string()),
        steps: None,
    };

    let snapshot = serde_json::to_vec(&world).expect("snapshot");
    let hidden_stake = request(hidden, target);
    let preview = world
        .preview_upgrade(&profile, &hidden_stake)
        .expect("preview");
    assert!(!preview.valid);
    assert_eq!(error_codes(&preview), vec!["item_not_tradable"]);
    assert!(matches!(
        world.execute_upgrade(&profile, &hidden_stake, T0 + 1),
        Err(WorldError::ItemNotTradable { sku }) if sku == hidden
    ));
    assert_eq!(
        snapshot,
        serde_json::to_vec(&world).expect("unchanged snapshot")
    );

    let key_stake = request(key, target);
    let key_preview = world
        .preview_upgrade(&profile, &key_stake)
        .expect("key preview");
    assert!(!key_preview.valid);
    assert_eq!(error_codes(&key_preview), vec!["item_not_tradable"]);
    assert!(matches!(
        world.execute_upgrade(&profile, &key_stake, T0 + 2),
        Err(WorldError::ItemNotTradable { sku }) if sku == key
    ));

    set_price(&mut world, hidden, 200_000);
    let hidden_target = request(STAKE_STACK, hidden);
    let target_preview = world
        .preview_upgrade(&profile, &hidden_target)
        .expect("target preview");
    assert!(!target_preview.valid);
    assert_eq!(error_codes(&target_preview), vec!["item_not_tradable"]);
    assert!(matches!(
        world.execute_upgrade(&profile, &hidden_target, T0 + 3),
        Err(WorldError::ItemNotTradable { sku }) if sku == hidden
    ));

    let search = world
        .upgrader_targets(
            Some(&profile),
            &UpgraderTargetRequest {
                q: Some("2015 Service Medal".to_string()),
                category: Some("collectibles".to_string()),
                limit: Some(50),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("target search");
    assert!(search.items.iter().all(|item| item.sku != hidden));
    let collectibles = world
        .upgrader_targets(
            Some(&profile),
            &UpgraderTargetRequest {
                category: Some("collectibles".to_string()),
                limit: Some(50),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("collectible targets");
    assert!(
        collectibles
            .items
            .iter()
            .all(|item| world.is_sku_tradable(&item.sku))
    );
}
