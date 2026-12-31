//! Shared fixtures and helpers for engine upgrader integration tests.

use std::sync::{Arc, OnceLock};

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::Difficulty;
use domain::games::{GamesArtifact, parse_games_artifact};
use domain::pricebook::{PriceBook, parse_pricebook};
use domain::rng::StreamRng;
use engine::catalog_index::{BaseMeta, SkuMeta};
use engine::games::{GamePreferencesPatch, UpgradeRequest, UpgradeStackInput};
use engine::vault::IntakeState;
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const STAKE_STACK: &str = "sticker-34_stack";
pub(super) const TARGET_STACK_A: &str = "keychain-5_stack";
pub(super) const TARGET_STACK_B: &str = "agent-4619_stack";
pub(super) const TARGET_STACK_C: &str = "music_kit-29_stack";
pub(super) const TARGET_STACK_D: &str = "sticker-103_stack";
pub(super) const TARGET_STACK_E: &str = "patch-4562_stack";
pub(super) const UNIQUE_SKU: &str = "skin-24736fc09703_fn_normal";

pub(super) type FullData = (Catalog, ContentBundle, PriceBook, GamesArtifact);

pub(super) fn full_data() -> &'static FullData {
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

pub(super) fn full_world_at(now_ms: i64) -> (World, String) {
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

pub(super) fn raw_world() -> World {
    let (world, _) = common::market_world(T0);
    world
}

pub(super) fn attach_and_profile(world: &mut World) -> String {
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

pub(super) fn setup() -> (World, String) {
    let mut world = raw_world();
    let profile = attach_and_profile(&mut world);
    (world, profile)
}

pub(super) fn set_price(world: &mut World, sku: &str, cents: i64) {
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), cents);
}

pub(super) fn prepare_buyback(world: &mut World, skus: &[&str]) {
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

pub(super) fn set_auto_sell_threshold(world: &mut World, profile: &str, threshold: Option<i64>) {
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
pub(super) fn insert_synthetic_sku(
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

pub(super) fn mint_unique(
    world: &mut World,
    profile: &str,
    sku: &str,
    float: i64,
    basis: i64,
) -> String {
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

pub(super) fn mint_stake_stack(world: &mut World, profile: &str, qty: u64, basis: i64) -> String {
    world
        .mint_stack(profile, STAKE_STACK, qty, basis, "market", None, None)
        .expect("mint stake stack")
}

pub(super) fn single_request(stake_qty: u32, target_sku: &str) -> UpgradeRequest {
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

pub(super) fn error_codes(result: &engine::games::UpgradePreviewResult) -> Vec<&str> {
    result
        .errors
        .iter()
        .map(|issue| issue.code.as_str())
        .collect()
}

pub(super) fn find_seed_for_pattern(
    serial: u64,
    chances: &[i64],
    wins: &[bool],
) -> (u64, Vec<i64>) {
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
