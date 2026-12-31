//! A-1 promo-purchase guards across partner channels, lot house, OTC, Quiet
//! Desk, wanted ads, collateral valuation, settlements and legacy lots.

use domain::enums::{ContactId, Difficulty, Wallet};
use engine::WorldError;
use engine::credit::{CreditBorrowRequest, CreditCollateralRequest};
use engine::exchange::{
    ExchangeOfferRequest, OtcQuoteRequest, PartnerItemSide, PartnerModel, TradeSelectBudgetRequest,
    partner_line_value_cents, resolve_partner, select_trade_within_budget,
};
use engine::lots::{CreateAuctionRequest, CreateBundleRequest};
use engine::quiet::{
    QuietDealRequest, QuietDealStatus, QuietIndication, QuietIndicationRequest, QuietIndicationSide,
};
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedFulfillRequest, WantedStatus};
use engine::world::World;

use super::support::*;

const HIGH_UNIQUE: &str = "skin-6dbefc59c1b9_fn_stattrak";
const HIGH_STACK: &str = "sticker-103_stack";

fn mint_promo_stack(
    world: &mut World,
    owner: &str,
    sku: &str,
    qty: u64,
    total_basis_cents: i64,
) -> String {
    world
        .mint_stack_with_metadata(engine::StackMintSpec {
            owner_id: owner.to_string(),
            sku: sku.to_string(),
            qty,
            cost_basis_total_cents: total_basis_cents,
            source: "test".to_string(),
            origin_source: "test".to_string(),
            promo_purchase: true,
            ..engine::StackMintSpec::default()
        })
        .expect("mint promo stack")
}

fn unlock_otc_liquidity(world: &mut World, profile: &str) -> (String, Wallet, i64) {
    unlock(world, profile, ContactId::MaraVoss, 3);
    let desk = world
        .otc_desks(Some(profile))
        .into_iter()
        .find(|desk| desk.desk == "liquidity")
        .expect("liquidity desk");
    let wallet = if desk.wallet == "market" {
        Wallet::Market
    } else {
        Wallet::Vault
    };
    let now = world.world_time_ms;
    engine::economy::fund_external_contribution(
        world,
        &desk.actor_id,
        wallet,
        500_000_000,
        engine::economy::ExternalFundingKind::EntrantCapital,
        Some("test desk funding".to_string()),
        "test desk funding",
        now,
    )
    .expect("fund desk");
    (desk.actor_id, wallet, desk.min_ticket_cents)
}

