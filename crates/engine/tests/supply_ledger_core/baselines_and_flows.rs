//! House lazy baselines, non-minting inventory flows and owner buckets.

use crate::common;
use domain::enums::Difficulty;
use engine::credit::CreditCollateralRequest;
use engine::exchange::{ShopGiveStackLine, ShopReceiveLine, ShopTradeRequest};
use engine::inventory::supply_ledger::{
    LAZY_HOUSE_BASELINE_VERSION, SupplyLedger, SupplyOwnerBucket,
};
use engine::inventory::{MoveInventoryRequest, StackMoveRequest};
use engine::vault::virtual_stock::virtual_base_stock_with_profile;
use engine::vault::{CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR, SupplyTier};
use engine::venues::StackLine;

use super::support::T0;

#[test]
fn lazy_house_baseline_is_deterministic_idempotent_and_recorded() {
    let (world, _) = common::market_world(T0);
    let rules = world.rules.vault.clone();
    let mut ledger = SupplyLedger::default();

    let expected = virtual_base_stock_with_profile(
        730,
        &rules,
        "lazy_stack_sku",
        true,
        "stickers",
        0,
        0,
        None,
    );
    let issued = ledger
        .ensure_lazy_house_baseline(&rules, 730, "lazy_stack_sku", true, "stickers", 0, 0, None)
        .expect("lazy baseline");
    assert_eq!(issued, expected);
    assert!(issued > 0);
    let supply = ledger.sku_supply("lazy_stack_sku").expect("lazy sku");
    assert_eq!(supply.minted_units, 0, "lazy baseline is plan only");
    assert_eq!(supply.house_units, 0, "lazy baseline is plan only");
    assert_eq!(supply.live_units(), 0, "lazy baseline is not live");
    assert_eq!(supply.lazy_house_issued_units, expected);
    assert_eq!(supply.burned_units, 0);
    let lazy = supply.lazy_issuance.as_ref().expect("lazy record");
    assert_eq!(lazy.seed, 730);
    assert_eq!(lazy.version, LAZY_HOUSE_BASELINE_VERSION);
    assert_eq!(lazy.baseline_units, expected);
    assert_eq!(supply.unique_units, 0);
    assert_eq!(ledger.total_minted_units(), 0);
    assert_eq!(ledger.total_live_units(), 0);

    let before = ledger.clone();
    let issued_again = ledger
        .ensure_lazy_house_baseline(&rules, 730, "lazy_stack_sku", true, "stickers", 0, 0, None)
        .expect("idempotent lazy baseline");
    assert_eq!(issued_again, expected);
    assert_eq!(ledger, before, "lazy baseline plan must be idempotent");

    // A changed effective supply tier refreshes the deterministic baseline plan
    // even for the same seed/version (tier growth must not stay stale).
    let updated_plan = ledger
        .ensure_lazy_house_baseline(
            &rules,
            730,
            "lazy_stack_sku",
            true,
            "stickers",
            0,
            0,
            Some(SupplyTier::Abundant),
        )
        .expect("changed tier updates baseline plan");
    let expected_updated = SupplyTier::Abundant.effective_base_units(true, "stickers", 0, 0);
    assert_eq!(updated_plan, expected_updated);
    assert_ne!(updated_plan, expected);
    let updated = ledger.sku_supply("lazy_stack_sku").expect("updated sku");
    assert_eq!(updated.lazy_house_issued_units, expected_updated);
    assert_eq!(
        updated
            .lazy_issuance
            .as_ref()
            .expect("updated plan")
            .baseline_units,
        expected_updated
    );
    assert_eq!(updated.minted_units, 0);
    assert_eq!(updated.house_units, 0);
    let after_update = ledger.clone();
    assert_eq!(
        ledger
            .ensure_lazy_house_baseline(
                &rules,
                730,
                "lazy_stack_sku",
                true,
                "stickers",
                0,
                0,
                Some(SupplyTier::Abundant),
            )
            .expect("same tier idempotent"),
        expected_updated
    );
    assert_eq!(ledger, after_update);

    let expected_mapped = SupplyTier::Deep.effective_base_units(true, "stickers", 0, 0);
    let issued_mapped = ledger
        .ensure_lazy_house_baseline(
            &rules,
            730,
            "lazy_mapped_sku",
            true,
            "stickers",
            0,
            0,
            Some(SupplyTier::Deep),
        )
        .expect("mapped tier lazy baseline");
    assert_eq!(issued_mapped, expected_mapped);
    let mapped = ledger.sku_supply("lazy_mapped_sku").expect("mapped sku");
    assert_eq!(mapped.house_units, 0);
    assert_eq!(mapped.minted_units, 0);
    assert_eq!(mapped.lazy_house_issued_units, expected_mapped);

    let expected_unique = virtual_base_stock_with_profile(
        730,
        &rules,
        "lazy_unique_sku",
        false,
        "rifles",
        0,
        0,
        None,
    );
    let issued_unique = ledger
        .ensure_lazy_house_baseline(&rules, 730, "lazy_unique_sku", false, "rifles", 0, 0, None)
        .expect("unique lazy baseline plan");
    assert_eq!(issued_unique, expected_unique.max(1));
    let unique_plan = ledger.sku_supply("lazy_unique_sku").expect("unique plan");
    assert_eq!(unique_plan.minted_units, 0);
    assert_eq!(unique_plan.house_units, 0);
    assert_eq!(unique_plan.live_units(), 0);
    assert_eq!(unique_plan.unique_units, 0);
    assert_eq!(unique_plan.lazy_house_issued_units, expected_unique.max(1));
    assert!(
        !ledger
            .unique_instances
            .values()
            .any(|record| record.sku == "lazy_unique_sku"),
        "lazy unique plan must not create live registry entries"
    );

    let zero_plan = ledger
        .ensure_lazy_house_baseline(
            &rules,
            730,
            "lazy_finite_sku",
            true,
            "stickers",
            0,
            0,
            Some(SupplyTier::Finite),
        )
        .expect("zero-unit finite lazy plan");
    assert_eq!(zero_plan, 0, "tier-0 finite baseline stays zero");
    let finite_plan = ledger
        .sku_supply("lazy_finite_sku")
        .expect("finite plan recorded");
    assert_eq!(finite_plan.lazy_house_issued_units, 0);
    assert_eq!(
        finite_plan
            .lazy_issuance
            .as_ref()
            .expect("finite plan metadata")
            .baseline_units,
        0
    );
    assert_eq!(finite_plan.minted_units, 0);
    assert_eq!(finite_plan.house_units, 0);
    assert_eq!(finite_plan.live_units(), 0);

    ledger.validate().expect("lazy ledger valid");
}

