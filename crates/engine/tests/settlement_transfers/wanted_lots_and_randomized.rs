//! Wanted ad fulfillment/refunds, lot settlement/refunds and randomized
//! mixed-operation conservation scenarios.

use domain::enums::{ContactId, Difficulty};
use engine::WorldError;
use engine::exchange::{ExchangeOfferRequest, OfferStatus, StackLine};
use engine::lots::{CreateAuctionRequest, CreateBundleRequest, LotStatus};
use engine::vault::{BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest};
use engine::wanted::{
    WantedAdRequest, WantedCriteria, WantedFulfillRequest, WantedStatus, stack_line,
};
use engine::world::World;

use super::support::*;

#[test]
fn wanted_fulfill_credits_seller_and_house_and_cancel_expiry_refund_once() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    fund(&mut world, &alice, 100_000, 0);
    world.rules.fees.wanted_commission_bps = 500;
    world
        .mint_stack(&bob, STICKER, 4, 400, "test", None, None)
        .expect("mint");
    let ad = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(STICKER.to_string()),
                    ..WantedCriteria::default()
                },
                quantity: 2,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(86_400_000),
                title: "Wanted sticker".to_string(),
            },
            T0,
        )
        .expect("ad");
    assert_eq!(ad.escrow_remaining_cents, 200);
    let cash_before = total_cash(&world);
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let bob_before = world.profile(&bob).unwrap().balances.vault_cents;
    let fill = world
        .fulfill_wanted_ad(
            &bob,
            &ad.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![stack_line(STICKER, 1)],
            },
            T0,
        )
        .expect("fill");
    let commission = 5;
    let net = 95;
    assert_eq!(fill.commission_cents, commission);
    assert_eq!(
        world.profile(&bob).unwrap().balances.vault_cents,
        bob_before + net
    );
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before + commission
    );
    assert_eq!(fill.counterparty_label.as_deref(), Some("Alice"));
    assert_eq!(fill.profile_balance_delta_cents, Some(net));
    assert_eq!(fill.counterparty_balance_delta_cents, Some(-100));
    assert_eq!(total_cash(&world), cash_before);
    // Cancel refunds only the remaining escrow once.
    let alice_after_fill = world.profile(&alice).unwrap().balances.vault_cents;
    let cancelled = world.cancel_wanted_ad(&alice, &ad.id, T0).expect("cancel");
    assert_eq!(cancelled.status, WantedStatus::Cancelled);
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_after_fill + 100
    );
    assert_eq!(world.profile(&alice).unwrap().escrow.vault_cents, 0);
    let err = world
        .cancel_wanted_ad(&alice, &ad.id, T0)
        .expect_err("second cancel");
    assert!(matches!(err, WorldError::WantedAdClosed));
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_after_fill + 100
    );
    // Expiry refunds remaining escrow once.
    let expiring = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(STICKER.to_string()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 500,
                partial_fill: true,
                duration_ms: Some(600_000),
                title: "Expiring".to_string(),
            },
            T0,
        )
        .expect("expiring");
    let before_expiry = world.profile(&alice).unwrap().balances.vault_cents;
    let expiry_at = expiring.expires_at_ms + 1;
    world.world_time_ms = expiry_at;
    world.on_venues_tick(expiry_at);
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        before_expiry + 500
    );
    assert_eq!(world.profile(&alice).unwrap().escrow.vault_cents, 0);
    // A repeated tick does not double-refund.
    world.on_venues_tick(expiry_at + 300_000);
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        before_expiry + 500
    );
    assert_eq!(total_cash(&world), cash_before);
}

