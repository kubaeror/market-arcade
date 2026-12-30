//! VAULT730 checkout revalidation/conflict handling, buyback flows, ledger,
//! tape prints, locks, cost basis and typed availability errors.

#![allow(clippy::too_many_lines)]

mod common;

use domain::enums::{Difficulty, Venue};
use engine::ledger::LedgerKind;
use engine::mib::MibSignal;
use engine::tape::TapeFilter;
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR,
    instance_quote, sku_quote,
};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STICKER: &str = "sticker-34_stack";
const CHEAP: &str = "skin-24736fc09703_fn_normal";
const KNIFE: &str = "skin-d4d2d91dc87b_fn_normal";

fn setup() -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile("Alice", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn house_instance_id(world: &World, sku: &str) -> String {
    world
        .inventory
        .instances
        .values()
        .find(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR && instance.sku == sku)
        .map(|instance| instance.id.clone())
        .expect("house instance")
}

fn checkout_request(
    world: &World,
    profile: &str,
    sku: &str,
    qty: u64,
    instance_id: Option<&str>,
) -> CheckoutRequest {
    let quote = engine::vault::sku_quote(world, sku, Some(profile)).expect("quote");
    CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: instance_id.map(str::to_string),
            sku: if instance_id.is_some() {
                None
            } else {
                Some(sku.to_string())
            },
            qty: Some(qty),
            expected_unit_price_cents: Some(quote.sale_cents),
        }],
        expected_total_cents: None,
        accept_changed: false,
    }
}

#[test]
fn checkout_preview_execute_updates_balance_stock_ledger_tape_and_locks() {
    let (mut world, alice) = setup();
    let stock_before = world.vault_stock_units(STICKER);
    let balance_before = world.profile(&alice).expect("profile").balances.vault_cents;
    let request = checkout_request(&world, &alice, STICKER, 2, None);
    let preview = world.preview_checkout(&alice, &request).expect("preview");
    assert!(preview.all_available);
    assert!(preview.changed_lines.is_empty());
    assert_eq!(preview.item_count, 2);
    assert!(preview.total_cents > 0);
    assert!(preview.sufficient);
    let preview_total = preview.total_cents;
    let request = CheckoutRequest {
        expected_total_cents: Some(preview_total),
        ..request
    };
    let result = world
        .execute_checkout(&alice, &request, T0)
        .expect("checkout");
    assert_eq!(result.total_cents, preview_total);
    assert_eq!(
        world.profile(&alice).expect("profile").balances.vault_cents,
        balance_before - preview_total
    );
    assert_eq!(world.vault_stock_units(STICKER), stock_before - 2);
    assert_eq!(result.purchased_stacks.len(), 1);
    let stack_id = &result.purchased_stacks[0].stack_id;
    let stack = world
        .inventory
        .stacks
        .get(stack_id)
        .expect("bought stack")
        .clone();
    assert_eq!(stack.owner_id, alice);
    assert_eq!(stack.qty, 2);
    assert_eq!(stack.cost_basis_total_cents, preview_total);
    assert_eq!(stack.source, "vault");
    assert!(stack.unlock_at_ms.unwrap_or(0) > world.world_time_ms);
    assert_eq!(stack.lock_kind, Some(domain::enums::LockKind::Purchase));
    assert_eq!(stack.lock_scope, domain::enums::LockScope::Market);
    // Ledger, tape, reserve and MIB signals.
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == alice
            && entry.kind == LedgerKind::VaultPurchase
            && entry.amount_cents == -preview_total
    }));
    let tape = world.tape_query(&TapeFilter {
        venue: Some(Venue::VaultRetail),
        ..TapeFilter::default()
    });
    assert!(tape.total >= 1);
    assert_eq!(tape.items[0].buyer_id, alice);
    assert_eq!(tape.items[0].seller_id, HOUSE_RETAIL_ACTOR);
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        MibSignal::TapePrint {
            venue: Venue::VaultRetail,
            ..
        }
    )));
    assert!(world.vault.house.treasury.sales_cents >= preview_total);
    assert!(world.vault.house.treasury.reserve_cents >= preview_total);
}

