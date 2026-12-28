//! T42 supply-chain ledger wiring and shared fundamental valuation contract.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, Wallet};
use engine::catalog_index::{catalog_fallback_scan_count, reset_catalog_fallback_scan_count};
use engine::games::{
    RolledPrizeAttrs, expected_intrinsic_sku_value_cents, mint_exact_sku_prize_prepared,
    world_usable_reference_price_cents,
};
use engine::inventory::{
    LazyHouseIssuance, full_inventory_rollback_clone_count,
    reset_full_inventory_rollback_clone_count,
};
use engine::items::stickers::{sticker_single_slot_uplift_cents, sticker_uplift_cents};
use engine::items::{
    ContainerOpenRequest, StickerCraftRequest, StickerLineRequest, StickerScrapeRequest,
    TradeUpRequest,
};
use engine::progression::armory::{
    armory_credit_cost_for_sku, armory_offers, buy_armory_pass, current_rotation_index,
    earn_profile_xp, grant_armory_credits, pass_xp_target, redeem_armory_offer,
};
use engine::valuation::{
    FundamentalAnchor, FundamentalInputs, compute_fundamental_anchor, fundamental_inputs,
};
use engine::vault::pricing::sku_quote;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const CASE_SKU: &str = "crate-4669_stack";
const KEYLESS_SKU: &str = "crate-4090_stack";
const KEY_SKU: &str = "key-1385_stack";
const STICKER: &str = "sticker-34_stack";
const SKIN: &str = "skin-24736fc09703_fn_normal";
const CONSUMER_VERTIGO: &str = "skin-93c8e6d94f2a_fn_normal";
const COVERT_NORMAL: &str = "skin-82dc98e09ba6_fn_normal";
const KNIFE: &str = "skin-d4d2d91dc87b_fn_normal";

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let profile = world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    for (wallet, field, target, reference) in [
        (
            domain::enums::Wallet::Vault,
            "vault",
            500_000_000_i64,
            "test_setup_vault",
        ),
        (
            domain::enums::Wallet::Market,
            "market",
            50_000_000_i64,
            "test_setup_market",
        ),
    ] {
        let current = world.profile(&profile).map_or(0, |profile| {
            if field == "vault" {
                profile.balances.vault_cents
            } else {
                profile.balances.market_cents
            }
        });
        if target > current {
            engine::economy::fund_external_contribution(
                &mut world,
                &profile,
                wallet,
                target - current,
                engine::economy::ExternalFundingKind::EntrantCapital,
                Some(reference.to_string()),
                "test setup profile funding",
                T0,
            )
            .expect("fund test profile");
        }
    }
    (world, profile)
}

fn mint_unique(world: &mut World, owner: &str, sku: &str, float_micro: i64) -> String {
    world
        .mint_instance(owner, sku, float_micro, None, None, 100, "test", None, None)
        .expect("mint unique")
}

fn stack_qty(world: &World, owner: &str, sku: &str) -> u64 {
    world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == owner && stack.sku == sku)
        .map(|stack| stack.qty)
        .sum()
}

fn assert_anchor_bounds(anchor: &FundamentalAnchor) {
    assert!(
        anchor.anchor_cents > 0,
        "positive anchor for {}",
        anchor.sku
    );
    assert!(
        anchor.anchor_cents >= (anchor.market_reference_cents / 2).max(1),
        "anchor below 0.5x market for {}: {} vs {}",
        anchor.sku,
        anchor.anchor_cents,
        anchor.market_reference_cents
    );
    assert!(
        anchor.anchor_cents <= anchor.market_reference_cents.saturating_mul(2),
        "anchor above 2x market for {}: {} vs {}",
        anchor.sku,
        anchor.anchor_cents,
        anchor.market_reference_cents
    );
    assert!(anchor.confidence_bps >= 0 && anchor.confidence_bps <= 10_000);
    assert!(anchor.inputs.fundamental_value_cents > 0);
    assert!(anchor.inputs.container_rtp_bps >= 0);
    assert!(anchor.inputs.trade_up_parity_bps >= 0);
    assert!(anchor.inputs.supply_scarcity_bps.abs() <= 10_000);
    assert!(anchor.inputs.supply_pressure_bps.abs() <= 10_000);
    let weights = anchor.inputs.case_weight_bps
        + anchor.inputs.trade_up_weight_bps
        + anchor.inputs.scarcity_weight_bps
        + anchor.inputs.market_weight_bps;
    assert_eq!(weights, 10_000, "fundamental weights must partition 10_000");
}

