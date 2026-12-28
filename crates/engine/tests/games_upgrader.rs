//! Engine Upgrader validation, stake planning, preview, target search/presets
//! and exploit resistance tests.
#![allow(clippy::too_many_lines)]

mod common;

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::{Difficulty, LockKind};
use domain::games::{
    ELIGIBLE_GAME_CATEGORIES, GAME_FEED_LIMIT, GAME_HISTORY_LIMIT, GAME_HISTORY_RECORD_MAX_BYTES,
    GAME_SEASON_DAYS, GamesArtifact, parse_games_artifact,
};
use domain::pricebook::{PriceBook, parse_pricebook};
use domain::rng::StreamRng;
use engine::WorldError;
use engine::catalog_index::{BaseMeta, SkuMeta};
use engine::games::{
    GamePreferencesPatch, GameRecord, OutcomeKind, SeasonProgress, UpgradePreset, UpgradeRequest,
    UpgradeStackInput, UpgradeStepRequest, UpgraderTargetRequest,
    expected_intrinsic_sku_value_cents, world_intrinsic_instance_value_cents,
};
use engine::inventory::AppliedSticker;
use engine::items::provenance::{Certificate, CertificateTier, InstanceProvenance};
use engine::ledger::LedgerKind;
use engine::mib::MibSignal;
use engine::profile::{MAX_JOURNAL_ENTRIES, MAX_NOTIFICATIONS};
use engine::progression::time::day_index;
use engine::vault::IntakeState;
use engine::vault::floats::resolve_float_bounds;
use engine::vault::pricing::instance_value_cents;
use engine::vault::unique::pattern_for;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STAKE_STACK: &str = "sticker-34_stack";
const TARGET_STACK_A: &str = "keychain-5_stack";
const TARGET_STACK_B: &str = "agent-4619_stack";
const TARGET_STACK_C: &str = "music_kit-29_stack";
const TARGET_STACK_D: &str = "sticker-103_stack";
const TARGET_STACK_E: &str = "patch-4562_stack";
const UNIQUE_SKU: &str = "skin-24736fc09703_fn_normal";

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
        .create_profile("Upgrader Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
}

fn raw_world() -> World {
    let (world, _) = common::market_world(T0);
    world
}

fn attach_and_profile(world: &mut World) -> String {
    world
        .attach_games_catalog(common::games_artifact::valid_artifact())
        .expect("games artifact attaches");
    let profile = world
        .create_profile("Upgrader Tester", Difficulty::Standard, None, T0)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    profile
}

fn setup() -> (World, String) {
    let mut world = raw_world();
    let profile = attach_and_profile(&mut world);
    (world, profile)
}

fn set_price(world: &mut World, sku: &str, cents: i64) {
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), cents);
}

fn prepare_buyback(world: &mut World, skus: &[&str]) {
    for sku in skus {
        world.vault.stock_units.insert((*sku).to_string(), 0);
        if let Some(state) = world.vault.skus.get_mut(*sku) {
            state.intake_state = IntakeState::Open;
            state.state_since_ms = world.world_time_ms;
        }
        let category = world
            .catalog
            .sku(sku)
            .map_or_else(String::new, |meta| meta.category.clone());
        let _ = world.refresh_vault_category_state(&category);
    }
    world.vault.house.treasury.reserve_cents =
        world.vault.house.treasury.reserve_cents.max(20_000_000);
}

fn set_auto_sell_threshold(world: &mut World, profile: &str, threshold: Option<i64>) {
    world
        .update_game_preferences(
            profile,
            &GamePreferencesPatch {
                auto_sell_threshold_cents: Some(threshold),
                ..GamePreferencesPatch::default()
            },
        )
        .expect("preference updates");
}

#[allow(clippy::too_many_arguments)]
fn insert_synthetic_sku(
    world: &mut World,
    sku: &str,
    base_name: &str,
    category: &str,
    stackable: bool,
    min: Option<i64>,
    max: Option<i64>,
) {
    let index = Arc::make_mut(&mut world.catalog);
    let base_id = format!("base_{sku}");
    index.bases.insert(
        base_id.clone(),
        BaseMeta {
            id: base_id.clone(),
            name: base_name.to_string(),
            item_type: if stackable { "sticker" } else { "skin" }.to_string(),
            category: category.to_string(),
            rarity: "rarity_rare".to_string(),
            stackable,
            ..BaseMeta::default()
        },
    );
    index.skus.insert(
        sku.to_string(),
        SkuMeta {
            base_id,
            category: category.to_string(),
            rarity: "rarity_rare".to_string(),
            stackable,
            kind: if stackable {
                "stackable"
            } else {
                "unique_skin_variant"
            }
            .to_string(),
            wear: (!stackable).then(|| "fn".to_string()),
            edition: (!stackable).then(|| "normal".to_string()),
            min_float_micro: min,
            max_float_micro: max,
            market_hash_name: Some(format!("{base_name} ({sku})")),
            display_name: format!("{base_name} ({sku})"),
            image: format!("{sku}.png"),
            ..SkuMeta::default()
        },
    );
}

fn mint_unique(world: &mut World, profile: &str, sku: &str, float: i64, basis: i64) -> String {
    world
        .mint_instance(
            profile,
            sku,
            float,
            Some("fn".to_string()),
            Some("normal".to_string()),
            basis,
            "market",
            None,
            None,
        )
        .expect("mint unique")
}

fn mint_stake_stack(world: &mut World, profile: &str, qty: u64, basis: i64) -> String {
    world
        .mint_stack(profile, STAKE_STACK, qty, basis, "market", None, None)
        .expect("mint stake stack")
}

fn single_request(stake_qty: u32, target_sku: &str) -> UpgradeRequest {
    UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: stake_qty,
        }],
        target_sku: Some(target_sku.to_string()),
        steps: None,
    }
}

fn error_codes(result: &engine::games::UpgradePreviewResult) -> Vec<&str> {
    result
        .errors
        .iter()
        .map(|issue| issue.code.as_str())
        .collect()
}

fn find_seed_for_pattern(serial: u64, chances: &[i64], wins: &[bool]) -> (u64, Vec<i64>) {
    assert!(wins.len() <= chances.len());
    for seed in 0..=2_000_000_u64 {
        let mut rng = StreamRng::derive(seed, "games_upgrade", serial);
        let mut rolls = Vec::with_capacity(wins.len());
        let mut matched = true;
        for (chance, want_win) in chances.iter().zip(wins) {
            let roll = i64::try_from(rng.below(10_000)).expect("roll fits i64");
            rolls.push(roll);
            if (roll < *chance) != *want_win {
                matched = false;
                break;
            }
        }
        if matched {
            return (seed, rolls);
        }
    }
    panic!("no seed found for roll pattern");
}

