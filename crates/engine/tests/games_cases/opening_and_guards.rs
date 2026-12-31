//! Game case opening, minting, validation guards and request parsing.

use domain::enums::{Difficulty, Wallet};
use domain::games::{GameCaseFamily, GameDropEntry, PoolType};
use engine::WorldError;
use engine::games::{OpenGameCasesRequest, OutcomeKind, select_case_drop_entry};
use engine::ledger::LedgerKind;
use engine::progression::time::DAY_MS;
use engine::vault::unique::pattern_for_catalog;

use crate::common;

use super::support::{T0, case_def, clear_events, full_data, full_world_at};

fn souvenir_only_sku() -> String {
    let (catalog, _, _, _) = full_data();
    let base = catalog
        .base_items
        .iter()
        .find(|base| base.souvenir_only)
        .expect("souvenir-only base");
    catalog
        .skus
        .iter()
        .find(|sku| sku.base_id == base.id)
        .expect("souvenir-only SKU")
        .id
        .clone()
}

#[test]
fn open_single_debits_vault_books_house_and_mints_exact_unlocked_sku_with_basis() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    clear_events(&mut world);
    let case = case_def(&world, "gcase_0001");
    let balance_before = world.venue_balance(&profile, Wallet::Vault);
    let fees_before = world.vault.house.treasury.fees_cents;
    let ledger_before = world.ledger.len();
    let serial_before = world.games.next_serial;
    let revision_before = world.revision;
    let mib_before = world.mib.total_emitted;
    let notifications_before = world
        .profile(&profile)
        .expect("profile")
        .notifications
        .len();
    let journal_before = world.profile(&profile).expect("profile").journal.len();
    let now_ms = 123_456_789_i64;

    let result = world
        .open_game_cases(
            &profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: None },
            now_ms,
        )
        .expect("single open succeeds");
    assert_eq!(result.serial, serial_before);
    assert_eq!(result.record_id, format!("game_{serial_before:06}"));
    assert_eq!(result.case_id, "gcase_0001");
    assert_eq!(result.qty, 1);
    assert_eq!(result.price_per_open_cents, case.price_cents);
    assert_eq!(result.total_cost_cents, case.price_cents);
    assert_eq!(result.outcomes.len(), 1);
    assert_eq!(world.games.next_serial, serial_before + 1);
    assert_eq!(world.revision, revision_before + 1);
    assert_eq!(
        world.venue_balance(&profile, Wallet::Vault),
        balance_before - case.price_cents
    );
    assert_eq!(
        world.vault.house.treasury.fees_cents,
        fees_before + case.price_cents,
        "house fee intake must equal player debit"
    );
    assert_eq!(world.ledger.len(), ledger_before + 1);
    let entry = world.ledger.last().expect("ledger entry");
    assert_eq!(entry.kind, LedgerKind::GameCaseOpen);
    assert_eq!(entry.wallet, Wallet::Vault);
    assert_eq!(entry.profile_id, profile);
    assert_eq!(entry.amount_cents, -case.price_cents);
    assert_eq!(entry.reference.as_deref(), Some(result.record_id.as_str()));
    assert_eq!(entry.at_ms, now_ms);

    let outcome = &result.outcomes[0];
    assert_eq!(outcome.kind, OutcomeKind::Instance);
    let selected = select_case_drop_entry(&case, outcome.roll_bps).expect("roll selects entry");
    assert_eq!(selected.sku, outcome.sku);
    let meta = world.catalog.sku(&outcome.sku).expect("meta");
    assert!(!meta.stackable);
    let instance = world
        .inventory
        .instances
        .get(&outcome.item_id)
        .expect("instance minted");
    assert_eq!(instance.owner_id, profile);
    assert_eq!(instance.sku, outcome.sku);
    assert_eq!(instance.cost_basis_cents, case.price_cents);
    assert_eq!(instance.source, "game_case");
    assert!(!instance.promo_purchase);
    assert_eq!(instance.lock_kind, None);
    assert!(instance.unlock_at_ms.is_none());
    assert!(instance.stickers.is_empty());
    assert_eq!(
        instance.float_micro,
        outcome.float_micro.expect("unique float")
    );
    assert_eq!(instance.pattern_tier, outcome.pattern_tier);
    assert_eq!(instance.pattern_seed, outcome.pattern_seed);
    let seed = outcome.pattern_seed.expect("pattern seed");
    let (expected_tier, _label) = pattern_for_catalog(&world.catalog, &outcome.sku, seed);
    assert_eq!(outcome.pattern_tier, expected_tier);
    assert_eq!(instance.pattern_tier, expected_tier);
    if world.sku_is_provenance_eligible(&outcome.sku) {
        assert!(
            instance
                .provenance
                .entries
                .iter()
                .any(|entry| entry.kind == "game_case")
        );
    } else {
        assert!(instance.provenance.entries.is_empty());
    }
    assert!(world.mib.total_emitted > mib_before);
    let intrinsic = engine::games::world_intrinsic_instance_value_cents(&world, instance);
    assert_eq!(outcome.estimated_value_cents, intrinsic);
    assert_eq!(result.total_estimated_value_cents, intrinsic);
    assert_eq!(result.best_value_cents, intrinsic);

    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(games_profile.stats.cases_opened, 1);
    assert_eq!(games_profile.stats.case_open_requests, 1);
    assert_eq!(games_profile.stats.case_spend_cents, case.price_cents);
    assert_eq!(games_profile.stats.case_prize_value_cents, intrinsic);
    assert_eq!(games_profile.stats.knife_only_cases_opened, 1);
    assert_eq!(
        games_profile.stats.family_counts[GameCaseFamily::Standard.index()],
        1
    );
    assert_eq!(
        games_profile.stats.pool_type_counts[PoolType::KnifeOnly.index()],
        1
    );
    assert_eq!(games_profile.season.cases_opened, 1);
    assert_eq!(games_profile.season.knife_only_cases_opened, 1);
    assert_eq!(games_profile.season.xp, 1);
    assert_eq!(games_profile.season.xp_at_ms, world.world_time_ms);
    assert_eq!(games_profile.history.len(), 1);
    match &games_profile.history[0] {
        engine::games::GameRecord::CaseOpen {
            id,
            serial,
            at_ms,
            world_time_ms,
            case_id,
            family,
            rarity,
            pool_type,
            qty,
            price_per_open_cents,
            total_cost_cents,
            outcomes,
            total_estimated_value_cents,
            best_value_cents,
            big_pull_count,
        } => {
            assert_eq!(id, &result.record_id);
            assert_eq!(*serial, result.serial);
            assert_eq!(*at_ms, now_ms);
            assert_eq!(*world_time_ms, world.world_time_ms);
            assert_eq!(case_id, "gcase_0001");
            assert_eq!(*family, case.family);
            assert_eq!(*rarity, case.rarity);
            assert_eq!(*pool_type, case.pool_type);
            assert_eq!(*qty, 1);
            assert_eq!(*price_per_open_cents, case.price_cents);
            assert_eq!(*total_cost_cents, case.price_cents);
            assert_eq!(outcomes.len(), 1);
            // Compact persisted outcomes intentionally omit derived display_name.
            assert_eq!(
                outcomes[0],
                engine::games::CompactOutcome::from_wire(outcome)
            );
            assert_eq!(*total_estimated_value_cents, intrinsic);
            assert_eq!(*best_value_cents, intrinsic);
            assert_eq!(*big_pull_count, result.big_pull_count);
        }
        other => panic!("unexpected record {other:?}"),
    }

    let profile_obj = world.profile(&profile).expect("profile");
    assert_eq!(profile_obj.notifications.len(), notifications_before + 1);
    let notification = profile_obj.notifications.last().expect("notification");
    assert_eq!(notification.kind, "game_case_open");
    assert_eq!(notification.at_ms, now_ms);
    assert_eq!(notification.world_time_ms, world.world_time_ms);
    let text = format!("{} {}", notification.title, notification.message);
    assert!(text.contains(&case.name));
    assert!(text.contains(&domain::format_usd_cents(case.price_cents)));
    assert!(!text.contains("gcase_0001"));
    assert!(!text.to_ascii_lowercase().contains("cents"));
    assert_eq!(profile_obj.journal.len(), journal_before + 1);
    let journal = profile_obj.journal.last().expect("journal");
    assert_eq!(journal.kind, "game_case_open");
    assert!(journal.text.contains(&case.name));
    assert!(!journal.text.contains("gcase_0001"));
    assert!(!journal.text.to_ascii_lowercase().contains("cents"));
}

