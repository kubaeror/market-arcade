//! Promo caps, cross-venue settlements, credit liquidation and scale invariants.

use domain::enums::ContactId;
use engine::WorldError;
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest};
use engine::exchange::{
    ExchangeOfferRequest, PartnerItemSide, PartnerModel, partner_inventory,
    partner_line_value_cents, resolve_partner,
};
use engine::invariants::{INVARIANT_REGISTRY, InvariantScope, assert_world, check_world};
use engine::lots::{CreateBundleRequest, LotStatus};
use engine::market::requests::OrderRequest;
use engine::quiet::{QuietDealRequest, QuietDealStatus, QuietIndication, QuietIndicationSide};
use engine::vault::{
    BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest, HOUSE_RETAIL_ACTOR,
    sku_quote,
};
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedFulfillRequest, WantedStatus};
use engine::world::initialize_new_world;

use crate::common;

use super::support::*;

#[test]
fn vault_unique_cart_cannot_exceed_active_promo_quantity_across_lines() {
    let (mut world, _) = common::market_world(T0);
    let buyer = funded_profile(&mut world, "Promo Cart Buyer");
    let (sku, ids) = world
        .catalog
        .skus
        .keys()
        .filter(|sku| {
            world.catalog.sku(sku).is_some_and(|meta| !meta.stackable)
                && world.is_sku_retail_sellable(sku)
        })
        .find_map(|sku| {
            let ids: Vec<String> = world
                .vault_available_offer_instances(sku)
                .into_iter()
                .filter(|instance| instance.owner_id == HOUSE_RETAIL_ACTOR)
                .map(|instance| instance.id)
                .take(2)
                .collect();
            (ids.len() == 2).then(|| (sku.clone(), ids))
        })
        .expect("unique SKU with at least two house offers");
    world
        .create_vault_promo(&sku, "scheduled", 5_000, 1, T0, T0 + DAY)
        .expect("promo");
    let sale = sku_quote(&world, &sku, Some(&buyer))
        .expect("quote")
        .sale_cents;
    let request = CheckoutRequest {
        items: ids
            .iter()
            .map(|id| CheckoutLineRequest {
                instance_id: Some(id.clone()),
                sku: None,
                qty: Some(1),
                expected_unit_price_cents: Some(sale),
            })
            .collect(),
        expected_total_cents: Some(sale.saturating_mul(2)),
        accept_changed: true,
    };
    let preview = world.preview_checkout(&buyer, &request).expect("preview");
    assert!(
        !preview.all_available,
        "two unique promo lines must not both be available under qty_limit 1"
    );
    assert!(
        preview
            .changed_lines
            .iter()
            .any(|line| line.reason == "promo_changed" || line.reason == "out_of_stock"),
        "expected promo_changed/out_of_stock change, got {:?}",
        preview.changed_lines
    );
    let before = world.clone();
    let err = world
        .execute_checkout(&buyer, &request, T0)
        .expect_err("promo overflow checkout must fail");
    assert!(
        matches!(
            err,
            WorldError::VaultOutOfStock { .. } | WorldError::VaultCheckoutConflict { .. }
        ),
        "unexpected error {err:?}"
    );
    assert_eq!(world, before, "failed promo checkout must not mutate world");
    // A single line at the allowed promo quantity still succeeds.
    let single = CheckoutRequest {
        items: vec![request.items[0].clone()],
        expected_total_cents: Some(sale),
        accept_changed: true,
    };
    let result = world
        .execute_checkout(&buyer, &single, T0)
        .expect("single promo line executes");
    assert_eq!(result.purchased_instances.len(), 1);
    assert_eq!(result.total_cents, sale);
    // Reusing the consumed offer instance id must conflict without mutation.
    let before_stale_offer = world.clone();
    let stale_offer = world
        .execute_checkout(&buyer, &single, T0)
        .expect_err("consumed Vault offer id must not double-fill");
    assert!(
        matches!(
            stale_offer,
            WorldError::VaultOutOfStock { .. } | WorldError::VaultCheckoutConflict { .. }
        ),
        "unexpected stale offer error {stale_offer:?}"
    );
    assert_eq!(
        world, before_stale_offer,
        "stale Vault offer checkout must not mutate world"
    );
}