#[test]
fn intrinsic_stake_excludes_sticker_and_provenance_premium() {
    let (mut world, profile) = setup();
    set_price(&mut world, UNIQUE_SKU, 25_000);
    if let Some(state) = world.market.skus.get_mut(UNIQUE_SKU) {
        state.fvm_cents = 50_000;
    }
    if let Some(seed) = world.market.seeds.get_mut(UNIQUE_SKU) {
        seed.seed_price_cents = 50_000;
    }
    let instance_id = mint_unique(&mut world, &profile, UNIQUE_SKU, 42_000, 1_000);
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&instance_id)
            .expect("instance exists");
        instance.pattern_seed = Some(17);
        instance.pattern_tier = Some("ruby".to_string());
        instance.pattern_label = Some("Ruby".to_string());
    }
    let plain = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("instance")
        .clone();
    let intrinsic_before = world_intrinsic_instance_value_cents(&world, &plain);
    assert_eq!(
        intrinsic_before,
        world_intrinsic_instance_value_cents(&world, &plain)
    );
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&instance_id)
            .expect("instance exists");
        instance.stickers.push(AppliedSticker {
            slot: 0,
            sticker_sku: STAKE_STACK.to_string(),
            applied_at_ms: T0,
            cost_basis_cents: 250_000,
        });
        instance.provenance = InstanceProvenance {
            eligible: true,
            activated_at_ms: Some(T0),
            backfilled: true,
            certificate: Some(Certificate {
                id: "cert_00000001".to_string(),
                tier: CertificateTier::Masterwork,
                score: 9_500,
                certified_at_ms: T0,
                premium_bps: 1_500,
            }),
            featured: true,
            entries: Vec::new(),
        };
    }
    let decorated = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("instance")
        .clone();
    let intrinsic = world_intrinsic_instance_value_cents(&world, &decorated);
    assert_eq!(intrinsic, intrinsic_before);
    let display = instance_value_cents(&world, &decorated);
    assert!(
        display > intrinsic,
        "display value includes stickers/provenance: {display} vs {intrinsic}"
    );

    set_price(&mut world, TARGET_STACK_A, 100_000);
    let request = UpgradeRequest {
        instance_ids: vec![instance_id.clone()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    let preview = world
        .preview_upgrade(&profile, &request)
        .expect("preview succeeds");
    assert!(preview.valid, "errors: {:?}", preview.errors);
    let data = preview.preview.expect("preview data");
    assert_eq!(data.stake_value_cents, intrinsic);
    assert_ne!(data.stake_value_cents, display);
    let step = &data.steps[0];
    let expected_raw =
        i64::try_from(i128::from(intrinsic) * 9_500 / i128::from(100_000_i64)).expect("raw fits");
    assert_eq!(step.raw_chance_bps, expected_raw);
    assert_eq!(step.chance_bps, expected_raw);
    assert_eq!(
        data.input_summaries[0].unit_intrinsic_value_cents,
        intrinsic
    );
    assert_eq!(
        data.input_summaries[0].total_intrinsic_value_cents,
        intrinsic
    );

    // A target at or below the intrinsic stake is too cheap even though the
    // inflated display value would cover it.
    set_price(&mut world, TARGET_STACK_B, intrinsic);
    let too_cheap = UpgradeRequest {
        instance_ids: vec![instance_id.clone()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_B.to_string()),
        steps: None,
    };
    let result = world
        .preview_upgrade(&profile, &too_cheap)
        .expect("preview succeeds");
    assert!(!result.valid);
    assert_eq!(error_codes(&result), vec!["upgrade_target_too_cheap"]);
    assert!(result.preview.is_none());

    // Execute win uses the same intrinsic stake chance and basis (stickers and
    // provenance are ignored in execution too).
    let serial = world.games.next_serial;
    let (win_seed, win_rolls) = find_seed_for_pattern(serial, &[expected_raw], &[true]);
    world.seed = win_seed;
    let request_win = UpgradeRequest {
        instance_ids: vec![instance_id.clone()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    let win = world
        .execute_upgrade(&profile, &request_win, T0 + 111)
        .expect("execute win");
    assert!(win.won);
    assert_eq!(win.steps[0].roll_bps, Some(win_rolls[0]));
    assert_eq!(win.steps[0].chance_bps, expected_raw);
    assert_eq!(win.stake_value_cents, intrinsic);
    assert_eq!(win.consumed_basis_cents, 1_000);
    let delivered = win.delivered.expect("delivered wire");
    assert_eq!(delivered.sku, TARGET_STACK_A);
    assert_eq!(delivered.estimated_value_cents, 100_000);
    assert!(!world.inventory.instances.contains_key(&instance_id));

    // Execute loss also uses intrinsic chance, consumes the stake and mints
    // nothing.
    let second_id = mint_unique(&mut world, &profile, UNIQUE_SKU, 42_000, 1_000);
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&second_id)
            .expect("second instance");
        instance.pattern_seed = Some(17);
        instance.pattern_tier = Some("ruby".to_string());
        instance.pattern_label = Some("Ruby".to_string());
    }
    let loss_serial = world.games.next_serial;
    let (loss_seed, loss_rolls) = find_seed_for_pattern(loss_serial, &[expected_raw], &[false]);
    world.seed = loss_seed;
    let stacks_before = world.inventory.stacks.len();
    let request_loss = UpgradeRequest {
        instance_ids: vec![second_id.clone()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    let loss = world
        .execute_upgrade(&profile, &request_loss, T0 + 222)
        .expect("execute loss");
    assert!(!loss.won);
    assert_eq!(loss.steps[0].chance_bps, expected_raw);
    assert_eq!(loss.steps[0].roll_bps, Some(loss_rolls[0]));
    assert_eq!(loss.steps[0].won, Some(false));
    assert!(loss.delivered.is_none());
    assert!(!world.inventory.instances.contains_key(&second_id));
    assert_eq!(world.inventory.stacks.len(), stacks_before);
}

#[test]
fn chance_formula_applies_5pct_edge_floor_80pct_cap() {
    let (mut world, profile) = setup();
    mint_stake_stack(&mut world, &profile, 1, 10_000);
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    let request = single_request(1, TARGET_STACK_A);
    let preview = world.preview_upgrade(&profile, &request).expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);
    let step = &preview.preview.expect("data").steps[0];
    assert_eq!(step.stake_value_cents, 10_000);
    assert_eq!(step.target_expected_value_cents, 20_000);
    assert_eq!(step.raw_chance_bps, 4_750);
    assert_eq!(step.chance_bps, 4_750);
    assert!(!step.capped);
    assert_eq!(step.expected_prize_value_cents, 9_500);

    // Exact floor, non-trivial division: floor(10000 * 9500 / 30000) = 3166.
    set_price(&mut world, TARGET_STACK_A, 30_000);
    let preview = world.preview_upgrade(&profile, &request).expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);
    let step = &preview.preview.expect("data").steps[0];
    assert_eq!(step.raw_chance_bps, 3_166);
    assert_eq!(step.chance_bps, 3_166);
    assert!(!step.capped);
    assert_eq!(step.expected_prize_value_cents, 9_498);

    // High raw chance caps at 8000 bps (floor(10000*9500/11000) = 8636).
    set_price(&mut world, TARGET_STACK_A, 11_000);
    let preview = world.preview_upgrade(&profile, &request).expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);
    let step = &preview.preview.expect("data").steps[0];
    assert_eq!(step.raw_chance_bps, 8_636);
    assert_eq!(step.chance_bps, 8_000);
    assert!(step.capped);
    assert_eq!(step.expected_prize_value_cents, 8_800);

    // Target expected value <= stake rejects (strictly greater required).
    for price in [10_000_i64, 9_999] {
        set_price(&mut world, TARGET_STACK_A, price);
        let result = world.preview_upgrade(&profile, &request).expect("preview");
        assert!(!result.valid);
        assert_eq!(error_codes(&result), vec!["upgrade_target_too_cheap"]);
    }

    // Low raw chance rejects instead of clamping up to 1%.
    set_price(&mut world, STAKE_STACK, 100);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    let result = world.preview_upgrade(&profile, &request).expect("preview");
    assert!(!result.valid);
    assert_eq!(error_codes(&result), vec!["upgrade_chance_too_low"]);

    // Raw exactly 100 bps is accepted (floor(100*9500/9500)=100).
    set_price(&mut world, STAKE_STACK, 100);
    set_price(&mut world, TARGET_STACK_A, 9_500);
    let preview = world.preview_upgrade(&profile, &request).expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);
    assert_eq!(preview.preview.expect("data").steps[0].raw_chance_bps, 100);
}

#[test]
fn rejects_too_many_units_duplicate_ids_promo_locked_escrowed_collateral_inputs() {
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 1_000);
    set_price(&mut world, UNIQUE_SKU, 1_000);
    set_price(&mut world, TARGET_STACK_A, 50_000);

    let check = |world: &World, request: &UpgradeRequest, expected: &str, label: &str| {
        let snapshot_before = serde_json::to_vec(world).expect("snapshot");
        let result = world
            .preview_upgrade(&profile, request)
            .unwrap_or_else(|err| panic!("{label}: preview returned {err:?}"));
        assert!(!result.valid, "{label}: expected invalid");
        assert!(result.preview.is_none(), "{label}");
        assert!(
            error_codes(&result).contains(&expected),
            "{label}: errors {:?}, expected {expected}",
            result.errors
        );
        let snapshot_after = serde_json::to_vec(world).expect("snapshot");
        assert_eq!(snapshot_before, snapshot_after, "{label}: preview mutated");
    };

    // 21 total item units.
    let too_many = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 21,
        }],
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(&world, &too_many, "upgrade_too_many_items", "21 units");

    let instance_id = mint_unique(&mut world, &profile, UNIQUE_SKU, 100_000, 500);
    let duplicate_instances = UpgradeRequest {
        instance_ids: vec![instance_id.clone(), instance_id.clone()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(
        &world,
        &duplicate_instances,
        "invalid_game_request",
        "duplicate instances",
    );

    let duplicate_stacks = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![
            UpgradeStackInput {
                sku: STAKE_STACK.to_string(),
                qty: 1,
            },
            UpgradeStackInput {
                sku: STAKE_STACK.to_string(),
                qty: 1,
            },
        ],
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(
        &world,
        &duplicate_stacks,
        "invalid_game_request",
        "duplicate stack sku",
    );

    let non_stackable = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: UNIQUE_SKU.to_string(),
            qty: 1,
        }],
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(
        &world,
        &non_stackable,
        "invalid_game_request",
        "non-stackable stack input",
    );

    let zero_qty = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 0,
        }],
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(&world, &zero_qty, "invalid_game_request", "zero qty");

    let zero_units = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(&world, &zero_units, "invalid_game_request", "zero units");

    // Missing and not-owned instances.
    let missing_instance = UpgradeRequest {
        instance_ids: vec!["inst_99999999".to_string()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(
        &world,
        &missing_instance,
        "upgrade_item_unavailable",
        "missing instance",
    );
    let other_profile = world
        .create_profile("Other", Difficulty::Standard, None, T0)
        .expect("other profile")
        .id;
    let other_instance = mint_unique(&mut world, &other_profile, UNIQUE_SKU, 100_000, 500);
    let not_owned = UpgradeRequest {
        instance_ids: vec![other_instance],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(
        &world,
        &not_owned,
        "upgrade_item_unavailable",
        "not owned instance",
    );

    // Promo instance blocks preview.
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&instance_id)
            .expect("instance");
        instance.promo_purchase = true;
    }
    let instance_request = UpgradeRequest {
        instance_ids: vec![instance_id.clone()],
        stacks: Vec::new(),
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    check(
        &world,
        &instance_request,
        "upgrade_item_unavailable",
        "promo instance",
    );
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .promo_purchase = false;

    // Locked instance.
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&instance_id)
            .expect("instance");
        instance.unlock_at_ms = Some(world.world_time_ms + 10_000);
    }
    check(
        &world,
        &instance_request,
        "upgrade_item_unavailable",
        "locked instance",
    );
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .unlock_at_ms = None;

    // Escrowed instance.
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .escrow_order_id = Some("order_1".to_string());
    check(
        &world,
        &instance_request,
        "upgrade_item_unavailable",
        "escrowed instance",
    );
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .escrow_order_id = None;

    // Collateral instance.
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .collateral_id = Some("credit_1".to_string());
    check(
        &world,
        &instance_request,
        "upgrade_item_unavailable",
        "collateral instance",
    );
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .collateral_id = None;

    // Stack input promo / locked / collateral.
    let stack_id = world
        .mint_stack(&profile, STAKE_STACK, 3, 3_000, "market", None, None)
        .expect("mint stack");
    let stack_request = single_request(1, TARGET_STACK_A);
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.promo_purchase = true;
    }
    check(
        &world,
        &stack_request,
        "upgrade_item_unavailable",
        "promo stack",
    );
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.promo_purchase = false;
        stack.unlock_at_ms = Some(world.world_time_ms + 10_000);
    }
    check(
        &world,
        &stack_request,
        "upgrade_item_unavailable",
        "locked stack",
    );
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.unlock_at_ms = None;
        stack.collateral_id = Some("credit_1".to_string());
    }
    check(
        &world,
        &stack_request,
        "upgrade_item_unavailable",
        "collateral stack",
    );
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.collateral_id = None;
    }
    // Eligible after clearing blockers.
    let preview = world
        .preview_upgrade(&profile, &stack_request)
        .expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);

    // Execute returns structured errors and leaves the world untouched.
    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");
    let too_many_result = world.execute_upgrade(&profile, &too_many, T0 + 10);
    assert!(matches!(
        too_many_result,
        Err(WorldError::UpgradeTooManyItems)
    ));
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.promo_purchase = true;
    }
    let promo_snapshot = serde_json::to_vec(&world).expect("snapshot");
    let promo_result = world.execute_upgrade(&profile, &stack_request, T0 + 11);
    assert!(matches!(
        promo_result,
        Err(WorldError::UpgradeItemUnavailable(_))
    ));
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        promo_snapshot
    );
}