#[test]
fn checkout_conflict_requires_explicit_acceptance_and_is_atomic() {
    let (mut world, alice) = setup();
    let quote = engine::vault::sku_quote(&world, STICKER, Some(&alice)).expect("quote");
    let mut request = checkout_request(&world, &alice, STICKER, 1, None);
    request.items[0].expected_unit_price_cents = Some(quote.sale_cents - 1);
    let balance_before = world.profile(&alice).expect("profile").balances.vault_cents;
    let stock_before = world.vault_stock_units(STICKER);
    let err = world
        .execute_checkout(&alice, &request, T0)
        .expect_err("conflict");
    match err {
        engine::WorldError::VaultCheckoutConflict {
            changed_lines,
            new_total_cents,
        } => {
            assert_eq!(new_total_cents, quote.sale_cents);
            assert!(
                changed_lines
                    .iter()
                    .any(|line| line.reason == "price_changed")
            );
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert_eq!(
        world.profile(&alice).expect("profile").balances.vault_cents,
        balance_before
    );
    assert_eq!(world.vault_stock_units(STICKER), stock_before);
    assert!(
        world
            .tape_query(&TapeFilter {
                venue: Some(Venue::VaultRetail),
                ..TapeFilter::default()
            })
            .items
            .is_empty()
    );
    // Explicit acceptance proceeds atomically.
    request.accept_changed = true;
    let result = world
        .execute_checkout(&alice, &request, T0)
        .expect("accepted checkout");
    assert_eq!(result.total_cents, quote.sale_cents);
    assert_eq!(world.vault_stock_units(STICKER), stock_before - 1);
}

#[test]
fn checkout_out_of_stock_insufficient_funds_promo_and_unique_instance() {
    let (mut world, alice) = setup();
    // Out of stock is reported without partial charge.
    let stock = world.vault_stock_units(STICKER);
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(stock + 1),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: true,
    };
    let preview = world.preview_checkout(&alice, &request).expect("preview");
    assert!(!preview.all_available);
    assert_eq!(preview.lines[0].reason.as_deref(), Some("out_of_stock"));
    let err = world
        .execute_checkout(&alice, &request, T0)
        .expect_err("oos");
    assert_eq!(err.code(), "vault_out_of_stock");

    // Insufficient funds on a hardcore profile trying to buy a knife instance.
    let poor = world
        .create_profile("Poor", Difficulty::Hardcore, None, T0)
        .expect("profile")
        .id;
    let knife_id = house_instance_id(&world, KNIFE);
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(knife_id),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: false,
    };
    let preview = world.preview_checkout(&poor, &request).expect("preview");
    assert!(!preview.sufficient);
    assert!(preview.shortfall_cents > 0);
    let err = world
        .execute_checkout(&poor, &request, T0)
        .expect_err("funds");
    assert_eq!(err.code(), "insufficient_funds");

    // Active promo price is applied and limited stock validated.
    let promo = world
        .create_vault_promo(
            STICKER,
            "clearance",
            3_000,
            1,
            world.world_time_ms,
            world.world_time_ms + 3_600_000,
        )
        .expect("promo");
    let too_many_request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(2),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: false,
    };
    let limited = world
        .preview_checkout(&alice, &too_many_request)
        .expect("promo limit preview");
    assert!(!limited.all_available);
    assert_eq!(limited.lines[0].reason.as_deref(), Some("promo_changed"));
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: false,
    };
    let preview = world.preview_checkout(&alice, &request).expect("preview");
    assert_eq!(
        preview.lines[0].promo_id.as_deref(),
        Some(promo.id.as_str())
    );
    assert_eq!(preview.lines[0].promo_discount_bps, Some(3_000));
    let promo_total = preview.total_cents;
    let result = world
        .execute_checkout(&alice, &request, T0)
        .expect("promo checkout");
    assert_eq!(result.total_cents, promo_total);
    assert!(
        world
            .vault
            .promos
            .iter()
            .find(|p| p.id == promo.id)
            .is_some_and(|p| p.qty_sold == 1)
    );
    // Once the limited promo stock is exhausted the normal price applies.
    let normal = world
        .preview_checkout(&alice, &request)
        .expect("normal preview");
    assert!(normal.lines[0].promo_id.is_none());
    assert!(normal.all_available);

    // Unique instance purchase transfers ownership, basis and purchase lock.
    let cheap_id = house_instance_id(&world, CHEAP);
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some(cheap_id.clone()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: true,
    };
    let preview = world.preview_checkout(&alice, &request).expect("preview");
    let result = world
        .execute_checkout(&alice, &request, T0)
        .expect("unique checkout");
    assert_eq!(result.purchased_instances, vec![cheap_id.clone()]);
    let instance = world
        .inventory
        .instances
        .get(&cheap_id)
        .expect("bought instance");
    assert_eq!(instance.owner_id, alice);
    assert_eq!(instance.cost_basis_cents, preview.total_cents);
    assert_eq!(instance.source, "vault");
    assert!(instance.is_locked(world.world_time_ms));
    assert_eq!(instance.lock_scope, domain::enums::LockScope::Market);
    assert!(!instance.is_escrowed());
}