#[test]
fn sampled_scope_covers_wanted_quiet_lot_skus_and_checks_unscoped_wanted_caps() {
    let (mut world, _) = common::market_world(T0);
    let wanted_sku = "sticker-103_stack".to_string();
    let bot = "bot_scope_wanted_buyer";
    engine::economy::ensure_funded_venue_seed_account(&mut world, bot, T0)
        .expect("fund wanted bot");
    let ad = world
        .create_actor_wanted_ad(
            bot,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(wanted_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 10_000,
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Scope wanted".to_string(),
            },
            T0,
        )
        .expect("wanted ad");
    let quiet_actor = funded_profile(&mut world, "Scope Quiet Reader");
    unlock_contact(&mut world, &quiet_actor, ContactId::CipherNowak, 1);
    world
        .quiet_indications(&quiet_actor)
        .expect("seed quiet books");
    let seeded_quiet: std::collections::BTreeSet<String> = world
        .quiet
        .indications
        .values()
        .map(|indication| indication.sku.clone())
        .collect();
    let quiet_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| {
            meta.stackable
                && world.is_sku_tradable(sku)
                && *sku != &wanted_sku
                && !seeded_quiet.contains(*sku)
        })
        .map(|(sku, _)| sku.clone())
        .expect("quiet scope sku");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("quiet counterparty")
        .clone();
    world.quiet.indications.insert(
        "qind_scope_probe".to_string(),
        QuietIndication {
            id: "qind_scope_probe".to_string(),
            counterparty_id: cp.id.clone(),
            label: cp.label.clone(),
            side: QuietIndicationSide::Bid,
            sku: quiet_sku.clone(),
            display_name: None,
            stackable: true,
            qty_total: 1,
            qty_remaining: 1,
            pct_bps: 10_000,
            created_at_ms: world.world_time_ms,
            expires_at_ms: world.world_time_ms + DAY,
        },
    );
    let lot_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| {
            meta.stackable
                && world.is_sku_tradable(sku)
                && *sku != &wanted_sku
                && *sku != &quiet_sku
                && !seeded_quiet.contains(*sku)
        })
        .map(|(sku, _)| sku.clone())
        .expect("lot scope sku");
    let seller = funded_profile(&mut world, "Scope Lot Seller");
    world
        .mint_stack(&seller, &lot_sku, 1, 100, "test_scope", None, None)
        .expect("lot stack");
    let lot = world
        .create_bundle_lot(
            &seller,
            &CreateBundleRequest {
                instances: Vec::new(),
                stacks: vec![StackLine {
                    sku: lot_sku.clone(),
                    qty: 1,
                }],
                price_cents: 1_000,
                duration_days: 2,
                title: "Scope lot".to_string(),
                description: "Scope union lot".to_string(),
            },
            T0,
        )
        .expect("lot");
    assert!(lot.is_live());
    let scope = InvariantScope::sampled(&world, 0);
    for required in [&wanted_sku, &quiet_sku, &lot_sku] {
        assert!(
            scope.liquidity_skus.contains(required),
            "sampled scope missing touched sku {required}"
        );
    }
    // A cap violation on an automated Wanted ad must fail even when the
    // explicit scope contains no SKU at all.
    let sale = sku_quote(&world, &wanted_sku, None)
        .expect("wanted sku quote")
        .sale_cents;
    let winner = world.wanted.ads.get_mut(&ad.id).expect("stored wanted ad");
    winner.price_per_unit_cents = sale.saturating_mul(2).max(1);
    let report = check_world(&world, &InvariantScope::explicit(Vec::<String>::new()));
    let check = report
        .checks
        .iter()
        .find(|check| check.id == "promo_aware_buy_caps")
        .expect("promo caps report row");
    assert!(
        !check.passed,
        "unscoped automated wanted ad above cap must fail"
    );
    assert!(
        check
            .failure
            .as_deref()
            .is_some_and(|failure| failure.contains(&ad.id)),
        "unexpected promo caps failure: {:?}",
        check.failure
    );
}