#[test]
fn stack_lots_filter_sort_half_up_basis_and_preserve_remaining() {
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 1_000);
    set_price(&mut world, TARGET_STACK_A, 100_000);
    let other_profile = world
        .create_profile("Other", Difficulty::Standard, None, T0)
        .expect("other profile")
        .id;

    let locked_until = world.world_time_ms + 5_000;
    let spec = |owner: &str,
                qty: u64,
                basis: i64,
                source: &str,
                acquired_at_ms: i64,
                promo: bool,
                unlock: Option<i64>,
                collateral: Option<&str>| engine::StackMintSpec {
        owner_id: owner.to_string(),
        sku: STAKE_STACK.to_string(),
        qty,
        cost_basis_total_cents: basis,
        source: source.to_string(),
        origin_source: "market".to_string(),
        unlock_at_ms: unlock,
        lock_kind: unlock.map(|_| LockKind::Purchase),
        promo_purchase: promo,
        collateral_id: collateral.map(str::to_string),
        acquired_at_ms: Some(acquired_at_ms),
        ..engine::StackMintSpec::default()
    };
    let lot_a = world
        .mint_stack_with_metadata(spec(&profile, 3, 1_000, "market", 100, false, None, None))
        .expect("lot a");
    let lot_b = world
        .mint_stack_with_metadata(spec(&profile, 5, 9_999, "promo", 50, true, None, None))
        .expect("lot b");
    let lot_c = world
        .mint_stack_with_metadata(spec(
            &profile,
            5,
            9_999,
            "market",
            60,
            false,
            Some(locked_until),
            None,
        ))
        .expect("lot c");
    let lot_d = world
        .mint_stack_with_metadata(spec(
            &profile,
            5,
            9_999,
            "market",
            70,
            false,
            None,
            Some("credit_1"),
        ))
        .expect("lot d");
    let lot_e = world
        .mint_stack_with_metadata(spec(
            &profile,
            3,
            1_000,
            "market_alt",
            200,
            false,
            None,
            None,
        ))
        .expect("lot e");
    let lot_f = world
        .mint_stack_with_metadata(spec(&profile, 2, 500, "market_f", 200, false, None, None))
        .expect("lot f");
    let other_lot = world
        .mint_stack_with_metadata(spec(
            &other_profile,
            9,
            9_000,
            "market",
            10,
            false,
            None,
            None,
        ))
        .expect("other lot");

    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");
    let request = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 5,
        }],
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    let preview = world
        .preview_upgrade(&profile, &request)
        .expect("preview succeeds");
    assert!(preview.valid, "{:?}", preview.errors);
    let data = preview.preview.expect("preview data");
    assert_eq!(data.stake_value_cents, 5_000);
    assert_eq!(data.expected_basis_cents, 1_667);
    assert_eq!(data.eligible_units, 8);
    assert_eq!(data.requested_units, 5);
    assert_eq!(data.input_summaries.len(), 2);
    let first = &data.input_summaries[0];
    assert_eq!(first.stack_id.as_deref(), Some(lot_a.as_str()));
    assert_eq!(first.item_id, None);
    assert_eq!(first.sku, STAKE_STACK);
    assert_eq!(first.qty, 3);
    assert_eq!(first.unit_intrinsic_value_cents, 1_000);
    assert_eq!(first.total_intrinsic_value_cents, 3_000);
    assert_eq!(first.cost_basis_cents, 1_000);
    let second = &data.input_summaries[1];
    assert_eq!(second.stack_id.as_deref(), Some(lot_e.as_str()));
    assert_eq!(second.qty, 2);
    assert_eq!(second.total_intrinsic_value_cents, 2_000);
    assert_eq!(second.cost_basis_cents, 667);
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );

    // Insufficient eligible units rejects the whole request.
    let insufficient = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 9,
        }],
        target_sku: Some(TARGET_STACK_A.to_string()),
        steps: None,
    };
    let result = world
        .preview_upgrade(&profile, &insufficient)
        .expect("preview");
    assert!(!result.valid);
    assert_eq!(error_codes(&result), vec!["upgrade_item_unavailable"]);
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );

    // Executing consumes the exact planned takes, preserves remaining lot
    // basis, removes empty lots, leaves ineligible lots untouched and emits
    // negative MIB supply signals.
    let serial = world.games.next_serial;
    let (seed, rolls) = find_seed_for_pattern(serial, &[475], &[true]);
    world.seed = seed;
    world.mib.pending.clear();
    let executed = world
        .execute_upgrade(&profile, &request, T0 + 50)
        .expect("execute stack take");
    assert!(executed.won, "{executed:?}");
    assert_eq!(executed.steps[0].roll_bps, Some(rolls[0]));
    assert_eq!(executed.consumed_basis_cents, 1_667);
    assert_eq!(
        executed.delivered.as_ref().expect("delivered").sku,
        TARGET_STACK_A
    );
    assert!(!world.inventory.stacks.contains_key(&lot_a));
    let remaining_e = world.inventory.stacks.get(&lot_e).expect("lot e remains");
    assert_eq!(remaining_e.qty, 1);
    assert_eq!(remaining_e.cost_basis_total_cents, 333);
    let untouched_f = world.inventory.stacks.get(&lot_f).expect("lot f untouched");
    assert_eq!(untouched_f.qty, 2);
    assert_eq!(untouched_f.cost_basis_total_cents, 500);
    for untouched in [&lot_b, &lot_c, &lot_d, &other_lot] {
        let stack = world
            .inventory
            .stacks
            .get(untouched)
            .unwrap_or_else(|| panic!("lot {untouched} exists"));
        assert_eq!(stack.qty, if *untouched == other_lot { 9 } else { 5 });
        assert!(stack.cost_basis_total_cents > 0);
    }
    for (stack_id, qty) in [(&lot_a, 3_i64), (&lot_e, 2_i64)] {
        assert!(
            world.mib.pending.iter().any(|signal| matches!(
                signal,
                MibSignal::SupplyChange { sku, delta_qty, source, related_id }
                    if sku == STAKE_STACK
                        && *delta_qty == -qty
                        && source == "game_upgrade_consume"
                        && related_id.as_deref() == Some(stack_id.as_str())
            )),
            "missing consume MIB signal for {stack_id}"
        );
    }
    let delivered_stack = world
        .inventory
        .stacks
        .get(&executed.delivered.as_ref().expect("delivered").item_id)
        .expect("delivered stack");
    assert_eq!(delivered_stack.qty, 1);
    assert_eq!(delivered_stack.cost_basis_total_cents, 1_667);
    assert_eq!(delivered_stack.source, "upgrader");
}

