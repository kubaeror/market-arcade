//! T41b supply accounting integration tests: ledger-backed Vault stock,
//! venue/item mint/burn/transfer wiring, real float read models and hydration.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::Difficulty;
use engine::items::{
    ContainerOpenRequest, StickerCraftRequest, StickerLineRequest, StickerScrapeRequest,
    TradeUpRequest,
};
use engine::lots::CreateBundleRequest;
use engine::market::requests::OrderRequest;
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR,
    instance_quote, sku_quote,
};
use engine::venues::StackLine;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STICKER: &str = "sticker-34_stack";
const STICKER_B: &str = "sticker-31_stack";
const KNIFE: &str = "skin-d4d2d91dc87b_fn_normal";
const SKIN: &str = "skin-24736fc09703_fn_normal";
const CASE_SKU: &str = "crate-4669_stack";
const KEY_SKU: &str = "key-1385_stack";
const TRADEUP_SKU: &str = "skin-93c8e6d94f2a_fn_normal";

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

fn assert_partition(view: &engine::inventory::SkuSupplyFloatView) {
    assert_eq!(view.minted_units - view.burned_units, view.live_units);
    assert_eq!(
        view.player_units + view.agent_units + view.house_units + view.venue_units,
        view.live_units
    );
    assert!(view.unique_units <= view.live_units);
}

fn test_order(
    kind: &str,
    side: &str,
    sku: &str,
    price_cents: Option<i64>,
    qty: i64,
    ids: Option<Vec<String>>,
) -> OrderRequest {
    let mut request = OrderRequest {
        kind: kind.into(),
        side: side.into(),
        sku: sku.into(),
        price_cents,
        qty,
        instance_ids: ids,
        ..OrderRequest::default()
    };
    if kind == "market" {
        if side == "buy" {
            request.max_price_per_unit_cents = price_cents;
        } else {
            request.min_price_per_unit_cents = price_cents;
        }
        request.price_cents = None;
    }
    request
}