#[test]
fn promo_taint_survives_market_transfer_and_caps_later_buyback() {
    let (mut world, _) = common::market_world(T0);
    let sku = "sticker-103_stack".to_string();
    ensure_house_stack(&mut world, &sku, 4);
    let alice = funded_profile(&mut world, "Taint Alice");
    let bob = funded_profile(&mut world, "Taint Bob");
    let promo = world
        .create_vault_promo(&sku, "scheduled", 5_000, 10, T0, T0 + DAY)
        .expect("promo");
    let sale = sku_quote(&world, &sku, Some(&alice))
        .expect("quote")
        .sale_cents;
    let checkout = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            expected_unit_price_cents: Some(sale),
        }],
        expected_total_cents: Some(sale),
        accept_changed: false,
    };
    let bought = world
        .execute_checkout(&alice, &checkout, T0)
        .expect("promo checkout");
    assert_eq!(bought.total_cents, sale);
    assert!(
        world
            .owned_stacks(&alice)
            .iter()
            .any(|stack| stack.sku == sku && stack.promo_purchase)
    );
    world.advance_ticks(7);
    world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: sku.clone(),
                price_cents: Some(sale),
                qty: 1,
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("alice promo relist");
    world
        .place_order(
            &bob,
            &OrderRequest {
                kind: "market".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                qty: 1,
                max_price_per_unit_cents: Some(sale),
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("bob buys promo unit");
    let bob_stack = world
        .owned_stacks(&bob)
        .into_iter()
        .find(|stack| stack.sku == sku)
        .expect("bob received stack");
    assert!(
        bob_stack.promo_purchase,
        "promo taint must survive Market settlement"
    );
    world.world_time_ms = promo.end_at_ms.saturating_add(world.rules.tick_ms.max(1));
    assert!(world.vault_active_promo(&sku).is_none());
    let buyback_request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            stack_id: None,
        }],
    };
    let preview = world
        .preview_buyback(&bob, &buyback_request)
        .expect("bob buyback preview");
    assert!(
        preview.total_cents <= sale,
        "promo-tainted resale buyback {} must not exceed paid price {sale}",
        preview.total_cents
    );
    assert!(
        preview.total_cents < sale,
        "guard must retain minimum margin"
    );
    assert_scope_ok(&world, "promo taint");
}