#[test]
fn insufficient_funds_qty_0_qty_101_unknown_and_locked_cases_leave_world_byte_identical() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    clear_events(&mut world);
    let case = case_def(&world, "gcase_0001");
    let available = case.price_cents * 2 - 1;
    world
        .profile_mut(&profile)
        .expect("profile")
        .balances
        .vault_cents = available;
    let baseline = serde_json::to_value(&world).expect("baseline");
    let serial_before = world.games.next_serial;
    let revision_before = world.revision;

    let err = world
        .open_game_cases(
            &profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(2) },
            999,
        )
        .expect_err("insufficient funds rejected");
    match err {
        WorldError::InsufficientFunds {
            required_cents,
            available_cents,
        } => {
            assert_eq!(required_cents, case.price_cents * 2);
            assert_eq!(available_cents, available);
        }
        other => panic!("unexpected error {other:?}"),
    }
    assert_eq!(serde_json::to_value(&world).expect("after"), baseline);

    for qty in [0_u32, 101] {
        let err = world
            .open_game_cases(
                &profile,
                "gcase_0001",
                &OpenGameCasesRequest { qty: Some(qty) },
                999,
            )
            .expect_err("qty bounds rejected");
        assert!(matches!(err, WorldError::InvalidGameRequest(_)));
        assert_eq!(serde_json::to_value(&world).expect("after"), baseline);
    }

    let err = world
        .open_game_cases(
            &profile,
            "gcase_9999",
            &OpenGameCasesRequest { qty: Some(1) },
            999,
        )
        .expect_err("unknown case rejected");
    assert!(matches!(err, WorldError::GameCaseNotFound(_)));
    assert_eq!(serde_json::to_value(&world).expect("after"), baseline);

    // Off-season seasonal case (winter in spring).
    let balance = world
        .profile_mut(&profile)
        .expect("profile")
        .balances
        .vault_cents;
    world
        .profile_mut(&profile)
        .expect("profile")
        .balances
        .vault_cents = balance.max(100_000_000);
    let baseline_funded = serde_json::to_value(&world).expect("baseline funded");
    let err = world
        .open_game_cases(
            &profile,
            "gcase_0041",
            &OpenGameCasesRequest { qty: Some(1) },
            999,
        )
        .expect_err("off-season case rejected");
    assert!(matches!(err, WorldError::GameCaseUnavailableSeason(_)));
    assert_eq!(
        serde_json::to_value(&world).expect("after"),
        baseline_funded
    );

    // Event-gated in-season case without active matching event.
    let err = world
        .open_game_cases(
            &profile,
            "gcase_0029",
            &OpenGameCasesRequest { qty: Some(1) },
            999,
        )
        .expect_err("event-gated case rejected");
    assert!(matches!(err, WorldError::GameCaseUnavailableEvent(_)));
    assert_eq!(
        serde_json::to_value(&world).expect("after"),
        baseline_funded
    );
    assert_eq!(world.games.next_serial, serial_before);
    assert_eq!(world.revision, revision_before);

    // Availability uses world.world_time_ms, not the real now_ms argument.
    world
        .trigger_event_template("content_update", "test", world.world_time_ms)
        .expect("event triggers");
    let far_future_now = world.world_time_ms + 365 * DAY_MS;
    let result = world
        .open_game_cases(
            &profile,
            "gcase_0029",
            &OpenGameCasesRequest { qty: Some(1) },
            far_future_now,
        )
        .expect("active event case opens using world time");
    assert_eq!(result.qty, 1);
    assert_eq!(result.outcomes.len(), 1);
    let entry = world.ledger.last().expect("ledger entry");
    assert_eq!(entry.at_ms, far_future_now);
    match &world
        .games
        .profile(&profile)
        .expect("games profile")
        .history[0]
    {
        engine::games::GameRecord::CaseOpen { world_time_ms, .. } => {
            assert_eq!(*world_time_ms, world.world_time_ms);
        }
        other => panic!("unexpected record {other:?}"),
    }

    // Curated world without a games artifact fails closed unchanged.
    let (mut curated, _catalog) = common::market_world(T0);
    let curated_profile = curated
        .create_profile("No Games", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    curated
        .profile_mut(&curated_profile)
        .expect("profile")
        .balances
        .vault_cents = 100_000_000;
    let curated_before = serde_json::to_value(&curated).expect("curated baseline");
    let err = curated
        .open_game_cases(
            &curated_profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(1) },
            T0,
        )
        .expect_err("games unavailable");
    assert!(matches!(err, WorldError::GamesUnavailable));
    assert_eq!(
        serde_json::to_value(&curated).expect("curated after"),
        curated_before
    );
}