#[test]
fn target_allowlist_usable_price_non_vanilla_and_strictly_higher() {
    let mut world = raw_world();
    let unique_categories = [
        "knives",
        "gloves",
        "rifles",
        "pistols",
        "smgs",
        "heavy",
        "equipment",
    ];
    let stack_categories = [
        "stickers",
        "charms",
        "agents",
        "music_kits",
        "pins",
        "patches",
        "graffiti",
        "collectibles",
    ];
    assert_eq!(
        unique_categories.len() + stack_categories.len(),
        ELIGIBLE_GAME_CATEGORIES.len()
    );
    for (index, category) in unique_categories.into_iter().enumerate() {
        insert_synthetic_sku(
            &mut world,
            &format!("upg_unique_{index}"),
            &format!("Unique Target {index}"),
            category,
            false,
            Some(0),
            Some(1_000_000),
        );
    }
    for (index, category) in stack_categories.into_iter().enumerate() {
        insert_synthetic_sku(
            &mut world,
            &format!("upg_stack_{index}"),
            &format!("Stack Target {index}"),
            category,
            true,
            None,
            None,
        );
    }
    insert_synthetic_sku(
        &mut world,
        "upg_vanilla",
        "Vanilla Target",
        "knives",
        false,
        None,
        None,
    );
    insert_synthetic_sku(
        &mut world,
        "upg_no_price",
        "No Price Target",
        "knives",
        false,
        Some(0),
        Some(1_000_000),
    );
    let profile = attach_and_profile(&mut world);
    mint_stake_stack(&mut world, &profile, 1, 100_000);
    set_price(&mut world, STAKE_STACK, 100_000);
    for (index, _) in unique_categories.iter().enumerate() {
        set_price(&mut world, &format!("upg_unique_{index}"), 1_000_000);
    }
    for (index, _) in stack_categories.iter().enumerate() {
        set_price(&mut world, &format!("upg_stack_{index}"), 1_000_000);
    }
    set_price(&mut world, "upg_vanilla", 1_000_000);
    set_price(&mut world, "crate-4669_stack", 1_000_000);
    set_price(&mut world, "key-1385_stack", 1_000_000);

    // Every one of the 15 eligible categories validates as a target.
    for (index, category) in unique_categories.into_iter().enumerate() {
        let sku = format!("upg_unique_{index}");
        let preview = world
            .preview_upgrade(&profile, &single_request(1, &sku))
            .expect("preview");
        assert!(preview.valid, "category {category}: {:?}", preview.errors);
        let meta_rarity = world.catalog.sku(&sku).expect("meta").rarity.clone();
        let step = &preview.preview.expect("data").steps[0];
        assert_eq!(step.target_category, category);
        assert_eq!(step.target_rarity, meta_rarity);
        assert!(!step.target_name.is_empty());
        assert!(!step.target_image.is_empty());
    }
    for (index, category) in stack_categories.into_iter().enumerate() {
        let sku = format!("upg_stack_{index}");
        let preview = world
            .preview_upgrade(&profile, &single_request(1, &sku))
            .expect("preview");
        if category == "collectibles" {
            assert!(!preview.valid, "collectibles are non-tradable targets");
            assert_eq!(error_codes(&preview), vec!["item_not_tradable"]);
            continue;
        }
        assert!(preview.valid, "category {category}: {:?}", preview.errors);
        assert_eq!(
            preview.preview.expect("data").steps[0].target_category,
            category
        );
    }

    // Excluded categories, vanilla, missing price, unknown SKU.
    for sku in [
        "crate-4669_stack",
        "upg_vanilla",
        "upg_no_price",
        "missing_target_sku",
    ] {
        let result = world
            .preview_upgrade(&profile, &single_request(1, sku))
            .expect("preview");
        assert!(!result.valid, "expected invalid target {sku}");
        assert_eq!(
            error_codes(&result),
            vec!["upgrade_target_invalid"],
            "target {sku}"
        );
    }
    // Keys are non-tradable and rejected before category/price checks.
    let key_target = world
        .preview_upgrade(&profile, &single_request(1, "key-1385_stack"))
        .expect("key target preview");
    assert!(!key_target.valid);
    assert_eq!(error_codes(&key_target), vec!["item_not_tradable"]);

    // Strictly higher expected target value required.
    set_price(&mut world, TARGET_STACK_A, 100_000);
    let equal = world
        .preview_upgrade(&profile, &single_request(1, TARGET_STACK_A))
        .expect("preview");
    assert!(!equal.valid);
    assert_eq!(error_codes(&equal), vec!["upgrade_target_too_cheap"]);
    set_price(&mut world, TARGET_STACK_A, 99_999);
    let cheaper = world
        .preview_upgrade(&profile, &single_request(1, TARGET_STACK_A))
        .expect("preview");
    assert!(!cheaper.valid);
    assert_eq!(error_codes(&cheaper), vec!["upgrade_target_too_cheap"]);

    // Expected target value uses the shared exact formula with crafting caps.
    let target = "upg_unique_0";
    set_price(&mut world, target, 1_000_000);
    let reference = 1_000_000_i64;
    let exact = expected_intrinsic_sku_value_cents(
        &world.catalog,
        &world.rules.crafting,
        target,
        reference,
    )
    .expect("expected value");
    let preview = world
        .preview_upgrade(&profile, &single_request(1, target))
        .expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);
    assert_eq!(
        preview.preview.expect("data").steps[0].target_expected_value_cents,
        exact
    );
    // Changing caps changes expected value using the same helper.
    world.rules.crafting.unique_pricing.float_premium_max_bps = 250;
    world.rules.crafting.unique_pricing.pattern_premium_max_bps = 500;
    world.rules.crafting.unique_pricing.total_premium_cap_bps = 1_000;
    let exact_capped = expected_intrinsic_sku_value_cents(
        &world.catalog,
        &world.rules.crafting,
        target,
        reference,
    )
    .expect("expected value capped");
    assert_ne!(exact_capped, exact);
    let preview = world
        .preview_upgrade(&profile, &single_request(1, target))
        .expect("preview");
    assert!(preview.valid, "{:?}", preview.errors);
    assert_eq!(
        preview.preview.expect("data").steps[0].target_expected_value_cents,
        exact_capped
    );
}

#[test]
fn all_or_nothing_ladder_validates_all_steps_before_mutation_and_previews_cumulative() {
    let (mut world, profile) = setup();
    mint_stake_stack(&mut world, &profile, 1, 10_000);
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    set_price(&mut world, TARGET_STACK_B, 50_000);
    set_price(&mut world, TARGET_STACK_C, 150_000);
    set_price(&mut world, TARGET_STACK_D, 500_000);
    set_price(&mut world, TARGET_STACK_E, 2_000_000);
    set_price(&mut world, "crate-4669_stack", 1_000_000);

    let request_with_steps = |steps: Vec<&str>| UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 1,
        }],
        target_sku: None,
        steps: Some(
            steps
                .into_iter()
                .map(|sku| UpgradeStepRequest {
                    target_sku: sku.to_string(),
                })
                .collect(),
        ),
    };

    // One-step plan is identical to the single target path.
    let single = world
        .preview_upgrade(&profile, &request_with_steps(vec![TARGET_STACK_A]))
        .expect("preview");
    assert!(single.valid, "{:?}", single.errors);
    let single = single.preview.expect("data");
    assert_eq!(single.steps.len(), 1);
    assert_eq!(single.steps[0].chance_bps, 4_750);
    assert_eq!(single.cumulative_success_bps, 4_750);
    assert_eq!(single.cumulative_expected_prize_value_cents, 9_500);

    // Two-step plan: second stake is previous target expected value.
    let two = world
        .preview_upgrade(
            &profile,
            &request_with_steps(vec![TARGET_STACK_A, TARGET_STACK_B]),
        )
        .expect("preview");
    assert!(two.valid, "{:?}", two.errors);
    let data = two.preview.expect("data");
    assert_eq!(data.steps.len(), 2);
    assert_eq!(data.steps[0].step, 1);
    assert_eq!(data.steps[1].step, 2);
    assert_eq!(data.steps[0].stake_value_cents, 10_000);
    assert_eq!(data.steps[0].raw_chance_bps, 4_750);
    assert_eq!(data.steps[1].stake_value_cents, 20_000);
    assert_eq!(data.steps[1].raw_chance_bps, 3_800);
    assert_eq!(data.steps[1].expected_prize_value_cents, 19_000);
    // Cumulative: floor(4750 * 3800 / 10000) = 1805.
    assert_eq!(data.cumulative_success_bps, 1_805);
    // Cumulative EV: floor(4750 * 3800 * 50_000 / 10000^2) = 9_025.
    assert_eq!(data.cumulative_expected_prize_value_cents, 9_025);

    // Five steps allowed; all-or-nothing multi-step with cap/floor per step.
    let five = world
        .preview_upgrade(
            &profile,
            &request_with_steps(vec![
                TARGET_STACK_A,
                TARGET_STACK_B,
                TARGET_STACK_C,
                TARGET_STACK_D,
                TARGET_STACK_E,
            ]),
        )
        .expect("preview");
    assert!(five.valid, "{:?}", five.errors);
    let data = five.preview.expect("data");
    assert_eq!(data.steps.len(), 5);
    assert_eq!(data.steps[2].stake_value_cents, 50_000);
    assert_eq!(data.steps[3].stake_value_cents, 150_000);
    assert_eq!(data.steps[4].stake_value_cents, 500_000);
    let chances: Vec<i128> = data
        .steps
        .iter()
        .map(|s| i128::from(s.chance_bps))
        .collect();
    let product = chances.iter().product::<i128>();
    let denominator = 10_000_i128.pow(5);
    assert_eq!(
        i128::from(data.cumulative_success_bps),
        product * 10_000 / denominator
    );
    assert_eq!(
        i128::from(data.cumulative_expected_prize_value_cents),
        product * 2_000_000 / denominator
    );

    // Invalid plan shapes.
    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");
    let invalid_shapes = [
        UpgradeRequest {
            instance_ids: Vec::new(),
            stacks: vec![UpgradeStackInput {
                sku: STAKE_STACK.to_string(),
                qty: 1,
            }],
            target_sku: Some(TARGET_STACK_A.to_string()),
            steps: Some(vec![UpgradeStepRequest {
                target_sku: TARGET_STACK_B.to_string(),
            }]),
        },
        UpgradeRequest {
            instance_ids: Vec::new(),
            stacks: vec![UpgradeStackInput {
                sku: STAKE_STACK.to_string(),
                qty: 1,
            }],
            target_sku: None,
            steps: None,
        },
        request_with_steps(Vec::new()),
        request_with_steps(vec![
            TARGET_STACK_A,
            TARGET_STACK_A,
            TARGET_STACK_A,
            TARGET_STACK_A,
            TARGET_STACK_A,
            TARGET_STACK_A,
        ]),
    ];
    for request in invalid_shapes {
        let result = world.preview_upgrade(&profile, &request).expect("preview");
        assert!(!result.valid);
        assert_eq!(error_codes(&result), vec!["invalid_upgrade_plan"]);
        assert!(result.preview.is_none());
    }

    // Any bad step invalidates the whole preview: step 2 too cheap after cap
    // or raw chance below floor.
    set_price(&mut world, TARGET_STACK_B, 5_000); // T <= stake 20_000 at step 2
    let result = world
        .preview_upgrade(
            &profile,
            &request_with_steps(vec![TARGET_STACK_A, TARGET_STACK_B]),
        )
        .expect("preview");
    assert!(!result.valid);
    assert_eq!(error_codes(&result), vec!["upgrade_target_too_cheap"]);
    // Target invalid in second step.
    set_price(&mut world, TARGET_STACK_B, 50_000);
    let result = world
        .preview_upgrade(
            &profile,
            &request_with_steps(vec![TARGET_STACK_A, "crate-4669_stack"]),
        )
        .expect("preview");
    assert!(!result.valid);
    assert_eq!(error_codes(&result), vec!["upgrade_target_invalid"]);
    // Raw chance too low at a later step.
    set_price(&mut world, TARGET_STACK_B, 50_000_000);
    let result = world
        .preview_upgrade(
            &profile,
            &request_with_steps(vec![TARGET_STACK_A, TARGET_STACK_B]),
        )
        .expect("preview");
    assert!(!result.valid);
    assert_eq!(error_codes(&result), vec!["upgrade_chance_too_low"]);
    set_price(&mut world, TARGET_STACK_B, 50_000);
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );

    // Unknown fields including `stop_on_win` are rejected by serde before the
    // engine sees the request.
    let stop_on_win = r#"{
        "stacks": [{"sku":"sticker-34_stack","qty":1}],
        "steps": [{"target_sku":"keychain-5_stack"}],
        "stop_on_win": true
    }"#;
    assert!(serde_json::from_str::<UpgradeRequest>(stop_on_win).is_err());
    let unknown_stack = r#"{"stacks":[{"sku":"sticker-34_stack","qty":1,"extra":1}],"target_sku":"keychain-5_stack"}"#;
    assert!(serde_json::from_str::<UpgradeRequest>(unknown_stack).is_err());
    let unknown_step = r#"{"stacks":[{"sku":"sticker-34_stack","qty":1}],"steps":[{"target_sku":"keychain-5_stack","stop":true}]}"#;
    assert!(serde_json::from_str::<UpgradeRequest>(unknown_step).is_err());
    let parsed: UpgradeRequest = serde_json::from_str(
        r#"{"stacks":[{"sku":"sticker-34_stack","qty":1}],"steps":[{"target_sku":"keychain-5_stack"}]}"#,
    )
    .expect("valid request parses");
    let value = serde_json::to_value(&parsed).expect("request serializes");
    assert!(value.get("stop_on_win").is_none());
}