#[test]
fn cross_venue_settlements_preserve_conservation_escrow_promo_and_intake() {
    let (mut world, _) = common::market_world(T0);
    let sku = "sticker-103_stack".to_string();
    ensure_house_stack(&mut world, &sku, 4);
    let alice = funded_profile(&mut world, "Settle Alice");
    let bob = funded_profile(&mut world, "Settle Bob");
    let carol = funded_profile(&mut world, "Settle Carol");
    let promo = world
        .create_vault_promo(&sku, "scheduled", 5_000, 100, T0, T0 + DAY)
        .expect("promo");
    let sale = sku_quote(&world, &sku, Some(&alice))
        .expect("quote")
        .sale_cents;
    // Vault promo checkout.
    let checkout = CheckoutRequest {
        items: vec![CheckoutLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(3),
            expected_unit_price_cents: Some(sale),
        }],
        expected_total_cents: Some(sale.saturating_mul(3)),
        accept_changed: false,
    };
    let bought = world
        .execute_checkout(&alice, &checkout, T0)
        .expect("promo checkout");
    assert_eq!(bought.total_cents, sale.saturating_mul(3));
    assert!(
        world
            .owned_stacks(&alice)
            .iter()
            .any(|stack| stack.sku == sku && stack.promo_purchase)
    );
    let promo_after_checkout = world
        .vault_active_promo(&sku)
        .expect("promo remains active after partial checkout");
    assert_eq!(promo_after_checkout.id, promo.id);
    assert_eq!(promo_after_checkout.qty_sold, 3);
    assert_scope_light(&world, "vault promo checkout");
    // Market settlement transfers promo taint and conserves cash/items.
    world.advance_ticks(7);
    let relist = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: sku.clone(),
                price_cents: Some(sale),
                qty: 1,
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("market ask");
    assert_eq!(relist.order.status, engine::market::OrderStatus::Open);
    let market_buy = world
        .place_order(
            &bob,
            &OrderRequest {
                kind: "market".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                qty: 1,
                max_price_per_unit_cents: Some(sale),
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("market buy");
    assert_ne!(market_buy.trades.len(), 0, "market buy should fill");
    assert!(
        world
            .owned_stacks(&bob)
            .iter()
            .any(|stack| stack.sku == sku && stack.promo_purchase)
    );
    assert_scope_light(&world, "market settlement");
    // Exchange TradeDesk settlement.
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let exchange_sku = partner_inventory(&world, &partner)
        .into_iter()
        .find(|item| item.kind == "stack" && item.qty > 0)
        .expect("trade desk stack")
        .sku;
    let unit_value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &exchange_sku,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    let margin = partner.model.margin_bps();
    let required_topup = engine::valuation::mul_div_sat(unit_value, 10_000 + margin, 10_000);
    let exchange_req = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        receive_stacks: vec![StackLine {
            sku: exchange_sku,
            qty: 1,
        }],
        profile_topup_cents: required_topup,
        ..ExchangeOfferRequest::default()
    };
    let offer = world
        .create_exchange_offer(&alice, &exchange_req, world.world_time_ms)
        .expect("exchange offer");
    assert_eq!(offer.status, engine::exchange::OfferStatus::Accepted);
    assert_scope_light(&world, "exchange settlement");
    // Automated Wanted ad creation + human fulfillment settlement.
    engine::economy::ensure_funded_venue_seed_account(&mut world, "bot_settle_buyer", T0)
        .expect("bot actor");
    world
        .mint_stack(&bob, &sku, 4, 800, "test_seed", None, None)
        .expect("bob normal stack");
    let current_sale = sku_quote(&world, &sku, Some(&alice))
        .expect("current promo sale")
        .sale_cents;
    let ad = world
        .create_actor_wanted_ad(
            "bot_settle_buyer",
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: current_sale.saturating_mul(2),
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Settlement wanted".to_string(),
            },
            world.world_time_ms,
        )
        .expect("wanted ad");
    assert_eq!(ad.status, WantedStatus::Open);
    assert!(ad.price_per_unit_cents <= current_sale);
    let fill = world
        .fulfill_wanted_ad(
            &bob,
            &ad.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: sku.clone(),
                    qty: 1,
                }],
            },
            world.world_time_ms,
        )
        .expect("wanted fulfillment");
    assert!(fill.payout_cents > 0 && fill.payout_cents <= current_sale);
    assert_scope_light(&world, "wanted settlement");
    // Quiet counterparty deal settlement (counter then accept if needed).
    unlock_contact(&mut world, &alice, ContactId::CipherNowak, 1);
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    let holdings = world.quiet_counterparty_holdings(&cp.id);
    let quiet_sku = holdings
        .iter()
        .find(|(sku, qty)| **qty >= 1 && sku.ends_with("_stack"))
        .map(|(sku, _)| sku.clone())
        .expect("quiet counterparty stack");
    let receive_fvm = world.venue_unit_fvm_cents(&quiet_sku, None);
    let archetype = cp.archetype;
    let receive_value =
        engine::valuation::mul_div_sat(receive_fvm, archetype.default_receive_pct_bps(), 10_000);
    let quiet_required =
        engine::valuation::mul_div_sat(receive_value, 10_000 + archetype.margin_bps(), 10_000)
            .max(1);
    let quiet_req = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        receive_stacks: vec![StackLine {
            sku: quiet_sku,
            qty: 1,
        }],
        profile_topup_cents: quiet_required,
        ..QuietDealRequest::default()
    };
    let deal = world
        .create_quiet_deal(&alice, &quiet_req, world.world_time_ms)
        .expect("quiet deal");
    let settled_deal = if deal.status == QuietDealStatus::Countered {
        world
            .accept_quiet_deal(&alice, &deal.id, world.world_time_ms)
            .expect("accept quiet counter")
    } else {
        deal
    };
    assert_eq!(settled_deal.status, QuietDealStatus::Settled);
    assert_scope_light(&world, "quiet settlement");
    // Bundle lot escrow + settlement.
    let unique_sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| !meta.stackable && world.is_sku_tradable(sku))
        .map(|(sku, _)| sku.clone())
        .expect("unique tradable");
    let instance_id = world
        .mint_instance(
            &bob,
            &unique_sku,
            10_000,
            None,
            None,
            10_000,
            "test",
            None,
            None,
        )
        .expect("bob unique");
    world
        .mint_stack(&bob, &sku, 4, 800, "test_seed", None, None)
        .expect("bob bundle stack");
    let bundle_req = CreateBundleRequest {
        instances: vec![instance_id],
        stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 2,
        }],
        price_cents: 5_000,
        duration_days: 2,
        title: "Settlement bundle".to_string(),
        description: "Conservation bundle".to_string(),
    };
    let lot = world
        .create_bundle_lot(&bob, &bundle_req, world.world_time_ms)
        .expect("bundle lot");
    assert_eq!(lot.status, LotStatus::Live);
    assert_scope_light(&world, "lot escrow");
    let sold = world
        .buy_lot_now(&carol, &lot.id, world.world_time_ms)
        .expect("buy lot");
    assert_eq!(sold.status, LotStatus::Settled);
    assert_scope_light(&world, "lot settlement");
    // Vault buyback update preserves intake and margin guard.
    world
        .mint_stack(&carol, &sku, 2, 400, "test_seed", None, None)
        .expect("carol stack");
    world.advance_ticks(7);
    let carol_stack = world
        .owned_stacks(&carol)
        .into_iter()
        .find(|stack| stack.sku == sku)
        .expect("carol owned stack");
    let buyback_req = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.clone()),
            qty: Some(1),
            stack_id: Some(carol_stack.id.clone()),
        }],
    };
    let preview = world
        .preview_buyback(&carol, &buyback_req)
        .expect("buyback preview");
    assert!(preview.total_cents > 0);
    let executed = world
        .execute_buyback(&carol, &buyback_req, world.world_time_ms)
        .expect("buyback execution");
    assert_eq!(
        executed
            .sold_stacks
            .iter()
            .map(|line| line.qty)
            .sum::<u64>(),
        1
    );
    assert!(
        world.vault.promos.iter().any(|entry| entry.id == promo.id)
            && world.vault_active_promo(&sku).is_some(),
        "promo record/active state must survive buyback; now={} promos={:?}",
        world.world_time_ms,
        world
            .vault
            .promos
            .iter()
            .filter(|entry| entry.sku == sku)
            .map(|entry| (
                entry.id.clone(),
                entry.qty_sold,
                entry.qty_limit,
                entry.start_at_ms,
                entry.end_at_ms
            ))
            .collect::<Vec<_>>()
    );
    assert_scope_ok(&world, "cross venue settlements");
}