#[test]
fn drop_roll_boundaries_map_to_first_cumulative_strictly_greater() {
    let (world, _profile) = full_world_at(T0);
    let mut temp = case_def(&world, "gcase_0021");
    temp.drop_table = vec![
        GameDropEntry {
            sku: "first".to_string(),
            probability_bps: 500,
            is_top_tier: false,
        },
        GameDropEntry {
            sku: "second".to_string(),
            probability_bps: 9_500,
            is_top_tier: true,
        },
    ];
    assert_eq!(select_case_drop_entry(&temp, 0).expect("0").sku, "first");
    assert_eq!(
        select_case_drop_entry(&temp, 499).expect("499").sku,
        "first"
    );
    assert_eq!(
        select_case_drop_entry(&temp, 500).expect("500").sku,
        "second"
    );
    assert_eq!(
        select_case_drop_entry(&temp, 9_999).expect("9999").sku,
        "second"
    );
    for roll in [-1, 10_000, 123_456] {
        assert!(matches!(
            select_case_drop_entry(&temp, roll),
            Err(WorldError::InvalidGameRequest(_))
        ));
    }

    // Empty, short and non-positive tables are invalid.
    let mut empty = temp.clone();
    empty.drop_table.clear();
    assert!(matches!(
        select_case_drop_entry(&empty, 0),
        Err(WorldError::InvalidGameRequest(_))
    ));
    let mut short = temp.clone();
    short.drop_table[1].probability_bps = 9_000;
    assert!(matches!(
        select_case_drop_entry(&short, 9_999),
        Err(WorldError::InvalidGameRequest(_))
    ));
    let mut zero_prob = temp.clone();
    zero_prob.drop_table[0].probability_bps = 0;
    assert!(matches!(
        select_case_drop_entry(&zero_prob, 0),
        Err(WorldError::InvalidGameRequest(_))
    ));
    let mut negative = temp.clone();
    negative.drop_table[0].probability_bps = -1;
    assert!(matches!(
        select_case_drop_entry(&negative, 0),
        Err(WorldError::InvalidGameRequest(_))
    ));

    // Real table: every cumulative boundary maps to the first entry whose
    // cumulative tail strictly exceeds the roll.
    let real = case_def(&world, "gcase_0021");
    let mut cumulative = 0_i64;
    for (index, entry) in real.drop_table.iter().enumerate() {
        cumulative += entry.probability_bps;
        assert_eq!(
            select_case_drop_entry(&real, cumulative - 1)
                .expect("boundary hit")
                .sku,
            entry.sku,
            "entry {index}"
        );
        if cumulative < 10_000 {
            assert_eq!(
                select_case_drop_entry(&real, cumulative).expect("next").sku,
                real.drop_table[index + 1].sku,
                "next entry after {index}"
            );
        }
    }
}