#[test]
fn a1_partner_channels_guard_promo_cost_basis_active_expired_and_post_overhang() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    fund_profile(&mut world, &bob, 50_000_000, 5_000_000);
    world.bots.initialized = true;
    world.bots.bots.clear();
    let (promo, sale, _total) = buy_promo_stack(&mut world, &alice, STICKER, 8, 2);
    let basis = sale;
    let cap = guard_cap(&world, basis);
    let unlock_at = world
        .inventory
        .stacks
        .values()
        .find(|stack| stack.owner_id == alice && stack.sku == STICKER)
        .and_then(|stack| stack.unlock_at_ms)
        .unwrap_or(T0);
    let overhang = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
    let phases = [
        ("active", unlock_at + 1),
        ("expired", promo.end_at_ms + 1),
        ("post_overhang", promo.end_at_ms + overhang + 1),
    ];
    unlock(&mut world, &alice, ContactId::MaraVoss, 3);
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    engine::economy::ensure_funded_venue_seed_account(&mut world, "bot_wanted_test", T0)
        .expect("explicit wanted bot funding");
    // Promo-purchased unique instance for instance-side coverage.
    let promo_instance = mint_promo_instance(&mut world, &alice, UNIQUE, 100_000);
    let instance_cap = guard_cap(&world, 100_000);

    for (phase_name, phase) in phases {
        world.world_time_ms = phase;
        // Exchange: stack and instance receive values are capped at cost basis.
        let exchange_stack = ExchangeOfferRequest {
            partner_id: "trade_desk".into(),
            give_stacks: vec![StackLine {
                sku: STICKER.into(),
                qty: 1,
            }],
            ..ExchangeOfferRequest::default()
        };
        let preview = world
            .preview_exchange_offer(&alice, &exchange_stack)
            .expect("exchange preview");
        let give_value = preview.give_lines[0].partner_value_cents;
        assert!(
            give_value <= cap,
            "{phase_name}: exchange promo stack value {give_value} > guard {cap}"
        );
        let exchange_instance = ExchangeOfferRequest {
            partner_id: "trade_desk".into(),
            give_instances: vec![promo_instance.clone()],
            ..ExchangeOfferRequest::default()
        };
        let preview = world
            .preview_exchange_offer(&alice, &exchange_instance)
            .expect("exchange instance preview");
        assert!(
            preview.give_lines[0].partner_value_cents <= instance_cap,
            "{phase_name}: exchange promo instance value above guard"
        );
        // Direct partner valuation helper also enforces the permanent guard.
        let direct_instance = partner_line_value_cents(
            &world,
            engine::exchange::PartnerModel::TradeDesk,
            UNIQUE,
            Some(&promo_instance),
            1,
            PartnerItemSide::PartnerReceives,
        );
        assert!(direct_instance <= instance_cap);

        // Quiet Desk Bid payout capped (plan/settle path).
        let quiet_id = "qind_a1_guard".to_string();
        world.quiet.indications.insert(
            quiet_id.clone(),
            QuietIndication {
                id: quiet_id.clone(),
                counterparty_id: cp.id.clone(),
                label: cp.label.clone(),
                side: QuietIndicationSide::Bid,
                sku: STICKER.to_string(),
                display_name: None,
                stackable: true,
                qty_total: 1,
                qty_remaining: 1,
                pct_bps: 20_000,
                created_at_ms: phase,
                expires_at_ms: phase + 10 * DAY,
            },
        );
        let quiet = world
            .preview_quiet_indication(
                &alice,
                &QuietIndicationRequest {
                    indication_id: quiet_id,
                    qty: 1,
                    give_instances: Vec::new(),
                    give_stacks: vec![StackLine {
                        sku: STICKER.into(),
                        qty: 1,
                    }],
                },
            )
            .expect("quiet preview");
        assert!(
            quiet.counterparty_topup_cents <= cap,
            "{phase_name}: quiet payout {} > guard {cap}",
            quiet.counterparty_topup_cents
        );

        // OTC desk sell quote and negotiated band max capped.
        let otc = OtcQuoteRequest {
            desk: "liquidity".into(),
            side: "sell".into(),
            sku: STICKER.into(),
            qty: 1,
            unit_price_cents: None,
        };
        let quote = world.quote_otc(&alice, &otc).expect("otc quote");
        assert!(
            quote.unit_price_cents <= cap,
            "{phase_name}: otc unit {} > guard {cap}",
            quote.unit_price_cents
        );
        assert!(
            quote.max_unit_price_cents <= cap,
            "{phase_name}: otc band max {} > guard {cap}",
            quote.max_unit_price_cents
        );

        // Wanted automated ads cap payout; human ads remain unaffected.
        let automated_ad = world
            .create_actor_wanted_ad(
                "bot_wanted_test",
                &WantedAdRequest {
                    criteria: WantedCriteria {
                        sku: Some(STICKER.into()),
                        ..WantedCriteria::default()
                    },
                    quantity: 1,
                    price_per_unit_cents: 50_000,
                    partial_fill: false,
                    duration_ms: Some(DAY),
                    title: "Bot buys promo".into(),
                },
                phase,
            )
            .expect("actor ad");
        let fill = world
            .fulfill_wanted_ad(
                &alice,
                &automated_ad.id,
                &WantedFulfillRequest {
                    instance_ids: Vec::new(),
                    stacks: vec![StackLine {
                        sku: STICKER.into(),
                        qty: 1,
                    }],
                },
                phase,
            )
            .expect("automated fill");
        assert_eq!(fill.status, WantedStatus::Filled);
        assert!(
            fill.payout_cents <= cap,
            "{phase_name}: wanted automated payout {} > guard {cap}",
            fill.payout_cents
        );
        let human_ad = world
            .create_wanted_ad(
                &bob,
                &WantedAdRequest {
                    criteria: WantedCriteria {
                        sku: Some(STICKER.into()),
                        ..WantedCriteria::default()
                    },
                    quantity: 1,
                    price_per_unit_cents: 50_000,
                    partial_fill: false,
                    duration_ms: Some(DAY),
                    title: "Human buys promo".into(),
                },
                phase,
            )
            .expect("human ad");
        let human_fill = world
            .fulfill_wanted_ad(
                &alice,
                &human_ad.id,
                &WantedFulfillRequest {
                    instance_ids: Vec::new(),
                    stacks: vec![StackLine {
                        sku: STICKER.into(),
                        qty: 1,
                    }],
                },
                phase,
            )
            .expect("human fill");
        assert_eq!(human_fill.payout_cents, 50_000, "human ad stays uncapped");
    }
}

