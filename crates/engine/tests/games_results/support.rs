//! Shared fixtures and helpers for game-result sell integration tests.

use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::{Difficulty, LockKind};
use domain::games::{GamesArtifact, parse_games_artifact};
use domain::pricebook::{PriceBook, parse_pricebook};
use engine::WorldError;
use engine::games::{
    GameResultItemKind, GameResultItemRef, GameResultSellLine, GameResultSellRequest,
};
use engine::vault::{BuybackLineRequest, IntakeState};
use engine::world::World;

use crate::common;

pub(super) const T0: i64 = 1_700_006_400_000;
pub(super) const STICKER: &str = "sticker-34_stack";
pub(super) const CRATE: &str = "crate-4669_stack";
pub(super) const KEY: &str = "key-1385_stack";
pub(super) const STICKER_HIGH: &str = "sticker-103_stack";
pub(super) const KNIFE: &str = "skin-d4d2d91dc87b_fn_normal";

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
        .create_profile("Results Tester", Difficulty::Standard, None, now_ms)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
}

pub(super) fn setup() -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    world
        .attach_games_catalog(common::games_artifact::valid_artifact())
        .expect("games artifact attaches");
    let profile = world
        .create_profile("Result Tester", Difficulty::Standard, None, T0)
        .expect("profile creates")
        .id;
    world
        .profile_mut(&profile)
        .expect("profile exists")
        .balances
        .vault_cents = 100_000_000;
    (world, profile)
}

pub(super) fn set_reference(world: &mut World, sku: &str, cents: i64) {
    world
        .market
        .pricebook_references
        .insert(sku.to_string(), cents);
    if let Some(seed) = world.market.seeds.get_mut(sku) {
        seed.seed_price_cents = cents;
    }
    if let Some(state) = world.market.skus.get_mut(sku) {
        state.seed_price_cents = cents;
        state.reference_price_cents = cents;
        state.reference_anchor_cents = cents;
        state.fvm_cents = cents;
        state.fvm_tick_start_cents = cents;
    }
}

pub(super) fn reset_buyback(world: &mut World, skus: &[&str]) {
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
    world.vault.house.treasury.reserve_cents = world.vault.house.treasury.target_cents.max(1);
}

pub(super) fn mint_game_stack(
    world: &mut World,
    profile: &str,
    sku: &str,
    qty: u64,
    basis: i64,
    unlock_at_ms: Option<i64>,
) -> String {
    world
        .mint_stack_with_origin(
            profile,
            sku,
            qty,
            basis,
            "game_case",
            "game_case",
            unlock_at_ms,
            unlock_at_ms.map(|_| LockKind::Reward),
        )
        .expect("game stack mints")
}

pub(super) fn mint_game_instance(
    world: &mut World,
    profile: &str,
    sku: &str,
    float_micro: i64,
    basis: i64,
    unlock_at_ms: Option<i64>,
) -> String {
    let meta = world.catalog.sku(sku).expect("meta").clone();
    world
        .mint_instance(
            profile,
            sku,
            float_micro,
            meta.wear.clone(),
            meta.edition.clone(),
            basis,
            "game_case",
            unlock_at_ms,
            unlock_at_ms.map(|_| LockKind::Reward),
        )
        .expect("game instance mints")
}

pub(super) fn stack_ref(item_id: &str) -> GameResultItemRef {
    GameResultItemRef {
        kind: GameResultItemKind::Stack,
        item_id: item_id.to_string(),
        qty: None,
    }
}

pub(super) fn instance_ref(item_id: &str) -> GameResultItemRef {
    GameResultItemRef {
        kind: GameResultItemKind::Instance,
        item_id: item_id.to_string(),
        qty: None,
    }
}

pub(super) fn sell_request(
    items: Vec<GameResultItemRef>,
    threshold_cents: Option<i64>,
) -> GameResultSellRequest {
    GameResultSellRequest {
        items,
        threshold_cents,
    }
}

pub(super) fn buyback_stack_line(
    sku: &str,
    qty: u64,
    stack_id: Option<&str>,
) -> BuybackLineRequest {
    BuybackLineRequest {
        instance_id: None,
        sku: Some(sku.to_string()),
        qty: Some(qty),
        stack_id: stack_id.map(str::to_string),
    }
}

pub(super) fn buyback_instance_line(instance_id: &str) -> BuybackLineRequest {
    BuybackLineRequest {
        instance_id: Some(instance_id.to_string()),
        sku: None,
        qty: Some(1),
        stack_id: None,
    }
}

pub(super) fn line_for<'a>(
    lines: &'a [GameResultSellLine],
    item_id: &str,
) -> &'a GameResultSellLine {
    lines
        .iter()
        .find(|line| line.item_id == item_id)
        .unwrap_or_else(|| panic!("line for {item_id}"))
}

pub(super) fn assert_batch_failure(
    world: &mut World,
    profile: &str,
    request: &GameResultSellRequest,
    expected_item: &str,
    expected_code: &str,
) {
    let snapshot = serde_json::to_value(&*world).expect("snapshot");
    let preview = world
        .sell_game_results_preview(profile, request)
        .expect("preview returns per-line errors");
    assert!(!preview.can_execute);
    let line = line_for(&preview.lines, expected_item);
    let error = line.error.as_ref().expect("line has error");
    assert_eq!(error.item_id, expected_item);
    assert_eq!(error.code, expected_code);
    assert_eq!(
        serde_json::to_value(&*world).expect("snapshot after preview"),
        snapshot,
        "preview must not mutate"
    );
    let err = world
        .sell_game_results_to_vault(profile, request, T0 + 500)
        .expect_err("execute fails atomically");
    match err {
        WorldError::GameResultActionFailed {
            item_id,
            code,
            message,
        } => {
            assert_eq!(item_id, expected_item);
            assert_eq!(code, expected_code);
            assert!(!message.is_empty());
        }
        other => panic!("unexpected execute error: {other:?}"),
    }
    assert_eq!(
        serde_json::to_value(&*world).expect("snapshot after failed execute"),
        snapshot,
        "failed batch must leave world byte-identical"
    );
}