#[test]
fn fresh_world_and_vault_flows_match_storage_and_ledger_exactly() {
    let (mut world, profile) = setup("Ledger Trader");
    let stack_quote = sku_quote(&world, STICKER, Some(&profile)).expect("stack quote");
    let stack_view_before = world.supply_float_view(STICKER);
    assert_partition(&stack_view_before);
    let stack_minted = stack_view_before.minted_units;
    let stack_burned = stack_view_before.burned_units;
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(2),
            expected_unit_price_cents: Some(stack_quote.sale_cents),
        }],
        expected_total_cents: Some(stack_quote.sale_cents.saturating_mul(2)),
        accept_changed: false,
    };
    world
        .execute_checkout(&profile, &request, T0)
        .expect("stack checkout");
    world
        .validate_supply_ledger()
        .expect("ledger valid after stack checkout");
    let stack_after = world.supply_float_view(STICKER);
    assert_partition(&stack_after);
    assert_eq!(stack_after.minted_units, stack_minted);
    assert_eq!(stack_after.burned_units, stack_burned);
    assert_eq!(stack_after.live_units, stack_view_before.live_units);
    assert_eq!(stack_after.house_units, stack_view_before.house_units - 2);
    assert_eq!(stack_after.player_units, stack_view_before.player_units + 2);
    assert_eq!(stack_after.float_units, stack_view_before.float_units + 2);

    let offer = world
        .vault_available_offer_instances(KNIFE)
        .into_iter()
        .next()
        .expect("house unique offer");
    let unique_view_before = world.supply_float_view(KNIFE);
    let unique_quote = instance_quote(&world, &offer, Some(&profile)).expect("unique quote");
    let unique_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(offer.id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: Some(unique_quote.sale_cents),
        }],
        expected_total_cents: Some(unique_quote.sale_cents),
        accept_changed: false,
    };
    let bought = world
        .execute_checkout(&profile, &unique_request, T0)
        .expect("unique checkout");
    assert_eq!(bought.purchased_instances, vec![offer.id.clone()]);
    world
        .validate_supply_ledger()
        .expect("ledger valid after unique checkout");
    let unique_after = world.supply_float_view(KNIFE);
    assert_partition(&unique_after);
    assert_eq!(unique_after.minted_units, unique_view_before.minted_units);
    assert_eq!(unique_after.burned_units, unique_view_before.burned_units);
    assert_eq!(unique_after.unique_units, unique_view_before.unique_units);
    assert_eq!(unique_after.house_units, unique_view_before.house_units - 1);
    assert_eq!(
        unique_after.player_units,
        unique_view_before.player_units + 1
    );
    let crossed = world.instance(&offer.id).expect("transferred instance");
    assert_eq!(crossed.owner_id, profile);

    // Buyback moves the same units back player -> house through ledger
    // transfers (no mint/burn) and updates real float.
    let buyback = BuybackRequest {
        items: vec![
            BuybackLineRequest {
                instance_id: None,
                sku: Some(STICKER.to_string()),
                qty: Some(1),
                stack_id: None,
            },
            BuybackLineRequest {
                instance_id: Some(offer.id.clone()),
                sku: None,
                qty: Some(1),
                stack_id: None,
            },
        ],
    };
    world
        .execute_buyback(&profile, &buyback, T0 + 1)
        .expect("buyback");
    world
        .validate_supply_ledger()
        .expect("ledger valid after buyback");
    let stack_final = world.supply_float_view(STICKER);
    assert_eq!(stack_final.minted_units, stack_minted);
    assert_eq!(stack_final.burned_units, stack_burned);
    assert_eq!(stack_final.house_units, stack_view_before.house_units - 1);
    assert_eq!(stack_final.float_units, stack_view_before.float_units + 1);
    let unique_final = world.supply_float_view(KNIFE);
    assert_eq!(unique_final.minted_units, unique_view_before.minted_units);
    assert_eq!(unique_final.unique_units, unique_view_before.unique_units);
    assert_eq!(unique_final.house_units, unique_view_before.house_units);
    assert_eq!(unique_final.player_units, unique_view_before.player_units);
    assert_eq!(
        world.instance(&offer.id).expect("returned house").owner_id,
        HOUSE_RETAIL_ACTOR
    );

    // Snapshot/hydration roundtrip preserves and validates ledger state.
    let encoded = world.to_snapshot_value().expect("snapshot value");
    let mut loaded = World::from_snapshot_value(encoded).expect("snapshot decode");
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    loaded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    loaded
        .validate_supply_ledger()
        .expect("hydrated ledger matches storage");
    assert_eq!(loaded.supply_ledger, world.supply_ledger);
    assert_eq!(
        loaded.sim_float_estimate(STICKER),
        world.sim_float_estimate(STICKER)
    );
}

#[test]
fn container_open_burns_inputs_and_mints_outputs_with_exact_ledger_deltas() {
    let (mut world, profile) = setup("Ledger Opener");
    world
        .mint_stack(&profile, CASE_SKU, 2, 200, "test_owned", None, None)
        .expect("cases");
    world
        .mint_stack(&profile, KEY_SKU, 2, 200, "test_owned", None, None)
        .expect("keys");
    world
        .validate_supply_ledger()
        .expect("ledger valid after mint");
    let summary_before = world.supply_ledger_summary();
    let case_before = world.supply_float_view(CASE_SKU);
    let key_before = world.supply_float_view(KEY_SKU);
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
    world
        .validate_supply_ledger()
        .expect("ledger valid after container open");
    let case_after = world.supply_float_view(CASE_SKU);
    assert_eq!(case_after.minted_units, case_before.minted_units);
    assert_eq!(case_after.burned_units, case_before.burned_units + 2);
    assert_eq!(case_after.live_units, case_before.live_units - 2);
    assert_eq!(case_after.player_units, case_before.player_units - 2);
    let key_after = world.supply_float_view(KEY_SKU);
    assert_eq!(key_after.burned_units, key_before.burned_units + 2);
    assert_eq!(key_after.live_units, key_before.live_units - 2);
    let summary_after = world.supply_ledger_summary();
    assert_eq!(summary_after.minted_units, summary_before.minted_units + 2);
    assert_eq!(summary_after.burned_units, summary_before.burned_units + 4);
    assert_eq!(summary_after.live_units, summary_before.live_units + 2 - 4);
    assert_eq!(
        summary_after.minted_units - summary_after.burned_units,
        summary_after.live_units
    );
}