#[test]
fn a1_lot_house_guard_caps_automated_bids_and_buy_now() {
    let (mut world, alice) = setup("Alice");
    let bot = "bot_lot_buyer".to_string();
    engine::economy::ensure_funded_venue_seed_account(&mut world, &bot, T0)
        .expect("explicit lot bot funding");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    let (promo, sale, _total) = buy_promo_stack(&mut world, &alice, STICKER, 6, 2);
    let cap = guard_cap(&world, sale);
    let unlock_at = world
        .inventory
        .stacks
        .values()
        .find(|stack| stack.owner_id == alice && stack.sku == STICKER)
        .and_then(|stack| stack.unlock_at_ms)
        .unwrap_or(T0);
    let overhang = i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0);
    let phases = [
        ("active", unlock_at + 1),
        ("expired", promo.end_at_ms + 1),
        ("post_overhang", promo.end_at_ms + overhang + 1),
    ];
    let duration_ms = world
        .rules
        .lot_house
        .auction_durations_ms
        .first()
        .copied()
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or(21_600_000);
    for (phase_name, phase) in phases {
        world.world_time_ms = phase;
        // Bundle buy-now above the cost-basis guard is rejected for automated actors.
        let bundle = world
            .create_bundle_lot(
                &alice,
                &CreateBundleRequest {
                    stacks: vec![StackLine {
                        sku: STICKER.into(),
                        qty: 1,
                    }],
                    price_cents: cap + 1,
                    duration_days: 7,
                    title: "Promo bundle".into(),
                    ..CreateBundleRequest::default()
                },
                phase,
            )
            .expect("bundle");
        let err = world
            .buy_lot_now(&bot, &bundle.id, phase)
            .expect_err("automated buy above promo guard");
        assert!(
            matches!(err, WorldError::InvalidPrice(_)),
            "{phase_name}: bundle guard error {err:?}"
        );
        // Auction bid above the guard is rejected for automated actors.
        let auction = world
            .create_auction_lot(
                &alice,
                &CreateAuctionRequest {
                    title: "Promo auction".into(),
                    stacks: vec![StackLine {
                        sku: STICKER.into(),
                        qty: 1,
                    }],
                    start_price_cents: cap + 2,
                    duration_ms,
                    ..CreateAuctionRequest::default()
                },
                phase,
            )
            .expect("auction");
        let err = world
            .place_lot_bid(&bot, &auction.id, cap + 2, phase)
            .expect_err("automated bid above promo guard");
        assert!(
            matches!(err, WorldError::InvalidPrice(_)),
            "{phase_name}: auction bid guard error {err:?}"
        );
    }
}