#[test]
fn lots_credit_seller_buyer_and_house_with_receipts_and_refund_bids_once() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    let carol = world
        .create_profile("Carol", Difficulty::Standard, None, T0)
        .expect("carol")
        .id;
    fund(&mut world, &alice, 0, 0);
    fund(&mut world, &bob, 200_000, 0);
    fund(&mut world, &carol, 200_000, 0);
    world
        .mint_stack(&alice, STICKER, 6, 600, "test", None, None)
        .expect("mint");
    // Bundle buy-now: buyer pays hammer, seller receives net, house gets fee.
    let bundle = world
        .create_bundle_lot(
            &alice,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 2,
                }],
                price_cents: 1_000,
                duration_days: 1,
                title: "Bundle".to_string(),
                description: String::new(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle");
    let cash_before = total_cash(&world);
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let seller_before = world.profile(&alice).unwrap().balances.vault_cents;
    let buyer_before = world.profile(&bob).unwrap().balances.vault_cents;
    let settled = world.buy_lot_now(&bob, &bundle.id, T0).expect("buy bundle");
    let settlement = settled.settlement.expect("settlement");
    assert_eq!(settlement.commission_cents, 30);
    assert_eq!(settlement.seller_proceeds_cents, 970);
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        seller_before + 970
    );
    assert_eq!(
        world.profile(&bob).unwrap().balances.vault_cents,
        buyer_before - 1_000
    );
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before + 30
    );
    assert_eq!(settlement.buyer_label.as_deref(), Some("Bob"));
    assert_eq!(settlement.seller_label.as_deref(), Some("Alice"));
    assert_eq!(settlement.buyer_balance_delta_cents, Some(-1_000));
    assert_eq!(settlement.seller_balance_delta_cents, Some(970));
    assert_eq!(total_cash(&world), cash_before);

    // Collector auction: consignment fee goes to house, outbid and buy-now
    // refunds return exact payer escrow once.
    {
        let state = world
            .profile_mut(&alice)
            .unwrap()
            .contacts
            .get_mut(&ContactId::IrisChen)
            .expect("iris");
        state.unlocked = true;
        state.level = 3;
    }
    let auction = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Auction".to_string(),
                description: String::new(),
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 2,
                }],
                start_price_cents: 500,
                reserve_price_cents: None,
                buy_now_cents: Some(1_500),
                duration_ms: 21_600_000,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("auction");
    let carol_before = world.profile(&carol).unwrap().balances.vault_cents;
    let bob_before = world.profile(&bob).unwrap().balances.vault_cents;
    world
        .place_lot_bid(&carol, &auction.id, 500, T0)
        .expect("carol bid");
    assert_eq!(
        world.profile(&carol).unwrap().balances.vault_cents,
        carol_before - 500
    );
    world
        .place_lot_bid(&bob, &auction.id, 600, T0)
        .expect("bob bid");
    assert_eq!(
        world.profile(&carol).unwrap().balances.vault_cents,
        carol_before
    );
    assert_eq!(world.profile(&bob).unwrap().escrow.vault_cents, 600);
    let cash_before = total_cash(&world);
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let seller_before = world.profile(&alice).unwrap().balances.vault_cents;
    let settled = world
        .buy_lot_now(&bob, &auction.id, T0)
        .expect("buy auction now");
    let settlement = settled.settlement.expect("auction settlement");
    assert_eq!(settlement.commission_cents, 75);
    assert_eq!(settlement.seller_proceeds_cents, 1_425);
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        seller_before + 1_425
    );
    assert_eq!(
        world.profile(&bob).unwrap().balances.vault_cents,
        bob_before - 1_500
    );
    assert_eq!(world.profile(&bob).unwrap().escrow.vault_cents, 0);
    assert_eq!(
        world.profile(&carol).unwrap().balances.vault_cents,
        carol_before
    );
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before + 75
    );
    assert_eq!(total_cash(&world), cash_before);

    // Auction reserve not met: expires unsold and refunds the bidder once.
    let reserve_lot = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Reserve auction".to_string(),
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 1,
                }],
                start_price_cents: 500,
                reserve_price_cents: Some(1_500),
                duration_ms: 21_600_000,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("reserve lot");
    let carol_before = world.profile(&carol).unwrap().balances.vault_cents;
    world
        .place_lot_bid(&carol, &reserve_lot.id, 700, T0)
        .expect("reserve bid");
    assert_eq!(
        world.profile(&carol).unwrap().balances.vault_cents,
        carol_before - 700
    );
    let end = T0 + 21_600_000 + 1;
    world.world_time_ms = end;
    world.on_venues_tick(end);
    let unsold = world.lot_snapshot(&reserve_lot.id).expect("lot");
    assert_eq!(unsold.status, LotStatus::Unsold);
    assert_eq!(
        world.profile(&carol).unwrap().balances.vault_cents,
        carol_before
    );
    assert_eq!(world.profile(&carol).unwrap().escrow.vault_cents, 0);
    world.on_venues_tick(end + 300_000);
    assert_eq!(
        world.profile(&carol).unwrap().balances.vault_cents,
        carol_before
    );
}