fn reset_stock_for_buyback(world: &mut World, sku: &str) {
    world.vault.stock_units.insert(sku.to_string(), 0);
    if let Some(state) = world.vault.skus.get_mut(sku) {
        state.intake_state = engine::vault::IntakeState::Open;
        state.state_since_ms = world.world_time_ms;
    }
    let category = world
        .catalog
        .sku(sku)
        .map(|meta| meta.category.clone())
        .unwrap_or_default();
    let _ = world.refresh_vault_category_state(&category);
    world.vault.house.treasury.reserve_cents = world.vault.house.treasury.target_cents;
}

#[test]
fn buyback_moves_items_credits_vault_emits_tape_and_enforces_guards() {
    let (mut world, seller) = setup();
    world
        .mint_stack(&seller, STICKER, 4, 100, "test", None, None)
        .expect("stack");
    let knife_id = world
        .mint_instance(
            &seller,
            KNIFE,
            123_456,
            Some("fn".into()),
            Some("normal".into()),
            10_000,
            "test",
            None,
            None,
        )
        .expect("knife");
    reset_stock_for_buyback(&mut world, STICKER);
    reset_stock_for_buyback(&mut world, KNIFE);
    let balance_before = world
        .profile(&seller)
        .expect("profile")
        .balances
        .vault_cents;
    let reserve_before = world.vault_reserve_cents();
    let request = BuybackRequest {
        items: vec![
            BuybackLineRequest {
                instance_id: None,
                sku: Some(STICKER.to_string()),
                qty: Some(2),
                stack_id: None,
            },
            BuybackLineRequest {
                instance_id: Some(knife_id.clone()),
                sku: None,
                qty: Some(1),
                stack_id: None,
            },
        ],
    };
    let preview = world.preview_buyback(&seller, &request).expect("preview");
    assert_eq!(preview.item_count, 3);
    assert!(preview.total_cents > 0);
    let preview_total = preview.total_cents;
    let result = world
        .execute_buyback(&seller, &request, T0)
        .expect("buyback");
    assert_eq!(result.total_cents, preview_total);
    assert_eq!(
        world
            .profile(&seller)
            .expect("profile")
            .balances
            .vault_cents,
        balance_before + preview_total
    );
    assert_eq!(world.vault_reserve_cents(), reserve_before - preview_total);
    assert_eq!(world.vault_stock_units(STICKER), 2);
    assert_eq!(world.vault_stock_units(KNIFE), 1);
    assert_eq!(
        world
            .vault_effective_sku_state(STICKER)
            .buyback_pressure_bps,
        600
    );
    assert_eq!(
        world.vault_effective_sku_state(KNIFE).buyback_pressure_bps,
        300
    );
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|s| s.owner_id == seller && s.sku == STICKER)
            .map(|s| s.qty)
            .sum::<u64>(),
        2
    );
    let house_stack_qty: u64 = world
        .inventory
        .stacks
        .values()
        .filter(|s| s.owner_id == HOUSE_RETAIL_ACTOR && s.sku == STICKER)
        .map(|s| s.qty)
        .sum();
    assert!(house_stack_qty >= 2);
    let knife = world.inventory.instances.get(&knife_id).expect("knife");
    assert_eq!(knife.owner_id, HOUSE_RETAIL_ACTOR);
    assert_eq!(knife.source, "vault_buyback");
    assert_eq!(
        knife.lock_scope,
        domain::enums::LockScope::Market,
        "house-side buyback acquisition blocks Market only"
    );
    assert_eq!(knife.lock_kind, Some(domain::enums::LockKind::Purchase));
    assert!(
        knife
            .unlock_at_ms
            .is_some_and(|until| until > world.world_time_ms)
    );
    assert!(world.ledger.iter().any(|entry| {
        entry.profile_id == seller
            && entry.kind == LedgerKind::VaultBuyback
            && entry.amount_cents == preview_total
    }));
    let tape = world.tape_query(&TapeFilter {
        venue: Some(Venue::VaultBuyback),
        ..TapeFilter::default()
    });
    assert!(tape.total >= 2);
    assert!(tape.items.iter().all(|entry| entry.seller_id == seller));
    let quota = world.vault_quota_limits(&seller);
    assert_eq!(quota.used_units, 3);
    assert_eq!(quota.used_value_cents, preview_total);

    // Locked items are rejected.
    let locked_id = world
        .mint_instance(
            &seller,
            KNIFE,
            10_000,
            Some("fn".into()),
            Some("normal".into()),
            1_000,
            "test",
            Some(T0 + 5_000),
            Some(domain::enums::LockKind::Purchase),
        )
        .expect("locked");
    let locked_req = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(locked_id),
            sku: None,
            qty: None,
            stack_id: None,
        }],
    };
    let err = world
        .preview_buyback(&seller, &locked_req)
        .expect_err("locked");
    assert_eq!(err.code(), "item_locked");

    // Typed errors: intake full, reserve low and quota exceeded.
    world.vault.stock_units.insert(STICKER.to_string(), 0);
    {
        let state = world.vault.skus.get_mut(STICKER).expect("state");
        state.intake_state = engine::vault::IntakeState::Full;
        state.state_since_ms = T0;
    }
    let full_req = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let err = world.preview_buyback(&seller, &full_req).expect_err("full");
    assert_eq!(err.code(), "vault_intake_full");
    reset_stock_for_buyback(&mut world, STICKER);
    world.vault.house.treasury.reserve_cents = 0;
    let err = world
        .preview_buyback(&seller, &full_req)
        .expect_err("reserve");
    assert_eq!(err.code(), "vault_reserve_low");
    world.vault.house.treasury.reserve_cents = world.vault.house.treasury.target_cents;
    world.record_vault_quota(&seller, STICKER, 150, 500_000);
    let err = world
        .preview_buyback(&seller, &full_req)
        .expect_err("quota");
    assert_eq!(err.code(), "vault_quota_exceeded");
}