#[test]
fn otc_unique_and_mixed_sell_guard_uses_exact_selected_instances_all_phases() {
    let overhang = {
        let (world, _) = setup("Probe");
        i64::try_from(world.rules.promos.promo_overhang_ms).unwrap_or(0)
    };
    assert!(overhang > 0);
    for (phase_name, phase_offset) in [
        ("active", 0i64),
        ("expired", DAY + 1),
        ("post_overhang", DAY + overhang + 1),
    ] {
        for qty in [1u64, 2u64] {
            let (mut world, alice) = setup("Alice");
            fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
            let (desk_actor, wallet, min_ticket) = unlock_otc_liquidity(&mut world, &alice);
            let basis = min_ticket.saturating_mul(2).max(40_000);
            let promo = world
                .create_vault_promo(HIGH_UNIQUE, "scheduled", 5_000, 10, T0, T0 + DAY)
                .expect("promo");
            world.world_time_ms = if phase_offset == 0 {
                T0
            } else {
                promo.end_at_ms.saturating_add(phase_offset - DAY)
            };
            let guard = world.promo_purchase_guard_cap(basis);
            // Promo instance gets the lowest id so OTC execution (sorted ids)
            // sells it; non-promo instance(s) are sold by plan_sell first,
            // which previously made the quote guard return None.
            let promo_instance = mint_promo_instance(&mut world, &alice, HIGH_UNIQUE, basis);
            let mut non_promo_ids = Vec::new();
            for _ in 0..qty {
                let id = world
                    .mint_instance(
                        &alice,
                        HIGH_UNIQUE,
                        100_000,
                        None,
                        None,
                        500_000,
                        "test",
                        None,
                        None,
                    )
                    .expect("non-promo instance");
                non_promo_ids.push(id);
            }
            assert!(
                promo_instance < non_promo_ids[0],
                "promo instance id must sort first"
            );
            let quote = world
                .quote_otc(
                    &alice,
                    &OtcQuoteRequest {
                        desk: "liquidity".into(),
                        side: "sell".into(),
                        sku: HIGH_UNIQUE.into(),
                        qty,
                        unit_price_cents: None,
                    },
                )
                .expect("otc quote");
            assert!(
                quote.unit_price_cents <= guard,
                "{phase_name} qty {qty}: OTC quote {} must be <= guard {guard}",
                quote.unit_price_cents
            );
            assert!(
                quote.max_unit_price_cents <= guard,
                "{phase_name} qty {qty}: negotiated max {} must be <= guard {guard}",
                quote.max_unit_price_cents
            );
            assert!(
                quote.executable,
                "{phase_name} qty {qty}: quote should execute at guarded price: {:?}",
                quote.reason
            );
            let balance_before = world.venue_balance(&alice, wallet);
            let execution = world
                .execute_otc(
                    &alice,
                    &OtcQuoteRequest {
                        desk: "liquidity".into(),
                        side: "sell".into(),
                        sku: HIGH_UNIQUE.into(),
                        qty,
                        unit_price_cents: None,
                    },
                    world.world_time_ms,
                )
                .expect("otc execute");
            let delta = world
                .venue_balance(&alice, wallet)
                .saturating_sub(balance_before);
            assert_eq!(
                delta,
                execution
                    .trade
                    .gross_cents
                    .saturating_sub(execution.trade.fee_cents)
            );
            assert!(
                delta <= guard.saturating_mul(i64::try_from(qty).unwrap_or(1)),
                "{phase_name} qty {qty}: payout {delta} exceeds guard {}",
                guard * i64::try_from(qty).unwrap_or(1)
            );
            assert_eq!(
                world
                    .inventory
                    .instances
                    .get(&promo_instance)
                    .expect("promo instance")
                    .owner_id,
                desk_actor,
                "{phase_name} qty {qty}: promo instance must be the one execution sold"
            );
        }
    }
}