#[test]
fn sticker_craft_burns_consumed_stickers_and_scrape_keeps_ledger_consistent() {
    let (mut world, profile) = setup("Ledger Crafter");
    let skin_id = world
        .mint_instance(&profile, SKIN, 100_000, None, None, 100, "test", None, None)
        .expect("skin");
    world
        .mint_stack(&profile, STICKER, 2, 200, "test", None, None)
        .expect("sticker a");
    world
        .mint_stack(&profile, STICKER_B, 1, 100, "test", None, None)
        .expect("sticker b");
    let before_a = world.supply_float_view(STICKER);
    let before_b = world.supply_float_view(STICKER_B);
    let request = StickerCraftRequest {
        stickers: vec![
            StickerLineRequest {
                sku: STICKER.to_string(),
                qty: 2,
            },
            StickerLineRequest {
                sku: STICKER_B.to_string(),
                qty: 1,
            },
        ],
    };
    let result = world
        .apply_sticker_craft(&profile, &skin_id, &request, T0)
        .expect("apply stickers");
    assert_eq!(result.applied_qty, 3);
    world
        .validate_supply_ledger()
        .expect("ledger valid after sticker craft");
    let after_a = world.supply_float_view(STICKER);
    let after_b = world.supply_float_view(STICKER_B);
    assert_eq!(after_a.burned_units, before_a.burned_units + 2);
    assert_eq!(after_a.live_units, before_a.live_units - 2);
    assert_eq!(after_b.burned_units, before_b.burned_units + 1);
    assert_eq!(after_b.live_units, before_b.live_units - 1);
    let burned_before_scrape = after_a.burned_units;
    world
        .scrape_sticker(
            &profile,
            &skin_id,
            &StickerScrapeRequest { slot: 0 },
            T0 + 1,
        )
        .expect("scrape");
    // Applied stickers were already accounted as burned at craft time; scrape
    // destroys an applied attribute without double-burning inventory units.
    assert_eq!(
        world.supply_float_view(STICKER).burned_units,
        burned_before_scrape
    );
    world
        .validate_supply_ledger()
        .expect("ledger valid after sticker scrape");
}

#[test]
fn trade_up_burns_inputs_mints_output_and_preserves_partition() {
    let (mut world, profile) = setup("Ledger Alchemy");
    let ids: Vec<String> = (0..10)
        .map(|_| {
            world
                .mint_instance(
                    &profile,
                    TRADEUP_SKU,
                    100_000,
                    None,
                    None,
                    100,
                    "test",
                    None,
                    None,
                )
                .expect("input")
        })
        .collect();
    let summary_before = world.supply_ledger_summary();
    let result = world
        .execute_trade_up(
            &profile,
            &TradeUpRequest {
                instance_ids: ids.clone(),
            },
            T0,
        )
        .expect("trade up");
    world
        .validate_supply_ledger()
        .expect("ledger valid after trade-up");
    let input_after = world.supply_float_view(TRADEUP_SKU);
    // Ten inputs consumed/burned; outputs may include a TRADEUP_SKU outcome,
    // so assert net burn/live change via summary conservation and partition.
    assert_eq!(
        input_after.minted_units - input_after.burned_units,
        input_after.live_units
    );
    let summary_after = world.supply_ledger_summary();
    assert_eq!(
        summary_after.minted_units,
        summary_before.minted_units + 1,
        "one output instance minted"
    );
    assert_eq!(
        summary_after.burned_units,
        summary_before.burned_units + 10,
        "ten input instances burned"
    );
    assert_eq!(summary_after.live_units, summary_before.live_units - 9);
    let output = world
        .instance(&result.output_instance_id)
        .expect("output instance");
    assert_eq!(output.owner_id, profile);
}