#[test]
fn multi_line_buyback_failure_is_atomic() {
    let (mut world, seller) = setup();
    world
        .mint_stack(&seller, STICKER, 3, 100, "test", None, None)
        .expect("stack");
    let knife_id = world
        .mint_instance(
            &seller,
            KNIFE,
            123_456,
            Some("fn".into()),
            Some("normal".into()),
            10_000,
            "test",
            None,
            None,
        )
        .expect("knife");
    let locked_id = world
        .mint_instance(
            &seller,
            KNIFE,
            200_000,
            Some("ft".into()),
            Some("normal".into()),
            2_000,
            "test",
            Some(T0 + 5_000),
            Some(domain::enums::LockKind::Purchase),
        )
        .expect("locked instance");
    reset_stock_for_buyback(&mut world, STICKER);
    reset_stock_for_buyback(&mut world, KNIFE);
    let balance_before = world
        .profile(&seller)
        .expect("profile")
        .balances
        .vault_cents;
    let reserve_before = world.vault_reserve_cents();
    let revision_before = world.revision;
    let ledger_len_before = world.ledger.len();
    let tape_before = world.tape_query(&TapeFilter::default()).total;
    let request = BuybackRequest {
        items: vec![
            BuybackLineRequest {
                instance_id: None,
                sku: Some(STICKER.to_string()),
                qty: Some(2),
                stack_id: None,
            },
            BuybackLineRequest {
                instance_id: Some(knife_id.clone()),
                sku: None,
                qty: Some(1),
                stack_id: None,
            },
            BuybackLineRequest {
                instance_id: Some(locked_id),
                sku: None,
                qty: None,
                stack_id: None,
            },
        ],
    };

    let err = world
        .execute_buyback(&seller, &request, T0)
        .expect_err("locked third line rejects the whole batch");
    assert_eq!(err.code(), "item_locked");
    assert_eq!(
        world
            .profile(&seller)
            .expect("profile")
            .balances
            .vault_cents,
        balance_before
    );
    assert_eq!(world.vault_reserve_cents(), reserve_before);
    assert_eq!(world.revision, revision_before);
    assert_eq!(world.ledger.len(), ledger_len_before);
    assert_eq!(world.tape_query(&TapeFilter::default()).total, tape_before);
    assert_eq!(world.vault_stock_units(STICKER), 0);
    assert_eq!(world.vault_stock_units(KNIFE), 0);
    assert_eq!(
        world
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == seller && stack.sku == STICKER)
            .map(|stack| stack.qty)
            .sum::<u64>(),
        3
    );
    let knife = world
        .inventory
        .instances
        .get(&knife_id)
        .expect("knife still owned");
    assert_eq!(knife.owner_id, seller);
    assert_eq!(knife.source, "test");
}

