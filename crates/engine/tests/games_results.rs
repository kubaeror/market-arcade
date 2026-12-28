//! Engine atomic batch Sell-below-to-Vault result actions and exact stack-lot
//! buyback delegation.
#![allow(clippy::too_many_lines)]

mod common;

use std::sync::OnceLock;

use domain::catalog::{Catalog, parse_catalog};
use domain::content::ContentBundle;
use domain::enums::{Difficulty, LockKind, Wallet};
use domain::games::{GamesArtifact, parse_games_artifact};
use domain::pricebook::{MAX_PRICE_CENTS, PriceBook, parse_pricebook};
use engine::WorldError;
use engine::games::{
    GameOutcomeWire, GamePreferencesPatch, GameResultItemKind, GameResultItemRef,
    GameResultSellLine, GameResultSellRequest, OpenGameCasesRequest, OutcomeKind,
    world_intrinsic_instance_value_cents,
};
use engine::ledger::LedgerKind;
use engine::progression::time::DAY_MS;
use engine::vault::{BuybackLineRequest, BuybackRequest, IntakeState};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STICKER: &str = "sticker-34_stack";
const CRATE: &str = "crate-4669_stack";
const KEY: &str = "key-1385_stack";
const STICKER_HIGH: &str = "sticker-103_stack";
const KNIFE: &str = "skin-d4d2d91dc87b_fn_normal";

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