#[test]
fn target_search_presets_filter_sort_pagination_and_favorites() {
    let mut world = raw_world();
    let entries = [
        ("upg_t1", "Alpha One", "stickers", 1_000_i64),
        ("upg_t2", "Bravo Two", "stickers", 2_500),
        ("upg_t3", "Charlie Three", "charms", 3_500),
        ("upg_t4", "Delta Four", "stickers", 5_000),
        ("upg_t5", "Echo Five", "stickers", 9_500),
        ("upg_t6", "Foxtrot Six", "stickers", 10_000),
        ("upg_t7", "Golf Seven", "patches", 20_000),
        ("upg_t8", "Hotel High", "stickers", 10_000_000),
    ];
    for (sku, name, category, _) in entries {
        insert_synthetic_sku(&mut world, sku, name, category, true, None, None);
    }
    let profile = attach_and_profile(&mut world);
    for (sku, _, _, price) in entries {
        set_price(&mut world, sku, price);
    }
    world
        .games
        .profile_mut_or_insert(&profile)
        .preferences
        .favorite_target_skus = vec!["upg_t3".to_string()];
    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");

    // No preset: expected asc then sku asc; q/category/range filters.
    let request = UpgraderTargetRequest {
        q: Some("UPG_T".to_string()),
        limit: Some(50),
        ..UpgraderTargetRequest::default()
    };
    let page = world
        .upgrader_targets(None, &request)
        .expect("target search");
    assert_eq!(page.total, 8);
    assert_eq!(
        page.items
            .iter()
            .map(|i| i.sku.as_str())
            .collect::<Vec<_>>(),
        vec![
            "upg_t1", "upg_t2", "upg_t3", "upg_t4", "upg_t5", "upg_t6", "upg_t7", "upg_t8"
        ]
    );
    assert!(page.items.iter().all(|item| !item.favorite));
    assert_eq!(page.next_cursor, None);
    assert_eq!(page.items[0].name, "Alpha One (upg_t1)");
    assert_eq!(page.items[0].category, "stickers");
    assert!(page.items[0].stackable);
    assert_eq!(page.items[0].expected_value_cents, 1_000);
    assert_eq!(page.items[0].advisory_chance_bps, None);

    // Case-insensitive search over display/base name.
    let by_name = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("echo five".to_string()),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("search by name");
    assert_eq!(by_name.items.len(), 1);
    assert_eq!(by_name.items[0].sku, "upg_t5");

    let by_category = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                category: Some("charms".to_string()),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("category filter");
    assert_eq!(by_category.total, 1);
    assert_eq!(by_category.items[0].sku, "upg_t3");

    let by_range = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                min_value_cents: Some(3_500),
                max_value_cents: Some(10_000),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("range filter");
    assert_eq!(
        by_range
            .items
            .iter()
            .map(|i| i.sku.as_str())
            .collect::<Vec<_>>(),
        vec!["upg_t3", "upg_t4", "upg_t5", "upg_t6"]
    );

    // Multiplier presets sort by distance to stake * bps / 10000 with tie
    // lower expected value then sku.
    let preset_request = |preset, stake| UpgraderTargetRequest {
        q: Some("upg_t".to_string()),
        preset: Some(preset),
        stake_value_cents: Some(stake),
        limit: Some(50),
        ..UpgraderTargetRequest::default()
    };
    let expected_order = |stake: i64, multiplier_bps: i64| {
        let target = i128::from(stake) * i128::from(multiplier_bps) / 10_000;
        let mut values: Vec<(&str, i64)> = entries
            .iter()
            .map(|(sku, _, _, price)| (*sku, *price))
            .collect();
        values.sort_by_key(|(sku, price)| {
            ((i128::from(*price) - target).abs(), *price, sku.to_string())
        });
        values
            .into_iter()
            .map(|(sku, _)| sku)
            .collect::<Vec<&str>>()
    };
    for (preset, bps) in [
        (UpgradePreset::Multiplier1_5, 15_000_i64),
        (UpgradePreset::Multiplier2, 20_000),
        (UpgradePreset::Multiplier5, 50_000),
        (UpgradePreset::Multiplier10, 100_000),
    ] {
        let stake = 2_000;
        let page = world
            .upgrader_targets(None, &preset_request(preset, stake))
            .expect("preset page");
        let expected = expected_order(stake, bps);
        assert_eq!(
            page.items
                .iter()
                .map(|i| i.sku.as_str())
                .collect::<Vec<_>>(),
            expected,
            "preset {preset:?}"
        );
        for item in &page.items {
            let raw = i128::from(stake) * 9_500 / i128::from(item.expected_value_cents);
            let capped = raw.min(8_000);
            assert_eq!(
                item.advisory_chance_bps,
                Some(i64::try_from(capped).expect("fits"))
            );
        }
    }

    // 50/50 preset includes all usable targets (even targets that preview
    // would reject) sorted by distance of capped chance from 5000.
    let page = world
        .upgrader_targets(None, &preset_request(UpgradePreset::FiftyFifty, 5_000))
        .expect("50/50 page");
    assert_eq!(page.total, 8);
    let expected_50: Vec<&str> = {
        let mut rows: Vec<(&str, i64, i64)> = entries
            .iter()
            .map(|(sku, _, _, price)| {
                let raw = i128::from(5_000_i64) * 9_500 / i128::from(*price);
                let capped = i64::try_from(raw.min(8_000)).expect("fits");
                (*sku, capped, *price)
            })
            .collect();
        rows.sort_by_key(|(sku, chance, price)| ((chance - 5_000).abs(), *price, sku.to_string()));
        rows.into_iter().map(|(sku, _, _)| sku).collect()
    };
    assert_eq!(
        page.items
            .iter()
            .map(|i| i.sku.as_str())
            .collect::<Vec<_>>(),
        expected_50
    );
    assert_eq!(page.items.first().expect("first").sku, "upg_t5");
    let capped = page
        .items
        .iter()
        .find(|i| i.sku == "upg_t1")
        .expect("upg_t1 present");
    assert_eq!(capped.advisory_chance_bps, Some(8_000));
    let low = page
        .items
        .iter()
        .find(|i| i.sku == "upg_t8")
        .expect("upg_t8 present");
    assert_eq!(low.advisory_chance_bps, Some(4));

    // Pagination cursor/limit and bounded total.
    let first = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                limit: Some(3),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("first page");
    assert_eq!(first.total, 8);
    assert_eq!(first.items.len(), 3);
    assert_eq!(first.next_cursor.as_deref(), Some("o:3"));
    let second = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                limit: Some(3),
                cursor: Some("o:3".to_string()),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("second page");
    assert_eq!(second.total, 8);
    assert_eq!(second.items.len(), 3);
    assert_eq!(second.next_cursor.as_deref(), Some("o:6"));
    let third = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                limit: Some(3),
                cursor: Some("o:6".to_string()),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("third page");
    assert_eq!(third.items.len(), 2);
    assert_eq!(third.next_cursor, None);
    let default_limit = world
        .upgrader_targets(None, &request)
        .expect("default limit");
    assert_eq!(default_limit.items.len(), 8);

    // Favorites: profile-scoped, anonymous always false and favorites_only
    // requires a profile.
    let favored = world
        .upgrader_targets(
            Some(&profile),
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("favored page");
    assert_eq!(
        favored
            .items
            .iter()
            .filter(|item| item.favorite)
            .map(|item| item.sku.as_str())
            .collect::<Vec<_>>(),
        vec!["upg_t3"]
    );
    let favorites_only = world
        .upgrader_targets(
            Some(&profile),
            &UpgraderTargetRequest {
                q: Some("upg_t".to_string()),
                favorites_only: Some(true),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("favorites only");
    assert_eq!(favorites_only.total, 1);
    assert_eq!(favorites_only.items[0].sku, "upg_t3");
    assert!(favorites_only.items[0].favorite);
    let anonymous_favorites_only = world.upgrader_targets(
        None,
        &UpgraderTargetRequest {
            q: Some("upg_t".to_string()),
            favorites_only: Some(true),
            ..UpgraderTargetRequest::default()
        },
    );
    assert!(matches!(
        anonymous_favorites_only,
        Err(WorldError::InvalidGameRequest(_))
    ));
    let anonymous = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                q: Some("upg_t3".to_string()),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("anonymous");
    assert!(!anonymous.items[0].favorite);

    // Invalid bounds/cursor/preset/category/q.
    let invalid_requests = [
        UpgraderTargetRequest {
            limit: Some(0),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            limit: Some(51),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            cursor: Some("bad".to_string()),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            cursor: Some("o:x".to_string()),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            preset: Some(UpgradePreset::Multiplier2),
            stake_value_cents: None,
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            preset: Some(UpgradePreset::Multiplier2),
            stake_value_cents: Some(0),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            stake_value_cents: Some(-1),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            category: Some("cases_capsules".to_string()),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            category: Some("keys".to_string()),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            category: Some("not_a_category".to_string()),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            min_value_cents: Some(-1),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            min_value_cents: Some(100),
            max_value_cents: Some(99),
            ..UpgraderTargetRequest::default()
        },
        UpgraderTargetRequest {
            q: Some("x".repeat(200)),
            ..UpgraderTargetRequest::default()
        },
    ];
    for request in invalid_requests {
        let result = world.upgrader_targets(None, &request);
        assert!(
            matches!(result, Err(WorldError::InvalidGameRequest(_))),
            "expected invalid request for {request:?}, got {result:?}"
        );
    }

    // Pinned preset JSON strings and deny_unknown_fields.
    assert_eq!(
        serde_json::to_string(&UpgradePreset::Multiplier1_5).expect("json"),
        "\"x1_5\""
    );
    assert_eq!(
        serde_json::to_string(&UpgradePreset::Multiplier2).expect("json"),
        "\"x2\""
    );
    assert_eq!(
        serde_json::to_string(&UpgradePreset::Multiplier5).expect("json"),
        "\"x5\""
    );
    assert_eq!(
        serde_json::to_string(&UpgradePreset::Multiplier10).expect("json"),
        "\"x10\""
    );
    assert_eq!(
        serde_json::to_string(&UpgradePreset::FiftyFifty).expect("json"),
        "\"fifty_fifty\""
    );
    assert!(serde_json::from_str::<UpgraderTargetRequest>(r#"{"bogus":true}"#).is_err());
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before,
        "target search must not mutate"
    );
}

#[test]
fn target_search_uses_bounded_catalog_cache_and_meets_full_data_bound() {
    let (world, _profile) = full_world_at(5 * 3_600_000);
    assert_eq!(world.games_catalog.expected_premium_cache_len(), 0);
    let started = Instant::now();
    let page = world
        .upgrader_targets(None, &UpgraderTargetRequest::default())
        .expect("full target search");
    assert!(!page.items.is_empty());
    assert!(page.total > 1_000, "full target catalog loaded");
    let first_elapsed = started.elapsed();
    let computes_after_first = world.games_catalog.expected_premium_cache_computes();
    let len_after_first = world.games_catalog.expected_premium_cache_len();
    assert!(computes_after_first > 0);
    assert!(len_after_first > 0);
    assert!(len_after_first <= world.catalog.skus.len());
    assert!(computes_after_first <= len_after_first as u64);
    assert!(len_after_first <= usize::try_from(computes_after_first).unwrap_or(usize::MAX));

    // Second request with 50/50 preset and a positive advisory stake reuses
    // every cached `(sku, caps)` entry; no closed-form recomputation occurs.
    let started = Instant::now();
    let preset_page = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                preset: Some(UpgradePreset::FiftyFifty),
                stake_value_cents: Some(100_000),
                limit: Some(20),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("50/50 full target search");
    let second_elapsed = started.elapsed();
    assert_eq!(preset_page.items.len(), 20);
    assert!(
        preset_page
            .items
            .iter()
            .all(|item| item.advisory_chance_bps.is_some())
    );
    assert_eq!(
        world.games_catalog.expected_premium_cache_len(),
        len_after_first
    );
    assert_eq!(
        world.games_catalog.expected_premium_cache_computes(),
        computes_after_first
    );
    // Multiplier preset path also remains cache-only.
    let multiplier_page = world
        .upgrader_targets(
            None,
            &UpgraderTargetRequest {
                preset: Some(UpgradePreset::Multiplier2),
                stake_value_cents: Some(100_000),
                limit: Some(20),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("x2 full target search");
    assert_eq!(multiplier_page.items.len(), 20);
    assert_eq!(
        world.games_catalog.expected_premium_cache_computes(),
        computes_after_first
    );
    eprintln!(
        "full target search first={first_elapsed:?} second={second_elapsed:?} cache_len={len_after_first} computes={computes_after_first}"
    );
    assert!(
        first_elapsed < Duration::from_secs(60),
        "full target search took {first_elapsed:?}"
    );
    assert!(
        second_elapsed < Duration::from_secs(5),
        "cached target search took {second_elapsed:?}"
    );
}

#[test]
fn preview_never_mutates_or_consumes_serial_or_rng() {
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 100_000);
    let stack_id = world
        .mint_stack(&profile, STAKE_STACK, 2, 20_000, "market", None, None)
        .expect("mint stack");
    let snapshot_before = serde_json::to_vec(&world).expect("snapshot");
    let serial_before = world.games.next_serial;
    let revision_before = world.revision;

    let valid = world
        .preview_upgrade(&profile, &single_request(2, TARGET_STACK_A))
        .expect("valid preview");
    assert!(valid.valid);
    let invalid = world
        .preview_upgrade(&profile, &single_request(2, "missing_target"))
        .expect("invalid preview");
    assert!(!invalid.valid);
    let _ = world
        .upgrader_targets(
            Some(&profile),
            &UpgraderTargetRequest {
                stake_value_cents: Some(10_000),
                ..UpgraderTargetRequest::default()
            },
        )
        .expect("targets");
    let _ = world
        .upgrader_targets(None, &UpgraderTargetRequest::default())
        .expect("anonymous targets");

    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        snapshot_before
    );
    assert_eq!(world.games.next_serial, serial_before);
    assert_eq!(world.revision, revision_before);
    assert!(
        world
            .inventory
            .stacks
            .get(&stack_id)
            .is_some_and(|stack| stack.qty == 2 && stack.cost_basis_total_cents == 20_000)
    );
    assert!(world.games.profiles.is_empty());
    // Early infra errors are surfaced as errors, not business previews.
    assert_eq!(
        world
            .preview_upgrade("p_missing", &single_request(1, TARGET_STACK_A))
            .expect_err("missing profile"),
        WorldError::ProfileNotFound
    );
    world.profile_mut(&profile).expect("profile").retired = true;
    assert_eq!(
        world
            .preview_upgrade(&profile, &single_request(1, TARGET_STACK_A))
            .expect_err("retired profile"),
        WorldError::ProfileRetired
    );
    world.profile_mut(&profile).expect("profile").retired = false;
    world
        .attach_games_catalog_arc(Arc::new(engine::games::GamesCatalog::empty()))
        .expect("detach games");
    assert_eq!(
        world
            .preview_upgrade(&profile, &single_request(1, TARGET_STACK_A))
            .expect_err("games unavailable"),
        WorldError::GamesUnavailable
    );
}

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
fn ladder_all_or_nothing_rejects_partial_and_only_terminal_win_mints() {
    // Partial ladder: win step 1, lose step 2, step 3 unattempted.
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    set_price(&mut world, TARGET_STACK_B, 50_000);
    set_price(&mut world, TARGET_STACK_C, 150_000);
    let stake_stack_id = mint_stake_stack(&mut world, &profile, 1, 4_321);
    let serial = world.games.next_serial;
    let (seed, rolls) = find_seed_for_pattern(serial, &[4_750, 3_800, 3_166], &[true, false]);
    world.seed = seed;
    let stack_keys_before: std::collections::BTreeSet<String> =
        world.inventory.stacks.keys().cloned().collect();
    let instance_keys_before: std::collections::BTreeSet<String> =
        world.inventory.instances.keys().cloned().collect();
    let partial_request = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 1,
        }],
        target_sku: None,
        steps: Some(vec![
            UpgradeStepRequest {
                target_sku: TARGET_STACK_A.to_string(),
            },
            UpgradeStepRequest {
                target_sku: TARGET_STACK_B.to_string(),
            },
            UpgradeStepRequest {
                target_sku: TARGET_STACK_C.to_string(),
            },
        ]),
    };
    let partial = world
        .execute_upgrade(&profile, &partial_request, T0 + 100)
        .expect("partial ladder executes");
    assert!(!partial.won);
    assert_eq!(partial.terminal_step, None);
    assert!(partial.delivered.is_none());
    assert!(partial.delivered_expected_value_cents.is_none());
    assert!(partial.delivered_actual_intrinsic_value_cents.is_none());
    assert_eq!(partial.steps.len(), 3);
    assert_eq!(partial.steps[0].roll_bps, Some(rolls[0]));
    assert_eq!(partial.steps[0].won, Some(true));
    assert_eq!(partial.steps[1].roll_bps, Some(rolls[1]));
    assert_eq!(partial.steps[1].won, Some(false));
    assert_eq!(partial.steps[2].roll_bps, None);
    assert_eq!(partial.steps[2].won, None);
    assert_eq!(partial.steps[2].target_sku, TARGET_STACK_C);
    assert_eq!(partial.steps[2].stake_value_cents, 50_000);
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
    assert_eq!(world.games.next_serial, serial + 1);
    let games_profile = world.games.profile(&profile).expect("games profile");
    let GameRecord::Upgrade {
        won,
        terminal_step,
        delivered,
        steps,
        ..
    } = &games_profile.history[0]
    else {
        panic!("expected Upgrade record");
    };
    assert!(!*won);
    assert_eq!(*terminal_step, None);
    assert!(delivered.is_none());
    assert_eq!(steps.len(), 3);
    assert_eq!(steps[2].roll_bps, None);
    assert_eq!(steps[2].won, None);
    assert_eq!(games_profile.stats.upgrade_wins, 0);
    assert_eq!(games_profile.stats.upgrade_plan_wins, 0);
    assert_eq!(games_profile.stats.upgrade_staked_value_cents, 10_000);
    assert_eq!(games_profile.stats.upgrade_target_expected_value_cents, 0);
    assert_eq!(games_profile.stats.upgrade_delivered_value_cents, 0);

    // Five-step all-wins ladder with capped 80% chances: only final target is
    // minted with the initial consumed basis.
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 11_000);
    set_price(&mut world, TARGET_STACK_B, 12_100);
    set_price(&mut world, TARGET_STACK_C, 13_310);
    set_price(&mut world, TARGET_STACK_D, 14_641);
    set_price(&mut world, TARGET_STACK_E, 16_105);
    let stake_stack_id = mint_stake_stack(&mut world, &profile, 1, 4_321);
    let serial = world.games.next_serial;
    let (seed, rolls) =
        find_seed_for_pattern(serial, &[8_000, 8_000, 8_000, 8_000, 8_000], &[true; 5]);
    world.seed = seed;
    let stack_keys_before: std::collections::BTreeSet<String> =
        world.inventory.stacks.keys().cloned().collect();
    let instance_keys_before: std::collections::BTreeSet<String> =
        world.inventory.instances.keys().cloned().collect();
    let ladder_targets = [
        TARGET_STACK_A,
        TARGET_STACK_B,
        TARGET_STACK_C,
        TARGET_STACK_D,
        TARGET_STACK_E,
    ];
    let all_wins_request = UpgradeRequest {
        instance_ids: Vec::new(),
        stacks: vec![UpgradeStackInput {
            sku: STAKE_STACK.to_string(),
            qty: 1,
        }],
        target_sku: None,
        steps: Some(
            ladder_targets
                .iter()
                .map(|sku| UpgradeStepRequest {
                    target_sku: (*sku).to_string(),
                })
                .collect(),
        ),
    };
    let all_wins = world
        .execute_upgrade(&profile, &all_wins_request, T0 + 200)
        .expect("all-wins ladder executes");
    assert!(all_wins.won, "{all_wins:?}");
    assert_eq!(all_wins.terminal_step, Some(5));
    assert_eq!(all_wins.steps.len(), 5);
    for (index, step) in all_wins.steps.iter().enumerate() {
        assert_eq!(step.step, u8::try_from(index + 1).unwrap());
        assert_eq!(step.roll_bps, Some(rolls[index]));
        assert_eq!(step.won, Some(true));
        assert_eq!(step.chance_bps, 8_000);
    }
    assert_eq!(all_wins.consumed_basis_cents, 4_321);
    assert_eq!(all_wins.delivered_expected_value_cents, Some(16_105));
    assert_eq!(
        all_wins.delivered_actual_intrinsic_value_cents,
        Some(16_105)
    );
    let delivered = all_wins.delivered.as_ref().expect("delivered");
    assert_eq!(delivered.kind, OutcomeKind::Stack);
    assert_eq!(delivered.sku, TARGET_STACK_E);
    assert_eq!(delivered.estimated_value_cents, 16_105);
    assert_eq!(delivered.roll_bps, rolls[4]);
    assert_eq!(world.games.next_serial, serial + 1);
    assert!(!world.inventory.stacks.contains_key(&stake_stack_id));
    let new_stacks: Vec<&String> = world
        .inventory
        .stacks
        .keys()
        .filter(|id| !stack_keys_before.contains(*id))
        .collect();
    assert_eq!(new_stacks.len(), 1);
    assert_eq!(new_stacks[0], &delivered.item_id);
    assert!(
        world
            .inventory
            .instances
            .keys()
            .all(|id| instance_keys_before.contains(id))
    );
    for id in &new_stacks {
        let stack = world.inventory.stacks.get(*id).expect("new stack");
        for intermediate in &ladder_targets[..4] {
            assert_ne!(
                stack.sku, *intermediate,
                "intermediate target {intermediate} must not be minted"
            );
        }
    }
    let minted = world
        .inventory
        .stacks
        .get(&delivered.item_id)
        .expect("final stack");
    assert_eq!(minted.sku, TARGET_STACK_E);
    assert_eq!(minted.qty, 1);
    assert_eq!(minted.cost_basis_total_cents, 4_321);
    assert_eq!(minted.source, "upgrader");
    let games_profile = world.games.profile(&profile).expect("games profile");
    let GameRecord::Upgrade {
        won,
        terminal_step,
        delivered_expected_value_cents,
        delivered_actual_value_cents,
        steps,
        ..
    } = &games_profile.history[0]
    else {
        panic!("expected Upgrade record");
    };
    assert!(*won);
    assert_eq!(*terminal_step, Some(5));
    assert_eq!(*delivered_expected_value_cents, Some(16_105));
    assert_eq!(*delivered_actual_value_cents, Some(16_105));
    assert_eq!(steps.len(), 5);
    assert!(games_profile.history[0].serialized_len() <= GAME_HISTORY_RECORD_MAX_BYTES);
    assert_eq!(games_profile.stats.upgrade_attempts, 1);
    assert_eq!(games_profile.stats.upgrade_wins, 1);
    assert_eq!(games_profile.stats.upgrade_plan_wins, 1);
    assert_eq!(games_profile.stats.upgrade_staked_value_cents, 10_000);
    assert_eq!(
        games_profile.stats.upgrade_target_expected_value_cents,
        16_105
    );
    assert_eq!(games_profile.stats.upgrade_delivered_value_cents, 16_105);
    assert_eq!(games_profile.season.xp, 5);
    assert_eq!(
        games_profile.stats.best_upgrade_multiplier_bps,
        16_105_i64 * 10_000 / 10_000
    );

    // One-step plan form stops after its win with one mint and is not a plan win.
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 10_000);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    let _stake = mint_stake_stack(&mut world, &profile, 1, 100);
    let serial = world.games.next_serial;
    let (seed, rolls) = find_seed_for_pattern(serial, &[4_750], &[true]);
    world.seed = seed;
    let stack_keys_before: std::collections::BTreeSet<String> =
        world.inventory.stacks.keys().cloned().collect();
    let one_step = world
        .execute_upgrade(
            &profile,
            &UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: None,
                steps: Some(vec![UpgradeStepRequest {
                    target_sku: TARGET_STACK_A.to_string(),
                }]),
            },
            T0 + 300,
        )
        .expect("one-step plan executes");
    assert!(one_step.won);
    assert_eq!(one_step.terminal_step, Some(1));
    assert_eq!(one_step.steps[0].roll_bps, Some(rolls[0]));
    let new_stacks: Vec<&String> = world
        .inventory
        .stacks
        .keys()
        .filter(|id| !stack_keys_before.contains(*id))
        .collect();
    assert_eq!(new_stacks.len(), 1);
    assert_eq!(
        world
            .inventory
            .stacks
            .get(new_stacks[0])
            .expect("minted")
            .sku,
        TARGET_STACK_A
    );
    assert_eq!(
        world
            .games
            .profile(&profile)
            .expect("profile")
            .stats
            .upgrade_plan_wins,
        0
    );
}