#[test]
fn fundamental_anchor_is_finite_positive_bounded_and_reuses_ev_helpers() {
    let (world, profile) = setup("Fundamentals");
    let market_before = world.revision;

    let case_anchor = compute_fundamental_anchor(&world, CASE_SKU);
    assert_anchor_bounds(&case_anchor);
    let preview = world
        .preview_container_open(
            &profile,
            &ContainerOpenRequest {
                sku: CASE_SKU.to_string(),
                qty: Some(1),
                all_possible: None,
            },
        )
        .expect("container preview");
    assert_eq!(
        case_anchor.inputs.container_drop_ev_cents,
        Some(preview.ev_per_open_cents),
        "fundamental case EV must delegate to the shared container odds helper"
    );
    assert_eq!(
        case_anchor.container_drop_ev_cents,
        Some(preview.ev_per_open_cents)
    );
    assert!(case_anchor.inputs.container_cost_cents > 0);
    assert!(case_anchor.inputs.key_cost_cents > 0);
    assert_eq!(
        case_anchor.inputs.container_rtp_bps,
        engine::valuation::mul_div_sat(
            preview.ev_per_open_cents,
            10_000,
            case_anchor.inputs.container_cost_cents.max(1)
        )
    );

    let key_anchor = compute_fundamental_anchor(&world, KEY_SKU);
    assert_anchor_bounds(&key_anchor);
    assert!(key_anchor.inputs.container_drop_ev_cents.is_none());

    let sticker_anchor = compute_fundamental_anchor(&world, STICKER);
    assert_anchor_bounds(&sticker_anchor);
    let sticker_value = world.sku_fvm_cents(STICKER).max(1);
    assert!(sticker_anchor.sticker_uplift_cents > 0);
    assert_eq!(
        sticker_anchor.sticker_uplift_cents,
        sticker_single_slot_uplift_cents(&world, STICKER, sticker_value)
    );
    assert!(
        sticker_anchor.sticker_uplift_cents
            <= engine::valuation::mul_div_sat(sticker_value, 9_000, 10_000)
    );
    assert_eq!(
        sticker_anchor.inputs.sticker_tier_rate_bps,
        engine::items::stickers::sticker_tier_rate_bps(&world, STICKER)
    );

    let skin_anchor = compute_fundamental_anchor(&world, SKIN);
    assert_anchor_bounds(&skin_anchor);
    let reference = skin_anchor.inputs.market_reference_cents;
    assert_eq!(
        skin_anchor.inputs.intrinsic_expected_value_cents,
        expected_intrinsic_sku_value_cents(&world.catalog, &world.rules.crafting, SKIN, reference)
            .expect("intrinsic")
    );

    let tradeup_anchor = compute_fundamental_anchor(&world, CONSUMER_VERTIGO);
    assert_anchor_bounds(&tradeup_anchor);
    assert_eq!(
        tradeup_anchor.inputs.trade_up_required_inputs,
        Some(world.rules.crafting.trade_up.standard_inputs)
    );
    let output_ev = tradeup_anchor
        .trade_up_output_ev_cents
        .expect("trade-up output EV");
    assert!(output_ev > 0);
    assert_eq!(
        output_ev,
        tradeup_anchor
            .inputs
            .trade_up_output_ev_cents
            .unwrap_or_default()
    );

    let rotation = current_rotation_index(&world);
    let offers = armory_offers(&world, rotation);
    let offer = offers.first().expect("armory offer");
    let armory_anchor = compute_fundamental_anchor(&world, &offer.sku);
    assert_anchor_bounds(&armory_anchor);
    assert!(armory_anchor.inputs.armory_pass_cost_cents > 0);
    assert!(
        armory_anchor.inputs.armory_credit_value_cents > 0,
        "pass price must imply a positive credit value"
    );
    assert_eq!(
        armory_anchor.armory_redemption_cost_cents,
        Some(
            i64::try_from(offer.cost_credits)
                .unwrap_or(0)
                .saturating_mul(armory_anchor.inputs.armory_credit_value_cents)
        )
    );
    assert_eq!(
        armory_credit_cost_for_sku(&world, &offer.sku),
        Some(offer.cost_credits)
    );
    // A retail-sellable SKU not in the current rotation must not synthesize
    // an Armory production component/cost.
    let non_offer_sku = [KEY_SKU, STICKER, CASE_SKU, SKIN, CONSUMER_VERTIGO]
        .into_iter()
        .find(|sku| !offers.iter().any(|offer| offer.sku == *sku))
        .expect("known non-offer sku");
    assert!(armory_credit_cost_for_sku(&world, non_offer_sku).is_none());
    let non_offer_anchor = compute_fundamental_anchor(&world, non_offer_sku);
    assert_anchor_bounds(&non_offer_anchor);
    assert!(non_offer_anchor.armory_redemption_cost_cents.is_none());
    assert!(non_offer_anchor.inputs.armory_offer_cost_credits.is_none());
    assert!(
        non_offer_anchor.inputs.trade_up_weight_bps == 0
            || non_offer_anchor.inputs.trade_up_output_ev_cents.is_some()
            || non_offer_anchor.inputs.sticker_uplift_cents > 0,
        "trade-up weight must come only from real trade-up/sticker production"
    );

    // Pure computation is deterministic and never mutates the world.
    assert_eq!(
        fundamental_inputs(&world, CASE_SKU),
        case_anchor.inputs,
        "world and free helpers agree"
    );
    assert_eq!(compute_fundamental_anchor(&world, CASE_SKU), case_anchor);
    assert_eq!(world.revision, market_before);
    let _: FundamentalInputs = case_anchor.inputs.clone();

    // Bounded scan across a sample of every catalog shape.
    let sample: Vec<String> = world
        .catalog
        .skus
        .keys()
        .take(48)
        .cloned()
        .chain([
            CASE_SKU.to_string(),
            KEYLESS_SKU.to_string(),
            KEY_SKU.to_string(),
            STICKER.to_string(),
            SKIN.to_string(),
            CONSUMER_VERTIGO.to_string(),
        ])
        .collect();
    for sku in sample {
        let anchor = compute_fundamental_anchor(&world, &sku);
        assert_anchor_bounds(&anchor);
    }
    // Unknown SKUs still return a finite positive bounded anchor.
    let unknown = compute_fundamental_anchor(&world, "unknown-sku");
    assert!(unknown.anchor_cents > 0);
    assert!(unknown.anchor_cents <= 2);
}