#[test]
fn world_lazy_baseline_records_plan_without_minting_and_validates() {
    let (mut world, catalog) = common::market_world(T0);
    let stack_sku = catalog
        .skus
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(&sku.id)
                .is_some_and(|meta| meta.stackable)
        })
        .expect("stackable sku")
        .id
        .clone();
    let unique_sku = catalog
        .skus
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(&sku.id)
                .is_some_and(|meta| !meta.stackable)
        })
        .expect("unique sku")
        .id
        .clone();
    let minted_before = world.supply_ledger.total_minted_units();
    let live_before = world.supply_ledger.total_live_units();
    let stack_before = world
        .supply_ledger
        .sku_supply(&stack_sku)
        .cloned()
        .unwrap_or_default();
    let unique_before = world
        .supply_ledger
        .sku_supply(&unique_sku)
        .cloned()
        .unwrap_or_default();

    let stack_plan = world
        .ensure_lazy_house_supply_baseline(&stack_sku)
        .expect("stack lazy plan");
    let unique_plan = world
        .ensure_lazy_house_supply_baseline(&unique_sku)
        .expect("unique lazy plan");
    assert!(stack_plan > 0 && unique_plan > 0);
    assert_eq!(world.supply_ledger.total_minted_units(), minted_before);
    assert_eq!(world.supply_ledger.total_live_units(), live_before);
    let stack_after = world
        .supply_ledger
        .sku_supply(&stack_sku)
        .expect("stack entry");
    assert_eq!(stack_after.minted_units, stack_before.minted_units);
    assert_eq!(stack_after.house_units, stack_before.house_units);
    assert_eq!(stack_after.unique_units, stack_before.unique_units);
    assert_eq!(stack_after.lazy_house_issued_units, stack_plan);
    let unique_after = world
        .supply_ledger
        .sku_supply(&unique_sku)
        .expect("unique entry");
    assert_eq!(unique_after.minted_units, unique_before.minted_units);
    assert_eq!(unique_after.house_units, unique_before.house_units);
    assert_eq!(unique_after.unique_units, unique_before.unique_units);
    assert_eq!(unique_after.lazy_house_issued_units, unique_plan);
    world
        .validate_supply_ledger()
        .expect("plan-only lazy baseline keeps world ledger consistent");

    let ledger_before = world.supply_ledger.clone();
    assert_eq!(
        world
            .ensure_lazy_house_supply_baseline(&stack_sku)
            .expect("idempotent stack plan"),
        stack_plan
    );
    assert_eq!(
        world
            .ensure_lazy_house_supply_baseline(&unique_sku)
            .expect("idempotent unique plan"),
        unique_plan
    );
    assert_eq!(world.supply_ledger, ledger_before);
}