#[test]
fn buyback_never_pays_more_than_guarded_sale_price() {
    let (mut world, seller) = setup();
    let knife_id = world
        .mint_instance(
            &seller,
            KNIFE,
            100,
            Some("fn".into()),
            Some("normal".into()),
            1_000,
            "test",
            None,
            None,
        )
        .expect("knife");
    world.vault.house.treasury.reserve_cents = world.vault.house.treasury.target_cents;
    // Promo creation requires positive purchasable stock; create it before
    // resetting stock to zero for the buyback-guard fixture.
    let _ = world
        .create_vault_promo(
            KNIFE,
            "clearance",
            5_000,
            5,
            world.world_time_ms,
            world.world_time_ms + 3_600_000,
        )
        .expect("promo");
    reset_stock_for_buyback(&mut world, KNIFE);
    let instance = world
        .inventory
        .instances
        .get(&knife_id)
        .expect("instance")
        .clone();
    let iq = engine::vault::instance_quote(&world, &instance, Some(&seller)).expect("quote");
    if let Some(buyback) = iq.buyback_cents {
        let guard = engine::vault::buyback_guard_cap(iq.sale_cents, 300);
        assert!(buyback <= guard);
        assert!(buyback < iq.sale_cents);
    }
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(knife_id),
            sku: None,
            qty: None,
            stack_id: None,
        }],
    };
    if let Ok(preview) = world.preview_buyback(&seller, &request) {
        let sale = iq.sale_cents;
        assert!(preview.lines[0].unit_price_cents < sale);
        assert!(preview.lines[0].unit_price_cents <= engine::vault::buyback_guard_cap(sale, 300));
    }
}