fn setup() -> (World, String) {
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

fn set_reference(world: &mut World, sku: &str, cents: i64) {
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

fn reset_buyback(world: &mut World, skus: &[&str]) {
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

fn mint_game_stack(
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

fn mint_game_instance(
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

fn stack_ref(item_id: &str) -> GameResultItemRef {
    GameResultItemRef {
        kind: GameResultItemKind::Stack,
        item_id: item_id.to_string(),
        qty: None,
    }
}

fn instance_ref(item_id: &str) -> GameResultItemRef {
    GameResultItemRef {
        kind: GameResultItemKind::Instance,
        item_id: item_id.to_string(),
        qty: None,
    }
}

fn sell_request(
    items: Vec<GameResultItemRef>,
    threshold_cents: Option<i64>,
) -> GameResultSellRequest {
    GameResultSellRequest {
        items,
        threshold_cents,
    }
}

fn buyback_stack_line(sku: &str, qty: u64, stack_id: Option<&str>) -> BuybackLineRequest {
    BuybackLineRequest {
        instance_id: None,
        sku: Some(sku.to_string()),
        qty: Some(qty),
        stack_id: stack_id.map(str::to_string),
    }
}

fn buyback_instance_line(instance_id: &str) -> BuybackLineRequest {
    BuybackLineRequest {
        instance_id: Some(instance_id.to_string()),
        sku: None,
        qty: Some(1),
        stack_id: None,
    }
}

fn line_for<'a>(lines: &'a [GameResultSellLine], item_id: &str) -> &'a GameResultSellLine {
    lines
        .iter()
        .find(|line| line.item_id == item_id)
        .unwrap_or_else(|| panic!("line for {item_id}"))
}

fn assert_batch_failure(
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

#[test]
fn batch_sell_below_uses_strict_intrinsic_comparator_and_delegates_buyback() {
    let (mut world, profile) = setup();
    set_reference(&mut world, STICKER, 100);
    set_reference(&mut world, CRATE, 200);
    set_reference(&mut world, STICKER_HIGH, 300);
    reset_buyback(&mut world, &[STICKER, CRATE, STICKER_HIGH]);
    let id100 = mint_game_stack(&mut world, &profile, STICKER, 1, 100, None);
    let id200 = mint_game_stack(&mut world, &profile, CRATE, 1, 200, None);
    let id300 = mint_game_stack(&mut world, &profile, STICKER_HIGH, 1, 300, None);
    let items = vec![stack_ref(&id100), stack_ref(&id200), stack_ref(&id300)];
    let balance_before = world.venue_balance(&profile, Wallet::Vault);
    let serial_before = world.games.next_serial;
    let ledger_before = world.ledger.len();
    let before_previews = serde_json::to_value(&world).expect("snapshot before previews");

    let preview_201 = world
        .sell_game_results_preview(&profile, &sell_request(items.clone(), Some(201)))
        .expect("preview 201");
    assert_eq!(preview_201.lines.len(), 3);
    assert_eq!(preview_201.selected_count, 2);
    assert!(preview_201.can_execute);
    assert_eq!(preview_201.wallet_vault_cents, balance_before);
    for (item_id, expected_value, selected) in [
        (&id100, 100, true),
        (&id200, 200, true),
        (&id300, 300, false),
    ] {
        let line = line_for(&preview_201.lines, item_id);
        assert_eq!(line.qty, 1);
        assert_eq!(line.current_intrinsic_value_cents, Some(expected_value));
        assert_eq!(line.selected, selected);
        assert_eq!(line.error, None);
        if selected {
            assert!(line.buyback_unit_cents.unwrap_or(0) > 0);
            assert_eq!(line.buyback_unit_cents, line.buyback_total_cents);
            assert_eq!(line.skip_reason, None);
        } else {
            assert_eq!(line.skip_reason.as_deref(), Some("threshold_not_met"));
            assert_eq!(line.buyback_unit_cents, None);
            assert_eq!(line.buyback_total_cents, None);
        }
    }
    let expected_201_total: i64 = preview_201
        .lines
        .iter()
        .filter(|line| line.selected)
        .map(|line| line.buyback_total_cents.unwrap_or(0))
        .sum();
    assert_eq!(preview_201.total_proceeds_cents, expected_201_total);

    // Strict comparator: intrinsic value equal to threshold is skipped.
    let preview_200 = world
        .sell_game_results_preview(&profile, &sell_request(items.clone(), Some(200)))
        .expect("preview 200");
    assert_eq!(preview_200.selected_count, 1);
    assert!(line_for(&preview_200.lines, &id100).selected);
    let equal = line_for(&preview_200.lines, &id200);
    assert!(!equal.selected);
    assert_eq!(equal.skip_reason.as_deref(), Some("threshold_not_met"));
    assert!(!line_for(&preview_200.lines, &id300).selected);

    let preview_100 = world
        .sell_game_results_preview(&profile, &sell_request(items.clone(), Some(100)))
        .expect("preview 100");
    assert_eq!(preview_100.selected_count, 0);
    assert_eq!(preview_100.total_proceeds_cents, 0);
    assert!(!preview_100.can_execute);
    assert!(preview_100.lines.iter().all(|line| !line.selected));
    assert_eq!(
        line_for(&preview_100.lines, &id100).skip_reason.as_deref(),
        Some("threshold_not_met")
    );

    let preview_all = world
        .sell_game_results_preview(&profile, &sell_request(items.clone(), None))
        .expect("preview no threshold");
    assert_eq!(preview_all.selected_count, 3);
    assert!(preview_all.can_execute);

    assert_eq!(
        serde_json::to_value(&world).expect("snapshot after previews"),
        before_previews,
        "previews never mutate"
    );
    let result = world
        .sell_game_results_to_vault(&profile, &sell_request(items.clone(), Some(201)), T0 + 900)
        .expect("execute selected results");
    assert_eq!(result.sold.len(), 2);
    assert_eq!(result.skipped.len(), 1);
    assert_eq!(result.skipped[0].item_id, id300);
    assert_eq!(
        result.skipped[0].skip_reason.as_deref(),
        Some("threshold_not_met")
    );
    assert_eq!(
        result.total_proceeds_cents,
        preview_201.total_proceeds_cents
    );
    assert_eq!(
        result.wallet_vault_after_cents,
        balance_before + result.total_proceeds_cents
    );
    assert_eq!(
        world.venue_balance(&profile, Wallet::Vault),
        balance_before + result.total_proceeds_cents
    );
    for sold in &result.sold {
        let preview_line = line_for(&preview_201.lines, &sold.item_id);
        assert_eq!(sold.kind, GameResultItemKind::Stack);
        assert_eq!(sold.qty, 1);
        assert_eq!(sold.sku, preview_line.sku);
        assert_eq!(
            sold.current_intrinsic_value_cents,
            preview_line.current_intrinsic_value_cents.unwrap_or(0)
        );
        assert_eq!(
            sold.proceeds_cents,
            preview_line.buyback_total_cents.unwrap_or(0)
        );
        assert!(sold.ledger_entry_id.is_some());
    }
    assert!(!world.inventory.stacks.contains_key(&id100));
    assert!(!world.inventory.stacks.contains_key(&id200));
    assert_eq!(
        world
            .inventory
            .stacks
            .get(&id300)
            .expect("skipped stack")
            .owner_id,
        profile
    );
    let house_sticker_qty: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == engine::vault::HOUSE_RETAIL_ACTOR && stack.sku == STICKER)
        .map(|stack| stack.qty)
        .sum();
    let house_crate_qty: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == engine::vault::HOUSE_RETAIL_ACTOR && stack.sku == CRATE)
        .map(|stack| stack.qty)
        .sum();
    assert!(house_sticker_qty >= 1);
    assert!(house_crate_qty >= 1);
    let new_ledger = &world.ledger[ledger_before..];
    assert_eq!(new_ledger.len(), 2);
    assert!(new_ledger.iter().all(|entry| {
        entry.profile_id == profile
            && entry.kind == LedgerKind::VaultBuyback
            && entry.amount_cents > 0
    }));
    assert_eq!(
        new_ledger
            .iter()
            .map(|entry| entry.amount_cents)
            .sum::<i64>(),
        result.total_proceeds_cents
    );
    assert_eq!(world.games.next_serial, serial_before);
    assert!(
        world
            .games
            .profile(&profile)
            .is_none_or(|state| state.history.is_empty())
    );

    // Selecting zero items rejects without mutation.
    let remaining_request = sell_request(vec![stack_ref(&id300)], Some(100));
    let before_no_selected = serde_json::to_value(&world).expect("snapshot");
    let err = world
        .sell_game_results_to_vault(&profile, &remaining_request, T0 + 901)
        .expect_err("no selected items");
    assert!(matches!(err, WorldError::InvalidGameRequest(_)));
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot after rejected"),
        before_no_selected
    );
}

#[test]
fn batch_sell_exact_stack_lot_identity_with_preexisting_same_sku_and_multiple_outcomes() {
    let (mut world, profile) = setup();
    set_reference(&mut world, STICKER, 300);
    reset_buyback(&mut world, &[STICKER]);
    let older = world
        .mint_stack_with_origin(
            &profile,
            STICKER,
            3,
            900,
            "vault_purchase",
            "vault_purchase",
            None,
            None,
        )
        .expect("older non-game stack");
    let game1 = mint_game_stack(&mut world, &profile, STICKER, 1, 300, None);
    let game2 = mint_game_stack(&mut world, &profile, STICKER, 1, 300, Some(T0 - 1));
    let older_before = world.inventory.stacks.get(&older).expect("older").clone();

    // Public JSON deserialization cannot populate the internal stack_id field;
    // existing buyback JSON shape remains accepted and exact-lot selection
    // stays engine-internal only.
    let parsed_line: BuybackLineRequest = serde_json::from_value(serde_json::json!({
        "instance_id": null,
        "sku": STICKER,
        "qty": 1,
        "stack_id": game1,
    }))
    .expect("existing public buyback line JSON shape remains accepted");
    assert_eq!(parsed_line.stack_id, None);

    // Internal buyback extension: exact stack ids dedupe by stack_id, allowing
    // multiple lines of the same SKU and consuming only those exact lots.
    let exact_batch = BuybackRequest {
        items: vec![
            buyback_stack_line(STICKER, 1, Some(&game1)),
            buyback_stack_line(STICKER, 1, Some(&game2)),
        ],
    };
    let exact_preview = world
        .preview_buyback(&profile, &exact_batch)
        .expect("multiple exact same-SKU stack lines plan");
    assert_eq!(exact_preview.lines.len(), 2);
    assert_eq!(exact_preview.item_count, 2);
    let mut clone_world = world.clone();
    let exact_result = clone_world
        .execute_buyback(&profile, &exact_batch, T0 + 100)
        .expect("exact stack batch executes");
    assert_eq!(exact_result.total_cents, exact_preview.total_cents);
    assert!(!clone_world.inventory.stacks.contains_key(&game1));
    assert!(!clone_world.inventory.stacks.contains_key(&game2));
    let older_after_clone = clone_world
        .inventory
        .stacks
        .get(&older)
        .expect("older remains");
    assert_eq!(older_after_clone.qty, older_before.qty);
    assert_eq!(
        older_after_clone.cost_basis_total_cents,
        older_before.cost_basis_total_cents
    );
    assert!(!clone_world.inventory.stacks.contains_key(&game1));

    // Duplicate stack_id, duplicate SKU lines without stack_id, wrong owner,
    // mismatched SKU, unknown stack and locked/collateral guards.
    let dup_stack = BuybackRequest {
        items: vec![
            buyback_stack_line(STICKER, 1, Some(&game1)),
            buyback_stack_line(STICKER, 1, Some(&game1)),
        ],
    };
    assert!(matches!(
        world.preview_buyback(&profile, &dup_stack),
        Err(WorldError::InvalidQty(_))
    ));
    let dup_sku = BuybackRequest {
        items: vec![
            buyback_stack_line(STICKER, 1, None),
            buyback_stack_line(STICKER, 1, None),
        ],
    };
    assert!(matches!(
        world.preview_buyback(&profile, &dup_sku),
        Err(WorldError::InvalidQty(_))
    ));
    let mismatched_sku = BuybackRequest {
        items: vec![buyback_stack_line(CRATE, 1, Some(&game1))],
    };
    assert!(world.preview_buyback(&profile, &mismatched_sku).is_err());
    let unknown_stack = BuybackRequest {
        items: vec![buyback_stack_line(STICKER, 1, Some("stk_missing"))],
    };
    assert!(world.preview_buyback(&profile, &unknown_stack).is_err());
    let other_profile = world
        .create_profile("Other Owner", Difficulty::Standard, None, T0)
        .expect("other profile")
        .id;
    let other_stack = mint_game_stack(&mut world, &other_profile, STICKER, 1, 300, None);
    let wrong_owner = BuybackRequest {
        items: vec![buyback_stack_line(STICKER, 1, Some(&other_stack))],
    };
    assert!(world.preview_buyback(&profile, &wrong_owner).is_err());
    let locked_stack = mint_game_stack(&mut world, &profile, STICKER, 1, 300, Some(T0 + 50_000));
    let locked_line = BuybackRequest {
        items: vec![buyback_stack_line(STICKER, 1, Some(&locked_stack))],
    };
    let err = world
        .preview_buyback(&profile, &locked_line)
        .expect_err("locked");
    assert_eq!(err.code(), "item_locked");
    let collateral_stack = mint_game_stack(&mut world, &profile, STICKER, 1, 300, None);
    world
        .inventory
        .stacks
        .get_mut(&collateral_stack)
        .expect("stack")
        .collateral_id = Some("col_1".to_string());
    let collateral_line = BuybackRequest {
        items: vec![buyback_stack_line(STICKER, 1, Some(&collateral_stack))],
    };
    let err = world
        .preview_buyback(&profile, &collateral_line)
        .expect_err("collateral");
    assert_eq!(err.code(), "collateral_locked");
    let instance_and_stack = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some("inst_x".to_string()),
            sku: Some(STICKER.to_string()),
            qty: Some(1),
            stack_id: Some(game1.clone()),
        }],
    };
    assert!(
        world
            .preview_buyback(&profile, &instance_and_stack)
            .is_err()
    );

    // Exact half-up basis split on a partial lot take preserves the remainder.
    let partial_stack = mint_game_stack(&mut world, &profile, STICKER, 3, 1_000, None);
    let partial_request = BuybackRequest {
        items: vec![buyback_stack_line(STICKER, 2, Some(&partial_stack))],
    };
    let partial_preview = world
        .preview_buyback(&profile, &partial_request)
        .expect("partial exact take plans");
    assert_eq!(partial_preview.lines[0].qty, 2);
    let partial_result = world
        .execute_buyback(&profile, &partial_request, T0 + 101)
        .expect("partial exact take executes");
    assert_eq!(partial_result.total_cents, partial_preview.total_cents);
    let remainder = world
        .inventory
        .stacks
        .get(&partial_stack)
        .expect("partial stack remains");
    assert_eq!(remainder.qty, 1);
    assert_eq!(remainder.cost_basis_total_cents, 333);

    // Reset the profile state after the direct guard checks for game-result
    // exact-lot identity assertions.
    let (mut world, profile2) = setup();
    set_reference(&mut world, STICKER, 300);
    reset_buyback(&mut world, &[STICKER]);
    let older = world
        .mint_stack_with_origin(
            &profile2,
            STICKER,
            3,
            900,
            "vault_purchase",
            "vault_purchase",
            None,
            None,
        )
        .expect("older non-game stack");
    let game1 = mint_game_stack(&mut world, &profile2, STICKER, 1, 300, None);
    let game2 = mint_game_stack(&mut world, &profile2, STICKER, 1, 300, Some(T0 - 1));
    let older_before = world.inventory.stacks.get(&older).expect("older").clone();

    // Single exact outcome sale leaves older same-SKU stack and the other game
    // outcome untouched.
    let single_request = sell_request(vec![stack_ref(&game1)], None);
    let single_preview = world
        .sell_game_results_preview(&profile2, &single_request)
        .expect("single preview");
    assert_eq!(single_preview.selected_count, 1);
    assert!(single_preview.can_execute);
    let single_result = world
        .sell_game_results_to_vault(&profile2, &single_request, T0 + 200)
        .expect("single exact sale");
    assert_eq!(single_result.sold.len(), 1);
    assert_eq!(
        single_result.sold[0].proceeds_cents,
        single_preview.total_proceeds_cents
    );
    assert!(!world.inventory.stacks.contains_key(&game1));
    assert_eq!(
        world
            .inventory
            .stacks
            .get(&game2)
            .expect("game2 remains")
            .qty,
        1
    );
    let older_after = world.inventory.stacks.get(&older).expect("older remains");
    assert_eq!(older_after.qty, older_before.qty);
    assert_eq!(
        older_after.cost_basis_total_cents,
        older_before.cost_basis_total_cents
    );

    // Batch with two same-SKU game outcomes consumes both exact lots and
    // leaves the pre-existing older lot untouched; per-line quotes match.
    let batch_request = sell_request(vec![stack_ref(&game2), stack_ref(&game1)], None);
    let batch_preview = world
        .sell_game_results_preview(&profile2, &batch_request)
        .expect("batch preview");
    assert_eq!(batch_preview.lines.len(), 2);
    // game1 was already sold in the first step; line error for unavailable
    // second exact lot must fail closed without touching game2.
    assert!(!batch_preview.can_execute);
    assert!(line_for(&batch_preview.lines, &game1).error.is_some());
    let snapshot = serde_json::to_value(&world).expect("snapshot");
    let err = world
        .sell_game_results_to_vault(&profile2, &batch_request, T0 + 201)
        .expect_err("sold exact lot fails closed");
    assert!(matches!(err, WorldError::GameResultActionFailed { .. }));
    assert_eq!(serde_json::to_value(&world).expect("snapshot"), snapshot);

    // Fresh world: batch both game outcomes sells both exact lots and leaves
    // the older stack.
    let (mut world, profile3) = setup();
    set_reference(&mut world, STICKER, 300);
    reset_buyback(&mut world, &[STICKER]);
    let older = world
        .mint_stack_with_origin(
            &profile3,
            STICKER,
            3,
            900,
            "vault_purchase",
            "vault_purchase",
            None,
            None,
        )
        .expect("older non-game stack");
    let game1 = mint_game_stack(&mut world, &profile3, STICKER, 1, 300, None);
    let game2 = mint_game_stack(&mut world, &profile3, STICKER, 1, 300, Some(T0 - 1));
    let older_before = world.inventory.stacks.get(&older).expect("older").clone();
    let batch_request = sell_request(vec![stack_ref(&game1), stack_ref(&game2)], None);
    let batch_preview = world
        .sell_game_results_preview(&profile3, &batch_request)
        .expect("batch preview");
    assert_eq!(batch_preview.selected_count, 2);
    assert!(batch_preview.can_execute);
    let batch_result = world
        .sell_game_results_to_vault(&profile3, &batch_request, T0 + 202)
        .expect("batch exact sale");
    assert_eq!(batch_result.sold.len(), 2);
    for sold in &batch_result.sold {
        assert_eq!(
            sold.proceeds_cents,
            line_for(&batch_preview.lines, &sold.item_id)
                .buyback_total_cents
                .unwrap_or(0)
        );
    }
    assert_eq!(
        batch_result.total_proceeds_cents,
        batch_preview.total_proceeds_cents
    );
    assert!(!world.inventory.stacks.contains_key(&game1));
    assert!(!world.inventory.stacks.contains_key(&game2));
    let older_after = world.inventory.stacks.get(&older).expect("older remains");
    assert_eq!(older_after.qty, older_before.qty);
    assert_eq!(
        older_after.cost_basis_total_cents,
        older_before.cost_basis_total_cents
    );

    // Mis-referenced non-game and locked lots are rejected.
    let non_game_request = sell_request(vec![stack_ref(&older)], None);
    let snapshot = serde_json::to_value(&world).expect("snapshot");
    let preview = world
        .sell_game_results_preview(&profile3, &non_game_request)
        .expect("non game preview");
    let line = line_for(&preview.lines, &older);
    assert!(!line.selected);
    assert_eq!(
        line.error.as_ref().map(|error| error.code.as_str()),
        Some("invalid_game_request")
    );
    assert!(!preview.can_execute);
    let err = world
        .sell_game_results_to_vault(&profile3, &non_game_request, T0 + 203)
        .expect_err("non game lot rejected");
    assert!(matches!(
        err,
        WorldError::GameResultActionFailed { ref item_id, ref code, .. }
            if item_id == &older && code == "invalid_game_request"
    ));
    assert_eq!(serde_json::to_value(&world).expect("snapshot"), snapshot);

    let locked_stack = mint_game_stack(&mut world, &profile3, STICKER, 1, 300, Some(T0 + 50_000));
    let locked_request = sell_request(vec![stack_ref(&locked_stack)], None);
    let snapshot = serde_json::to_value(&world).expect("snapshot");
    let preview = world
        .sell_game_results_preview(&profile3, &locked_request)
        .expect("locked preview");
    assert_eq!(
        line_for(&preview.lines, &locked_stack)
            .error
            .as_ref()
            .map(|error| error.code.as_str()),
        Some("item_locked")
    );
    assert!(!preview.can_execute);
    let err = world
        .sell_game_results_to_vault(&profile3, &locked_request, T0 + 204)
        .expect_err("locked lot rejected");
    assert!(matches!(
        err,
        WorldError::GameResultActionFailed { ref item_id, ref code, .. }
            if item_id == &locked_stack && code == "item_locked"
    ));
    assert_eq!(serde_json::to_value(&world).expect("snapshot"), snapshot);
}