#[test]
fn bundle_lot_escrow_cancel_and_profile_delete_burn_ledger_units() {
    let (mut world, profile) = setup("Ledger Lot");
    world
        .mint_stack(&profile, STICKER, 5, 500, "test", None, None)
        .expect("stack");
    let instance_id = world
        .mint_instance(
            &profile, KNIFE, 100_000, None, None, 100, "test", None, None,
        )
        .expect("unique");
    let summary_after_mint = world.supply_ledger_summary();
    let lot = world
        .create_bundle_lot(
            &profile,
            &CreateBundleRequest {
                instances: vec![instance_id.clone()],
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 2,
                }],
                price_cents: 1_000,
                duration_days: 2,
                title: "Ledger bundle".to_string(),
                description: "Ledger escrow".to_string(),
            },
            T0,
        )
        .expect("lot");
    world
        .validate_supply_ledger()
        .expect("ledger valid while lot escrow holds units");
    let escrow = world.supply_float_view(STICKER);
    assert_eq!(escrow.escrowed_units, 2);
    assert_eq!(world.supply_float_view(KNIFE).escrowed_units, 1);
    let summary_escrow = world.supply_ledger_summary();
    assert_eq!(summary_escrow.live_units, summary_after_mint.live_units);
    assert_eq!(summary_escrow.escrowed_units, 3);
    world.cancel_lot(&profile, &lot.id, T0).expect("cancel lot");
    world
        .validate_supply_ledger()
        .expect("ledger valid after lot cancel");
    assert_eq!(world.supply_float_view(STICKER).escrowed_units, 0);
    assert_eq!(world.supply_float_view(KNIFE).escrowed_units, 0);

    // Profile delete purges inventory and burns the owned units in the ledger.
    let before_delete = world.supply_ledger_summary();
    world.delete_profile(&profile, T0).expect("delete profile");
    world
        .validate_supply_ledger()
        .expect("ledger valid after profile purge");
    let after_delete = world.supply_ledger_summary();
    assert_eq!(after_delete.minted_units, before_delete.minted_units);
    assert_eq!(
        after_delete.burned_units,
        before_delete.burned_units + 1 + 5
    );
    assert_eq!(after_delete.live_units, before_delete.live_units - 6);
}

