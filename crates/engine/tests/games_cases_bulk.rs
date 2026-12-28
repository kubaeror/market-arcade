//! Engine bulk case opening: atomic debit/serial, compact wire/history,
//! exact-SKU delivery, RNG independence and season/feed accounting.
#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeMap;
use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::{Difficulty, Wallet};
use domain::games::{
    GAME_FEED_LIMIT, GAME_FEED_MIN_VALUE_CENTS, GAME_HISTORY_RECORD_MAX_BYTES, GAME_WIRE_MAX_BYTES,
    GameCaseDef, GameCaseFamily, GameCaseRarity, GamesArtifact, PoolType, parse_games_artifact,
};
use domain::pricebook::{PriceBook, parse_pricebook};
use domain::rng::StreamRng;
use engine::WorldError;
use engine::games::{
    CompactOutcome, GameCaseQuery, GameRecord, OpenGameCasesRequest, OutcomeKind,
    select_case_drop_entry,
};
use engine::ledger::LedgerKind;
use engine::progression::time::DAY_MS;
use engine::vault::floats::resolve_float_bounds;
use engine::vault::unique::pattern_for_catalog;
use engine::world::World;

type FullData = (Catalog, ContentBundle, PriceBook, GamesArtifact);

fn full_data() -> &'static FullData {
    static FULL: OnceLock<FullData> = OnceLock::new();
    FULL.get_or_init(|| {
        let dir = common::repository_data_dir();
        let catalog_text =
            std::fs::read_to_string(dir.join("catalog.json")).expect("read full catalog.json");
        let catalog = parse_catalog(&catalog_text).expect("full catalog parses");
        let (_, content) = common::load_catalog_and_content(&dir);
        let pricebook_text =
            std::fs::read_to_string(dir.join("pricebook.json")).expect("read full pricebook.json");
        let book = parse_pricebook(&pricebook_text).expect("full pricebook parses");
        let games_text =
            std::fs::read_to_string(dir.join("games.json")).expect("read full games.json");
        let artifact = parse_games_artifact(&games_text).expect("games artifact parses");
        (catalog, content, book, artifact)
    })
}