#[test]
fn profile_retired_blocks_open() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    clear_events(&mut world);
    let other = world
        .create_profile("Other Player", Difficulty::Standard, None, 5 * DAY_MS)
        .expect("second profile")
        .id;
    world
        .retire_profile(&profile, 5 * DAY_MS + 1_000)
        .expect("retire");
    let before = serde_json::to_value(&world).expect("baseline");
    let err = world
        .open_game_cases(
            &profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(1) },
            5 * DAY_MS + 2_000,
        )
        .expect_err("retired profile rejected");
    assert!(matches!(err, WorldError::ProfileRetired));
    assert_eq!(serde_json::to_value(&world).expect("after"), before);

    let err = world
        .open_game_cases(
            "p_9999",
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(1) },
            5 * DAY_MS + 2_000,
        )
        .expect_err("unknown profile rejected");
    assert!(matches!(err, WorldError::ProfileNotFound));
    assert_eq!(serde_json::to_value(&world).expect("after"), before);

    // Active second profile still works.
    let result = world
        .open_game_cases(
            &other,
            "gcase_0001",
            &OpenGameCasesRequest::default(),
            5 * DAY_MS + 2_000,
        )
        .expect("active profile opens");
    assert_eq!(result.qty, 1);
}

#[test]
fn open_game_case_runtime_guard_rejects_souvenir_only_drop_sku() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    let souvenir = souvenir_only_sku();
    let (_, _, _, artifact) = full_data();
    let mut artifact = artifact.clone();
    let case = artifact
        .cases
        .iter_mut()
        .find(|case| case.season_id.is_none() && case.event_tag.is_none())
        .expect("unconditional standard case");
    let old_sku = std::mem::replace(&mut case.drop_table[0].sku, souvenir.clone());
    for hero in &mut case.theme.hero_skus {
        if *hero == old_sku {
            *hero = souvenir.clone();
        }
    }
    case.drop_table.sort_by(|left, right| {
        right
            .probability_bps
            .cmp(&left.probability_bps)
            .then_with(|| left.sku.cmp(&right.sku))
    });
    let case_id = case.id.clone();
    world
        .attach_games_catalog(artifact)
        .expect("games artifact attaches");
    let before = serde_json::to_value(&world).expect("before");
    let err = world
        .open_game_cases(
            &profile,
            &case_id,
            &OpenGameCasesRequest { qty: Some(1) },
            5 * DAY_MS,
        )
        .expect_err("souvenir-only drop SKU rejected");
    assert!(
        matches!(err, WorldError::InvalidGameRequest(ref message) if message.contains("souvenir-only")),
        "unexpected error: {err:?}"
    );
    assert_eq!(serde_json::to_value(&world).expect("after"), before);
}