#[test]
fn quiet_legacy_pending_deal_guard_caps_promo_payout_at_settlement() {
    for with_instance in [false, true] {
        let (mut world, alice) = setup("Alice");
        fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
        unlock(&mut world, &alice, ContactId::CipherNowak, 1);
        let _ = world.quiet_indications(&alice).expect("quiet books");
        let cp = world
            .quiet
            .counterparties
            .values()
            .next()
            .expect("counterparty")
            .clone();
        let (sku, guard_basis, give_instances, give_stacks) = if with_instance {
            world
                .mint_instance(
                    &alice,
                    HIGH_UNIQUE,
                    100_000,
                    None,
                    None,
                    30_000,
                    "test",
                    None,
                    None,
                )
                .expect("instance");
            let id = world
                .inventory
                .instances
                .values()
                .find(|instance| instance.owner_id == alice && instance.sku == HIGH_UNIQUE)
                .expect("promo instance")
                .id
                .clone();
            world
                .inventory
                .instances
                .get_mut(&id)
                .expect("instance")
                .promo_purchase = true;
            (HIGH_UNIQUE.to_string(), 30_000, vec![id], Vec::new())
        } else {
            let id = mint_promo_stack(&mut world, &alice, HIGH_STACK, 2, 2_000);
            let _ = id;
            let stack = world
                .owned_stacks(&alice)
                .into_iter()
                .find(|stack| stack.sku == HIGH_STACK)
                .expect("stack");
            let basis = stack.cost_basis_total_cents / i64::try_from(stack.qty).unwrap_or(1);
            (
                HIGH_STACK.to_string(),
                basis,
                Vec::new(),
                vec![StackLine {
                    sku: HIGH_STACK.to_string(),
                    qty: 1,
                }],
            )
        };
        let guard = world.promo_purchase_guard_cap(guard_basis);
        let fvm = if with_instance {
            world.venue_unit_fvm_cents(&sku, give_instances.first().map(String::as_str))
        } else {
            world.venue_unit_fvm_cents(&sku, None)
        }
        .max(1);
        let pct_bps = 20_000i64;
        let unguarded_value = engine::valuation::mul_div_sat(fvm, pct_bps, 10_000).max(1);
        let legacy_topup = unguarded_value.saturating_mul(2).max(guard + 1);
        let request = QuietDealRequest {
            counterparty_id: Some(cp.id.clone()),
            give_instances: give_instances.clone(),
            give_stacks: give_stacks.clone(),
            counterparty_topup_cents: legacy_topup,
            ..QuietDealRequest::default()
        };
        let incoming = world
            .create_incoming_quiet_offer(&alice, &request, T0)
            .expect("incoming legacy-shaped deal");
        // Simulate a pre-B1 pending deal carrying the unguarded stored values.
        {
            let stored = world
                .quiet
                .deals
                .get_mut(&incoming.id)
                .expect("stored deal");
            stored.give_value_cents = unguarded_value;
            stored.counterparty_topup_cents = legacy_topup;
            // Stack case exercises the legacy firm-indication cap path; the
            // instance case exercises rejection of a general legacy deal whose
            // terms no longer satisfy the counterparty after guarding.
            if !with_instance {
                stored.indication_id = Some("legacy_indication".to_string());
            }
        }
        let profile_before = world.profile(&alice).expect("profile").balances.vault_cents;
        let result = world.accept_quiet_deal(&alice, &incoming.id, T0);
        if with_instance {
            assert!(
                matches!(result, Err(WorldError::QuietLimit(_))),
                "legacy general deal with promo instance must be rejected: {result:?}"
            );
            let after = world.profile(&alice).expect("profile").balances.vault_cents;
            assert_eq!(after, profile_before, "rejected legacy deal pays nothing");
        } else {
            let accepted = result.expect("legacy quiet indication settles guarded");
            assert_eq!(accepted.status, QuietDealStatus::Settled);
            let settlement = accepted.settlement.expect("settlement");
            assert!(
                settlement.give_value_cents <= guard,
                "stored unguarded give value must be capped at guard {guard}, got {}",
                settlement.give_value_cents
            );
            assert!(
                settlement.counterparty_topup_cents <= guard,
                "legacy counterparty topup {} must be capped at guard {guard}",
                settlement.counterparty_topup_cents
            );
            let delta = world
                .profile(&alice)
                .expect("profile")
                .balances
                .vault_cents
                .saturating_sub(profile_before);
            assert!(
                delta <= guard,
                "legacy Quiet payout {delta} must not exceed guard {guard}"
            );
        }
    }
}