#[test]
fn partial_locker_move_does_not_mint_supply() {
    let (mut world, catalog) = common::market_world(T0);
    let profile = world
        .create_profile("Locker Ledger", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let stack_sku = catalog
        .skus
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(&sku.id)
                .is_some_and(|meta| meta.stackable)
        })
        .expect("stackable sku")
        .id
        .clone();
    let stack_id = world
        .mint_stack(&profile, &stack_sku, 7, 700, "test", None, None)
        .expect("mint stack");
    let minted_before = world.supply_ledger.total_minted_units();
    let live_before = world.supply_ledger.total_live_units();
    let sku_minted_before = world
        .supply_ledger
        .sku_supply(&stack_sku)
        .expect("sku ledger")
        .minted_units;
    let result = world
        .move_inventory(
            &profile,
            &MoveInventoryRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackMoveRequest {
                    stack_id,
                    qty: Some(3),
                }],
                locker_id: Some("locker_3".to_string()),
            },
        )
        .expect("partial locker move");
    assert_eq!(result.moved_stack_units, 3);
    assert_eq!(world.supply_ledger.total_minted_units(), minted_before);
    assert_eq!(world.supply_ledger.total_live_units(), live_before);
    assert_eq!(
        world
            .supply_ledger
            .sku_supply(&stack_sku)
            .expect("sku ledger")
            .minted_units,
        sku_minted_before
    );
    world
        .validate_supply_ledger()
        .expect("partial locker move preserves ledger consistency");
}