#[test]
fn credit_loan_liquidation_and_deadline_settlement_preserve_invariants() {
    let (mut world, _) = common::market_world(T0);
    let actor = funded_profile(&mut world, "Credit Invariant Actor");
    let unique = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
        .min_by_key(|(_, meta)| meta.seed_price_cents)
        .map(|(sku, _)| sku.clone())
        .expect("unique sku");
    let stack_sku = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable && meta.seed_price_cents >= 500)
        .min_by_key(|(_, meta)| meta.seed_price_cents)
        .map(|(sku, _)| sku.clone())
        .expect("stack sku");
    let instance = world
        .mint_instance(
            &actor, &unique, 100_000, None, None, 10_000, "test", None, None,
        )
        .expect("collateral instance");
    world
        .mint_stack(&actor, &stack_sku, 10, 20_000, "test", None, None)
        .expect("collateral stack");
    assert_scope_light(&world, "credit before collateral");
    world
        .add_credit_collateral(
            &actor,
            &CreditCollateralRequest {
                instance_ids: vec![instance],
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 10,
                }],
            },
            T0,
        )
        .expect("add collateral");
    assert_scope_light(&world, "credit collateral locked");
    let summary = world.credit_summary(&actor);
    let principal = (summary.credit_limit_cents / 2).max(1);
    let borrowed = world
        .borrow_credit(
            &actor,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow");
    assert!(borrowed.principal_cents > 0);
    assert_scope_light(&world, "credit borrowed");
    world.market.ensure_state(&unique).expect("unique state");
    world.market.ensure_state(&stack_sku).expect("stack state");
    let collateral_value = world.credit_account_collateral_values(&actor).0;
    let factor =
        engine::valuation::mul_div_sat(principal * 10_000 / 7_000, 10_000, collateral_value)
            .clamp(1, 9_999);
    crash_fvm(&mut world, &unique, factor);
    crash_fvm(&mut world, &stack_sku, factor);
    let margin_tick = T0 + 300_000;
    world.on_credit_tick(margin_tick);
    let loan = world.credit_summary(&actor).loan.expect("loan remains");
    assert!(loan.margin_deadline_ms.is_some());
    assert_scope_light(&world, "credit margin call");
    let deadline = loan.margin_deadline_ms.expect("margin deadline");
    world.credit_sync_actor(&actor, deadline);
    world.on_credit_tick(deadline);
    assert!(
        world
            .credit_history(&actor)
            .iter()
            .any(|entry| entry.kind == "liquidation"),
        "deadline liquidation must record history"
    );
    assert!(world.credit_summary(&actor).loan.is_none());
    assert_eq!(world.credit_account_collateral_values(&actor).0, 0);
    assert_eq!(world.credit.total_bad_debt_cents, 0);
    assert_scope_ok(&world, "credit liquidation settled");
}