#[test]
fn mixed_promo_and_normal_stack_lots_are_guarded_per_lot_not_whole_qty() {
    // Exchange
    let (mut world, alice) = setup("Alice");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world
        .mint_stack(&alice, HIGH_STACK, 2, 10_000, "test", None, None)
        .expect("normal stack");
    mint_promo_stack(&mut world, &alice, HIGH_STACK, 2, 200);
    let normal_unit = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        HIGH_STACK,
        None,
        1,
        PartnerItemSide::PartnerReceives,
    );
    let promo_take_cap = world.promo_purchase_guard_cap(100);
    let expected = normal_unit
        .saturating_mul(2)
        .saturating_add(normal_unit.min(promo_take_cap));
    let preview = world
        .preview_exchange_offer(
            &alice,
            &ExchangeOfferRequest {
                partner_id: "trade_desk".into(),
                give_stacks: vec![StackLine {
                    sku: HIGH_STACK.into(),
                    qty: 3,
                }],
                ..ExchangeOfferRequest::default()
            },
        )
        .expect("exchange preview");
    assert_eq!(
        preview.give_lines[0].partner_value_cents, expected,
        "normal lots keep normal value while promo lot alone is capped"
    );
    // Trade card/budget give-side value must use the owner-aware guard (M1).
    let budget = select_trade_within_budget(
        &world,
        Some(&alice),
        &TradeSelectBudgetRequest {
            partner: Some("trade_desk".into()),
            side: Some("give".into()),
            qty: Some(3),
            max_per_category: Some(10),
            budget_cents: Some(1_000_000),
            ..TradeSelectBudgetRequest::default()
        },
    )
    .expect("select budget");
    let stack_card = budget
        .selected_items
        .iter()
        .find(|item| item.kind == "stack" && item.sku == HIGH_STACK)
        .expect("stack card");
    assert_eq!(budget.selected_stacks[0].qty, 3);
    // Card/budget uses a conservative averaged unit value across the whole
    // owned stack (never above guarded value, and far below the old unguarded
    // normal-unit total).
    assert!(budget.total_value_cents <= expected);
    assert!(budget.total_value_cents < normal_unit.saturating_mul(3));
    assert!(stack_card.partner_value_cents <= expected / 3 + 1);
    assert!(stack_card.partner_value_cents < normal_unit);

    // Quiet
    unlock(&mut world, &alice, ContactId::CipherNowak, 1);
    let _ = world.quiet_indications(&alice).expect("quiet books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    let quiet_id = "qind_mixed_stack".to_string();
    world.quiet.indications.insert(
        quiet_id.clone(),
        QuietIndication {
            id: quiet_id.clone(),
            counterparty_id: cp.id.clone(),
            label: cp.label.clone(),
            side: QuietIndicationSide::Bid,
            sku: HIGH_STACK.into(),
            display_name: None,
            stackable: true,
            qty_total: 3,
            qty_remaining: 3,
            pct_bps: 15_000,
            created_at_ms: world.world_time_ms,
            expires_at_ms: world.world_time_ms + 3 * DAY,
        },
    );
    let quiet = world
        .preview_quiet_indication(
            &alice,
            &QuietIndicationRequest {
                indication_id: quiet_id,
                qty: 3,
                give_instances: Vec::new(),
                give_stacks: vec![StackLine {
                    sku: HIGH_STACK.into(),
                    qty: 3,
                }],
            },
        )
        .expect("quiet mixed preview");
    let quiet_fvm = world.venue_unit_fvm_cents(HIGH_STACK, None).max(1);
    let quiet_desired = world.automated_max_buy_price(
        HIGH_STACK,
        engine::valuation::mul_div_sat(quiet_fvm, 15_000, 10_000).max(1),
    );
    let quiet_expected = quiet_desired
        .saturating_mul(2)
        .saturating_add(quiet_desired.min(promo_take_cap));
    assert!(
        quiet.counterparty_topup_cents >= quiet_expected.saturating_sub(2),
        "Quiet mixed payout {} must approximate {quiet_expected} (not whole-qty cap)",
        quiet.counterparty_topup_cents
    );

    // Wanted automated ad
    engine::economy::ensure_funded_venue_seed_account(&mut world, "bot_wanted_mixed", T0)
        .expect("explicit wanted bot funding");
    let ad = world
        .create_actor_wanted_ad(
            "bot_wanted_mixed",
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(HIGH_STACK.into()),
                    ..WantedCriteria::default()
                },
                quantity: 3,
                price_per_unit_cents: 2_000,
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Mixed stack bot bid".into(),
            },
            world.world_time_ms,
        )
        .expect("wanted ad");
    let fill = world
        .fulfill_wanted_ad(
            &alice,
            &ad.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: HIGH_STACK.into(),
                    qty: 3,
                }],
            },
            world.world_time_ms,
        )
        .expect("mixed stack fill");
    let wanted_expected = 2_000i64
        .saturating_mul(2)
        .saturating_add(2_000.min(promo_take_cap));
    assert_eq!(
        fill.payout_cents, wanted_expected,
        "Wanted bot ad pays normal lots normally and caps only the promo lot"
    );
}