#[test]
fn collateral_pledge_and_release_do_not_mint_supply() {
    let (mut world, catalog) = common::market_world(T0);
    let profile = world
        .create_profile("Collateral Ledger", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let stack_sku = catalog
        .skus
        .iter()
        .find(|sku| {
            world
                .catalog
                .sku(&sku.id)
                .is_some_and(|meta| meta.stackable)
        })
        .expect("stackable sku")
        .id
        .clone();
    world
        .mint_stack(&profile, &stack_sku, 5, 500, "test", None, None)
        .expect("mint stack");
    let minted_before = world.supply_ledger.total_minted_units();
    let live_before = world.supply_ledger.total_live_units();
    let add_request = CreditCollateralRequest {
        instance_ids: Vec::new(),
        stacks: vec![StackLine {
            sku: stack_sku.clone(),
            qty: 3,
        }],
    };
    world
        .add_credit_collateral(&profile, &add_request, T0)
        .expect("pledge collateral");
    assert_eq!(world.supply_ledger.total_minted_units(), minted_before);
    assert_eq!(world.supply_ledger.total_live_units(), live_before);
    world
        .validate_supply_ledger()
        .expect("collateral pledge preserves ledger consistency");

    let remove_request = CreditCollateralRequest {
        instance_ids: Vec::new(),
        stacks: vec![StackLine {
            sku: stack_sku.clone(),
            qty: 2,
        }],
    };
    world
        .remove_credit_collateral(&profile, &remove_request, T0)
        .expect("release partial collateral");
    assert_eq!(world.supply_ledger.total_minted_units(), minted_before);
    assert_eq!(world.supply_ledger.total_live_units(), live_before);
    world
        .validate_supply_ledger()
        .expect("collateral release preserves ledger consistency");
}

#[test]
fn vault_and_shop_stack_purchases_transfer_without_inflating_mint() {
    let (mut world, _catalog) = common::market_world(T0);
    let profile = world
        .create_profile("Vault Stack Buyer", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    let stack_sku = "sticker-34_stack";
    assert!(world.is_sku_retail_sellable(stack_sku));
    assert!(world.vault_concrete_house_qty(stack_sku) > 0);
    let minted_before = world.supply_ledger.total_minted_units();
    let live_before = world.supply_ledger.total_live_units();
    let house_before = world.vault_concrete_house_qty(stack_sku);
    let quote = engine::vault::sku_quote(&world, stack_sku, Some(&profile)).expect("stack quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(stack_sku.to_string()),
            qty: Some(2),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: false,
    };
    let result = world
        .execute_checkout(&profile, &request, T0)
        .expect("vault stack checkout");
    assert_eq!(result.purchased_stacks.len(), 1);
    assert_eq!(world.supply_ledger.total_minted_units(), minted_before);
    assert_eq!(world.supply_ledger.total_live_units(), live_before);
    assert!(world.vault_concrete_house_qty(stack_sku) < house_before);
    world
        .validate_supply_ledger()
        .expect("vault stack sale preserves ledger consistency");

    let (mut shop_world, _) = common::market_world(T0);
    let shop_profile = shop_world
        .create_profile("Shop Stack Buyer", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    if let Some(profile) = shop_world.profile_mut(&shop_profile) {
        profile.balances.vault_cents = 1_000_000;
    }
    let give_sku = "sticker-34_stack";
    let receive_sku = "sticker-103_stack";
    let receive_price = shop_world
        .catalog
        .sku(receive_sku)
        .expect("receive sku")
        .seed_price_cents
        .max(1);
    shop_world
        .mint_stack(
            HOUSE_RETAIL_ACTOR,
            receive_sku,
            5,
            receive_price.saturating_mul(5),
            "vault_initial",
            None,
            None,
        )
        .expect("house receive stack");
    shop_world.vault_adjust_stock(receive_sku, 5);
    shop_world
        .mint_stack(&shop_profile, give_sku, 5, 500, "test", None, None)
        .expect("profile give stack");
    let minted_before = shop_world.supply_ledger.total_minted_units();
    let live_before = shop_world.supply_ledger.total_live_units();
    let request = ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![ShopGiveStackLine {
            sku: give_sku.to_string(),
            qty: 4,
        }],
        receive_items: vec![ShopReceiveLine {
            instance_id: None,
            sku: Some(receive_sku.to_string()),
            qty: Some(2),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = shop_world
        .preview_shop_trade(&shop_profile, &request)
        .expect("shop preview");
    assert!(preview.valid && preview.can_execute, "{:?}", preview.issues);
    shop_world
        .execute_shop_trade(&shop_profile, &request, T0)
        .expect("shop stack trade");
    assert_eq!(shop_world.supply_ledger.total_minted_units(), minted_before);
    assert_eq!(shop_world.supply_ledger.total_live_units(), live_before);
    shop_world
        .validate_supply_ledger()
        .expect("shop stack trade preserves ledger consistency");
}

#[test]
fn owner_classification_covers_profiles_agents_house_and_venue() {
    let (mut world, _) = common::market_world(T0);
    let profile = world
        .create_profile("Bucket Alice", Difficulty::Standard, None, T0)
        .expect("profile");
    assert_eq!(
        world.supply_owner_bucket(&profile.id),
        SupplyOwnerBucket::Player
    );
    assert_eq!(
        world.supply_owner_bucket(engine::vault::HOUSE_RETAIL_ACTOR),
        SupplyOwnerBucket::House
    );
    assert_eq!(
        world.supply_owner_bucket("bot_alpha"),
        SupplyOwnerBucket::Agent
    );
    assert_eq!(
        world.supply_owner_bucket("venue_contact"),
        SupplyOwnerBucket::Venue
    );
}