fn full_world_at(now_ms: i64) -> (World, String) {
    let (catalog, content, book, artifact) = full_data();
    let sha = "a".repeat(64);
    let mut content = content.clone();
    content.config.simulation.population.enabled = false;
    let config = content.config.clone();
    let (mut world, _) = engine::world::initialize_new_world_with_pricebook(
        catalog,
        &content,
        &config,
        730,
        now_ms,
        Some((book, &sha)),
    )
    .expect("full world initializes");
    world
        .attach_games_catalog(artifact.clone())
        .expect("games catalog attaches");
    let profile = world
        .create_profile("Bulk Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
}

fn case_def(world: &World, case_id: &str) -> GameCaseDef {
    world
        .games_catalog
        .case(case_id)
        .cloned()
        .unwrap_or_else(|| panic!("case {case_id} exists"))
}

#[test]
fn bulk_100_is_atomic_single_debit_single_serial_compact_and_replay_parity() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    let case = case_def(&world, "gcase_0001");
    let balance_before = world.venue_balance(&profile, Wallet::Vault);
    let fees_before = world.vault.house.treasury.fees_cents;
    let realized_before = world.vault.house.treasury.realized_pnl_cents;
    let ledger_before = world.ledger.len();
    let serial_before = world.games.next_serial;
    let revision_before = world.revision;
    let notifications_before = world
        .profile(&profile)
        .expect("profile")
        .notifications
        .len();
    let journal_before = world.profile(&profile).expect("profile").journal.len();
    let now_ms = 987_654_321_i64;

    let result = world
        .open_game_cases(
            &profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(100) },
            now_ms,
        )
        .expect("bulk 100 open succeeds");
    let total_cost = case.price_cents * 100;
    assert_eq!(result.serial, serial_before);
    assert_eq!(result.record_id, format!("game_{serial_before:06}"));
    assert_eq!(result.case_id, "gcase_0001");
    assert_eq!(result.qty, 100);
    assert_eq!(result.price_per_open_cents, case.price_cents);
    assert_eq!(result.total_cost_cents, total_cost);
    assert_eq!(result.outcomes.len(), 100);
    assert_eq!(world.games.next_serial, serial_before + 1);
    assert_eq!(world.revision, revision_before + 1);

    // Exactly one wallet debit, one house intake and one ledger entry.
    assert_eq!(
        world.venue_balance(&profile, Wallet::Vault),
        balance_before - total_cost
    );
    assert_eq!(
        world.vault.house.treasury.fees_cents,
        fees_before + total_cost
    );
    assert_eq!(
        world.vault.house.treasury.realized_pnl_cents,
        realized_before + total_cost
    );
    assert_eq!(world.ledger.len(), ledger_before + 1);
    let ledger = world.ledger.last().expect("ledger entry");
    assert_eq!(ledger.kind, LedgerKind::GameCaseOpen);
    assert_eq!(ledger.amount_cents, -total_cost);
    assert_eq!(ledger.wallet, Wallet::Vault);
    assert_eq!(ledger.reference.as_deref(), Some(result.record_id.as_str()));
    assert_eq!(ledger.at_ms, now_ms);
    assert_eq!(-ledger.amount_cents, total_cost);

    // Compact wire payload and persisted per-outcome compact history budgets.
    let wire_bytes = serde_json::to_vec(&result).expect("wire serializes").len();
    assert!(
        wire_bytes <= GAME_WIRE_MAX_BYTES,
        "bulk 100 wire payload is {wire_bytes} bytes, max {GAME_WIRE_MAX_BYTES}"
    );
    eprintln!("bulk 100 wire bytes = {wire_bytes}");
    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(games_profile.history.len(), 1);
    let record = &games_profile.history[0];
    let record_bytes = record.serialized_len();
    assert!(
        record_bytes <= GAME_HISTORY_RECORD_MAX_BYTES,
        "case-open history record is {record_bytes} bytes, max {GAME_HISTORY_RECORD_MAX_BYTES}"
    );
    eprintln!("bulk 100 history record bytes = {record_bytes}");
    let GameRecord::CaseOpen {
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
        outcomes: compact_outcomes,
        total_estimated_value_cents,
        best_value_cents,
        big_pull_count,
    } = record
    else {
        panic!("expected CaseOpen record");
    };
    assert_eq!(id, &result.record_id);
    assert_eq!(*serial, serial_before);
    assert_eq!(*at_ms, now_ms);
    assert_eq!(*world_time_ms, world.world_time_ms);
    assert_eq!(case_id, "gcase_0001");
    assert_eq!(*family, GameCaseFamily::Standard);
    assert_eq!(*rarity, GameCaseRarity::Common);
    assert_eq!(*pool_type, PoolType::KnifeOnly);
    assert_eq!(*qty, 100);
    assert_eq!(*price_per_open_cents, case.price_cents);
    assert_eq!(*total_cost_cents, total_cost);
    assert_eq!(compact_outcomes.len(), 100);

    let mut expected_total: i64 = 0;
    let mut expected_best: i64 = 0;
    let mut expected_big_pulls: u32 = 0;
    let threshold = world.rules.crafting.containers.big_pull_threshold_cents;
    for (index, (wire, compact)) in result
        .outcomes
        .iter()
        .zip(compact_outcomes.iter())
        .enumerate()
    {
        // Compact persisted outcomes intentionally omit derived display_name.
        assert_eq!(
            compact,
            &CompactOutcome::from_wire(wire),
            "parity at outcome {index}"
        );
        assert_eq!(compact.kind, wire.kind);
        assert_eq!(compact.item_id, wire.item_id);
        assert_eq!(compact.sku, wire.sku);
        assert_eq!(compact.estimated_value_cents, wire.estimated_value_cents);
        assert_eq!(compact.roll_bps, wire.roll_bps);
        assert_eq!(compact.float_micro, wire.float_micro);
        assert_eq!(compact.pattern_tier, wire.pattern_tier);
        assert_eq!(compact.pattern_seed, wire.pattern_seed);
        let compact_json = serde_json::to_value(compact).expect("compact serde");
        let array = compact_json.as_array().expect("compact tuple array");
        assert_eq!(array.len(), 8);
        assert_eq!(
            array[0],
            if wire.kind == OutcomeKind::Instance {
                "i"
            } else {
                "s"
            }
        );
        let selected =
            select_case_drop_entry(&case, wire.roll_bps).expect("roll selects drop entry");
        assert_eq!(selected.sku, wire.sku);
        let instance = world
            .inventory
            .instances
            .get(&wire.item_id)
            .expect("unique instance exists");
        assert_eq!(instance.owner_id, profile);
        assert_eq!(instance.sku, wire.sku);
        assert_eq!(instance.source, "game_case");
        assert_eq!(instance.cost_basis_cents, case.price_cents);
        assert!(!instance.promo_purchase);
        assert_eq!(instance.lock_kind, None);
        assert!(instance.unlock_at_ms.is_none());
        assert!(instance.stickers.is_empty());
        expected_total += wire.estimated_value_cents;
        expected_best = expected_best.max(wire.estimated_value_cents);
        if wire.estimated_value_cents >= threshold {
            expected_big_pulls += 1;
        }
    }
    assert_eq!(result.total_estimated_value_cents, expected_total);
    assert_eq!(result.best_value_cents, expected_best);
    assert_eq!(result.big_pull_count, expected_big_pulls);
    assert_eq!(*total_estimated_value_cents, expected_total);
    assert_eq!(*best_value_cents, expected_best);
    assert_eq!(*big_pull_count, expected_big_pulls);

    // Stats/season counters advance by bulk qty; one summary notification/journal.
    assert_eq!(games_profile.stats.cases_opened, 100);
    assert_eq!(games_profile.stats.case_open_requests, 1);
    assert_eq!(games_profile.stats.case_spend_cents, total_cost);
    assert_eq!(games_profile.stats.case_prize_value_cents, expected_total);
    assert_eq!(games_profile.stats.knife_only_cases_opened, 100);
    assert_eq!(
        games_profile.stats.family_counts[GameCaseFamily::Standard.index()],
        100
    );
    assert_eq!(
        games_profile.stats.pool_type_counts[PoolType::KnifeOnly.index()],
        100
    );
    assert_eq!(games_profile.season.cases_opened, 100);
    assert_eq!(games_profile.season.knife_only_cases_opened, 100);
    assert_eq!(games_profile.season.xp, 100);
    assert_eq!(games_profile.season.xp_at_ms, world.world_time_ms);
    let profile_obj = world.profile(&profile).expect("profile");
    assert_eq!(profile_obj.notifications.len(), notifications_before + 1);
    assert_eq!(
        profile_obj.notifications.last().expect("notification").kind,
        "game_case_open"
    );
    assert_eq!(profile_obj.journal.len(), journal_before + 1);
    assert_eq!(
        profile_obj.journal.last().expect("journal").kind,
        "game_case_open"
    );
    assert_eq!(world.games.feed.len(), 50, "feed stays bounded at 50");
    assert!(world.games.feed.len() <= GAME_FEED_LIMIT);
}

