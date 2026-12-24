//! Engine Upgrader validation, stake planning, preview, target search/presets
//! and exploit resistance tests.
#![allow(clippy::too_many_lines)]

mod common;

use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use domain::games::{ELIGIBLE_GAME_CATEGORIES, GamesArtifact, parse_games_artifact};
use domain::pricebook::{PriceBook, parse_pricebook};
use engine::WorldError;
use engine::catalog_index::{BaseMeta, SkuMeta};
use engine::games::{
    UpgradePreset, UpgradeRequest, UpgradeStackInput, UpgradeStepRequest, UpgraderTargetRequest,
    expected_intrinsic_sku_value_cents, world_intrinsic_instance_value_cents,
};
use engine::inventory::AppliedSticker;
use engine::items::provenance::{Certificate, CertificateTier, InstanceProvenance};
use engine::vault::pricing::instance_value_cents;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STAKE_STACK: &str = "sticker-34_stack";
const TARGET_STACK_A: &str = "keychain-5_stack";
const TARGET_STACK_B: &str = "agent-4619_stack";
const TARGET_STACK_C: &str = "music_kit-29_stack";
const TARGET_STACK_D: &str = "collectible-6130_stack";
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
    let (mut world, _) = engine::world::initialize_new_world_with_pricebook(
        catalog,
        content,
        &content.config,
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
        instance_ids: vec![instance_id],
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

    let lot_a = world
        .mint_stack(&profile, STAKE_STACK, 3, 1_000, "market", None, None)
        .expect("lot a");
    let lot_b = world
        .mint_stack(&profile, STAKE_STACK, 5, 9_999, "promo", None, None)
        .expect("lot b");
    let lot_c = world
        .mint_stack(&profile, STAKE_STACK, 5, 9_999, "market", None, None)
        .expect("lot c");
    let lot_d = world
        .mint_stack(&profile, STAKE_STACK, 5, 9_999, "market", None, None)
        .expect("lot d");
    let lot_e = world
        .mint_stack(&profile, STAKE_STACK, 3, 1_000, "market", None, None)
        .expect("lot e");
    let lot_f = world
        .mint_stack(&profile, STAKE_STACK, 2, 500, "market", None, None)
        .expect("lot f");
    let other_lot = world
        .mint_stack(&other_profile, STAKE_STACK, 9, 9_000, "market", None, None)
        .expect("other lot");
    {
        let stack = world.inventory.stacks.get_mut(&lot_a).expect("a");
        stack.acquired_at_ms = 100;
    }
    {
        let stack = world.inventory.stacks.get_mut(&lot_b).expect("b");
        stack.acquired_at_ms = 50;
        stack.promo_purchase = true;
    }
    {
        let stack = world.inventory.stacks.get_mut(&lot_c).expect("c");
        stack.acquired_at_ms = 60;
        stack.unlock_at_ms = Some(world.world_time_ms + 5_000);
    }
    {
        let stack = world.inventory.stacks.get_mut(&lot_d).expect("d");
        stack.acquired_at_ms = 70;
        stack.collateral_id = Some("credit_1".to_string());
    }
    {
        let stack = world.inventory.stacks.get_mut(&lot_e).expect("e");
        stack.acquired_at_ms = 200;
    }
    {
        let stack = world.inventory.stacks.get_mut(&lot_f).expect("f");
        stack.acquired_at_ms = 200;
    }
    {
        let stack = world.inventory.stacks.get_mut(&other_lot).expect("o");
        stack.acquired_at_ms = 10;
    }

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
        assert!(preview.valid, "category {category}: {:?}", preview.errors);
        assert_eq!(
            preview.preview.expect("data").steps[0].target_category,
            category
        );
    }

    // Excluded categories, vanilla, missing price, unknown SKU.
    for sku in [
        "crate-4669_stack",
        "key-1385_stack",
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
    assert!(len_after_first <= computes_after_first as usize);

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