fn total_item_units(world: &World) -> u64 {
    let mut total = u64::try_from(world.inventory.instances.len()).unwrap_or(u64::MAX);
    for stack in world.inventory.stacks.values() {
        total = total.saturating_add(stack.qty);
    }
    for lot in world.lots.lots.values().filter(|lot| lot.is_live()) {
        for item in &lot.items {
            total = total.saturating_add(item.qty);
        }
    }
    total
}

fn assert_no_negative_cash(world: &World) {
    for profile in &world.profiles {
        assert!(profile.balances.vault_cents >= 0);
        assert!(profile.balances.market_cents >= 0);
    }
    for account in world.venue_accounts.accounts.values() {
        assert!(account.vault_cents >= 0);
        assert!(account.market_cents >= 0);
    }
    assert!(world.vault.house.treasury.reserve_cents >= 0);
    assert!(world.vault.house.retail.cash_cents >= 0);
    assert!(world.vault.house.trade_desk.cash_cents >= 0);
}

#[test]
fn randomized_settlement_sequence_conserves_cash_fees_and_items() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    fund(&mut world, &alice, 2_000_000, 2_000_000);
    fund(&mut world, &bob, 2_000_000, 2_000_000);
    ensure_house_stack(&mut world, STICKER, 4);
    assert_no_negative_cash(&world);
    let baseline_cash = total_cash(&world);
    let mut rng = 0x5eed_c0de_1234_5678u64;
    let mut counts = [0usize; 6];
    for step in 0..30u32 {
        rng = rng
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let op = usize::try_from((rng >> 33) % 6).unwrap_or(0);
        counts[op] += 1;
        let before_cash = total_cash(&world);
        match op {
            0 => {
                // Market profile-to-profile full fill.
                world
                    .mint_stack(&alice, STICKER, 1, 100, "test", None, None)
                    .expect("mint market sell");
                let before_items = total_item_units(&world);
                let price = 100 + i64::from(step % 5) * 10;
                world
                    .place_order(
                        &alice,
                        &engine::market::OrderRequest {
                            kind: "limit".to_string(),
                            side: "sell".to_string(),
                            sku: STICKER.to_string(),
                            price_cents: Some(price),
                            qty: 1,
                            ..engine::market::OrderRequest::default()
                        },
                        T0,
                    )
                    .expect("market sell");
                let buy = world
                    .place_order(
                        &bob,
                        &engine::market::OrderRequest {
                            kind: "limit".to_string(),
                            side: "buy".to_string(),
                            sku: STICKER.to_string(),
                            price_cents: Some(price),
                            qty: 1,
                            ..engine::market::OrderRequest::default()
                        },
                        T0,
                    )
                    .expect("market buy");
                assert_eq!(buy.trades.len(), 1);
                assert_eq!(total_item_units(&world), before_items);
            }
            1 => {
                // Vault checkout into profile inventory.
                let before_items = total_item_units(&world);
                let preview = world
                    .preview_checkout(
                        &alice,
                        &CheckoutRequest {
                            items: vec![CheckoutLineRequest {
                                instance_id: None,
                                sku: Some(STICKER.to_string()),
                                qty: Some(1),
                                expected_unit_price_cents: None,
                            }],
                            expected_total_cents: None,
                            accept_changed: false,
                        },
                    )
                    .expect("vault preview");
                world
                    .execute_checkout(
                        &alice,
                        &CheckoutRequest {
                            items: vec![CheckoutLineRequest {
                                instance_id: None,
                                sku: Some(STICKER.to_string()),
                                qty: Some(1),
                                expected_unit_price_cents: None,
                            }],
                            expected_total_cents: Some(preview.total_cents),
                            accept_changed: false,
                        },
                        T0,
                    )
                    .expect("vault checkout");
                assert_eq!(total_item_units(&world), before_items);
            }
            2 => {
                // Vault buyback from profile inventory.
                world
                    .mint_stack(&alice, STICKER, 1, 100, "test", None, None)
                    .expect("mint buyback");
                let before_items = total_item_units(&world);
                world
                    .execute_buyback(
                        &alice,
                        &BuybackRequest {
                            items: vec![BuybackLineRequest {
                                instance_id: None,
                                sku: Some(STICKER.to_string()),
                                qty: Some(1),
                                stack_id: None,
                            }],
                        },
                        T0,
                    )
                    .expect("vault buyback");
                assert_eq!(total_item_units(&world), before_items);
            }
            3 => {
                // Exchange profile-to-profile with top-up + commission.
                world
                    .mint_stack(&alice, STICKER, 1, 100, "test", None, None)
                    .expect("mint exchange alice");
                world
                    .mint_stack(&bob, STICKER, 1, 100, "test", None, None)
                    .expect("mint exchange bob");
                let before_items = total_item_units(&world);
                let offer = world
                    .create_exchange_offer(
                        &alice,
                        &ExchangeOfferRequest {
                            partner_id: format!("profile_{bob}"),
                            give_stacks: vec![StackLine {
                                sku: STICKER.to_string(),
                                qty: 1,
                            }],
                            receive_stacks: vec![StackLine {
                                sku: STICKER.to_string(),
                                qty: 1,
                            }],
                            profile_topup_cents: 10 + i64::from(step % 7),
                            ..ExchangeOfferRequest::default()
                        },
                        T0,
                    )
                    .expect("exchange offer");
                assert_eq!(offer.status, OfferStatus::Pending);
                let accepted = world
                    .accept_exchange_offer(&bob, &offer.id, T0)
                    .expect("exchange accept");
                assert_eq!(accepted.status, OfferStatus::Accepted);
                assert_eq!(total_item_units(&world), before_items);
            }
            4 => {
                // Shop trade with net Vault top-up.
                world
                    .mint_stack(&alice, STICKER, 1, 100, "test", None, None)
                    .expect("mint shop give");
                let before_items = total_item_units(&world);
                let request = engine::exchange::ShopTradeRequest {
                    give_instances: Vec::new(),
                    give_stacks: vec![engine::exchange::ShopGiveStackLine {
                        sku: STICKER.to_string(),
                        qty: 1,
                    }],
                    receive_items: vec![engine::exchange::ShopReceiveLine {
                        instance_id: None,
                        sku: Some(STICKER.to_string()),
                        qty: Some(2),
                        expected_unit_price_cents: None,
                    }],
                    expected_give_value_cents: None,
                    expected_receive_value_cents: None,
                    expected_topup_cents: None,
                };
                let preview = world
                    .preview_shop_trade(&alice, &request)
                    .expect("shop preview");
                assert!(preview.valid && preview.can_execute);
                world
                    .execute_shop_trade(&alice, &request, T0)
                    .expect("shop trade");
                assert_eq!(total_item_units(&world), before_items);
            }
            _ => {
                // Bundle lot buy-now (seller/buyer/commission).
                world
                    .mint_stack(&bob, STICKER, 1, 100, "test", None, None)
                    .expect("mint bundle");
                let before_items = total_item_units(&world);
                let lot = world
                    .create_bundle_lot(
                        &bob,
                        &CreateBundleRequest {
                            stacks: vec![StackLine {
                                sku: STICKER.to_string(),
                                qty: 1,
                            }],
                            price_cents: 250,
                            duration_days: 1,
                            title: "Random bundle".to_string(),
                            description: String::new(),
                            ..CreateBundleRequest::default()
                        },
                        T0,
                    )
                    .expect("bundle create");
                let settled = world.buy_lot_now(&alice, &lot.id, T0).expect("bundle buy");
                assert_eq!(settled.status, LotStatus::Settled);
                assert_eq!(total_item_units(&world), before_items);
            }
        }
        assert_eq!(
            total_cash(&world),
            before_cash,
            "cash conserved on step {step} op {op}"
        );
        assert_no_negative_cash(&world);
    }
    assert_eq!(total_cash(&world), baseline_cash);
    assert!(
        counts.iter().all(|count| *count > 0),
        "all ops exercised: {counts:?}"
    );
}