#[test]
fn promo_credit_collateral_valuation_uses_guarded_market_value() {
    let (mut world, alice) = setup("Alice");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    let promo_instance = mint_promo_instance(&mut world, &alice, HIGH_UNIQUE, 1_000);
    world
        .mint_stack(&alice, HIGH_STACK, 1, 10_000, "test", None, None)
        .expect("normal stack");
    mint_promo_stack(&mut world, &alice, HIGH_STACK, 2, 200);
    let stack_unit = engine::vault::stack_unit_value_cents(&world, HIGH_STACK).max(1);
    let instance_guard = world.promo_purchase_guard_cap(1_000);
    let promo_stack_guard = world.promo_purchase_guard_cap(200);
    let request = CreditCollateralRequest {
        instance_ids: vec![promo_instance],
        stacks: vec![StackLine {
            sku: HIGH_STACK.into(),
            qty: 3,
        }],
    };
    let result = world
        .add_credit_collateral(&alice, &request, T0)
        .expect("add promos as collateral");
    let max_expected = instance_guard
        .saturating_add(stack_unit)
        .saturating_add(promo_stack_guard);
    assert!(
        result.collateral_market_value_cents <= max_expected,
        "promo collateral market {} must be guarded <= {max_expected}",
        result.collateral_market_value_cents
    );
    assert!(
        result.collateral_market_value_cents >= stack_unit,
        "normal stack unit keeps normal market value"
    );
    assert!(result.collateral_value_cents <= result.collateral_market_value_cents);
    let (coll, market) = world.credit_account_collateral_values(&alice);
    assert_eq!(coll, result.collateral_value_cents);
    assert_eq!(market, result.collateral_market_value_cents);
    let credit_limit = world.credit_summary(&alice).credit_limit_cents;
    let preview = world
        .preview_credit_borrow(
            &alice,
            &CreditBorrowRequest {
                principal_cents: credit_limit.saturating_add(1),
                ..CreditBorrowRequest::default()
            },
        )
        .expect("preview returns structured reason");
    assert!(!preview.executable);
    assert!(
        preview
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("LTV")),
        "borrow above guarded collateral LTV must be rejected: {:?}",
        preview.reason
    );
}

#[test]
fn legacy_lots_without_promo_metadata_stay_guarded_for_automated_buyers() {
    let (mut world, alice) = setup("Alice");
    let bot = "bot_legacy_lot_buyer".to_string();
    engine::economy::ensure_funded_venue_seed_account(&mut world, &bot, T0)
        .expect("explicit lot bot funding");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    // Instance legacy lot: inventory instance still carries promo flag/basis.
    let promo_instance = mint_promo_instance(&mut world, &alice, HIGH_UNIQUE, 1_000);
    let guard = world.promo_purchase_guard_cap(1_000);
    let duration_ms = world
        .rules
        .lot_house
        .auction_durations_ms
        .first()
        .copied()
        .and_then(|v| i64::try_from(v).ok())
        .unwrap_or(21_600_000);
    let auction = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Legacy promo auction".into(),
                instances: vec![promo_instance],
                start_price_cents: guard + 100,
                duration_ms,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("auction");
    {
        let stored = world.lots.lots.get_mut(&auction.id).expect("lot");
        stored.items[0].promo_purchase = false;
        stored.items[0].cost_basis_cents = 0;
    }
    let err = world
        .place_lot_bid(&bot, &auction.id, guard + 100, T0)
        .expect_err("legacy promo instance lot bid above guard rejected");
    assert!(matches!(err, WorldError::InvalidPrice(_)), "{err:?}");

    // Legacy stack bundle without metadata: conservative FVM component fallback.
    mint_promo_stack(&mut world, &alice, HIGH_STACK, 1, 200);
    let stack_fvm = world.venue_unit_fvm_cents(HIGH_STACK, None).max(1);
    let fallback_guard = world.promo_purchase_guard_cap(stack_fvm);
    let bundle = world
        .create_bundle_lot(
            &alice,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: HIGH_STACK.into(),
                    qty: 1,
                }],
                price_cents: fallback_guard + 1,
                duration_days: 7,
                title: "Legacy promo bundle".into(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle");
    {
        let stored = world.lots.lots.get_mut(&bundle.id).expect("lot");
        stored.items[0].promo_purchase = false;
        stored.items[0].cost_basis_cents = 0;
    }
    let err = world
        .buy_lot_now(&bot, &bundle.id, T0)
        .expect_err("legacy promo stack bundle buy-now above fallback guard rejected");
    assert!(matches!(err, WorldError::InvalidPrice(_)), "{err:?}");

    // Legacy lot containing a now-non-tradable item is rejected at settlement.
    let _ = mint_promo_stack(&mut world, &alice, HIGH_STACK, 1, 200);
    let key_bundle = world
        .create_bundle_lot(
            &alice,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: HIGH_STACK.into(),
                    qty: 1,
                }],
                price_cents: 100,
                duration_days: 7,
                title: "Legacy key bundle".into(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle");
    {
        let stored = world.lots.lots.get_mut(&key_bundle.id).expect("lot");
        stored.items[0].sku = KEY.to_string();
    }
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    fund_profile(&mut world, &bob, 10_000_000, 1_000_000);
    let err = world
        .buy_lot_now(&bob, &key_bundle.id, T0)
        .expect_err("legacy non-tradable lot rejected");
    assert!(matches!(err, WorldError::ItemNotTradable { .. }), "{err:?}");
}

