//! Exact stack-lot identity, partial quantities and repeated refs for game-result sales.

use domain::enums::Difficulty;
use engine::WorldError;
use engine::games::{GameResultItemKind, GameResultItemRef};
use engine::vault::{BuybackLineRequest, BuybackRequest};

use super::support::*;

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