#[test]
fn failed_validation_leaves_world_byte_identical_and_consumes_no_rng() {
    let (mut world, profile) = setup();
    set_price(&mut world, STAKE_STACK, 1_000);
    set_price(&mut world, TARGET_STACK_A, 50_000);
    set_price(&mut world, TARGET_STACK_B, 1_000);
    set_price(&mut world, UNIQUE_SKU, 1_000);
    set_price(&mut world, "crate-4669_stack", 50_000);
    insert_synthetic_sku(
        &mut world,
        "upg_vanilla_after_attach",
        "Vanilla",
        "knives",
        false,
        None,
        None,
    );
    set_price(&mut world, "upg_vanilla_after_attach", 50_000);
    let stack_id = mint_stake_stack(&mut world, &profile, 1, 1_000);
    let valid = single_request(1, TARGET_STACK_A);
    let base_snapshot = serde_json::to_vec(&world).expect("snapshot");
    let serial_before = world.games.next_serial;
    let revision_before = world.revision;

    let assert_unchanged = |world: &World, label: &str| {
        assert_eq!(
            serde_json::to_vec(world).expect("snapshot"),
            base_snapshot,
            "{label}: world mutated"
        );
        assert_eq!(world.games.next_serial, serial_before, "{label}");
        assert_eq!(world.revision, revision_before, "{label}");
    };

    let invalid_cases: Vec<(&str, UpgradeRequest, &str)> = vec![
        (
            "neither target nor steps",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: None,
                steps: None,
            },
            "invalid_upgrade_plan",
        ),
        (
            "both target and steps",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: Some(TARGET_STACK_A.to_string()),
                steps: Some(vec![UpgradeStepRequest {
                    target_sku: TARGET_STACK_A.to_string(),
                }]),
            },
            "invalid_upgrade_plan",
        ),
        (
            "empty steps",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: None,
                steps: Some(Vec::new()),
            },
            "invalid_upgrade_plan",
        ),
        (
            "six steps",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: None,
                steps: Some(
                    (0..6)
                        .map(|_| UpgradeStepRequest {
                            target_sku: TARGET_STACK_A.to_string(),
                        })
                        .collect(),
                ),
            },
            "invalid_upgrade_plan",
        ),
        (
            "too many units",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 21,
                }],
                target_sku: Some(TARGET_STACK_A.to_string()),
                steps: None,
            },
            "upgrade_too_many_items",
        ),
        (
            "target too cheap",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: Some(TARGET_STACK_B.to_string()),
                steps: None,
            },
            "upgrade_target_too_cheap",
        ),
        (
            "excluded category",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: Some("crate-4669_stack".to_string()),
                steps: None,
            },
            "upgrade_target_invalid",
        ),
        (
            "vanilla unique",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: Some("upg_vanilla_after_attach".to_string()),
                steps: None,
            },
            "upgrade_target_invalid",
        ),
        (
            "missing target",
            UpgradeRequest {
                instance_ids: Vec::new(),
                stacks: vec![UpgradeStackInput {
                    sku: STAKE_STACK.to_string(),
                    qty: 1,
                }],
                target_sku: Some("missing_target".to_string()),
                steps: None,
            },
            "upgrade_target_invalid",
        ),
    ];
    for (label, request, expected_code) in invalid_cases {
        let error = world
            .execute_upgrade(&profile, &request, T0 + 1)
            .expect_err(label);
        assert_eq!(error.code(), expected_code, "{label}: {error:?}");
        assert_unchanged(&world, label);
    }

    // Raw chance below 1% rejects without mutating or consuming RNG.
    set_price(&mut world, STAKE_STACK, 100);
    set_price(&mut world, TARGET_STACK_A, 20_000);
    let low_snapshot = serde_json::to_vec(&world).expect("snapshot");
    let low = world.execute_upgrade(&profile, &valid, T0 + 2);
    assert!(
        matches!(low, Err(WorldError::UpgradeChanceTooLow)),
        "{low:?}"
    );
    assert_eq!(serde_json::to_vec(&world).expect("snapshot"), low_snapshot);
    assert_eq!(world.games.next_serial, serial_before);
    assert_eq!(world.revision, revision_before);
    set_price(&mut world, STAKE_STACK, 1_000);
    set_price(&mut world, TARGET_STACK_A, 50_000);

    // Promo and locked stakes reject without mutation.
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.promo_purchase = true;
    }
    let promo_snapshot = serde_json::to_vec(&world).expect("snapshot");
    let promo = world.execute_upgrade(&profile, &valid, T0 + 3);
    assert!(matches!(promo, Err(WorldError::UpgradeItemUnavailable(_))));
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        promo_snapshot
    );
    {
        let stack = world.inventory.stacks.get_mut(&stack_id).expect("stack");
        stack.promo_purchase = false;
        stack.unlock_at_ms = Some(world.world_time_ms + 1_000);
    }
    let locked_snapshot = serde_json::to_vec(&world).expect("snapshot");
    let locked = world.execute_upgrade(&profile, &valid, T0 + 4);
    assert!(matches!(locked, Err(WorldError::UpgradeItemUnavailable(_))));
    assert_eq!(
        serde_json::to_vec(&world).expect("snapshot"),
        locked_snapshot
    );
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