#[test]
fn market_order_fill_and_cancel_transfer_conserve_ledger_buckets() {
    let (mut world, alice) = setup("Ledger Market Alice");
    let bob = world
        .create_profile("Ledger Market Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    for profile in [&alice, &bob] {
        world
            .profile_mut(profile)
            .expect("profile")
            .balances
            .market_cents = 50_000_000;
    }
    world.adjust_actor_cash("bot:buyer", 100_000);
    let instance_id = world
        .mint_instance(&alice, KNIFE, 100_000, None, None, 100, "test", None, None)
        .expect("unique");
    world
        .mint_stack(&alice, STICKER, 3, 300, "test", None, None)
        .expect("stack");
    let unique_before = world.supply_float_view(KNIFE);
    let stack_before = world.supply_float_view(STICKER);

    let ask = world
        .place_order(
            &alice,
            &test_order(
                "limit",
                "sell",
                KNIFE,
                Some(1_000),
                1,
                Some(vec![instance_id.clone()]),
            ),
            T0,
        )
        .expect("unique ask");
    assert_eq!(world.supply_float_view(KNIFE).escrowed_units, 1);
    world
        .validate_supply_ledger()
        .expect("ledger valid with unique escrow");

    let bot_buy = world
        .place_order(
            "bot:buyer",
            &test_order("limit", "buy", KNIFE, Some(1_500), 1, None),
            T0,
        )
        .expect("bot buys unique");
    assert_eq!(bot_buy.trades.len(), 1);
    assert_eq!(
        world.instance(&instance_id).expect("sold").owner_id,
        "bot:buyer"
    );
    world
        .validate_supply_ledger()
        .expect("ledger valid after unique fill");
    let unique_after = world.supply_float_view(KNIFE);
    assert_eq!(unique_after.minted_units, unique_before.minted_units);
    assert_eq!(unique_after.unique_units, unique_before.unique_units);
    assert_eq!(unique_after.live_units, unique_before.live_units);
    assert_eq!(unique_after.player_units, unique_before.player_units - 1);
    assert_eq!(unique_after.agent_units, unique_before.agent_units + 1);
    assert_eq!(unique_after.escrowed_units, 0);
    assert_eq!(
        world
            .order_view_by_id(&ask.order.id)
            .expect("unique ask")
            .status,
        engine::market::state::OrderStatus::Filled
    );

    let stack_ask = world
        .place_order(
            &alice,
            &test_order("limit", "sell", STICKER, Some(100), 2, None),
            T0,
        )
        .expect("stack ask");
    assert_eq!(world.supply_float_view(STICKER).escrowed_units, 2);
    let bot_stack_buy = world
        .place_order(
            "bot:buyer",
            &test_order("market", "buy", STICKER, Some(100), 1, None),
            T0,
        )
        .expect("bot buys stack");
    assert_eq!(bot_stack_buy.trades.len(), 1);
    world
        .validate_supply_ledger()
        .expect("ledger valid after stack fill");
    let stack_after = world.supply_float_view(STICKER);
    assert_eq!(stack_after.minted_units, stack_before.minted_units);
    assert_eq!(stack_after.live_units, stack_before.live_units);
    assert_eq!(stack_after.player_units, stack_before.player_units - 1);
    assert_eq!(stack_after.agent_units, stack_before.agent_units + 1);
    // Cancel the remaining resting stack ask: escrow returns to player stock.
    world
        .cancel_order(&alice, &stack_ask.order.id, T0 + 1)
        .expect("cancel residual ask");
    world
        .validate_supply_ledger()
        .expect("ledger valid after order cancel");
    let stack_cancelled = world.supply_float_view(STICKER);
    assert_eq!(stack_cancelled.minted_units, stack_before.minted_units);
    assert_eq!(stack_cancelled.live_units, stack_before.live_units);
    assert_eq!(stack_cancelled.escrowed_units, 0);
    assert_eq!(stack_cancelled.player_units, stack_before.player_units - 1);
    assert_eq!(stack_cancelled.agent_units, stack_before.agent_units + 1);
}