#[test]
fn container_open_and_bulk_wire_ledger_outcomes_and_fundamentals() {
    let (mut world, profile) = setup("ContainerFundamentals");
    world
        .mint_stack(&profile, CASE_SKU, 4, 400, "test", None, None)
        .expect("cases");
    world
        .mint_stack(&profile, KEY_SKU, 4, 400, "test", None, None)
        .expect("keys");
    let container = world
        .catalog
        .container_by_sku(CASE_SKU)
        .cloned()
        .expect("container");
    let case_before = world.supply_float_view(CASE_SKU);
    let key_before = world.supply_float_view(KEY_SKU);
    let summary_before = world.supply_ledger_summary();
    let case_anchor_before = compute_fundamental_anchor(&world, CASE_SKU);

    let result = world
        .open_containers(
            &profile,
            &ContainerOpenRequest {
                sku: CASE_SKU.to_string(),
                qty: Some(2),
                all_possible: None,
            },
            T0,
        )
        .expect("open containers");
    assert_eq!(result.opened_qty, 2);
    assert_eq!(result.results.len(), 2);
    world
        .validate_supply_ledger()
        .expect("ledger valid after open");
    let case_after = world.supply_float_view(CASE_SKU);
    let key_after = world.supply_float_view(KEY_SKU);
    assert_eq!(case_after.minted_units, case_before.minted_units);
    assert_eq!(case_after.burned_units, case_before.burned_units + 2);
    assert_eq!(case_after.live_units, case_before.live_units - 2);
    assert_eq!(key_after.burned_units, key_before.burned_units + 2);
    assert_eq!(key_after.live_units, key_before.live_units - 2);
    let summary_after = world.supply_ledger_summary();
    assert_eq!(summary_after.minted_units, summary_before.minted_units + 2);
    assert_eq!(summary_after.burned_units, summary_before.burned_units + 4);
    assert_eq!(summary_after.live_units, summary_before.live_units - 2);
    assert_eq!(
        summary_after.minted_units - summary_after.burned_units,
        summary_after.live_units
    );

    let valid_bases: Vec<&str> = container
        .drop_table
        .iter()
        .filter(|row| world.is_sku_tradable(&row.target_sku))
        .map(|row| row.target_base_id.as_str())
        .collect();
    for outcome in &result.results {
        assert!(
            valid_bases.contains(&outcome.base_id.as_str()),
            "outcome {} base {} is not a catalog-odds outcome",
            outcome.sku,
            outcome.base_id
        );
        let meta = world
            .catalog
            .sku(&outcome.sku)
            .expect("outcome catalog sku");
        assert_eq!(meta.base_id, outcome.base_id);
        if outcome.stat_trak {
            assert!(container.drop_table.iter().any(|row| {
                row.target_base_id == outcome.base_id
                    && row.stat_trak_chance_bps > 0
                    && row.stat_trak_sku.is_some()
            }));
        }
    }

    // Sparse fundamental flows reflect burns/mints and change the anchor.
    let case_flow = world.fundamental_flow(CASE_SKU).expect("case flow");
    assert_eq!(case_flow.burned_units, 2);
    assert_eq!(case_flow.minted_units, 0);
    let key_flow = world.fundamental_flow(KEY_SKU).expect("key flow");
    assert_eq!(key_flow.burned_units, 2);
    let mut outcome_flow_units = 0u64;
    for outcome in &result.results {
        if let Some(flow) = world.fundamental_flow(&outcome.sku) {
            outcome_flow_units = outcome_flow_units.saturating_add(flow.minted_units);
        }
    }
    assert_eq!(outcome_flow_units, 2);
    assert!(world.fundamental_pressure_bps(CASE_SKU) > 0);
    assert!(world.fundamental_pressure_bps(KEY_SKU) > 0);
    for outcome in &result.results {
        assert!(world.fundamental_pressure_bps(&outcome.sku) < 0);
    }
    let case_anchor_after = compute_fundamental_anchor(&world, CASE_SKU);
    assert_eq!(case_anchor_after.inputs.flow_burned_units, 2);
    assert_eq!(
        case_anchor_after.inputs.supply_live_units,
        case_after.live_units
    );
    assert_ne!(
        case_anchor_after.anchor_cents, case_anchor_before.anchor_cents,
        "before={case_anchor_before:?} after={case_anchor_after:?}"
    );

    // Deterministic bulk opening: same seed/state yields identical outcomes.
    let (mut world_a, profile_a) = setup("BulkDeterminism");
    let (mut world_b, profile_b) = setup("BulkDeterminism");
    for (world, profile) in [(&mut world_a, &profile_a), (&mut world_b, &profile_b)] {
        world
            .mint_stack(profile, KEYLESS_SKU, 3, 300, "test", None, None)
            .expect("capsules");
    }
    let open = |world: &mut World, profile: &str| {
        world
            .open_containers(
                profile,
                &ContainerOpenRequest {
                    sku: KEYLESS_SKU.to_string(),
                    qty: Some(2),
                    all_possible: None,
                },
                T0,
            )
            .expect("bulk open")
    };
    let result_a = open(&mut world_a, &profile_a);
    let result_b = open(&mut world_b, &profile_b);
    let skus_a: Vec<String> = result_a.results.iter().map(|row| row.sku.clone()).collect();
    let skus_b: Vec<String> = result_b.results.iter().map(|row| row.sku.clone()).collect();
    assert_eq!(skus_a, skus_b);
    assert_eq!(world_a.supply_ledger, world_b.supply_ledger);
    assert_eq!(world_a.fundamentals, world_b.fundamentals);
    world_a.validate_supply_ledger().expect("ledger valid");
    world_b.validate_supply_ledger().expect("ledger valid");
}

