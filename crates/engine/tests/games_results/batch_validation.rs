//! Validation, all-or-nothing atomicity and non-tradable guards for game-result sales.

use domain::enums::{Difficulty, Wallet};
use domain::pricebook::MAX_PRICE_CENTS;
use engine::WorldError;
use engine::games::{GameResultItemKind, GameResultItemRef, GameResultSellRequest};
use engine::vault::IntakeState;

use super::support::*;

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