#[test]
fn contacts_float_share_uses_ledger_float_instead_of_proxy_constants() {
    use engine::progression::contacts::profile_max_float_share_bps;

    let (mut world, alice) = setup("Ledger Share Alice");
    let bob = world
        .create_profile("Ledger Share Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    world
        .mint_stack(&alice, STICKER, 1, 100, "test", None, None)
        .expect("alice stack");
    world
        .mint_stack(&bob, STICKER, 4, 400, "test", None, None)
        .expect("bob stack");
    let view = world.supply_float_view(STICKER);
    assert!(view.float_units >= 5);
    let expected = |units: u64| {
        let denom = view.float_units.max(units).max(1);
        engine::valuation::mul_div_sat(
            i64::try_from(units).unwrap_or(i64::MAX),
            10_000,
            i64::try_from(denom).unwrap_or(i64::MAX),
        )
        .clamp(0, 10_000)
    };
    assert_eq!(profile_max_float_share_bps(&world, &alice), expected(1));
    assert_eq!(profile_max_float_share_bps(&world, &bob), expected(4));
    assert_ne!(
        profile_max_float_share_bps(&world, &bob),
        4 * 10_000 / 500,
        "ledger float replaces the old 500-copy proxy"
    );
    // Holding one unit of a ledger float of 1 is a 100% share (old proxy
    // would have reported 20 bps for a stackable).
    let unique = KNIFE;
    let carol = world
        .create_profile("Ledger Share Carol", Difficulty::Standard, None, T0)
        .expect("carol")
        .id;
    world
        .mint_instance(&carol, unique, 100_000, None, None, 100, "test", None, None)
        .expect("carol unique");
    let unique_view = world.supply_float_view(unique);
    let unique_denom = unique_view.float_units.max(1);
    assert_eq!(
        profile_max_float_share_bps(&world, &carol),
        engine::valuation::mul_div_sat(1, 10_000, i64::try_from(unique_denom).unwrap_or(i64::MAX))
            .clamp(0, 10_000)
    );
}

#[test]
fn stack_checkout_and_buyback_ledger_failures_are_atomic() {
    // Checkout stack failure: ledger transfer validation fails before any cash
    // debit or source stack removal.
    let (mut world, profile) = setup("Atomic Checkout");
    let quote = sku_quote(&world, STICKER, Some(&profile)).expect("quote");
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(1),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: Some(quote.sale_cents),
        accept_changed: false,
    };
    world
        .supply_ledger
        .skus
        .get_mut(STICKER)
        .expect("ledger stock")
        .house_units = 0;
    let before_checkout = world.clone();
    let err = world
        .execute_checkout(&profile, &request, T0)
        .expect_err("corrupted house ledger rejects checkout");
    assert!(matches!(err, engine::WorldError::InvalidQty(_)), "{err:?}");
    assert_eq!(world, before_checkout, "checkout failure mutates nothing");
    world
        .validate_supply_ledger()
        .expect_err("fixture ledger corruption remains unchanged");

    // Buyback stack failure: ledger transfer validation fails before reserve /
    // balance payout or player stack removal.
    let (mut world, profile) = setup("Atomic Buyback");
    world
        .mint_stack(&profile, STICKER, 2, 200, "test_owned", None, None)
        .expect("player stack");
    let buyback = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    world
        .supply_ledger
        .skus
        .get_mut(STICKER)
        .expect("ledger stock")
        .player_units = 0;
    let before_buyback = world.clone();
    let err = world
        .execute_buyback(&profile, &buyback, T0)
        .expect_err("corrupted player ledger rejects buyback");
    assert!(matches!(err, engine::WorldError::InvalidQty(_)), "{err:?}");
    assert_eq!(world, before_buyback, "buyback failure mutates nothing");
}

#[test]
fn bounded_randomized_vault_operations_preserve_partition_and_validation() {
    let (mut world, alice) = setup("Ledger Random Alice");
    let bob = world
        .create_profile("Ledger Random Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    for profile in [&alice, &bob] {
        world
            .profile_mut(profile)
            .expect("profile")
            .balances
            .vault_cents = 500_000_000;
    }
    let mut state = 0x9E37_79B9_7F4A_7C15_u64;
    for step in 0..32_u64 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let actor = if step % 2 == 0 { &alice } else { &bob };
        match (state >> 33) % 4 {
            0 => {
                let qty = 1 + ((state >> 24) % 3);
                world
                    .mint_stack(actor, STICKER, qty, 100, "test_random", None, None)
                    .expect("mint stack");
            }
            1 => {
                world
                    .mint_instance(
                        actor,
                        KNIFE,
                        100_000,
                        None,
                        None,
                        100,
                        "test_random",
                        None,
                        None,
                    )
                    .expect("mint instance");
            }
            2 => {
                let buyback = BuybackRequest {
                    items: vec![BuybackLineRequest {
                        instance_id: None,
                        sku: Some(STICKER.to_string()),
                        qty: Some(1),
                        stack_id: None,
                    }],
                };
                let _ =
                    world.execute_buyback(actor, &buyback, T0 + i64::try_from(step).unwrap_or(0));
            }
            _ => {
                let quote = sku_quote(&world, STICKER, Some(actor)).expect("quote");
                let request = CheckoutRequest {
                    items: vec![CheckoutLineRequest {
                        instance_id: None,
                        sku: Some(STICKER.to_string()),
                        qty: Some(1),
                        expected_unit_price_cents: Some(quote.sale_cents),
                    }],
                    expected_total_cents: Some(quote.sale_cents),
                    accept_changed: false,
                };
                let _ =
                    world.execute_checkout(actor, &request, T0 + i64::try_from(step).unwrap_or(0));
            }
        }
        world
            .validate_supply_ledger()
            .expect("random operations keep ledger/storage partition valid");
        let view = world.supply_float_view(STICKER);
        assert_eq!(view.minted_units - view.burned_units, view.live_units);
        assert_eq!(
            view.player_units + view.agent_units + view.house_units + view.venue_units,
            view.live_units
        );
    }
    let summary = world.supply_ledger_summary();
    assert_eq!(
        summary.minted_units - summary.burned_units,
        summary.live_units
    );
}