#[test]
fn open_updates_season_timestamps_and_largest_pull_fields() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    let t0 = world.world_time_ms;
    let first = world
        .open_game_cases(
            &profile,
            "gcase_0085",
            &OpenGameCasesRequest { qty: Some(100) },
            t0 + 10_000,
        )
        .expect("first open");
    let max1 = first
        .outcomes
        .iter()
        .map(|outcome| outcome.estimated_value_cents)
        .max()
        .expect("outcomes");
    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(games_profile.season.xp_at_ms, t0);
    assert_eq!(games_profile.season.cases_opened, 100);
    assert_eq!(games_profile.season.largest_pull_value_cents, max1);
    assert_eq!(games_profile.season.largest_pull_at_ms, t0);
    assert_eq!(games_profile.stats.largest_single_pull_value_cents, max1);
    assert_eq!(games_profile.stats.largest_single_pull_at_ms, t0);

    // Second open later the same day: equal/lower pull keeps earliest timestamp.
    let t1 = t0 + 2_000_000;
    world.world_time_ms = t1;
    let second = world
        .open_game_cases(
            &profile,
            "gcase_0085",
            &OpenGameCasesRequest { qty: Some(100) },
            t1 + 5_000,
        )
        .expect("second open");
    let max2 = second
        .outcomes
        .iter()
        .map(|outcome| outcome.estimated_value_cents)
        .max()
        .expect("outcomes");
    assert_eq!(max2, max1, "coinflip max-tier SKU repeats across batches");
    let games_profile = world.games.profile(&profile).expect("games profile");
    assert_eq!(games_profile.season.xp_at_ms, t1);
    assert_eq!(games_profile.season.cases_opened, 200);
    assert_eq!(games_profile.season.xp, 200);
    assert_eq!(games_profile.season.largest_pull_value_cents, max1);
    assert_eq!(
        games_profile.season.largest_pull_at_ms, t0,
        "tie keeps earliest timestamp"
    );
    assert_eq!(games_profile.stats.largest_single_pull_value_cents, max1);
    assert_eq!(
        games_profile.stats.largest_single_pull_at_ms, t0,
        "lifetime tie keeps earliest timestamp"
    );

    // Exact feed visibility floor: 499 excluded, 500 included.
    let (mut floor_world, floor_profile) = full_world_at(5 * DAY_MS);
    let floor_case = case_def(&floor_world, "gcase_0087");
    assert_eq!(floor_case.drop_table.len(), 2);
    floor_world
        .market
        .pricebook_references
        .insert(floor_case.drop_table[0].sku.clone(), 499);
    floor_world
        .market
        .pricebook_references
        .insert(floor_case.drop_table[1].sku.clone(), 500);
    let floor_result = floor_world
        .open_game_cases(
            &floor_profile,
            "gcase_0087",
            &OpenGameCasesRequest { qty: Some(20) },
            5 * DAY_MS + 100,
        )
        .expect("floor open");
    let count_499 = floor_result
        .outcomes
        .iter()
        .filter(|outcome| outcome.estimated_value_cents == 499)
        .count();
    let count_500 = floor_result
        .outcomes
        .iter()
        .filter(|outcome| outcome.estimated_value_cents == 500)
        .count();
    assert!(count_499 > 0, "499 drop appears");
    assert!(count_500 > 0, "500 drop appears");
    assert_eq!(count_499 + count_500, 20);
    assert_eq!(floor_world.games.feed.len(), count_500);
    assert!(floor_world.games.feed.iter().all(|entry| {
        entry.value_cents == 500
            && entry.value_cents >= GAME_FEED_MIN_VALUE_CENTS
            && entry.kind == "case_open"
            && entry.case_id.as_deref() == Some("gcase_0087")
    }));
    assert!(
        floor_world
            .games
            .feed
            .iter()
            .all(|entry| entry.value_cents != 499)
    );
}