#[test]
fn trade_up_5_and_10_wire_burns_mints_and_legal_outputs() {
    // Standard 10-input contract.
    let (mut world, profile) = setup("TradeUpFundamentals");
    let inputs: Vec<String> = (0..10)
        .map(|_| mint_unique(&mut world, &profile, CONSUMER_VERTIGO, 500_000))
        .collect();
    let anchor_before = compute_fundamental_anchor(&world, CONSUMER_VERTIGO);
    assert_eq!(anchor_before.inputs.trade_up_required_inputs, Some(10));
    assert!(anchor_before.trade_up_output_ev_cents.unwrap_or(0) > 0);
    assert!(anchor_before.inputs.trade_up_parity_bps > 0);
    let summary_before = world.supply_ledger_summary();
    let result = world
        .execute_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: inputs.clone(),
            },
            T0,
        )
        .expect("standard trade-up");
    world
        .validate_supply_ledger()
        .expect("ledger valid after trade-up");
    for id in &inputs {
        assert!(!world.inventory.instances.contains_key(id));
    }
    let summary_after = world.supply_ledger_summary();
    assert_eq!(summary_after.minted_units, summary_before.minted_units + 1);
    assert_eq!(summary_after.burned_units, summary_before.burned_units + 10);
    assert_eq!(summary_after.live_units, summary_before.live_units - 9);
    assert_eq!(
        world
            .fundamental_flow(CONSUMER_VERTIGO)
            .expect("input flow")
            .burned_units,
        10
    );
    assert_eq!(
        world
            .fundamental_flow(&result.output_sku)
            .expect("output flow")
            .minted_units,
        1
    );
    assert!(world.fundamental_pressure_bps(CONSUMER_VERTIGO) > 0);
    assert!(world.fundamental_pressure_bps(&result.output_sku) < 0);
    let output_instance = world
        .instance(&result.output_instance_id)
        .expect("output instance");
    let output_meta = world
        .catalog
        .sku(&output_instance.sku)
        .expect("output meta");
    assert!(!output_meta.stackable);
    assert!(
        !matches!(
            output_meta.category.as_str(),
            "knives" | "gloves" | "agents"
        ),
        "standard trade-up must not output knives/gloves/agents"
    );

    // Covert 5-input contract.
    let (mut world, profile) = setup("CovertTradeUp");
    let inputs: Vec<String> = (0..5)
        .map(|_| mint_unique(&mut world, &profile, COVERT_NORMAL, 400_000))
        .collect();
    let anchor = compute_fundamental_anchor(&world, COVERT_NORMAL);
    assert_eq!(anchor.inputs.trade_up_required_inputs, Some(5));
    assert!(anchor.trade_up_output_ev_cents.unwrap_or(0) > 0);
    let summary_before = world.supply_ledger_summary();
    let result = world
        .execute_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: inputs.clone(),
            },
            T0,
        )
        .expect("covert trade-up");
    world
        .validate_supply_ledger()
        .expect("ledger valid after covert trade-up");
    let summary_after = world.supply_ledger_summary();
    assert_eq!(summary_after.minted_units, summary_before.minted_units + 1);
    assert_eq!(summary_after.burned_units, summary_before.burned_units + 5);
    let output_meta = world
        .catalog
        .sku(&result.output_sku)
        .expect("covert output meta");
    assert!(matches!(output_meta.category.as_str(), "knives" | "gloves"));
    assert!(!output_meta.stackable);

    // Unknown instance id rejected.
    assert!(
        world
            .preview_trade_up(
                &profile,
                &TradeUpRequest {
                    instance_ids: vec!["missing".to_string()],
                }
            )
            .is_err()
    );
    // Actual knife and glove instances are rejected as trade-up inputs (the
    // agent category is stackable/non-skin and therefore rejected as well).
    let knife_id = mint_unique(&mut world, &profile, KNIFE, 100_000);
    let knife_err = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: vec![knife_id],
            },
        )
        .expect_err("knife input must be rejected");
    assert_eq!(knife_err.code(), "invalid_trade_up");
    let glove_sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| {
            meta.category == "gloves" && !meta.stackable && meta.min_float_micro.is_some()
        })
        .map(|(sku, _)| sku.clone())
        .expect("glove sku");
    let glove_id = mint_unique(&mut world, &profile, &glove_sku, 100_000);
    let glove_err = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: vec![glove_id],
            },
        )
        .expect_err("glove input must be rejected");
    assert_eq!(glove_err.code(), "invalid_trade_up");
}