#[test]
fn near_promo_expiry_and_simultaneous_derived_quote_selection_hold_caps_and_capacity() {
    let (mut world, _, _) = enabled_world_with(739, small_population_config);
    let alice = funded_profile(&mut world, "Simultaneous Alice");
    let bob = funded_profile(&mut world, "Simultaneous Bob");
    let sku = "sticker-103_stack".to_string();
    ensure_house_stack(&mut world, &sku, 20);
    let now = world.world_time_ms;
    let tick = world.rules.tick_ms.max(1);
    let promo = world
        .create_vault_promo(
            &sku,
            "scheduled",
            5_000,
            100,
            now,
            now.saturating_add(tick.saturating_mul(4)),
        )
        .expect("near-expiry promo");
    let sale = sku_quote(&world, &sku, Some(&alice))
        .expect("promo quote")
        .sale_cents;
    let desired = sale.saturating_mul(4).max(1);
    let overhang = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
    let cap_before_expiry =
        world.promo_aware_max_buy_price_at(&sku, desired, promo.end_at_ms.saturating_sub(1));
    assert!(
        cap_before_expiry <= sale,
        "near-expiry automated cap {cap_before_expiry} exceeds promo sale {sale}"
    );
    let cap_at_end = world.promo_aware_max_buy_price_at(&sku, desired, promo.end_at_ms);
    let cap_mid = world.promo_aware_max_buy_price_at(
        &sku,
        desired,
        promo.end_at_ms.saturating_add(overhang / 2),
    );
    let cap_after =
        world.promo_aware_max_buy_price_at(&sku, desired, promo.end_at_ms.saturating_add(overhang));
    assert!(cap_at_end <= cap_mid && cap_mid <= cap_after);
    assert!(cap_after <= desired);
    if promo.end_at_ms.saturating_add(overhang) > promo.end_at_ms {
        assert_eq!(
            cap_after, desired,
            "cooling ramp reaches desired cap at window end"
        );
    }
    let book = world.liquidity_book(&sku).expect("near-expiry book");
    for level in &book.bids {
        assert!(
            level.price_cents <= sale,
            "desk bid {} above promo retail ask {sale}",
            level.price_cents
        );
    }
    assert_scope_light(&world, "near promo expiry");
    // Two buyers select the same executable derived ask quote id. The first
    // fill invalidates the quote generation; the second cannot double-fill or
    // overcommit the desk reservation.
    let ask = world
        .liquidity_book(&sku)
        .expect("book")
        .asks
        .into_iter()
        .next()
        .expect("derived ask");
    assert!(ask.executable && ask.price_cents > 0);
    let request = OrderRequest {
        kind: "market".to_string(),
        side: "buy".to_string(),
        sku: sku.clone(),
        qty: 1,
        max_price_per_unit_cents: Some(ask.price_cents),
        quote_id: Some(ask.quote_id.clone()),
        ..OrderRequest::default()
    };
    let first = world
        .place_order(&alice, &request, world.world_time_ms)
        .expect("first selected fill");
    assert_ne!(first.trades.len(), 0);
    let before_stale = world.clone();
    let err = world
        .place_order(&bob, &request, world.world_time_ms)
        .expect_err("concurrent stale quote selection must conflict");
    assert!(
        matches!(err, WorldError::MarketQuoteStale { .. }),
        "{err:?}"
    );
    assert_eq!(world, before_stale, "stale selection must not mutate world");
    assert_scope_light(&world, "simultaneous derived quote");
    // Tick past promo expiry and ensure cooling caps/books remain bounded.
    world.advance_ticks(4);
    assert!(
        world
            .vault_active_promo_at(&sku, world.world_time_ms)
            .is_none(),
        "promo must be expired after its end tick"
    );
    let book_after = world.liquidity_book(&sku).expect("book after expiry");
    for level in &book_after.bids {
        assert!(
            level.price_cents <= desired,
            "post-promo desk bid {} exceeds desired cap {desired}",
            level.price_cents
        );
    }
    assert_scope_ok_with(&world, "near promo expired", 16);
}