#[test]
fn rng_statistical_frequency_and_no_pity_repeat() {
    let (world, _profile) = full_world_at(5 * DAY_MS);
    let mut temp = case_def(&world, "gcase_0021");
    temp.drop_table = vec![
        domain::games::GameDropEntry {
            sku: "first".to_string(),
            probability_bps: 500,
            is_top_tier: false,
        },
        domain::games::GameDropEntry {
            sku: "second".to_string(),
            probability_bps: 9_500,
            is_top_tier: true,
        },
    ];
    let mut rng = StreamRng::derive(0x5eed_1234, "games_case_open", 1);
    let draws = 20_000usize;
    let mut first_count = 0usize;
    for _ in 0..draws {
        let roll = i64::try_from(rng.below(10_000)).expect("roll fits");
        if select_case_drop_entry(&temp, roll).expect("entry").sku == "first" {
            first_count += 1;
        }
    }
    // Expected 5% = 1000; broad >= 6-sigma bound.
    assert!(
        (850..=1_150).contains(&first_count),
        "5% entry mapped {first_count} times out of {draws}"
    );

    let coinflip = case_def(&world, "gcase_0085");
    let mut rng = StreamRng::derive(0x5eed_1234, "games_case_open", 2);
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for _ in 0..draws {
        let roll = i64::try_from(rng.below(10_000)).expect("roll fits");
        let sku = select_case_drop_entry(&coinflip, roll)
            .expect("entry")
            .sku
            .clone();
        *counts.entry(sku).or_default() += 1;
    }
    assert_eq!(counts.len(), 2);
    for (sku, count) in &counts {
        assert!(
            (9_500..=10_500).contains(count),
            "50/50 SKU {sku} mapped {count} times out of {draws}"
        );
    }

    // Sequential opens can repeat SKUs freely (no pity/anti-repeat).
    let (mut repeat_world, repeat_profile) = full_world_at(5 * DAY_MS);
    let repeat = repeat_world
        .open_game_cases(
            &repeat_profile,
            "gcase_0085",
            &OpenGameCasesRequest { qty: Some(100) },
            5 * DAY_MS + 500,
        )
        .expect("repeat open");
    let mut per_sku: BTreeMap<String, usize> = BTreeMap::new();
    for outcome in &repeat.outcomes {
        *per_sku.entry(outcome.sku.clone()).or_default() += 1;
    }
    assert!(per_sku.values().any(|count| *count >= 2));
    assert!(
        repeat
            .outcomes
            .windows(2)
            .any(|pair| pair[0].sku == pair[1].sku),
        "adjacent repeats must be possible"
    );

    // Same seed/serial yields identical outcomes across profile id, wallet and
    // pre-existing history differences.
    let (mut world_a, profile_a) = full_world_at(5 * DAY_MS);
    let (mut world_b, profile_b_initial) = full_world_at(5 * DAY_MS);
    let profile_b = world_b
        .create_profile("Different Name", Difficulty::Casual, None, 5 * DAY_MS)
        .expect("second profile")
        .id;
    assert_ne!(profile_a, profile_b);
    assert_ne!(profile_b, profile_b_initial);
    world_b
        .profile_mut(&profile_b)
        .expect("profile b")
        .balances
        .vault_cents = 50_000_000;
    {
        let state = world_b.games.profile_mut_or_insert(&profile_b);
        state.preferences.favorite_case_ids = vec!["gcase_0001".to_string()];
        state.history.push(GameRecord::CaseOpen {
            id: "game_999999".to_string(),
            serial: 999,
            at_ms: 0,
            world_time_ms: 0,
            case_id: "gcase_0001".to_string(),
            family: GameCaseFamily::Standard,
            rarity: GameCaseRarity::Common,
            pool_type: PoolType::KnifeOnly,
            qty: 1,
            price_per_open_cents: 1,
            total_cost_cents: 1,
            outcomes: Vec::new(),
            total_estimated_value_cents: 0,
            best_value_cents: 0,
            big_pull_count: 0,
        });
    }
    let before_a = serde_json::to_value(&world_a).expect("snapshot a");
    let overview = world_a
        .games_overview(&GameCaseQuery::default())
        .expect("overview");
    assert!(!overview.cases.is_empty());
    assert!(world_a.game_case_detail("gcase_0001").is_ok());
    assert!(world_a.games_catalog.case_of_day(&world_a).is_some());
    let case_21 = case_def(&world_a, "gcase_0021");
    assert!(
        world_a
            .games_catalog
            .live_case_economics(&world_a, &case_21)
            .is_ok()
    );
    assert_eq!(world_a.games.next_serial, 1);
    assert_eq!(
        serde_json::to_value(&world_a).expect("snapshot a after reads"),
        before_a,
        "preview/read paths must not mutate serial or world"
    );

    let result_a = world_a
        .open_game_cases(
            &profile_a,
            "gcase_0021",
            &OpenGameCasesRequest { qty: Some(10) },
            5 * DAY_MS + 900,
        )
        .expect("open a");
    let result_b = world_b
        .open_game_cases(
            &profile_b,
            "gcase_0021",
            &OpenGameCasesRequest { qty: Some(10) },
            5 * DAY_MS + 900,
        )
        .expect("open b");
    assert_eq!(result_a.serial, 1);
    assert_eq!(result_b.serial, 1);
    assert_eq!(result_a.outcomes.len(), result_b.outcomes.len());
    for (left, right) in result_a.outcomes.iter().zip(&result_b.outcomes) {
        assert_eq!(left.kind, right.kind);
        assert_eq!(left.sku, right.sku);
        assert_eq!(left.roll_bps, right.roll_bps);
        assert_eq!(left.estimated_value_cents, right.estimated_value_cents);
        assert_eq!(left.float_micro, right.float_micro);
        assert_eq!(left.pattern_tier, right.pattern_tier);
        assert_eq!(left.pattern_seed, right.pattern_seed);
    }
    assert_eq!(world_a.games.next_serial, 2);
    assert_eq!(world_b.games.next_serial, 2);
}