#[test]
fn sticker_craft_scrape_and_armory_preserve_ledger_and_value_legality() {
    let (mut world, profile) = setup("StickerArmoryLedger");
    let skin_id = mint_unique(&mut world, &profile, SKIN, 100_000);
    world
        .mint_stack(&profile, STICKER, 5, 500, "test", None, None)
        .expect("stickers");
    let base_ref = world.sku_fvm_cents(SKIN).max(1);
    let before = world.supply_float_view(STICKER);
    let request = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER.to_string(),
            qty: 2,
        }],
    };
    let result = world
        .apply_sticker_craft(&profile, &skin_id, &request, T0)
        .expect("craft");
    assert_eq!(result.applied_qty, 2);
    assert_eq!(result.slots_used, 2);
    world
        .validate_supply_ledger()
        .expect("ledger valid after sticker craft");
    let after = world.supply_float_view(STICKER);
    assert_eq!(after.burned_units, before.burned_units + 2);
    assert_eq!(after.live_units, before.live_units - 2);
    assert_eq!(
        world
            .fundamental_flow(STICKER)
            .expect("sticker flow")
            .burned_units,
        2
    );
    assert!(world.fundamental_pressure_bps(STICKER) > 0);
    let instance = world.instance(&skin_id).expect("skin");
    let value_after_craft = engine::vault::instance_value_cents(&world, instance);
    let uplift = sticker_uplift_cents(&world, instance, base_ref);
    assert!(uplift > 0);
    assert!(
        value_after_craft
            <= engine::valuation::mul_div_sat(base_ref, 20_000, 10_000)
                + engine::valuation::mul_div_sat(result.sticker_cost_basis_cents, 10_000, 10_000)
    );
    // Fill the remaining three slots and verify five-slot saturation.
    let fill = StickerCraftRequest {
        stickers: vec![StickerLineRequest {
            sku: STICKER.to_string(),
            qty: 3,
        }],
    };
    let filled = world
        .apply_sticker_craft(&profile, &skin_id, &fill, T0 + 1)
        .expect("fill five slots");
    assert_eq!(filled.slots_used, 5);
    let sixth_err = world
        .preview_sticker_craft(
            &profile,
            &skin_id,
            &StickerCraftRequest {
                stickers: vec![StickerLineRequest {
                    sku: STICKER.to_string(),
                    qty: 1,
                }],
            },
        )
        .expect_err("sixth sticker slot must be rejected");
    assert_eq!(sixth_err.code(), "invalid_sticker_craft");
    let value_before_scrape =
        engine::vault::instance_value_cents(&world, world.instance(&skin_id).expect("full skin"));
    let burned_after_craft = world.supply_float_view(STICKER).burned_units;
    let skin_flow_before_scrape = world.fundamental_flow(SKIN).cloned().unwrap_or_default();
    let scrape = world
        .scrape_sticker(
            &profile,
            &skin_id,
            &StickerScrapeRequest { slot: 0 },
            T0 + 2,
        )
        .expect("scrape");
    assert_eq!(scrape.slots_used, 4);
    assert_eq!(
        world.supply_float_view(STICKER).burned_units,
        burned_after_craft
    );
    let skin_flow_after_scrape = world.fundamental_flow(SKIN).expect("scrape flow");
    assert_eq!(
        skin_flow_after_scrape.demand_events,
        skin_flow_before_scrape.demand_events + 1
    );
    assert!(
        skin_flow_after_scrape.notional_cents > skin_flow_before_scrape.notional_cents,
        "scrape must record a non-ledger demand/notional event"
    );
    world
        .validate_supply_ledger()
        .expect("ledger valid after scrape");
    let instance_after_scrape = world.instance(&skin_id).expect("skin after scrape");
    assert!(
        engine::vault::instance_value_cents(&world, instance_after_scrape) <= value_before_scrape
    );
    // Knives have zero sticker slots and remain ineligible.
    let knife_id = mint_unique(&mut world, &profile, KNIFE, 100_000);
    let knife_err = world
        .preview_sticker_craft(
            &profile,
            &knife_id,
            &StickerCraftRequest {
                stickers: vec![StickerLineRequest {
                    sku: STICKER.to_string(),
                    qty: 1,
                }],
            },
        )
        .expect_err("knife sticker craft must fail");
    assert_eq!(knife_err.code(), "invalid_sticker_craft");

    // Armory pass purchase debits Vault balance and grants one pass; XP earns
    // credits; redemption consumes exact credits and mints via ledger hooks.
    let vault_before = world.venue_balance(&profile, Wallet::Vault);
    let pass_price = world.rules.armory.pass_price_cents;
    let pass = buy_armory_pass(&mut world, &profile, T0).expect("buy pass");
    assert_eq!(pass_price, world.rules.armory.pass_price_cents);
    assert!(!pass.completed);
    assert!(pass.id.starts_with("apass_"));
    assert_eq!(
        world
            .armory_state_for(&profile)
            .map_or(0, engine::progression::PlayerArmoryState::active_pass_count),
        1
    );
    assert_eq!(
        world.venue_balance(&profile, Wallet::Vault),
        vault_before - pass_price
    );
    let xp_target = u64::from(pass_xp_target(&world));
    earn_profile_xp(&mut world, &profile, "test_event", xp_target, T0);
    let credits = world.armory_credits_for(&profile);
    assert!(credits > 0, "pass XP must grant armory credits");
    let rotation = current_rotation_index(&world);
    let offer = armory_offers(&world, rotation)
        .into_iter()
        .find(|offer| i64::try_from(offer.cost_credits).unwrap_or(i64::MAX) <= credits)
        .expect("affordable armory offer");
    let armory_anchor = compute_fundamental_anchor(&world, &offer.sku);
    assert_anchor_bounds(&armory_anchor);
    assert_eq!(
        armory_anchor.inputs.armory_offer_cost_credits,
        Some(offer.cost_credits)
    );
    let offer_before = world.supply_float_view(&offer.sku);
    let redeemed = redeem_armory_offer(&mut world, &profile, &offer.id, T0).expect("redeem");
    assert_eq!(
        world.armory_credits_for(&profile),
        credits - i64::try_from(offer.cost_credits).unwrap_or(i64::MAX)
    );
    assert_eq!(redeemed.offer.id, offer.id);
    world
        .validate_supply_ledger()
        .expect("ledger valid after armory redemption");
    let offer_after = world.supply_float_view(&offer.sku);
    assert_eq!(
        offer_after.minted_units,
        offer_before.minted_units + offer.qty
    );
    assert_eq!(
        world
            .fundamental_flow(&offer.sku)
            .expect("armory flow")
            .minted_units,
        offer.qty
    );
    assert!(world.fundamental_pressure_bps(&offer.sku) < 0);
}