#[test]
fn game_prize_mint_guard_rejects_souvenir_only_without_mutation() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    let souvenir = souvenir_only_sku();
    let before = serde_json::to_value(&world).expect("before");
    let err = engine::games::mint_exact_sku_prize_prepared(
        &mut world,
        &profile,
        &souvenir,
        100,
        "game_case",
        "game_case",
        "test",
        None,
        false,
        None,
    )
    .expect_err("souvenir-only prize rejected");
    assert!(
        matches!(err, WorldError::InvalidGameRequest(ref message) if message.contains("souvenir-only")),
        "unexpected error: {err:?}"
    );
    assert_eq!(serde_json::to_value(&world).expect("after"), before);
}

#[test]
fn games_eligibility_favorites_and_cleanup_reject_non_tradable_targets() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    let (catalog, _, _, _) = full_data();
    let souvenir = catalog
        .skus
        .iter()
        .find(|sku| {
            catalog
                .base_items
                .iter()
                .any(|base| base.id == sku.base_id && base.souvenir_only)
                && world.market.pricebook_references.contains_key(&sku.id)
        })
        .expect("priced souvenir-only SKU")
        .id
        .clone();
    let valid_target = "sticker-34_stack";
    let collectible = "collectible-5110_stack";
    assert!(
        world.market.pricebook_references.contains_key(valid_target),
        "sticker-34_stack has a live reference price"
    );
    assert!(
        world.market.pricebook_references.contains_key(collectible),
        "collectible-5110_stack has a live PriceBook reference"
    );
    assert!(
        !engine::games::is_games_eligible_sku(&world, &souvenir),
        "souvenir-only SKU is never a game target"
    );
    assert!(
        !engine::games::is_games_eligible_sku(&world, collectible),
        "non-tradable collectible is not an Upgrader target/favorite"
    );
    assert!(
        engine::games::is_games_eligible_sku(&world, valid_target),
        "ordinary priced sticker remains eligible"
    );
    let before_patch = serde_json::to_value(&world).expect("before patch");
    for rejected in [souvenir.clone(), collectible.to_string()] {
        let err = world
            .update_game_preferences(
                &profile,
                &engine::games::GamePreferencesPatch {
                    favorite_target_skus: Some(vec![rejected]),
                    ..engine::games::GamePreferencesPatch::default()
                },
            )
            .expect_err("non-eligible favorite rejected");
        assert!(
            matches!(err, WorldError::InvalidGamePreferences(_)),
            "unexpected error: {err:?}"
        );
        assert_eq!(
            serde_json::to_value(&world).expect("after rejected patch"),
            before_patch
        );
    }

    // The non-tradable collectible may still be delivered as a passive game
    // prize reward (policy: valid game reward, never an Upgrader stake/target).
    let prize = engine::games::mint_exact_sku_prize_prepared(
        &mut world,
        &profile,
        collectible,
        65,
        "game_case",
        "game_case",
        "collectible reward",
        None,
        false,
        None,
    )
    .expect("non-tradable collectible remains a valid game prize reward");
    assert_eq!(prize.kind, OutcomeKind::Stack);
    assert_eq!(prize.sku, collectible);
    let reward_stack = world
        .inventory
        .stacks
        .get(&prize.item_id)
        .expect("prize stack minted");
    assert!(!world.is_sku_tradable(&reward_stack.sku));
    // Remove the reward before snapshot validation/cleanup assertions.
    world.inventory.stacks.remove(&prize.item_id);

    // Legacy stored favorites: validation rejects them until cleanup drops them.
    world
        .games
        .profiles
        .entry(profile.clone())
        .or_default()
        .preferences
        .favorite_target_skus = vec![
        souvenir.clone(),
        collectible.to_string(),
        valid_target.to_string(),
    ];
    let stale = world.clone();
    let err = stale
        .validate_against_catalog(catalog)
        .expect_err("stale non-eligible favorites rejected by validation");
    assert!(err.to_string().contains("favorite"), "{err}");
    let stats = world.sanitize_non_tradable_state();
    assert_eq!(stats.removed_game_favorite_targets, 2);
    assert_eq!(
        world.games.profiles[&profile]
            .preferences
            .favorite_target_skus,
        vec![valid_target.to_string()]
    );
    world
        .validate_against_catalog(catalog)
        .expect("cleaned world validates");
    let snapshot_once = serde_json::to_value(&world).expect("snapshot once");
    let second = world.sanitize_non_tradable_state();
    assert_eq!(second.removed_game_favorite_targets, 0);
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot after second pass"),
        snapshot_once
    );
}

#[test]
fn open_request_defaults_and_denies_unknown_fields() {
    let default_request: OpenGameCasesRequest =
        serde_json::from_str("{}").expect("empty request defaults");
    assert_eq!(default_request.qty, None);
    let null_qty: OpenGameCasesRequest =
        serde_json::from_str(r#"{"qty":null}"#).expect("null qty defaults");
    assert_eq!(null_qty.qty, None);
    let qty: OpenGameCasesRequest = serde_json::from_str(r#"{"qty":7}"#).expect("qty parses");
    assert_eq!(qty.qty, Some(7));
    assert!(
        serde_json::from_str::<OpenGameCasesRequest>(r#"{"qty":1,"extra":true}"#).is_err(),
        "unknown fields must be rejected"
    );
    assert!(
        serde_json::from_str::<OpenGameCasesRequest>(r#"{"qty":"1"}"#).is_err(),
        "wrong qty type must be rejected"
    );
}