#[test]
fn float_estimate_uses_real_ledger_counts_and_storage_flags() {
    let (mut world, profile) = setup("Ledger Float");
    let instance_id = world
        .mint_instance(
            &profile, KNIFE, 100_000, None, None, 100, "test", None, None,
        )
        .expect("unique");
    world
        .mint_stack(&profile, STICKER, 4, 400, "test", None, None)
        .expect("stack");
    let estimate = world.sim_float_estimate(STICKER);
    let view = world.supply_float_view(STICKER);
    assert_eq!(estimate.estimated_float_units, view.float_units);
    assert_eq!(estimate.estimated_float_units, estimate.float_units);
    assert_eq!(estimate.live_units, view.live_units);
    assert_eq!(estimate.player_units, view.player_units);
    assert_eq!(estimate.house_units, view.house_units);
    assert_eq!(estimate.minted_units, view.minted_units);
    assert_eq!(estimate.burned_units, view.burned_units);
    assert_eq!(estimate.unique_units, view.unique_units);
    // Unique instance is counted in ledger unique units and player units.
    let unique_view = world.supply_float_view(KNIFE);
    assert!(unique_view.unique_units >= 1);
    assert_eq!(
        world.instance(&instance_id).expect("instance").owner_id,
        profile
    );
    let all = world.supply_float_views_for_skus(&[STICKER.to_string(), KNIFE.to_string()]);
    assert_eq!(all.get(STICKER), Some(&view));
    assert_eq!(all.get(KNIFE), Some(&unique_view));
}

#[test]
fn selected_float_views_match_per_sku_views_with_duplicates_and_storage_flags() {
    let (mut world, profile) = setup("Flags Float");
    let locked_stack = world
        .mint_stack(&profile, STICKER, 3, 300, "test", None, None)
        .expect("stack");
    let collateral_stack = world
        .mint_stack(&profile, STICKER, 2, 200, "test", None, None)
        .expect("stack");
    {
        let stack = world
            .inventory
            .stacks
            .get_mut(&locked_stack)
            .expect("locked stack");
        stack.unlock_at_ms = Some(T0 + 60_000);
        stack.lock_kind = Some(domain::enums::LockKind::Purchase);
        stack.lock_scope = domain::enums::LockScope::Both;
    }
    world
        .inventory
        .stacks
        .get_mut(&collateral_stack)
        .expect("collateral stack")
        .collateral_id = Some("coll-1".to_string());
    let instance_id = world
        .mint_instance(
            &profile, KNIFE, 100_000, None, None, 100, "test", None, None,
        )
        .expect("instance");
    world
        .inventory
        .instances
        .get_mut(&instance_id)
        .expect("instance")
        .collateral_id = Some("coll-2".to_string());

    let skus = vec![
        STICKER.to_string(),
        KNIFE.to_string(),
        STICKER.to_string(),
        "unknown-sku".to_string(),
    ];
    let bulk = world.supply_float_views_for_skus(&skus);
    for sku in [STICKER, KNIFE, "unknown-sku"] {
        assert_eq!(
            bulk.get(sku),
            Some(&world.supply_float_view(sku)),
            "bulk view mismatch for {sku}"
        );
    }
    let flags = world.supply_storage_flag_map();
    let (escrow, lock, coll) = flags.get(STICKER).copied().unwrap_or((0, 0, 0));
    assert!(lock >= 3 && coll >= 2);
    assert_eq!(
        world.supply_float_view_with_flags(STICKER, escrow, lock, coll),
        world.supply_float_view(STICKER)
    );
}
