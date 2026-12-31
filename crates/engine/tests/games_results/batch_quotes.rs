//! Game-result batch sale quoting, preview parity and grouped summaries.

use domain::enums::Wallet;
use engine::WorldError;
use engine::games::{GameResultItemKind, world_intrinsic_instance_value_cents};
use engine::ledger::LedgerKind;
use engine::vault::BuybackRequest;

use super::support::*;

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
