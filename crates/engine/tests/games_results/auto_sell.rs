//! Auto-sell after game results: grouping, skip reasons and preference opt-in.

use domain::enums::Wallet;
use engine::games::{GameOutcomeWire, GamePreferencesPatch, OpenGameCasesRequest, OutcomeKind};
use engine::ledger::LedgerKind;
use engine::progression::time::DAY_MS;

use super::support::*;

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