#[test]
fn batch_missing_usable_price_rejects_not_zero() {
    let (mut world, profile) = setup();
    set_reference(&mut world, STICKER, 100);
    reset_buyback(&mut world, &[STICKER]);
    let missing_stack = mint_game_stack(&mut world, &profile, CRATE, 1, 200, None);
    let missing_instance = mint_game_instance(&mut world, &profile, KNIFE, 100_000, 1_000, None);
    let valid_stack = mint_game_stack(&mut world, &profile, STICKER, 1, 100, None);
    let snapshot = serde_json::to_value(&world).expect("snapshot");

    let stack_request = sell_request(vec![stack_ref(&missing_stack)], None);
    let preview = world
        .sell_game_results_preview(&profile, &stack_request)
        .expect("preview returns line error");
    assert_eq!(preview.selected_count, 0);
    assert_eq!(preview.total_proceeds_cents, 0);
    assert!(!preview.can_execute);
    let line = line_for(&preview.lines, &missing_stack);
    assert_eq!(line.sku, CRATE);
    assert_eq!(line.current_intrinsic_value_cents, None);
    assert!(!line.selected);
    assert_eq!(line.buyback_unit_cents, None);
    assert_eq!(line.buyback_total_cents, None);
    let error = line.error.as_ref().expect("missing price error");
    assert_eq!(error.item_id, missing_stack);
    assert_eq!(error.sku.as_deref(), Some(CRATE));
    assert_eq!(error.code, "games_unavailable");
    assert_eq!(
        serde_json::to_value(&world).expect("preview snapshot"),
        snapshot
    );
    let err = world
        .sell_game_results_to_vault(&profile, &stack_request, T0 + 10)
        .expect_err("missing price fails closed");
    assert_eq!(err, WorldError::GamesUnavailable);
    assert_eq!(
        serde_json::to_value(&world).expect("execute snapshot"),
        snapshot
    );
    assert!(world.inventory.stacks.contains_key(&missing_stack));

    let instance_request = sell_request(vec![instance_ref(&missing_instance)], None);
    let preview = world
        .sell_game_results_preview(&profile, &instance_request)
        .expect("instance preview");
    assert!(!preview.can_execute);
    let line = line_for(&preview.lines, &missing_instance);
    assert_eq!(line.sku, KNIFE);
    assert_eq!(line.current_intrinsic_value_cents, None);
    assert!(!line.selected);
    assert_eq!(
        line.error.as_ref().map(|error| error.code.as_str()),
        Some("games_unavailable")
    );
    let err = world
        .sell_game_results_to_vault(&profile, &instance_request, T0 + 11)
        .expect_err("missing instance price fails closed");
    assert_eq!(err, WorldError::GamesUnavailable);
    assert_eq!(
        serde_json::to_value(&world).expect("execute snapshot"),
        snapshot
    );
    assert!(world.inventory.instances.contains_key(&missing_instance));

    // A mixed batch with a valid selected item and a missing-price item fails
    // before any partial sale.
    let mixed = sell_request(
        vec![stack_ref(&valid_stack), stack_ref(&missing_stack)],
        None,
    );
    let preview = world
        .sell_game_results_preview(&profile, &mixed)
        .expect("mixed preview");
    assert_eq!(preview.selected_count, 1);
    assert!(!preview.can_execute);
    assert!(line_for(&preview.lines, &valid_stack).selected);
    assert!(line_for(&preview.lines, &valid_stack).error.is_none());
    let missing_line = line_for(&preview.lines, &missing_stack);
    assert!(!missing_line.selected);
    assert_eq!(
        missing_line.error.as_ref().map(|error| error.code.as_str()),
        Some("games_unavailable")
    );
    let err = world
        .sell_game_results_to_vault(&profile, &mixed, T0 + 12)
        .expect_err("mixed missing price fails closed");
    assert_eq!(err, WorldError::GamesUnavailable);
    assert_eq!(
        serde_json::to_value(&world).expect("mixed execute snapshot"),
        snapshot
    );
    assert!(world.inventory.stacks.contains_key(&valid_stack));
    assert!(world.inventory.stacks.contains_key(&missing_stack));
}