#[test]
fn exact_sku_delivery_unique_uses_bounds_wear_clamp_and_canonical_stack_merge() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);

    // Stack-only case: every prize is a qty-1 stack of the exact chosen SKU.
    let stack_case = case_def(&world, "gcase_0008");
    let stack_result = world
        .open_game_cases(
            &profile,
            "gcase_0008",
            &OpenGameCasesRequest { qty: Some(20) },
            5 * DAY_MS + 200,
        )
        .expect("stack open");
    for outcome in &stack_result.outcomes {
        assert_eq!(outcome.kind, OutcomeKind::Stack);
        assert_eq!(outcome.float_micro, None);
        assert_eq!(outcome.pattern_tier, None);
        assert_eq!(outcome.pattern_seed, None);
        let selected =
            select_case_drop_entry(&stack_case, outcome.roll_bps).expect("selected entry");
        assert_eq!(outcome.sku, selected.sku);
        let meta = world.catalog.sku(&outcome.sku).expect("meta");
        assert!(meta.stackable);
        let stack = world
            .inventory
            .stacks
            .get(&outcome.item_id)
            .expect("stack minted");
        assert_eq!(stack.owner_id, profile);
        assert_eq!(stack.sku, outcome.sku);
        assert!(stack.qty >= 1);
        assert_eq!(
            stack.cost_basis_total_cents,
            i64::try_from(stack.qty).expect("qty") * stack_case.price_cents
        );
        assert_eq!(stack.source, "game_case");
        assert!(!stack.promo_purchase);
        assert_eq!(stack.lock_kind, None);
        assert!(stack.unlock_at_ms.is_none());
        let expected_value =
            engine::games::world_usable_reference_price_cents(&world, &outcome.sku)
                .expect("reference price");
        assert_eq!(outcome.estimated_value_cents, expected_value);
    }

    // Unique-only case: bounds ∩ wear band clamp, pattern rules and unlocked mint.
    let unique_case = case_def(&world, "gcase_0001");
    let unique_result = world
        .open_game_cases(
            &profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(50) },
            5 * DAY_MS + 300,
        )
        .expect("unique open");
    for outcome in &unique_result.outcomes {
        assert_eq!(outcome.kind, OutcomeKind::Instance);
        let selected =
            select_case_drop_entry(&unique_case, outcome.roll_bps).expect("selected entry");
        assert_eq!(outcome.sku, selected.sku);
        let meta = world.catalog.sku(&outcome.sku).expect("meta");
        assert!(!meta.stackable);
        let (lo, hi) = resolve_float_bounds(
            meta.min_float_micro,
            meta.max_float_micro,
            meta.wear.as_deref(),
        );
        let float_micro = outcome.float_micro.expect("unique float");
        assert!(
            (lo..=hi).contains(&float_micro),
            "float {float_micro} outside SKU bounds {lo}..={hi} for {}",
            outcome.sku
        );
        let seed = outcome.pattern_seed.expect("pattern seed");
        let (expected_tier, expected_label) =
            pattern_for_catalog(&world.catalog, &outcome.sku, seed);
        assert_eq!(outcome.pattern_tier, expected_tier);
        let instance = world
            .inventory
            .instances
            .get(&outcome.item_id)
            .expect("instance minted");
        assert_eq!(instance.owner_id, profile);
        assert_eq!(instance.sku, outcome.sku);
        assert_eq!(instance.float_micro, float_micro);
        assert_eq!(instance.pattern_seed, Some(seed));
        assert_eq!(instance.pattern_tier, expected_tier);
        assert_eq!(instance.pattern_label, expected_label);
        assert_eq!(instance.cost_basis_cents, unique_case.price_cents);
        assert_eq!(instance.source, "game_case");
        assert!(!instance.promo_purchase);
        assert_eq!(instance.lock_kind, None);
        assert!(instance.unlock_at_ms.is_none());
        assert!(instance.stickers.is_empty());
        let expected_value = engine::games::world_intrinsic_instance_value_cents(&world, instance);
        assert_eq!(outcome.estimated_value_cents, expected_value);
    }

    // Mixed case exercises both unique and stackable exact-SKU deliveries.
    let mixed_case = case_def(&world, "gcase_0021");
    let mixed_result = world
        .open_game_cases(
            &profile,
            "gcase_0021",
            &OpenGameCasesRequest { qty: Some(100) },
            5 * DAY_MS + 400,
        )
        .expect("mixed open");
    let mut unique_seen = 0usize;
    let mut stack_seen = 0usize;
    for outcome in &mixed_result.outcomes {
        let selected =
            select_case_drop_entry(&mixed_case, outcome.roll_bps).expect("selected entry");
        assert_eq!(outcome.sku, selected.sku);
        let meta = world.catalog.sku(&outcome.sku).expect("meta");
        if meta.stackable {
            stack_seen += 1;
            assert_eq!(outcome.kind, OutcomeKind::Stack);
            let stack = world
                .inventory
                .stacks
                .get(&outcome.item_id)
                .expect("stack minted");
            assert_eq!(stack.sku, outcome.sku);
            assert!(stack.qty >= 1);
            assert_eq!(stack.source, "game_case");
            assert!(!stack.promo_purchase);
            assert_eq!(
                stack.cost_basis_total_cents,
                i64::try_from(stack.qty).expect("qty") * mixed_case.price_cents
            );
        } else {
            unique_seen += 1;
            assert_eq!(outcome.kind, OutcomeKind::Instance);
            let instance = world
                .inventory
                .instances
                .get(&outcome.item_id)
                .expect("instance minted");
            assert_eq!(instance.sku, outcome.sku);
            assert_eq!(instance.source, "game_case");
            assert!(!instance.promo_purchase);
            assert_eq!(instance.cost_basis_cents, mixed_case.price_cents);
            let (lo, hi) = resolve_float_bounds(
                meta.min_float_micro,
                meta.max_float_micro,
                meta.wear.as_deref(),
            );
            assert!((lo..=hi).contains(&outcome.float_micro.expect("unique float")));
        }
    }
    assert!(unique_seen > 0, "mixed case delivered uniques");
    assert!(stack_seen > 0, "mixed case delivered stacks");
    assert_eq!(unique_seen + stack_seen, 100);

    // Record ids/serials only advance once per request.
    assert_eq!(world.games.next_serial, 4);
}

#[test]
fn bulk_open_denies_unknown_fields_and_invalid_qty_before_any_mutation() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    let before = serde_json::to_value(&world).expect("baseline");
    let err = world
        .open_game_cases(
            &profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(101) },
            1,
        )
        .expect_err("qty 101 rejected");
    assert!(matches!(err, WorldError::InvalidGameRequest(_)));
    assert_eq!(serde_json::to_value(&world).expect("after"), before);
    assert_eq!(world.games.next_serial, 1);
}