#[test]
fn supply_chain_failures_are_atomic_across_ledger_and_inventory() {
    reset_full_inventory_rollback_clone_count();
    // Container open: key burn fails after container validation -> neither the
    // container stack nor the ledger may change.
    let (mut world, profile) = setup("ContainerAtomic");
    world
        .mint_stack(&profile, CASE_SKU, 2, 200, "test", None, None)
        .expect("cases");
    world
        .mint_stack(&profile, KEY_SKU, 2, 200, "test", None, None)
        .expect("keys");
    {
        let entry = world
            .supply_ledger
            .skus
            .get_mut(KEY_SKU)
            .expect("key ledger entry");
        entry.player_units = 0;
    }
    let ledger_before = world.supply_ledger.clone();
    let case_before = stack_qty(&world, &profile, CASE_SKU);
    let key_before = stack_qty(&world, &profile, KEY_SKU);
    let err = world
        .open_containers(
            &profile,
            &ContainerOpenRequest {
                sku: CASE_SKU.to_string(),
                qty: Some(1),
                all_possible: None,
            },
            T0,
        )
        .expect_err("corrupt key ledger must fail opening");
    assert_eq!(err.code(), "invalid_qty");
    assert_eq!(world.supply_ledger, ledger_before);
    assert_eq!(stack_qty(&world, &profile, CASE_SKU), case_before);
    assert_eq!(stack_qty(&world, &profile, KEY_SKU), key_before);
    assert_eq!(world.supply_float_view(CASE_SKU).burned_units, 0);

    // Container output mint failure after input consumption rolls back the
    // consumed stacks, ledger, MIB buffer and flow state atomically.
    let (mut world, profile) = setup("ContainerMintAtomic");
    world
        .mint_stack(&profile, CASE_SKU, 1, 100, "test", None, None)
        .expect("case");
    world
        .mint_stack(&profile, KEY_SKU, 1, 100, "test", None, None)
        .expect("key");
    let mut probe = world.clone();
    let probe_result = probe
        .open_containers(
            &profile,
            &ContainerOpenRequest {
                sku: CASE_SKU.to_string(),
                qty: Some(1),
                all_possible: None,
            },
            T0,
        )
        .expect("probe open");
    for outcome in &probe_result.results {
        let entry = world
            .supply_ledger
            .skus
            .entry(outcome.sku.clone())
            .or_default();
        entry.minted_units = u64::MAX;
    }
    let ledger_before = world.supply_ledger.clone();
    let inventory_before = world.inventory.clone();
    let mib_before = world.mib.clone();
    let flows_before = world.fundamentals.clone();
    let serial_before = world.vault.next_open_serial;
    let err = world
        .open_containers(
            &profile,
            &ContainerOpenRequest {
                sku: CASE_SKU.to_string(),
                qty: Some(1),
                all_possible: None,
            },
            T0,
        )
        .expect_err("overflowing output mint must fail opening");
    assert_eq!(err.code(), "invalid_qty");
    assert_eq!(world.supply_ledger, ledger_before);
    assert_eq!(world.inventory, inventory_before);
    assert_eq!(world.mib, mib_before);
    assert_eq!(world.fundamentals, flows_before);
    assert_eq!(stack_qty(&world, &profile, CASE_SKU), 1);
    assert_eq!(stack_qty(&world, &profile, KEY_SKU), 1);
    assert_eq!(world.vault.next_open_serial, serial_before);

    // Trade-up: output mint failure after input burns must roll back inputs and
    // the ledger atomically.
    let (mut world, profile) = setup("TradeUpAtomic");
    let inputs: Vec<String> = (0..10)
        .map(|_| mint_unique(&mut world, &profile, CONSUMER_VERTIGO, 500_000))
        .collect();
    let preview = world
        .preview_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: inputs.clone(),
            },
        )
        .expect("preview");
    for output in &preview.possible_outputs {
        let entry = world
            .supply_ledger
            .skus
            .entry(output.sku.clone())
            .or_default();
        entry.minted_units = u64::MAX;
    }
    let ledger_before = world.supply_ledger.clone();
    let inventory_before = world.inventory.clone();
    let flows_before = world.fundamentals.clone();
    let serial_before = world.vault.next_tradeup_serial;
    let err = world
        .execute_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: inputs.clone(),
            },
            T0,
        )
        .expect_err("output mint overflow must fail trade-up");
    assert_eq!(err.code(), "invalid_qty");
    assert_eq!(world.supply_ledger, ledger_before);
    assert_eq!(world.inventory, inventory_before);
    assert_eq!(world.fundamentals, flows_before);
    assert_eq!(world.vault.next_tradeup_serial, serial_before);
    for id in &inputs {
        assert!(world.inventory.instances.contains_key(id));
    }

    // Sticker craft: corrupt sticker ledger burn must not consume stacks or
    // mutate the instance.
    let (mut world, profile) = setup("StickerAtomic");
    let skin_id = mint_unique(&mut world, &profile, SKIN, 100_000);
    world
        .mint_stack(&profile, STICKER, 3, 300, "test", None, None)
        .expect("stickers");
    {
        let entry = world
            .supply_ledger
            .skus
            .get_mut(STICKER)
            .expect("sticker ledger entry");
        entry.player_units = 0;
    }
    let ledger_before = world.supply_ledger.clone();
    let inventory_before = world.inventory.clone();
    let flows_before = world.fundamentals.clone();
    let err = world
        .apply_sticker_craft(
            &profile,
            &skin_id,
            &StickerCraftRequest {
                stickers: vec![StickerLineRequest {
                    sku: STICKER.to_string(),
                    qty: 1,
                }],
            },
            T0,
        )
        .expect_err("corrupt sticker ledger must fail craft");
    assert_eq!(err.code(), "invalid_qty");
    assert_eq!(world.supply_ledger, ledger_before);
    assert_eq!(world.inventory, inventory_before);
    assert_eq!(world.fundamentals, flows_before);

    // Armory redemption: mint failure must not spend credits or mutate state.
    let (mut world, profile) = setup("ArmoryAtomic");
    grant_armory_credits(&mut world, &profile, 500, "test", T0);
    let rotation = current_rotation_index(&world);
    let offer = armory_offers(&world, rotation)
        .into_iter()
        .next()
        .expect("armory offer");
    {
        let entry = world
            .supply_ledger
            .skus
            .entry(offer.sku.clone())
            .or_default();
        entry.minted_units = u64::MAX;
    }
    let credits_before = world.armory_credits_for(&profile);
    let ledger_before = world.supply_ledger.clone();
    let inventory_before = world.inventory.clone();
    let flows_before = world.fundamentals.clone();
    let err = redeem_armory_offer(&mut world, &profile, &offer.id, T0)
        .expect_err("overflowing reward mint must fail redemption");
    assert_eq!(err.code(), "invalid_qty");
    assert_eq!(world.armory_credits_for(&profile), credits_before);
    assert_eq!(world.supply_ledger, ledger_before);
    assert_eq!(world.inventory, inventory_before);
    assert_eq!(world.fundamentals, flows_before);
    assert_eq!(
        full_inventory_rollback_clone_count(),
        0,
        "supply-chain rollback paths must use targeted undo records, not full inventory clones"
    );
}