#[test]
fn upgrader_opt_in_auto_sell_sells_won_target_credits_and_respects_threshold_and_default_off() {
    // Default off: won target stays in inventory and no auto_sell summary.
    {
        let (mut world, profile) = setup();
        set_price(&mut world, STAKE_STACK, 10_000);
        set_price(&mut world, TARGET_STACK_A, 20_000);
        mint_stake_stack(&mut world, &profile, 1, 1_234);
        let serial = world.games.next_serial;
        let (seed, _) = find_seed_for_pattern(serial, &[4_750], &[true]);
        world.seed = seed;
        let balance_before = world.venue_balance(&profile, domain::enums::Wallet::Vault);
        let result = world
            .execute_upgrade(&profile, &single_request(1, TARGET_STACK_A), T0 + 2001)
            .expect("default-off win executes");
        assert!(result.won);
        assert!(result.auto_sell.is_none());
        let delivered = result.delivered.as_ref().expect("delivered target");
        assert_eq!(
            world
                .inventory
                .stacks
                .get(&delivered.item_id)
                .expect("retained delivered stack")
                .owner_id,
            profile
        );
        assert_eq!(
            world.venue_balance(&profile, domain::enums::Wallet::Vault),
            balance_before
        );
    }

    // Opt-in under threshold: delivered target auto-sells through buyback and
    // credits the recipient Vault wallet immediately.
    {
        let (mut world, profile) = setup();
        set_price(&mut world, STAKE_STACK, 10_000);
        set_price(&mut world, TARGET_STACK_A, 20_000);
        prepare_buyback(&mut world, &[TARGET_STACK_A]);
        set_auto_sell_threshold(&mut world, &profile, Some(25_000));
        mint_stake_stack(&mut world, &profile, 1, 1_234);
        let serial = world.games.next_serial;
        let (seed, _) = find_seed_for_pattern(serial, &[4_750], &[true]);
        world.seed = seed;
        let balance_before = world.venue_balance(&profile, domain::enums::Wallet::Vault);
        let ledger_before = world.ledger.len();
        let result = world
            .execute_upgrade(&profile, &single_request(1, TARGET_STACK_A), T0 + 2002)
            .expect("opt-in win executes");
        assert!(result.won);
        let auto_sell = result.auto_sell.as_ref().expect("auto-sell summary");
        assert_eq!(auto_sell.threshold_cents, 25_000);
        assert_eq!(auto_sell.sold_groups.len(), 1);
        let sold = &auto_sell.sold_groups[0];
        assert_eq!(sold.sku, TARGET_STACK_A);
        assert_eq!(sold.qty, 1);
        assert!(sold.proceeds_cents > 0);
        assert!(
            sold.display_name
                .as_deref()
                .is_some_and(|name| !name.is_empty())
        );
        assert!(auto_sell.skipped_groups.is_empty());
        assert_eq!(auto_sell.total_proceeds_cents, sold.proceeds_cents);
        assert_eq!(
            auto_sell.wallet_vault_after_cents,
            balance_before + auto_sell.total_proceeds_cents
        );
        assert_eq!(
            world.venue_balance(&profile, domain::enums::Wallet::Vault),
            auto_sell.wallet_vault_after_cents,
            "auto-sell proceeds credit Vault immediately"
        );
        let delivered = result.delivered.as_ref().expect("delivered target");
        assert!(
            world
                .inventory
                .stacks
                .get(&delivered.item_id)
                .is_none_or(|stack| stack.owner_id != profile),
            "auto-sold delivered stack must leave the profile"
        );
        let buyback_total: i64 = world.ledger[ledger_before..]
            .iter()
            .filter(|entry| entry.kind == LedgerKind::VaultBuyback)
            .map(|entry| entry.amount_cents)
            .sum();
        assert_eq!(buyback_total, auto_sell.total_proceeds_cents);
        assert_eq!(
            world
                .games
                .profile(&profile)
                .expect("games profile")
                .history
                .len(),
            1,
            "auto-sell does not pollute game history"
        );
        assert_eq!(world.games.next_serial, serial + 1);
    }

    // Threshold guard: when delivered value is >= threshold, skip with reason
    // and keep the item.
    {
        let (mut world, profile) = setup();
        set_price(&mut world, STAKE_STACK, 10_000);
        set_price(&mut world, TARGET_STACK_A, 20_000);
        prepare_buyback(&mut world, &[TARGET_STACK_A]);
        set_auto_sell_threshold(&mut world, &profile, Some(10_000));
        mint_stake_stack(&mut world, &profile, 1, 1_234);
        let serial = world.games.next_serial;
        let (seed, _) = find_seed_for_pattern(serial, &[4_750], &[true]);
        world.seed = seed;
        let balance_before = world.venue_balance(&profile, domain::enums::Wallet::Vault);
        let result = world
            .execute_upgrade(&profile, &single_request(1, TARGET_STACK_A), T0 + 2003)
            .expect("threshold-skipped win executes");
        assert!(result.won);
        let auto_sell = result.auto_sell.as_ref().expect("auto-sell summary");
        assert!(auto_sell.sold_groups.is_empty());
        let skipped = auto_sell
            .skipped_groups
            .iter()
            .find(|group| group.sku == TARGET_STACK_A)
            .expect("threshold skipped group");
        assert_eq!(skipped.qty, 1);
        assert_eq!(skipped.reason, "threshold_not_met");
        assert_eq!(auto_sell.total_proceeds_cents, 0);
        assert_eq!(
            world.venue_balance(&profile, domain::enums::Wallet::Vault),
            balance_before
        );
        let delivered = result.delivered.as_ref().expect("delivered target");
        assert_eq!(
            world
                .inventory
                .stacks
                .get(&delivered.item_id)
                .expect("retained delivered stack")
                .owner_id,
            profile
        );
    }

    // Loss with opt-in preference set: no outcome delivered, no auto_sell.
    {
        let (mut world, profile) = setup();
        set_price(&mut world, STAKE_STACK, 10_000);
        set_price(&mut world, TARGET_STACK_A, 20_000);
        prepare_buyback(&mut world, &[TARGET_STACK_A]);
        set_auto_sell_threshold(&mut world, &profile, Some(25_000));
        mint_stake_stack(&mut world, &profile, 1, 1_234);
        let serial = world.games.next_serial;
        let (seed, _) = find_seed_for_pattern(serial, &[4_750], &[false]);
        world.seed = seed;
        let balance_before = world.venue_balance(&profile, domain::enums::Wallet::Vault);
        let ledger_before = world.ledger.len();
        let result = world
            .execute_upgrade(&profile, &single_request(1, TARGET_STACK_A), T0 + 2004)
            .expect("loss executes");
        assert!(!result.won);
        assert!(result.delivered.is_none());
        assert!(
            result.auto_sell.is_none(),
            "loss has no delivered outcome and no auto_sell summary"
        );
        assert_eq!(
            world.venue_balance(&profile, domain::enums::Wallet::Vault),
            balance_before
        );
        assert!(
            !world.ledger[ledger_before..]
                .iter()
                .any(|entry| entry.kind == LedgerKind::VaultBuyback)
        );
    }
}