#[test]
fn buyback_pressure_lowers_sale_and_next_quote_and_caps_on_bulk() {
    let (mut world, seller) = setup();
    world
        .mint_stack(&seller, STICKER, 12, 100, "test", None, None)
        .expect("sticker stack");
    let knife_id = world
        .mint_instance(
            &seller,
            KNIFE,
            123_456,
            Some("fn".into()),
            Some("normal".into()),
            10_000,
            "test",
            None,
            None,
        )
        .expect("knife");
    reset_stock_for_buyback(&mut world, STICKER);
    reset_stock_for_buyback(&mut world, KNIFE);
    let base_quote = sku_quote(&world, STICKER, Some(&seller)).expect("base quote");
    let base_sale = base_quote.sale_cents;
    let base_buyback = base_quote.buyback_cents.expect("base buyback");
    let one_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    world
        .execute_buyback(&seller, &one_request, T0)
        .expect("single buyback");
    assert_eq!(
        world
            .vault_effective_sku_state(STICKER)
            .buyback_pressure_bps,
        300
    );
    let after_single = sku_quote(&world, STICKER, Some(&seller)).expect("after single");
    assert!(after_single.sale_cents < base_sale);
    assert!(
        after_single
            .buyback_cents
            .is_some_and(|quote| quote < base_buyback)
    );
    let next_preview = world
        .preview_buyback(&seller, &one_request)
        .expect("next preview");
    assert!(next_preview.lines[0].unit_price_cents < base_buyback);

    // A 10-unit buyback adds per_unit × qty and clamps at the 3000 bps cap.
    let bulk_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(10),
            stack_id: None,
        }],
    };
    world
        .execute_buyback(&seller, &bulk_request, T0 + 1)
        .expect("bulk buyback");
    assert_eq!(
        world
            .vault_effective_sku_state(STICKER)
            .buyback_pressure_bps,
        3_000
    );

    // Unique instance buyback also adds pressure and drops its own quotes.
    let knife = world
        .inventory
        .instances
        .get(&knife_id)
        .expect("knife")
        .clone();
    let base_instance = instance_quote(&world, &knife, Some(&seller)).expect("instance base");
    let base_instance_sale = base_instance.sale_cents;
    let base_instance_buyback = base_instance.buyback_cents.expect("instance buyback");
    let instance_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: Some(knife_id.clone()),
            sku: None,
            qty: Some(1),
            stack_id: None,
        }],
    };
    world
        .execute_buyback(&seller, &instance_request, T0 + 2)
        .expect("instance buyback");
    assert_eq!(
        world.vault_effective_sku_state(KNIFE).buyback_pressure_bps,
        300
    );
    let after_instance = instance_quote(&world, &knife, Some(&seller)).expect("instance after");
    assert!(after_instance.sale_cents < base_instance_sale);
    assert!(
        after_instance
            .buyback_cents
            .is_some_and(|quote| quote < base_instance_buyback)
    );
}

#[test]
fn buyback_pressure_suspension_is_reported_through_plan_validation() {
    let (mut world, seller) = setup();
    world
        .mint_stack(&seller, STICKER, 1, 100, "test", None, None)
        .expect("stack");
    reset_stock_for_buyback(&mut world, STICKER);
    let state = world.market.ensure_state(STICKER).expect("market state");
    state.seed_price_cents = 10;
    state.reference_price_cents = 10;
    state.reference_anchor_cents = 10;
    state.fvm_cents = 10;
    state.fvm_tick_start_cents = 10;
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    assert!(
        world.preview_buyback(&seller, &request).is_ok(),
        "baseline quote is valid before pressure"
    );
    world.vault_ensure_sku_state(STICKER).buyback_pressure_bps = 100_000;
    let quote = sku_quote(&world, STICKER, Some(&seller)).expect("suspended quote");
    assert!(quote.buyback_cents.is_none());
    assert!(quote.buyback_suspended);
    let err = world
        .preview_buyback(&seller, &request)
        .expect_err("suspended buyback");
    assert_eq!(err.code(), "vault_buyback_suspended");
}

#[test]
fn unavailable_unique_instance_with_accept_changed_is_vault_out_of_stock() {
    let (mut world, alice) = setup();
    let request = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: Some("inst_missing".to_string()),
            sku: None,
            qty: Some(1),
            expected_unit_price_cents: None,
        }],
        expected_total_cents: None,
        accept_changed: true,
    };
    let preview = world.preview_checkout(&alice, &request).expect("preview");
    assert!(!preview.all_available);
    assert_eq!(
        preview.lines[0].reason.as_deref(),
        Some("instance_unavailable")
    );
    let err = world
        .execute_checkout(&alice, &request, T0)
        .expect_err("unavailable instance");
    assert_eq!(err.code(), "vault_out_of_stock");
    assert!(matches!(err, engine::WorldError::VaultOutOfStock { .. }));
}