#[test]
fn fundamentals_update_prices_fvm_deterministically_and_hydrate_sparsely() {
    let (mut action_world, action_profile) = setup("ActionDynamics");
    let (mut control_world, control_profile) = setup("ActionDynamics");
    for (world, profile) in [
        (&mut action_world, &action_profile),
        (&mut control_world, &control_profile),
    ] {
        world
            .mint_stack(profile, CASE_SKU, 1, 200, "test", None, None)
            .expect("case");
        world
            .mint_stack(profile, KEY_SKU, 1, 100, "test", None, None)
            .expect("key");
    }
    assert_eq!(action_world.fundamentals, control_world.fundamentals);
    assert!(action_world.fundamentals.is_empty());
    assert!(
        action_world
            .to_snapshot_value()
            .expect("snapshot")
            .get("fundamentals")
            .is_none(),
        "empty sparse fundamentals must be omitted from snapshots"
    );
    let opened = action_world
        .open_containers(
            &action_profile,
            &ContainerOpenRequest {
                sku: CASE_SKU.to_string(),
                qty: Some(1),
                all_possible: None,
            },
            T0,
        )
        .expect("open");
    let outcome_sku = opened.results[0].sku.clone();
    assert!(
        action_world
            .to_snapshot_value()
            .expect("snapshot")
            .get("fundamentals")
            .is_some(),
        "non-empty sparse fundamentals must be persisted"
    );
    // Both worlds advance identically; only fundamental pressure differs.
    for _ in 0..24 {
        action_world.advance_ticks(1);
        control_world.advance_ticks(1);
    }
    let case_action = action_world
        .derived_market_state(CASE_SKU)
        .expect("action case derived");
    let case_control = control_world
        .derived_market_state(CASE_SKU)
        .expect("control case derived");
    let case_quote_action = action_world.quote(CASE_SKU, None).expect("action quote");
    let case_quote_control = control_world.quote(CASE_SKU, None).expect("control quote");
    assert!(
        case_action.reference_cents >= case_control.reference_cents,
        "burned container supply pressure must not lower reference"
    );
    assert!(case_quote_action.reference_price_cents >= case_quote_control.reference_price_cents);
    let outcome_action = action_world
        .derived_market_state(&outcome_sku)
        .expect("action outcome derived");
    let outcome_control = control_world
        .derived_market_state(&outcome_sku)
        .expect("control outcome derived");
    assert!(
        outcome_action.reference_cents <= outcome_control.reference_cents,
        "minted outcome abundance pressure must not raise reference"
    );
    assert!(
        case_action.reference_cents != case_control.reference_cents
            || outcome_action.reference_cents != outcome_control.reference_cents,
        "fundamental flows must move derived prices coherently"
    );
    let action_anchor = action_world.fundamental_anchor(CASE_SKU);
    let control_anchor = control_world.fundamental_anchor(CASE_SKU);
    assert_ne!(action_anchor.anchor_cents, control_anchor.anchor_cents);
    assert_eq!(
        action_world.fundamental_anchor(CASE_SKU),
        action_world.fundamental_anchor(CASE_SKU)
    );

    // Snapshot hydration preserves sparse flow state and ledger validity.
    action_world
        .validate_supply_ledger()
        .expect("action ledger valid");
    let encoded = action_world.to_snapshot_value().expect("snapshot");
    let mut loaded = World::from_snapshot_value(encoded).expect("decode");
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    loaded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    loaded
        .validate_supply_ledger()
        .expect("hydrated ledger valid");
    assert_eq!(loaded.fundamentals, action_world.fundamentals);
    assert_eq!(
        loaded.fundamental_anchor(CASE_SKU),
        action_world.fundamental_anchor(CASE_SKU)
    );
}

#[test]
fn game_prizes_mint_ledger_and_fundamental_flows_without_arbitrage() {
    let (mut world, profile) = setup("GamePrizeFlows");
    let meta = world.catalog.sku(SKIN).cloned().expect("skin meta");
    let reference = meta.seed_price_cents.max(1);
    world
        .market
        .pricebook_references
        .insert(SKIN.to_string(), reference);
    assert_eq!(
        world_usable_reference_price_cents(&world, SKIN),
        Some(reference)
    );
    let balances_before = world.profile(&profile).expect("profile").balances;
    let ledger_before = world.ledger.len();
    let fees_before = world.vault.house.treasury.fees_cents;
    let before = world.supply_float_view(SKIN);
    let outcome = mint_exact_sku_prize_prepared(
        &mut world,
        &profile,
        SKIN,
        100,
        "game_prize_test",
        "game_prize",
        "test prize",
        None,
        true,
        Some(RolledPrizeAttrs {
            float_micro: meta.min_float_micro.unwrap_or(0),
            pattern_seed: 7,
        }),
    )
    .expect("mint prize");
    world
        .validate_supply_ledger()
        .expect("ledger valid after prize mint");
    let after = world.supply_float_view(SKIN);
    assert_eq!(after.minted_units, before.minted_units + 1);
    let flow = world.fundamental_flow(SKIN).expect("prize flow");
    assert_eq!(flow.minted_units, 1);
    assert_eq!(flow.burned_units, 0);
    assert_eq!(flow.notional_cents, outcome.estimated_value_cents);
    assert!(world.fundamental_pressure_bps(SKIN) < 0);
    assert!(outcome.estimated_value_cents > 0);
    let expected_intrinsic =
        expected_intrinsic_sku_value_cents(&world.catalog, &world.rules.crafting, SKIN, reference)
            .expect("intrinsic");
    assert!(expected_intrinsic > 0);
    let anchor = world.fundamental_anchor(SKIN);
    assert_anchor_bounds(&anchor);
    // No arbitrage: minting a prize mints an item only; wallets, fees, money
    // ledger and flow notional do not create free cash or double-count value.
    assert_eq!(
        world.profile(&profile).expect("profile").balances,
        balances_before
    );
    assert_eq!(world.ledger.len(), ledger_before);
    assert_eq!(world.vault.house.treasury.fees_cents, fees_before);
    assert_eq!(anchor.inputs.flow_minted_units, 1);
    assert_eq!(anchor.inputs.flow_burned_units, 0);
}