#[test]
fn batch_is_all_or_nothing_when_one_item_is_locked_promo_escrowed_collateral_or_bad_buyback_state()
{
    // Locked instance after a valid stack.
    {
        let (mut world, profile) = setup();
        set_reference(&mut world, STICKER, 100);
        set_reference(&mut world, KNIFE, 10_000);
        reset_buyback(&mut world, &[STICKER, KNIFE]);
        let valid = mint_game_stack(&mut world, &profile, STICKER, 1, 100, None);
        let locked = mint_game_instance(
            &mut world,
            &profile,
            KNIFE,
            100_000,
            1_000,
            Some(T0 + 50_000),
        );
        let request = sell_request(vec![stack_ref(&valid), instance_ref(&locked)], None);
        assert_batch_failure(&mut world, &profile, &request, &locked, "item_locked");
        assert!(world.inventory.stacks.contains_key(&valid));
        assert!(world.inventory.instances.contains_key(&locked));
    }

    // Promo-purchased stack after a valid stack.
    {
        let (mut world, profile) = setup();
        set_reference(&mut world, STICKER, 100);
        set_reference(&mut world, CRATE, 200);
        reset_buyback(&mut world, &[STICKER, CRATE]);
        let valid = mint_game_stack(&mut world, &profile, STICKER, 1, 100, None);
        let promo = mint_game_stack(&mut world, &profile, CRATE, 1, 200, None);
        world
            .inventory
            .stacks
            .get_mut(&promo)
            .expect("promo stack")
            .promo_purchase = true;
        let request = sell_request(vec![stack_ref(&valid), stack_ref(&promo)], None);
        assert_batch_failure(
            &mut world,
            &profile,
            &request,
            &promo,
            "invalid_game_request",
        );
        assert!(world.inventory.stacks.contains_key(&valid));
        assert!(world.inventory.stacks.contains_key(&promo));
    }

    // Escrowed instance after a valid stack.
    {
        let (mut world, profile) = setup();
        set_reference(&mut world, STICKER, 100);
        set_reference(&mut world, KNIFE, 10_000);
        reset_buyback(&mut world, &[STICKER, KNIFE]);
        let valid = mint_game_stack(&mut world, &profile, STICKER, 1, 100, None);
        let escrowed = mint_game_instance(&mut world, &profile, KNIFE, 100_000, 1_000, None);
        world
            .inventory
            .instances
            .get_mut(&escrowed)
            .expect("escrowed instance")
            .escrow_order_id = Some("ord_1".to_string());
        let request = sell_request(vec![stack_ref(&valid), instance_ref(&escrowed)], None);
        assert_batch_failure(
            &mut world,
            &profile,
            &request,
            &escrowed,
            "invalid_game_request",
        );
        assert!(world.inventory.instances.contains_key(&escrowed));
    }

    // Collateral instance after a valid stack.
    {
        let (mut world, profile) = setup();
        set_reference(&mut world, STICKER, 100);
        set_reference(&mut world, KNIFE, 10_000);
        reset_buyback(&mut world, &[STICKER, KNIFE]);
        let valid = mint_game_stack(&mut world, &profile, STICKER, 1, 100, None);
        let collateral = mint_game_instance(&mut world, &profile, KNIFE, 100_000, 1_000, None);
        world
            .inventory
            .instances
            .get_mut(&collateral)
            .expect("collateral instance")
            .collateral_id = Some("col_1".to_string());
        let request = sell_request(vec![stack_ref(&valid), instance_ref(&collateral)], None);
        assert_batch_failure(
            &mut world,
            &profile,
            &request,
            &collateral,
            "collateral_locked",
        );
        assert!(world.inventory.instances.contains_key(&collateral));
    }

    // Bad buyback state: house reserve low after a valid stack.
    {
        let (mut world, profile) = setup();
        set_reference(&mut world, STICKER, 100);
        set_reference(&mut world, CRATE, 200);
        reset_buyback(&mut world, &[STICKER, CRATE]);
        let valid = mint_game_stack(&mut world, &profile, STICKER, 1, 100, None);
        let second = mint_game_stack(&mut world, &profile, CRATE, 1, 200, None);
        world.vault.house.treasury.reserve_cents = 0;
        let request = sell_request(vec![stack_ref(&valid), stack_ref(&second)], None);
        assert_batch_failure(&mut world, &profile, &request, &valid, "vault_reserve_low");
        assert!(world.inventory.stacks.contains_key(&valid));
        assert!(world.inventory.stacks.contains_key(&second));
    }

    // Bad buyback state: second item's SKU intake is FULL; the trial clone
    // must discard the first item's partial sale.
    {
        let (mut world, profile) = setup();
        set_reference(&mut world, STICKER, 100);
        set_reference(&mut world, CRATE, 200);
        reset_buyback(&mut world, &[STICKER, CRATE]);
        let valid = mint_game_stack(&mut world, &profile, STICKER, 1, 100, None);
        let full_sku = mint_game_stack(&mut world, &profile, CRATE, 1, 200, None);
        let state = world.vault.skus.get_mut(CRATE).expect("crate vault state");
        state.intake_state = IntakeState::Full;
        state.state_since_ms = world.world_time_ms;
        let request = sell_request(vec![stack_ref(&valid), stack_ref(&full_sku)], None);
        let snapshot = serde_json::to_value(&world).expect("snapshot");
        let preview = world
            .sell_game_results_preview(&profile, &request)
            .expect("preview reports intake full");
        assert_eq!(preview.selected_count, 2);
        assert!(!preview.can_execute);
        assert!(line_for(&preview.lines, &valid).error.is_none());
        assert_eq!(
            line_for(&preview.lines, &full_sku)
                .error
                .as_ref()
                .map(|error| error.code.as_str()),
            Some("vault_intake_full")
        );
        assert_eq!(
            serde_json::to_value(&world).expect("snapshot after preview"),
            snapshot
        );
        let balance_before = world.venue_balance(&profile, Wallet::Vault);
        let err = world
            .sell_game_results_to_vault(&profile, &request, T0 + 30)
            .expect_err("intake full rolls back whole batch");
        match err {
            WorldError::GameResultActionFailed { item_id, code, .. } => {
                assert_eq!(item_id, full_sku);
                assert_eq!(code, "vault_intake_full");
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert_eq!(
            serde_json::to_value(&world).expect("snapshot after failure"),
            snapshot
        );
        assert_eq!(world.venue_balance(&profile, Wallet::Vault), balance_before);
        assert!(world.inventory.stacks.contains_key(&valid));
        assert!(world.inventory.stacks.contains_key(&full_sku));
    }
}

#[test]
fn batch_rejects_non_game_origin_wrong_owner_duplicate_and_over_100() {
    let (mut world, profile) = setup();
    set_reference(&mut world, STICKER, 100);
    set_reference(&mut world, CRATE, 200);
    set_reference(&mut world, KNIFE, 10_000);
    reset_buyback(&mut world, &[STICKER, CRATE, KNIFE]);
    let valid = mint_game_stack(&mut world, &profile, STICKER, 1, 100, None);
    let non_game_stack = world
        .mint_stack_with_origin(
            &profile,
            CRATE,
            1,
            200,
            "vault_purchase",
            "vault_purchase",
            None,
            None,
        )
        .expect("non game stack");
    let non_game_instance = mint_game_instance(&mut world, &profile, KNIFE, 100_000, 1_000, None);
    {
        let instance = world
            .inventory
            .instances
            .get_mut(&non_game_instance)
            .expect("instance");
        instance.source = "vault_purchase".to_string();
        instance.origin_source = "vault_purchase".to_string();
    }
    let other_profile = world
        .create_profile("Other Owner", Difficulty::Standard, None, T0)
        .expect("other profile")
        .id;
    let wrong_owner_stack = mint_game_stack(&mut world, &other_profile, STICKER, 1, 100, None);
    let wrong_owner_instance =
        mint_game_instance(&mut world, &other_profile, KNIFE, 100_000, 1_000, None);
    let snapshot = serde_json::to_value(&world).expect("snapshot");

    // Shape errors return InvalidGameRequest without mutation.
    let shape_invalid = vec![
        sell_request(vec![], None),
        sell_request(
            vec![GameResultItemRef {
                kind: GameResultItemKind::Stack,
                item_id: valid.clone(),
                qty: Some(0),
            }],
            None,
        ),
        sell_request(
            vec![GameResultItemRef {
                kind: GameResultItemKind::Instance,
                item_id: valid.clone(),
                qty: Some(2),
            }],
            None,
        ),
        sell_request(
            vec![
                GameResultItemRef {
                    kind: GameResultItemKind::Instance,
                    item_id: valid.clone(),
                    qty: Some(1),
                },
                GameResultItemRef {
                    kind: GameResultItemKind::Instance,
                    item_id: valid.clone(),
                    qty: Some(1),
                },
            ],
            None,
        ),
        sell_request(vec![stack_ref(&valid)], Some(0)),
        sell_request(vec![stack_ref(&valid)], Some(MAX_PRICE_CENTS + 1)),
        sell_request(
            (0..101)
                .map(|index| stack_ref(&format!("stk_{index:06}")))
                .collect(),
            None,
        ),
        sell_request(
            vec![GameResultItemRef {
                kind: GameResultItemKind::Stack,
                item_id: String::new(),
                qty: Some(1),
            }],
            None,
        ),
    ];
    for request in &shape_invalid {
        let err = world
            .sell_game_results_preview(&profile, request)
            .expect_err("invalid shape preview rejected");
        assert!(matches!(err, WorldError::InvalidGameRequest(_)), "{err:?}");
        let err = world
            .sell_game_results_to_vault(&profile, request, T0 + 40)
            .expect_err("invalid shape execute rejected");
        assert!(matches!(err, WorldError::InvalidGameRequest(_)), "{err:?}");
        assert_eq!(serde_json::to_value(&world).expect("snapshot"), snapshot);
    }
    assert!(serde_json::from_str::<GameResultSellRequest>(r#"{"items":[],"unknown":1}"#).is_err());
    assert!(
        serde_json::from_str::<GameResultSellRequest>(
            r#"{"items":[{"kind":"stack","item_id":"x","qty":1,"extra":true}]}"#
        )
        .is_err()
    );
    assert!(
        serde_json::from_str::<GameResultItemRef>(r#"{"kind":"other","item_id":"x"}"#).is_err()
    );

    // Non-game-origin stack and instance.
    let request = sell_request(vec![stack_ref(&non_game_stack)], None);
    assert_batch_failure(
        &mut world,
        &profile,
        &request,
        &non_game_stack,
        "invalid_game_request",
    );
    let request = sell_request(vec![instance_ref(&non_game_instance)], None);
    assert_batch_failure(
        &mut world,
        &profile,
        &request,
        &non_game_instance,
        "invalid_game_request",
    );

    // Wrong owner (stack and instance).
    let request = sell_request(vec![stack_ref(&wrong_owner_stack)], None);
    assert_batch_failure(
        &mut world,
        &profile,
        &request,
        &wrong_owner_stack,
        "insufficient_items",
    );
    let request = sell_request(vec![instance_ref(&wrong_owner_instance)], None);
    assert_batch_failure(
        &mut world,
        &profile,
        &request,
        &wrong_owner_instance,
        "instance_not_found",
    );

    // Wrong kind / unknown id fails closed with line errors.
    let request = sell_request(vec![instance_ref(&valid)], None);
    let preview = world
        .sell_game_results_preview(&profile, &request)
        .expect("wrong kind preview");
    assert!(!preview.can_execute);
    assert_eq!(
        line_for(&preview.lines, &valid)
            .error
            .as_ref()
            .map(|error| error.code.as_str()),
        Some("instance_not_found")
    );
    let err = world
        .sell_game_results_to_vault(&profile, &request, T0 + 41)
        .expect_err("wrong kind rejected");
    assert!(matches!(
        err,
        WorldError::GameResultActionFailed { ref code, .. } if code == "instance_not_found"
    ));
    assert_eq!(serde_json::to_value(&world).expect("snapshot"), snapshot);
}

#[test]
fn stack_result_qty_and_repeated_refs_sell_exact_units() {
    let (mut world, profile) = setup();
    set_reference(&mut world, STICKER, 100);
    set_reference(&mut world, CRATE, 200);
    set_reference(&mut world, KNIFE, 10_000);
    reset_buyback(&mut world, &[STICKER, CRATE, KNIFE]);
    let older = world
        .mint_stack_with_origin(
            &profile,
            STICKER,
            3,
            999,
            "vault_purchase",
            "vault_purchase",
            None,
            None,
        )
        .expect("older non-game stack");
    let older_before = world.inventory.stacks.get(&older).expect("older").clone();
    let stack_id = mint_game_stack(&mut world, &profile, STICKER, 3, 300, None);

    let request = sell_request(
        vec![GameResultItemRef {
            kind: GameResultItemKind::Stack,
            item_id: stack_id.clone(),
            qty: Some(2),
        }],
        None,
    );
    let preview = world
        .sell_game_results_preview(&profile, &request)
        .expect("qty preview");
    assert_eq!(preview.lines.len(), 1);
    let line = &preview.lines[0];
    assert_eq!(line.qty, 2);
    assert_eq!(line.current_intrinsic_value_cents, Some(100));
    let unit_cents = line.buyback_unit_cents.expect("unit quote");
    assert_eq!(line.buyback_total_cents, Some(unit_cents * 2));
    assert_eq!(preview.total_proceeds_cents, unit_cents * 2);
    assert!(preview.can_execute);
    let result = world
        .sell_game_results_to_vault(&profile, &request, T0 + 60)
        .expect("qty execute");
    assert_eq!(result.sold.len(), 1);
    assert_eq!(result.sold[0].qty, 2);
    assert_eq!(result.sold[0].proceeds_cents, unit_cents * 2);
    assert_eq!(
        world
            .inventory
            .stacks
            .get(&stack_id)
            .expect("remainder stack")
            .qty,
        1
    );
    let older_after = world.inventory.stacks.get(&older).expect("older remains");
    assert_eq!(older_after.qty, older_before.qty);
    assert_eq!(
        older_after.cost_basis_total_cents,
        older_before.cost_basis_total_cents
    );

    // Repeated refs to the same canonical stack id aggregate into one line.
    let repeated_stack = mint_game_stack(&mut world, &profile, CRATE, 2, 400, None);
    let repeated = sell_request(
        vec![
            GameResultItemRef {
                kind: GameResultItemKind::Stack,
                item_id: repeated_stack.clone(),
                qty: Some(1),
            },
            GameResultItemRef {
                kind: GameResultItemKind::Stack,
                item_id: repeated_stack.clone(),
                qty: None,
            },
        ],
        None,
    );
    let repeated_preview = world
        .sell_game_results_preview(&profile, &repeated)
        .expect("repeated preview");
    assert_eq!(repeated_preview.lines.len(), 1);
    assert_eq!(repeated_preview.lines[0].qty, 2);
    assert_eq!(repeated_preview.lines[0].item_id, repeated_stack);
    assert!(repeated_preview.can_execute);
    let repeated_result = world
        .sell_game_results_to_vault(&profile, &repeated, T0 + 61)
        .expect("repeated execute");
    assert_eq!(repeated_result.sold.len(), 1);
    assert_eq!(repeated_result.sold[0].qty, 2);
    assert!(!world.inventory.stacks.contains_key(&repeated_stack));

    // Requesting more units than the stack holds is a per-line
    // `insufficient_items` error (stack_id has only 1 unit remaining).
    let over = sell_request(
        vec![GameResultItemRef {
            kind: GameResultItemKind::Stack,
            item_id: stack_id.clone(),
            qty: Some(2),
        }],
        None,
    );
    let over_preview = world
        .sell_game_results_preview(&profile, &over)
        .expect("over preview");
    assert!(!over_preview.can_execute);
    assert_eq!(
        over_preview.lines[0]
            .error
            .as_ref()
            .map(|error| error.code.as_str()),
        Some("insufficient_items")
    );
    assert_batch_failure(&mut world, &profile, &over, &stack_id, "insufficient_items");

    // Backward-compatible explicit qty 1 still works; instance qty > 1 and
    // duplicate instance refs are rejected shape errors.
    let explicit_one = sell_request(
        vec![GameResultItemRef {
            kind: GameResultItemKind::Stack,
            item_id: stack_id.clone(),
            qty: Some(1),
        }],
        None,
    );
    let explicit_preview = world
        .sell_game_results_preview(&profile, &explicit_one)
        .expect("explicit qty one preview");
    assert_eq!(explicit_preview.lines[0].qty, 1);
    assert!(explicit_preview.can_execute);

    let instance_id = mint_game_instance(&mut world, &profile, KNIFE, 100_000, 1_000, None);
    let instance_qty = sell_request(
        vec![GameResultItemRef {
            kind: GameResultItemKind::Instance,
            item_id: instance_id.clone(),
            qty: Some(2),
        }],
        None,
    );
    assert!(matches!(
        world.sell_game_results_preview(&profile, &instance_qty),
        Err(WorldError::InvalidGameRequest(_))
    ));
    let duplicate_instance = sell_request(
        vec![instance_ref(&instance_id), instance_ref(&instance_id)],
        None,
    );
    assert!(matches!(
        world.sell_game_results_preview(&profile, &duplicate_instance),
        Err(WorldError::InvalidGameRequest(_))
    ));
}

#[test]
fn preview_and_execute_do_not_bypass_buyback_quotes_or_mutate_on_preview() {
    let (mut world, profile) = setup();
    set_reference(&mut world, STICKER, 1_000);
    set_reference(&mut world, KNIFE, 10_000);
    reset_buyback(&mut world, &[STICKER, KNIFE]);
    let stack_id = mint_game_stack(&mut world, &profile, STICKER, 1, 1_000, None);
    let instance_id = mint_game_instance(&mut world, &profile, KNIFE, 100_000, 1_000, None);
    let instance = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("instance")
        .clone();
    let instance_value = world_intrinsic_instance_value_cents(&world, &instance);
    assert!(instance_value > 0);
    let stack_quote = world
        .preview_buyback(
            &profile,
            &BuybackRequest {
                items: vec![buyback_stack_line(STICKER, 1, Some(&stack_id))],
            },
        )
        .expect("direct stack quote");
    let instance_quote = world
        .preview_buyback(
            &profile,
            &BuybackRequest {
                items: vec![buyback_instance_line(&instance_id)],
            },
        )
        .expect("direct instance quote");
    let direct_total = stack_quote.total_cents + instance_quote.total_cents;

    let request = sell_request(vec![stack_ref(&stack_id), instance_ref(&instance_id)], None);
    let snapshot = serde_json::to_value(&world).expect("snapshot before preview");
    let revision_before = world.revision;
    let balance_before = world.venue_balance(&profile, Wallet::Vault);
    let preview = world
        .sell_game_results_preview(&profile, &request)
        .expect("preview");
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot after preview"),
        snapshot,
        "preview does not mutate"
    );
    assert_eq!(world.revision, revision_before);
    assert_eq!(preview.selected_count, 2);
    assert!(preview.can_execute);
    let stack_line = line_for(&preview.lines, &stack_id);
    assert_eq!(stack_line.current_intrinsic_value_cents, Some(1_000));
    assert_eq!(
        stack_line.buyback_unit_cents,
        Some(stack_quote.lines[0].unit_price_cents)
    );
    assert_eq!(
        stack_line.buyback_total_cents,
        Some(stack_quote.lines[0].line_total_cents)
    );
    let instance_line = line_for(&preview.lines, &instance_id);
    assert_eq!(
        instance_line.current_intrinsic_value_cents,
        Some(instance_value)
    );
    assert_eq!(
        instance_line.buyback_unit_cents,
        Some(instance_quote.lines[0].unit_price_cents)
    );
    assert_eq!(
        instance_line.buyback_total_cents,
        Some(instance_quote.lines[0].line_total_cents)
    );
    assert_eq!(preview.total_proceeds_cents, direct_total);

    let result = world
        .sell_game_results_to_vault(&profile, &request, T0 + 50)
        .expect("execute");
    assert_eq!(result.total_proceeds_cents, direct_total);
    assert_eq!(
        result.wallet_vault_after_cents,
        balance_before + direct_total
    );
    assert_eq!(
        world.venue_balance(&profile, Wallet::Vault),
        balance_before + direct_total
    );
    assert_eq!(result.sold.len(), 2);
    for sold in &result.sold {
        let line = line_for(&preview.lines, &sold.item_id);
        assert_eq!(sold.proceeds_cents, line.buyback_total_cents.unwrap_or(0));
    }
    assert_eq!(
        world.revision,
        revision_before + 2,
        "existing buyback revision bumps are retained"
    );
    assert!(!world.inventory.stacks.contains_key(&stack_id));
    let sold_instance = world
        .inventory
        .instances
        .get(&instance_id)
        .expect("sold instance moved to house");
    assert_eq!(sold_instance.owner_id, engine::vault::HOUSE_RETAIL_ACTOR);
    assert_eq!(sold_instance.source, "vault_buyback");
    assert_eq!(
        world
            .vault_effective_sku_state(STICKER)
            .buyback_pressure_bps,
        300,
        "game result stack sale delegates to Vault buyback pressure"
    );
    assert_eq!(
        world.vault_effective_sku_state(KNIFE).buyback_pressure_bps,
        300,
        "game result instance sale delegates to Vault buyback pressure"
    );
    assert!(
        world
            .games
            .profile(&profile)
            .is_none_or(|state| state.history.is_empty())
    );
    assert_eq!(world.games.next_serial, 1);
}

#[test]
fn batch_sell_result_reports_grouped_sold_and_skipped_summaries() {
    let (mut world, profile) = setup();
    set_reference(&mut world, STICKER, 100);
    set_reference(&mut world, CRATE, 200);
    set_reference(&mut world, STICKER_HIGH, 300);
    reset_buyback(&mut world, &[STICKER, CRATE, STICKER_HIGH]);
    let sticker_case = world
        .mint_stack_with_origin(
            &profile,
            STICKER,
            1,
            100,
            "game_case",
            "game_case",
            None,
            None,
        )
        .expect("game case sticker lot");
    let sticker_upgrader = world
        .mint_stack_with_origin(
            &profile, STICKER, 1, 100, "upgrader", "upgrader", None, None,
        )
        .expect("upgrader sticker lot");
    let crate_stack = mint_game_stack(&mut world, &profile, CRATE, 1, 200, None);
    let high = mint_game_stack(&mut world, &profile, STICKER_HIGH, 1, 300, None);
    assert_ne!(sticker_case, sticker_upgrader);

    let request = sell_request(
        vec![
            stack_ref(&sticker_case),
            stack_ref(&sticker_upgrader),
            stack_ref(&crate_stack),
            stack_ref(&high),
        ],
        Some(150),
    );
    let result = world
        .sell_game_results_to_vault(&profile, &request, T0 + 850)
        .expect("batch sale");
    assert_eq!(result.sold.len(), 2);
    assert_eq!(result.sold_groups.len(), 1);
    let sold_group = &result.sold_groups[0];
    assert_eq!(sold_group.sku, STICKER);
    assert_eq!(sold_group.qty, 2);
    assert_eq!(
        sold_group.proceeds_cents,
        result
            .sold
            .iter()
            .map(|line| line.proceeds_cents)
            .sum::<i64>()
    );
    assert!(
        sold_group
            .display_name
            .as_deref()
            .is_some_and(|name| !name.is_empty())
    );
    assert_eq!(result.skipped.len(), 2);
    assert_eq!(result.skipped_groups.len(), 2);
    for (sku, reason) in [
        (CRATE, "threshold_not_met"),
        (STICKER_HIGH, "threshold_not_met"),
    ] {
        let group = result
            .skipped_groups
            .iter()
            .find(|group| group.sku == sku)
            .unwrap_or_else(|| panic!("missing skipped group {sku}"));
        assert_eq!(group.qty, 1);
        assert_eq!(group.reason, reason);
        assert!(
            group
                .display_name
                .as_deref()
                .is_some_and(|name| !name.is_empty())
        );
    }
    let json = serde_json::to_value(&result).expect("result JSON");
    assert!(json["sold_groups"].is_array());
    assert!(json["skipped_groups"].is_array());
}

#[test]
fn auto_sell_groups_skip_promo_locked_non_tradable_and_threshold_items() {
    let (mut world, profile) = setup();
    set_reference(&mut world, STICKER, 300);
    set_reference(&mut world, CRATE, 400);
    set_reference(&mut world, KEY, 50);
    set_reference(&mut world, KNIFE, 10_000);
    reset_buyback(&mut world, &[STICKER, CRATE, KEY, KNIFE]);

    let eligible_stack = mint_game_stack(&mut world, &profile, STICKER, 1, 300, None);
    let promo_stack = mint_game_stack(&mut world, &profile, CRATE, 1, 400, None);
    world
        .inventory
        .stacks
        .get_mut(&promo_stack)
        .expect("promo stack")
        .promo_purchase = true;
    let non_tradable_stack = mint_game_stack(&mut world, &profile, KEY, 1, 50, None);
    let locked_instance = mint_game_instance(
        &mut world,
        &profile,
        KNIFE,
        100_000,
        1_000,
        Some(T0 + 50_000),
    );
    let high_instance = mint_game_instance(&mut world, &profile, KNIFE, 200_000, 1_000, None);

    let outcomes = vec![
        outcome_wire(OutcomeKind::Stack, &eligible_stack, STICKER, 300),
        outcome_wire(OutcomeKind::Stack, &promo_stack, CRATE, 400),
        outcome_wire(OutcomeKind::Stack, &non_tradable_stack, KEY, 50),
        outcome_wire(OutcomeKind::Instance, &locked_instance, KNIFE, 10_000),
        outcome_wire(OutcomeKind::Instance, &high_instance, KNIFE, 10_000),
    ];

    // Default preference off: no mutation, no summary.
    let snapshot = serde_json::to_value(&world).expect("snapshot before default off");
    assert!(
        world
            .auto_sell_game_results(&profile, &outcomes, T0 + 900)
            .expect("default off returns")
            .is_none()
    );
    assert_eq!(
        serde_json::to_value(&world).expect("snapshot after default off"),
        snapshot
    );

    let patch = GamePreferencesPatch {
        auto_sell_threshold_cents: Some(Some(5_000)),
        ..GamePreferencesPatch::default()
    };
    world
        .update_game_preferences(&profile, &patch)
        .expect("preference saved");
    let balance_before = world.venue_balance(&profile, Wallet::Vault);
    let summary = world
        .auto_sell_game_results(&profile, &outcomes, T0 + 901)
        .expect("auto sell executes")
        .expect("preference set returns summary");
    assert_eq!(summary.threshold_cents, 5_000);
    assert_eq!(summary.sold_groups.len(), 1);
    assert_eq!(summary.sold_groups[0].sku, STICKER);
    assert_eq!(summary.sold_groups[0].qty, 1);
    assert!(summary.sold_groups[0].proceeds_cents > 0);
    assert_eq!(
        summary.total_proceeds_cents,
        summary.sold_groups[0].proceeds_cents
    );
    assert_eq!(
        summary.wallet_vault_after_cents,
        balance_before + summary.total_proceeds_cents
    );
    assert_eq!(
        world.venue_balance(&profile, Wallet::Vault),
        summary.wallet_vault_after_cents
    );
    assert!(!world.inventory.stacks.contains_key(&eligible_stack));
    for skipped_sku in [CRATE, KEY] {
        let group = summary
            .skipped_groups
            .iter()
            .find(|group| group.sku == skipped_sku)
            .unwrap_or_else(|| panic!("missing skipped group {skipped_sku}"));
        assert!(group.qty >= 1);
    }
    let promo = summary
        .skipped_groups
        .iter()
        .find(|group| group.sku == CRATE)
        .expect("promo skipped");
    assert_eq!(promo.reason, "promo_purchase");
    let non_tradable = summary
        .skipped_groups
        .iter()
        .find(|group| group.sku == KEY)
        .expect("non-tradable skipped");
    assert_eq!(non_tradable.reason, "item_not_tradable");
    let locked = summary
        .skipped_groups
        .iter()
        .find(|group| group.sku == KNIFE && group.reason == "item_locked")
        .expect("locked skipped");
    assert_eq!(locked.qty, 1);
    let high = summary
        .skipped_groups
        .iter()
        .find(|group| group.sku == KNIFE && group.reason == "threshold_not_met")
        .expect("threshold skipped");
    assert_eq!(high.qty, 1);
    assert!(world.inventory.stacks.contains_key(&promo_stack));
    assert!(world.inventory.stacks.contains_key(&non_tradable_stack));
    assert!(world.inventory.instances.contains_key(&locked_instance));
    assert!(world.inventory.instances.contains_key(&high_instance));
}

fn outcome_wire(kind: OutcomeKind, item_id: &str, sku: &str, value: i64) -> GameOutcomeWire {
    GameOutcomeWire {
        kind,
        item_id: item_id.to_string(),
        sku: sku.to_string(),
        display_name: None,
        estimated_value_cents: value,
        roll_bps: 1_000,
        float_micro: None,
        pattern_tier: None,
        pattern_seed: None,
    }
}

#[test]
fn auto_sell_preference_opts_in_after_result_and_default_off_keeps_items() {
    let (mut world, profile) = full_world_at(5 * DAY_MS);
    let drop_skus: Vec<String> = world
        .games_catalog
        .case("gcase_0001")
        .expect("case exists")
        .drop_table
        .iter()
        .map(|entry| entry.sku.clone())
        .collect();
    let drop_sku_refs: Vec<&str> = drop_skus.iter().map(String::as_str).collect();
    reset_buyback(&mut world, &drop_sku_refs);
    world.vault.house.treasury.reserve_cents =
        world.vault.house.treasury.reserve_cents.max(20_000_000);
    let patch = GamePreferencesPatch {
        auto_sell_threshold_cents: Some(Some(1_000_000)),
        ..GamePreferencesPatch::default()
    };
    world
        .update_game_preferences(&profile, &patch)
        .expect("preference saved");
    let balance_before = world.venue_balance(&profile, Wallet::Vault);
    let ledger_before = world.ledger.len();
    let open = world
        .open_game_cases(
            &profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(2) },
            5 * DAY_MS + 100,
        )
        .expect("case open with opt-in auto sell");
    assert_eq!(open.outcomes.len(), 2);
    let auto_sell = open.auto_sell.as_ref().expect("auto-sell summary present");
    assert_eq!(auto_sell.threshold_cents, 1_000_000);
    assert!(
        !auto_sell.sold_groups.is_empty(),
        "opted-in outcomes under threshold sell"
    );
    assert_eq!(
        auto_sell
            .sold_groups
            .iter()
            .map(|group| group.qty)
            .sum::<u32>(),
        2
    );
    assert_eq!(
        auto_sell.total_proceeds_cents,
        auto_sell
            .sold_groups
            .iter()
            .map(|group| group.proceeds_cents)
            .sum::<i64>()
    );
    assert_eq!(
        auto_sell.wallet_vault_after_cents,
        balance_before - open.total_cost_cents + auto_sell.total_proceeds_cents
    );
    assert_eq!(
        world.venue_balance(&profile, Wallet::Vault),
        auto_sell.wallet_vault_after_cents,
        "auto-sell proceeds credit the Vault wallet immediately"
    );
    for outcome in &open.outcomes {
        match outcome.kind {
            OutcomeKind::Stack => assert!(
                !world.inventory.stacks.contains_key(&outcome.item_id),
                "sold outcome stack removed"
            ),
            OutcomeKind::Instance => assert_eq!(
                world
                    .inventory
                    .instances
                    .get(&outcome.item_id)
                    .expect("sold instance moved to house")
                    .owner_id,
                engine::vault::HOUSE_RETAIL_ACTOR,
                "sold outcome instance moved to house retail"
            ),
        }
    }
    assert_eq!(
        world.ledger[ledger_before..]
            .iter()
            .filter(|entry| entry.kind == LedgerKind::VaultBuyback)
            .map(|entry| entry.amount_cents)
            .sum::<i64>(),
        auto_sell.total_proceeds_cents
    );
    assert_eq!(
        world
            .games
            .profile(&profile)
            .expect("games profile")
            .history
            .len(),
        1
    );

    // Clearing the preference turns auto-sell off (default off, explicit
    // opt-in only) and keeps delivered outcomes in inventory.
    let clear = GamePreferencesPatch {
        auto_sell_threshold_cents: Some(None),
        ..GamePreferencesPatch::default()
    };
    world
        .update_game_preferences(&profile, &clear)
        .expect("preference cleared");
    let balance_before_second = world.venue_balance(&profile, Wallet::Vault);
    let second = world
        .open_game_cases(
            &profile,
            "gcase_0001",
            &OpenGameCasesRequest { qty: Some(1) },
            5 * DAY_MS + 200,
        )
        .expect("case open with auto sell off");
    assert!(second.auto_sell.is_none());
    assert_eq!(
        world.venue_balance(&profile, Wallet::Vault),
        balance_before_second - second.total_cost_cents
    );
    for outcome in &second.outcomes {
        match outcome.kind {
            OutcomeKind::Instance => {
                let instance = world
                    .inventory
                    .instances
                    .get(&outcome.item_id)
                    .expect("outcome instance retained");
                assert_eq!(instance.owner_id, profile);
            }
            OutcomeKind::Stack => {
                let stack = world
                    .inventory
                    .stacks
                    .get(&outcome.item_id)
                    .expect("outcome stack retained");
                assert_eq!(stack.owner_id, profile);
            }
        }
    }
}

#[test]
fn non_tradable_game_result_items_cannot_sell_to_vault() {
    let (mut world, profile) = setup();
    let stack_id = mint_game_stack(&mut world, &profile, KEY, 1, 100, None);
    let request = sell_request(vec![stack_ref(&stack_id)], None);
    let snapshot = serde_json::to_value(&world).expect("snapshot");
    let preview = world
        .sell_game_results_preview(&profile, &request)
        .expect("preview");
    assert!(!preview.can_execute);
    assert_eq!(
        line_for(&preview.lines, &stack_id)
            .error
            .as_ref()
            .map(|error| error.code.as_str()),
        Some("item_not_tradable")
    );
    let err = world
        .sell_game_results_to_vault(&profile, &request, T0 + 1)
        .expect_err("non-tradable result rejected");
    assert!(matches!(
        err,
        WorldError::GameResultActionFailed { ref item_id, ref code, .. }
            if item_id == &stack_id && code == "item_not_tradable"
    ));
    assert_eq!(snapshot, serde_json::to_value(&world).expect("snapshot"));
    assert_eq!(
        world
            .inventory
            .stacks
            .get(&stack_id)
            .expect("stack retained")
            .qty,
        1
    );
}