#[test]
fn legacy_non_tradable_promos_do_not_consume_live_promo_capacity() {
    let (mut world, _alice) = setup("Alice");
    let before_live = world.vault_live_promo_count(T0 + 1);
    let before_active = world.vault_active_promo_count(T0 + 1);
    world.vault.promos.push(legacy_promo(KEY, T0));
    assert_eq!(world.vault_live_promo_count(T0 + 1), before_live);
    assert_eq!(world.vault_active_promo_count(T0 + 1), before_active);
}

#[test]
fn exchange_promo_stack_settlement_respects_guard() {
    let (mut world, alice) = setup("Alice");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    world.bots.initialized = true;
    world.bots.bots.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    mint_promo_stack(&mut world, &alice, HIGH_STACK, 1, 200);
    let guard = world.promo_purchase_guard_cap(200);
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let request = ExchangeOfferRequest {
        partner_id: "trade_desk".into(),
        give_stacks: vec![StackLine {
            sku: HIGH_STACK.into(),
            qty: 1,
        }],
        partner_topup_cents: 10,
        ..ExchangeOfferRequest::default()
    };
    let preview = world
        .preview_exchange_offer(&alice, &request)
        .expect("preview");
    assert_eq!(preview.partner, partner);
    assert_eq!(preview.decision, engine::exchange::PartnerDecision::Accept);
    assert!(preview.profile_gives_value_cents <= guard);
    let offer = world
        .create_exchange_offer(&alice, &request, T0)
        .expect("accepted exchange offer");
    assert_eq!(offer.status, engine::exchange::OfferStatus::Accepted);
    let settlement = offer.settlement.clone().expect("settlement");
    assert!(settlement.given_value_cents <= guard);
    let promo_print = world
        .tape
        .entries
        .iter()
        .find(|entry| entry.venue == domain::enums::Venue::Exchange && entry.sku == HIGH_STACK)
        .expect("exchange tape print");
    assert!(
        promo_print.gross_cents <= guard,
        "exchange settlement print {} must be <= guard {guard}",
        promo_print.gross_cents
    );
}

#[test]
fn credit_liquidation_of_promo_collateral_never_exceeds_cost_basis_guard() {
    let (mut world, alice) = setup("Alice");
    fund_profile(&mut world, &alice, 50_000_000, 5_000_000);
    world.rules.credit.liquidation_ltv_bps = 1;
    let promo_instance = mint_promo_instance(&mut world, &alice, HIGH_UNIQUE, 1_000);
    let guard = world.promo_purchase_guard_cap(1_000);
    world
        .add_credit_collateral(
            &alice,
            &CreditCollateralRequest {
                instance_ids: vec![promo_instance],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("collateral");
    let summary = world.credit_summary(&alice);
    let principal = summary.credit_limit_cents.max(1);
    world
        .borrow_credit(
            &alice,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..CreditBorrowRequest::default()
            },
            T0,
        )
        .expect("borrow");
    let tape_before = world.tape.entries.len();
    world.on_credit_tick(T0 + 300_000);
    assert!(world.credit_summary(&alice).loan.is_none());
    assert!(world.credit.total_liquidations >= 1);
    let prints: Vec<_> = world
        .tape
        .entries
        .iter()
        .skip(tape_before)
        .filter(|entry| entry.venue == domain::enums::Venue::Liquidation)
        .collect();
    assert!(!prints.is_empty(), "liquidation print expected");
    for entry in prints {
        assert!(
            entry.unit_price_cents <= guard,
            "liquidation price {} must be <= promo guard {guard}",
            entry.unit_price_cents
        );
    }
}