#[test]
fn full_catalog_staged_1000_agent_world_passes_bounded_invariants() {
    let (catalog, mut content) = common::load_catalog_and_content(&common::repository_data_dir());
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = false;
    content.config.simulation.population.bands =
        domain::content::config::default_population_bands();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 2_000;
    content.config.simulation.population.max_archived = 4_000;
    let scheduler = &mut content.config.simulation.scheduler;
    scheduler.agent_actions_per_tick = 100;
    scheduler.max_actions_per_agent_per_tick = 1;
    scheduler.max_actions_per_archetype_per_tick = 60;
    scheduler.max_actions_per_venue_per_tick = 80;
    scheduler.fairness_window_ticks = 20;
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, 790, T0).expect("world");
    assert_eq!(world.generated_active_agent_count(), 1_000);
    assert!(world.bots.active_count() >= 1_000);
    let trader = funded_profile(&mut world, "Staged 1k Trader");
    let sku = world
        .catalog
        .skus
        .iter()
        .find(|(sku, meta)| {
            meta.stackable && world.is_sku_tradable(sku) && world.is_sku_retail_sellable(sku)
        })
        .map(|(sku, _)| sku.clone())
        .expect("tradable stackable sku");
    ensure_house_stack(&mut world, &sku, 4);
    let book = world.liquidity_book(&sku).expect("derived book");
    assert!(
        book.executable,
        "staged world must expose executable quotes"
    );
    let ask = book.asks[0].clone();
    let filled = world
        .place_order(
            &trader,
            &OrderRequest {
                kind: "market".to_string(),
                side: "buy".to_string(),
                sku: sku.clone(),
                qty: 1,
                max_price_per_unit_cents: Some(ask.price_cents),
                quote_id: Some(ask.quote_id.clone()),
                ..OrderRequest::default()
            },
            world.world_time_ms,
        )
        .expect("staged 1k executable quote fill");
    assert_ne!(filled.trades.len(), 0);
    assert_eq!(filled.order.filled_qty, 1);
    world.advance_ticks(2);
    let scope = InvariantScope::sampled(&world, 24);
    let report = check_world(&world, &scope);
    if !report.passed() {
        let failures: Vec<String> = report
            .checks
            .iter()
            .filter(|check| !check.passed)
            .map(|check| format!("{}: {:?}", check.id, check.failure))
            .collect();
        panic!("full catalog 1k staged invariant failures: {failures:?}");
    }
    assert_eq!(report.checks_run, INVARIANT_REGISTRY.len());
    assert_world(&world, &scope).expect("assert_world matches report");
    eprintln!(
        "full-catalog 1k staged world: active={} scope_skus={} checks={} samples={}",
        world.bots.active_count(),
        report.scope_skus,
        report.checks_run,
        report.total_samples
    );
}