#[test]
fn fundamentals_disabled_config_is_market_only_and_records_no_sparse_state() {
    let (mut world, profile) = setup("DisabledFundamentals");
    world.rules.simulation.fundamentals.enabled = false;
    let anchor = compute_fundamental_anchor(&world, CONSUMER_VERTIGO);
    assert_eq!(anchor.anchor_cents, anchor.market_fvm_cents);
    assert_eq!(anchor.fundamental_value_cents, anchor.market_fvm_cents);
    assert_eq!(anchor.dev_from_market_bps, 0);
    assert_eq!(anchor.inputs.market_weight_bps, 10_000);
    assert_eq!(anchor.inputs.case_weight_bps, 0);
    assert_eq!(anchor.inputs.trade_up_weight_bps, 0);
    assert_eq!(anchor.inputs.scarcity_weight_bps, 0);
    assert!(anchor.container_drop_ev_cents.is_none());
    assert!(anchor.trade_up_output_ev_cents.is_none());
    assert_eq!(anchor.sticker_uplift_cents, 0);
    assert!(anchor.armory_redemption_cost_cents.is_none());
    assert_eq!(anchor.inputs.supply_live_units, 0);
    assert_eq!(anchor.inputs.supply_pressure_bps, 0);
    assert_eq!(anchor.inputs.flow_minted_units, 0);
    assert_eq!(anchor.inputs.flow_burned_units, 0);
    assert_eq!(fundamental_inputs(&world, CONSUMER_VERTIGO), anchor.inputs);
    assert!(world.fundamentals.is_empty());
    assert!(
        world
            .to_snapshot_value()
            .expect("snapshot")
            .get("fundamentals")
            .is_none()
    );

    world
        .mint_stack(&profile, CASE_SKU, 1, 100, "test", None, None)
        .expect("case");
    world
        .mint_stack(&profile, KEY_SKU, 1, 100, "test", None, None)
        .expect("key");
    let opened = world
        .open_containers(
            &profile,
            &ContainerOpenRequest {
                sku: CASE_SKU.to_string(),
                qty: Some(1),
                all_possible: None,
            },
            T0,
        )
        .expect("open while disabled");
    let outcome_sku = opened.results[0].sku.clone();
    world
        .validate_supply_ledger()
        .expect("ledger valid while disabled");
    assert!(world.fundamentals.is_empty());
    assert!(world.fundamental_flow(CASE_SKU).is_none());
    assert!(world.fundamental_flow(KEY_SKU).is_none());
    assert!(world.fundamental_flow(&outcome_sku).is_none());
    assert_eq!(world.fundamental_pressure_bps(CASE_SKU), 0);
    assert_eq!(world.fundamental_pressure_bps(&outcome_sku), 0);
    let after = compute_fundamental_anchor(&world, CASE_SKU);
    assert_eq!(after.anchor_cents, after.market_fvm_cents);
    assert_eq!(after.inputs.market_weight_bps, 10_000);
    assert!(
        world
            .to_snapshot_value()
            .expect("snapshot")
            .get("fundamentals")
            .is_none(),
        "disabled fundamentals must leave snapshot state clean"
    );
}

#[test]
fn fundamental_anchor_uses_indexed_trade_up_lookup_without_catalog_scans() {
    reset_catalog_fallback_scan_count();
    let (world, _profile) = setup("IndexedFundamentals");
    let skins: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| {
            !meta.stackable
                && meta.min_float_micro.is_some()
                && !matches!(meta.category.as_str(), "knives" | "gloves" | "agents")
        })
        .take(64)
        .map(|(sku, _)| sku.clone())
        .collect();
    assert!(
        skins.len() >= 8,
        "expected a representative unique skin sample"
    );
    let mut saw_trade_up = false;
    for sku in &skins {
        let anchor = compute_fundamental_anchor(&world, sku);
        assert_anchor_bounds(&anchor);
        saw_trade_up |= anchor.trade_up_output_ev_cents.is_some();
    }
    assert!(saw_trade_up, "sample must exercise trade-up anchor parity");
    assert_eq!(
        catalog_fallback_scan_count(),
        0,
        "fundamental anchors must use precomputed catalog indexes, not full scans"
    );
}

#[test]
fn lazy_baseline_capacity_counts_as_future_supply_not_scarcity() {
    let (world, _profile) = setup("LazyBaselineSign");
    let base_anchor = world.fundamental_anchor(SKIN);
    let live = world
        .supply_ledger
        .sku_supply(SKIN)
        .map_or(0, engine::inventory::SkuSupply::live_units);
    let mut planned = world.clone();
    let baseline = live.saturating_add(1_000).max(1);
    let entry = planned
        .supply_ledger
        .skus
        .entry(SKIN.to_string())
        .or_default();
    entry.lazy_house_issued_units = baseline;
    entry.lazy_issuance = Some(LazyHouseIssuance {
        seed: world.seed,
        version: engine::inventory::SUPPLY_LEDGER_VERSION,
        baseline_units: baseline,
    });
    planned
        .validate_supply_ledger()
        .expect("lazy baseline plan ledger valid");
    let plan_anchor = planned.fundamental_anchor(SKIN);
    assert_eq!(plan_anchor.inputs.supply_lazy_baseline_units, baseline);
    assert_eq!(plan_anchor.inputs.supply_pressure_bps, 0);
    assert!(
        plan_anchor.inputs.supply_scarcity_bps <= base_anchor.inputs.supply_scarcity_bps,
        "unmaterialized future house capacity must not increase scarcity"
    );
    assert!(plan_anchor.anchor_cents <= base_anchor.anchor_cents);
}

#[test]
fn quote_and_container_ev_rtp_remain_unchanged_after_wiring() {
    let (mut world, profile) = setup("EvParity");
    world
        .mint_stack(&profile, CASE_SKU, 2, 200, "test", None, None)
        .expect("cases");
    world
        .mint_stack(&profile, KEY_SKU, 2, 200, "test", None, None)
        .expect("keys");
    let preview = world
        .preview_container_open(
            &profile,
            &ContainerOpenRequest {
                sku: CASE_SKU.to_string(),
                qty: Some(1),
                all_possible: None,
            },
        )
        .expect("preview");
    let odds_sum: i64 = preview.odds.iter().map(|row| row.probability_bps).sum();
    assert_eq!(odds_sum, 10_000);
    let weighted: i64 = preview
        .odds
        .iter()
        .map(|row| {
            let expected = match row.estimated_stat_trak_value_cents {
                Some(st) if row.stat_trak_chance_bps > 0 => {
                    let chance = row.stat_trak_chance_bps.clamp(0, 10_000);
                    engine::valuation::mul_div_sat(
                        row.estimated_value_cents,
                        10_000 - chance,
                        10_000,
                    )
                    .saturating_add(engine::valuation::mul_div_sat(st, chance, 10_000))
                }
                _ => row.estimated_value_cents,
            };
            engine::valuation::mul_div_sat(expected, row.probability_bps.clamp(0, 10_000), 10_000)
        })
        .fold(0i64, i64::saturating_add);
    assert_eq!(preview.ev_per_open_cents, weighted);
    let anchor = world.fundamental_anchor(CASE_SKU);
    assert_eq!(anchor.inputs.container_drop_ev_cents, Some(weighted));
    let quote = sku_quote(&world, CASE_SKU, Some(&profile)).expect("quote");
    assert!(quote.sale_cents > 0);
    assert!(quote.buyback_cents.unwrap_or(0) < quote.sale_cents);
}
