//! Task 7 Lot House engine tests: bundle buy-now, collector auctions
//! (consignment gate, fee, bids, reserve/unsold, anti-snipe, buy-now),
//! liquidation lots (Elias gating, LIQUIDATION prints) and operator cancel.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{ContactId, Difficulty, LockKind, LockScope, Venue};
use engine::WorldError;
use engine::lots::{
    CreateAuctionRequest, CreateBundleRequest, CreateLiquidationRequest, LotFilter, LotKind,
    LotStatus, SMALL_LIQUIDATION_POSITIONS,
};
use engine::tape::TapeFilter;
use engine::venues::StackLine;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const SIX_HOURS_MS: i64 = 21_600_000;
const SIX_HOURS_TICKS: u64 = 72;

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn unlock(world: &mut World, profile: &str, contact: ContactId, level: u8) {
    let state = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&contact)
        .expect("contact");
    state.unlocked = true;
    state.level = level;
}

fn skus(world: &World) -> (String, String) {
    let mut stackable = None;
    let mut unique = None;
    for (id, meta) in &world.catalog.skus {
        if meta.stackable && stackable.is_none() {
            stackable = Some(id.clone());
        }
        if !meta.stackable && unique.is_none() {
            unique = Some(id.clone());
        }
    }
    (stackable.expect("stack"), unique.expect("unique"))
}

fn tape_for(world: &World, venue: Venue) -> Vec<engine::tape::TapeEntry> {
    world
        .tape_query(&TapeFilter {
            venue: Some(venue),
            limit: 500,
            ..TapeFilter::default()
        })
        .items
}

#[test]
fn bundle_lot_escrow_buy_tape_sum_basis_and_cancel() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    let (stack_sku, unique_sku) = skus(&world);
    world
        .mint_stack(&alice, &stack_sku, 5, 500, "test", None, None)
        .expect("mint stack");
    let instance_id = world
        .mint_instance(
            &alice,
            &unique_sku,
            100_000,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("mint instance");
    let request = CreateBundleRequest {
        instances: vec![instance_id.clone()],
        stacks: vec![StackLine {
            sku: stack_sku.clone(),
            qty: 2,
        }],
        price_cents: 1_000,
        duration_days: 2,
        title: "Starter bundle".to_string(),
        description: "Mixed stack and unique".to_string(),
    };
    let preview = world.preview_bundle_lot(&request).expect("preview");
    assert!(preview.fvm_total_cents > 0);
    assert!(preview.suggested_price_cents > 0);
    assert_eq!(preview.item_count, 2);
    assert_eq!(preview.unit_count, 3);
    let lot = world
        .create_bundle_lot(&alice, &request, T0)
        .expect("bundle");
    assert_eq!(lot.kind, LotKind::BundleBuyNow);
    assert_eq!(lot.status, LotStatus::Live);
    // Items are escrowed.
    assert_eq!(world.instance(&instance_id).expect("inst").owner_id, alice);
    assert!(world.instance(&instance_id).expect("inst").is_escrowed());
    assert_eq!(world.available_units(&alice, &stack_sku, true), 3);
    // Self buy rejected.
    let err = world
        .buy_lot_now(&alice, &lot.id, T0)
        .expect_err("self buy");
    assert!(matches!(err, WorldError::LotSelfBid));
    let alice_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let bob_before = world.profile(&bob).expect("bob").balances.vault_cents;
    let settled = world.buy_lot_now(&bob, &lot.id, T0).expect("buy");
    assert_eq!(settled.status, LotStatus::Settled);
    let settlement = settled.settlement.expect("settlement");
    assert_eq!(settlement.hammer_cents, 1_000);
    assert_eq!(settlement.commission_cents, 30);
    assert_eq!(settlement.seller_proceeds_cents, 970);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        alice_before + 970
    );
    assert_eq!(
        world.profile(&bob).expect("bob").balances.vault_cents,
        bob_before - 1_000
    );
    let prints = tape_for(&world, Venue::Bundle);
    assert_eq!(prints.len(), 2);
    assert_eq!(prints.iter().map(|p| p.gross_cents).sum::<i64>(), 1_000);
    assert!(
        prints
            .iter()
            .all(|p| p.buyer_id == bob && p.seller_id == alice)
    );
    // Buyer items locked 30m and allocated basis sums to the lot price.
    let received_instance = world.instance(&instance_id).expect("inst");
    assert_eq!(received_instance.owner_id, bob);
    assert_eq!(received_instance.lock_kind, Some(LockKind::Purchase));
    assert_eq!(received_instance.lock_scope, LockScope::Market);
    assert!(received_instance.unlock_at_ms.unwrap_or(0) > world.world_time_ms);
    let received_stack = world
        .owned_stacks(&bob)
        .into_iter()
        .find(|stack| stack.sku == stack_sku && stack.qty == 2)
        .expect("buyer stack");
    assert_eq!(received_stack.lock_scope, LockScope::Market);
    assert_eq!(
        received_instance.cost_basis_cents + received_stack.cost_basis_total_cents,
        1_000
    );

    // Cancel returns escrowed items without fee and without prints.
    let bundle2 = world
        .create_bundle_lot(
            &alice,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                price_cents: 500,
                duration_days: 1,
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle2");
    let tape_before = world.tape.entries.len();
    let cancelled = world.cancel_lot(&alice, &bundle2.id, T0).expect("cancel");
    world
        .validate_supply_ledger()
        .expect("ledger valid after bundle lot flows");
    assert_eq!(cancelled.status, LotStatus::Cancelled);
    assert_eq!(world.available_units(&alice, &stack_sku, true), 3);
    assert_eq!(world.tape.entries.len(), tape_before);
}

#[test]
fn collector_auction_consignment_fee_bids_reserve_unsold_buy_now_and_anti_snipe() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    let carol = world
        .create_profile("Carol", Difficulty::Casual, None, T0)
        .expect("carol")
        .id;
    let (stack_sku, _) = skus(&world);
    // Without Iris/Mira access consignment is locked/trust too low.
    let base_request = CreateAuctionRequest {
        title: "Rare bundle".to_string(),
        description: "Two units".to_string(),
        stacks: vec![StackLine {
            sku: stack_sku.clone(),
            qty: 2,
        }],
        start_price_cents: 1_000,
        reserve_price_cents: None,
        buy_now_cents: None,
        duration_ms: SIX_HOURS_MS,
        ..CreateAuctionRequest::default()
    };
    let err = world
        .create_auction_lot(&alice, &base_request, T0)
        .expect_err("locked");
    assert!(matches!(err, WorldError::ContactLocked { .. }));
    unlock(&mut world, &alice, ContactId::IrisChen, 2);
    let err = world
        .create_auction_lot(&alice, &base_request, T0)
        .expect_err("trust");
    assert!(matches!(err, WorldError::TrustTooLow { .. }));
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    world
        .mint_stack(&alice, &stack_sku, 20, 2_000, "test", None, None)
        .expect("mint");
    let balance_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let auction = world
        .create_auction_lot(&alice, &base_request, T0)
        .expect("auction");
    assert_eq!(auction.kind, LotKind::CollectorAuction);
    assert_eq!(auction.listing_fee_cents, 200);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        balance_before - 200
    );
    // Self bid rejected.
    let err = world
        .place_lot_bid(&alice, &auction.id, 1_000, T0)
        .expect_err("self bid");
    assert!(matches!(err, WorldError::LotSelfBid));
    // Bob bids start price; escrow held.
    let bob_before = world.profile(&bob).expect("bob").balances.vault_cents;
    world
        .place_lot_bid(&bob, &auction.id, 1_000, T0)
        .expect("bob bid");
    assert_eq!(
        world.profile(&bob).expect("bob").balances.vault_cents,
        bob_before - 1_000
    );
    assert_eq!(world.profile(&bob).expect("bob").escrow.vault_cents, 1_000);
    // Too-low bid rejected.
    let err = world
        .place_lot_bid(&carol, &auction.id, 1_049, T0)
        .expect_err("low");
    assert!(matches!(
        err,
        WorldError::LotBidTooLow {
            minimum_cents: 1_050
        }
    ));
    // Outbid auto-refunds Bob.
    world
        .place_lot_bid(&carol, &auction.id, 1_050, T0)
        .expect("carol bid");
    assert_eq!(
        world.profile(&bob).expect("bob").balances.vault_cents,
        bob_before
    );
    assert_eq!(world.profile(&bob).expect("bob").escrow.vault_cents, 0);
    assert_eq!(
        world.profile(&carol).expect("carol").escrow.vault_cents,
        1_050
    );
    // Seller cannot cancel an auction with bids.
    let err = world
        .cancel_lot(&alice, &auction.id, T0)
        .expect_err("has bids");
    assert!(matches!(err, WorldError::LotHasBids));

    // Anti-snipe: bid within final 5 minutes extends by 5 minutes max 6 times.
    for expected_extensions in 1..=6u8 {
        {
            let lot = world.lots.lots.get_mut(&auction.id).expect("lot");
            lot.end_at_ms = world.world_time_ms + 100_000;
        }
        let bid = world.lot_snapshot(&auction.id).expect("snapshot");
        let next = world.lot_min_next_bid(&bid);
        world
            .place_lot_bid(&bob, &auction.id, next, T0)
            .expect("anti-snipe bid");
        let lot = world.lot_snapshot(&auction.id).expect("lot");
        assert_eq!(lot.extensions, expected_extensions);
        assert!(lot.end_at_ms >= world.world_time_ms + 300_000 + 90_000);
    }
    // 7th bid in final window does not extend further.
    {
        let lot = world.lots.lots.get_mut(&auction.id).expect("lot");
        lot.end_at_ms = world.world_time_ms + 100_000;
    }
    let bid = world.lot_snapshot(&auction.id).expect("snapshot");
    let next = world.lot_min_next_bid(&bid);
    world
        .place_lot_bid(&carol, &auction.id, next, T0)
        .expect("7th bid");
    let lot = world.lot_snapshot(&auction.id).expect("lot");
    assert_eq!(lot.extensions, 6);
    assert_eq!(lot.end_at_ms, world.world_time_ms + 100_000);

    // Reserve not met => unsold, refund leader, return items, no prints.
    let reserve_request = CreateAuctionRequest {
        title: "Reserve auction".to_string(),
        stacks: vec![StackLine {
            sku: stack_sku.clone(),
            qty: 1,
        }],
        start_price_cents: 1_000,
        reserve_price_cents: Some(2_000),
        duration_ms: SIX_HOURS_MS,
        ..base_request.clone()
    };
    let reserve_lot = world
        .create_auction_lot(&alice, &reserve_request, T0)
        .expect("reserve lot");
    let leader_before = world.profile(&bob).expect("bob").balances.vault_cents;
    world
        .place_lot_bid(&bob, &reserve_lot.id, 1_500, T0)
        .expect("bid below reserve");
    let prints_before_unsold = tape_for(&world, Venue::Auction).len();
    world.advance_ticks(SIX_HOURS_TICKS + 1);
    let unsold = world.lot_snapshot(&reserve_lot.id).expect("lot");
    assert_eq!(unsold.status, LotStatus::Unsold);
    assert_eq!(
        world.profile(&bob).expect("bob").balances.vault_cents,
        leader_before
    );
    assert_eq!(world.profile(&bob).expect("bob").escrow.vault_cents, 0);
    assert_eq!(
        tape_for(&world, Venue::Auction)
            .iter()
            .filter(|print| print.related_ids.contains(&reserve_lot.id))
            .count(),
        0
    );
    let _ = prints_before_unsold;

    // Winning settlement: hammer − 5% to seller, prints sum to hammer.
    let win_request = CreateAuctionRequest {
        title: "Winning auction".to_string(),
        stacks: vec![StackLine {
            sku: stack_sku.clone(),
            qty: 2,
        }],
        start_price_cents: 1_000,
        reserve_price_cents: Some(1_200),
        duration_ms: SIX_HOURS_MS,
        ..base_request.clone()
    };
    let win_lot = world
        .create_auction_lot(&alice, &win_request, T0)
        .expect("win lot");
    world
        .place_lot_bid(&bob, &win_lot.id, 1_500, T0)
        .expect("winning bid");
    let seller_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let buyer_before = world.profile(&bob).expect("bob").balances.vault_cents;
    world.advance_ticks(SIX_HOURS_TICKS + 1);
    let won = world.lot_snapshot(&win_lot.id).expect("won");
    assert_eq!(won.status, LotStatus::Settled);
    let settlement = won.settlement.expect("settlement");
    assert_eq!(settlement.hammer_cents, 1_500);
    assert_eq!(settlement.commission_cents, 75);
    assert_eq!(settlement.seller_proceeds_cents, 1_425);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        seller_before + 1_425
    );
    assert_eq!(
        world.profile(&bob).expect("bob").balances.vault_cents,
        buyer_before
    );
    let prints = tape_for(&world, Venue::Auction);
    let lot_prints: Vec<_> = prints
        .iter()
        .filter(|print| print.related_ids.contains(&win_lot.id))
        .collect();
    assert_eq!(lot_prints.len(), 1);
    assert_eq!(lot_prints[0].gross_cents, 1_500);
    let buyer_stack = world
        .owned_stacks(&bob)
        .into_iter()
        .find(|stack| stack.sku == stack_sku && stack.cost_basis_total_cents == 1_500)
        .expect("buyer auction stack");
    assert_eq!(buyer_stack.qty, 2);
    assert_eq!(buyer_stack.lock_kind, Some(LockKind::Purchase));

    // Buy-now on an auction refunds the standing leader and settles immediately.
    let buy_now_request = CreateAuctionRequest {
        title: "Buy now auction".to_string(),
        stacks: vec![StackLine {
            sku: stack_sku.clone(),
            qty: 1,
        }],
        start_price_cents: 1_000,
        reserve_price_cents: Some(1_500),
        buy_now_cents: Some(3_000),
        duration_ms: SIX_HOURS_MS,
        ..base_request
    };
    let buy_lot = world
        .create_auction_lot(&alice, &buy_now_request, T0)
        .expect("buy-now lot");
    world
        .place_lot_bid(&bob, &buy_lot.id, 1_500, T0)
        .expect("leader");
    let bob_before_buy = world.profile(&bob).expect("bob").balances.vault_cents;
    let carol_before = world.profile(&carol).expect("carol").balances.vault_cents;
    let alice_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let bought = world.buy_lot_now(&carol, &buy_lot.id, T0).expect("buy now");
    assert_eq!(bought.status, LotStatus::Settled);
    let settlement = bought.settlement.expect("settlement");
    assert_eq!(settlement.hammer_cents, 3_000);
    assert_eq!(settlement.seller_proceeds_cents, 2_850);
    assert_eq!(
        world.profile(&bob).expect("bob").balances.vault_cents,
        bob_before_buy + 1_500
    );
    assert_eq!(world.profile(&bob).expect("bob").escrow.vault_cents, 0);
    assert_eq!(
        world.profile(&carol).expect("carol").balances.vault_cents,
        carol_before - 3_000
    );
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        alice_before + 2_850
    );
}

#[test]
fn liquidation_lots_elias_gating_prints_operator_cancel_and_watchers() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    let (stack_sku, _) = skus(&world);
    let firm = "firm_insolvent_1";
    world
        .mint_stack(firm, &stack_sku, 10, 100, "firm", None, None)
        .expect("mint firm");
    let positions = SMALL_LIQUIDATION_POSITIONS;
    let mut stacks = vec![StackLine {
        sku: stack_sku.clone(),
        qty: 2,
    }];
    for i in 1..positions {
        let extra_sku = match world
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| meta.stackable)
            .map(|(id, _)| id.clone())
            .nth(i)
        {
            Some(sku) => sku,
            None => stack_sku.clone(),
        };
        if extra_sku != stack_sku {
            world
                .mint_stack(firm, &extra_sku, 1, 10, "firm", None, None)
                .expect("mint extra");
        }
        stacks.push(StackLine {
            sku: extra_sku,
            qty: 1,
        });
    }
    let lot = world
        .create_liquidation_lot(
            firm,
            &CreateLiquidationRequest {
                title: "Failed firm liquidation".to_string(),
                description: "Forced sale".to_string(),
                stacks,
                start_price_cents: 1_000,
                reserve_price_cents: None,
                buy_now_cents: Some(2_500),
                duration_ms: SIX_HOURS_MS,
                source: "liquidation:firm_insolvent_1".to_string(),
                ..CreateLiquidationRequest::default()
            },
            T0,
        )
        .expect("liquidation lot");
    assert_eq!(lot.kind, LotKind::Liquidation);
    // Public preview is locked without Elias access; contents hidden.
    let public_view = world.lot_detail(None, &lot.id).expect("view");
    assert!(public_view.preview_locked);
    assert!(public_view.items.is_empty());
    assert!(public_view.reserve_price_cents.is_none());
    // Bidding locked without Elias.
    let err = world
        .place_lot_bid(&bob, &lot.id, 1_000, T0)
        .expect_err("locked");
    assert!(matches!(err, WorldError::ContactLocked { .. }));
    // Elias L1 still cannot preview/access.
    unlock(&mut world, &bob, ContactId::EliasWard, 1);
    let view_l1 = world.lot_detail(Some(&bob), &lot.id).expect("view l1");
    assert!(view_l1.preview_locked);
    let err = world
        .place_lot_bid(&bob, &lot.id, 1_000, T0)
        .expect_err("trust");
    assert!(matches!(err, WorldError::TrustTooLow { .. }));
    // Elias L2 can preview and bid/buy small lots.
    unlock(&mut world, &bob, ContactId::EliasWard, 2);
    let view_l2 = world.lot_detail(Some(&bob), &lot.id).expect("view l2");
    assert!(!view_l2.preview_locked);
    assert_eq!(view_l2.items.len(), positions);
    world
        .place_lot_bid(&bob, &lot.id, 1_000, T0)
        .expect("bid l2");
    let bob_before = world.profile(&bob).expect("bob").balances.vault_cents;
    let settled = world
        .buy_lot_now(&bob, &lot.id, T0)
        .expect("buy liquidation");
    assert_eq!(settled.status, LotStatus::Settled);
    let settlement = settled.settlement.expect("settlement");
    assert_eq!(settlement.hammer_cents, 2_500);
    assert_eq!(settlement.commission_cents, 125);
    assert_eq!(settlement.seller_proceeds_cents, 2_375);
    assert_eq!(
        world.venue_balance(firm, domain::enums::Wallet::Vault),
        2_375
    );
    assert_eq!(
        world.profile(&bob).expect("bob").balances.vault_cents,
        bob_before + 1_000 - 2_500
    );
    let prints = tape_for(&world, Venue::Liquidation);
    assert_eq!(prints.len(), positions);
    assert_eq!(prints.iter().map(|p| p.gross_cents).sum::<i64>(), 2_500);
    assert!(
        prints
            .iter()
            .all(|p| p.venue == Venue::Liquidation && p.buyer_id == bob)
    );
    // Liquidation acquisitions receive a Both-scope purchase lock: no instant
    // NonMarket (Vault buyback/Exchange) or Market resale edge while locked.
    let owned = world.owned_stacks(&bob);
    assert!(!owned.is_empty());
    for stack in &owned {
        assert_eq!(stack.lock_scope, LockScope::Both);
        assert_eq!(stack.lock_kind, Some(LockKind::Purchase));
        assert!(stack.unlock_at_ms.unwrap_or(0) > T0);
    }
    let locked_sku = owned[0].sku.clone();
    let err = world
        .preview_buyback(
            &bob,
            &engine::vault::BuybackRequest {
                items: vec![engine::vault::BuybackLineRequest {
                    instance_id: None,
                    sku: Some(locked_sku.clone()),
                    qty: Some(1),
                    stack_id: None,
                }],
            },
        )
        .expect_err("liquidation purchase must not be instantly resellable");
    assert!(matches!(err, WorldError::ItemLocked { .. }));
    world.advance_ticks(7);
    let unlocked = world
        .owned_stacks(&bob)
        .into_iter()
        .find(|stack| stack.sku == locked_sku && stack.qty > 0)
        .expect("unlocked stack");
    assert!(!unlocked.is_locked_for(world.world_time_ms, domain::enums::TradePlatform::NonMarket));
    world
        .preview_buyback(
            &bob,
            &engine::vault::BuybackRequest {
                items: vec![engine::vault::BuybackLineRequest {
                    instance_id: None,
                    sku: Some(unlocked.sku.clone()),
                    qty: Some(1),
                    stack_id: None,
                }],
            },
        )
        .expect("buyback available after purchase lock");

    // Filters and watchers.
    world.set_lot_watch(&alice, &lot.id, true).expect("watch");
    let watched = world
        .list_lots(
            Some(&alice),
            &LotFilter {
                kind: Some("liquidation".to_string()),
                watching: true,
                ..LotFilter::default()
            },
        )
        .expect("filter");
    assert_eq!(watched.len(), 1);
    assert!(watched[0].watching);
    assert_eq!(watched[0].watcher_count, 1);
    let mine = world.bids_by_profile(&bob);
    assert_eq!(mine.len(), 1);
    assert_eq!(mine[0].lot_id, lot.id);

    // Operator cancel refunds standing bids and returns items.
    let (stack2, _) = skus(&world);
    let cancel_lot = world
        .create_liquidation_lot(
            firm,
            &CreateLiquidationRequest {
                title: "Operator cancel test".to_string(),
                stacks: vec![StackLine {
                    sku: stack2.clone(),
                    qty: 1,
                }],
                start_price_cents: 500,
                duration_ms: SIX_HOURS_MS,
                ..CreateLiquidationRequest::default()
            },
            T0,
        )
        .expect("cancel lot");
    world
        .place_lot_bid(&bob, &cancel_lot.id, 500, T0)
        .expect("bid cancel lot");
    let bob_before_cancel = world.profile(&bob).expect("bob").balances.vault_cents;
    let cancelled = world
        .operator_cancel_lot(&cancel_lot.id, "audit hold", T0)
        .expect("operator cancel");
    assert_eq!(cancelled.status, LotStatus::Cancelled);
    assert_eq!(
        world.profile(&bob).expect("bob").balances.vault_cents,
        bob_before_cancel + 500
    );
    assert_eq!(world.profile(&bob).expect("bob").escrow.vault_cents, 0);
    let _ = alice;
}

#[test]
fn lots_atomic_failures_buy_now_leader_rollback_and_liquidation_preview_privacy() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    let carol = world
        .create_profile("Carol", Difficulty::Casual, None, T0)
        .expect("carol")
        .id;
    let (stack_sku, unique_sku) = skus(&world);
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    world
        .mint_stack(&alice, &stack_sku, 10, 1_000, "test", None, None)
        .expect("mint");
    // Invalid auction listing (locked item) must not charge the listing fee
    // or leave escrow behind.
    let locked_instance = world
        .mint_instance(
            &alice,
            &unique_sku,
            100_000,
            None,
            None,
            100,
            "test",
            Some(T0 + 3_600_000),
            Some(LockKind::Purchase),
        )
        .expect("mint locked");
    let alice_balance_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let lots_before = world.lots.lots.len();
    let err = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Locked item auction".to_string(),
                instances: vec![locked_instance.clone()],
                start_price_cents: 1_000,
                duration_ms: SIX_HOURS_MS,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect_err("locked item");
    assert!(matches!(err, WorldError::ItemLocked { .. }));
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        alice_balance_before
    );
    assert_eq!(world.lots.lots.len(), lots_before);
    assert!(
        !world
            .instance(&locked_instance)
            .expect("inst")
            .is_escrowed()
    );

    // Bundle and auction with a market seed that will be removed before
    // settlement to inject a late print failure.
    let bundle = world
        .create_bundle_lot(
            &alice,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                price_cents: 1_000,
                duration_days: 1,
                title: "Atomic bundle".to_string(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle");
    let auction = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Atomic auction".to_string(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                start_price_cents: 1_000,
                buy_now_cents: Some(3_000),
                duration_ms: SIX_HOURS_MS,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("auction");
    world
        .place_lot_bid(&bob, &auction.id, 1_000, T0)
        .expect("bid");
    world.market.seeds.remove(&stack_sku);
    let tape_before = world.tape.entries.len();
    let bob_balance_after_bid = world.profile(&bob).expect("bob").balances.vault_cents;
    let bob_escrow = world.profile(&bob).expect("bob").escrow.vault_cents;
    let carol_before = world.profile(&carol).expect("carol").balances.vault_cents;
    let alice_stacks_before: Vec<_> = world
        .owned_stacks(&alice)
        .iter()
        .map(|stack| (stack.id.clone(), stack.sku.clone(), stack.qty))
        .collect();
    let err = world
        .buy_lot_now(&bob, &bundle.id, T0)
        .expect_err("late bundle failure");
    assert!(matches!(err, WorldError::InvalidSku(_)));
    assert_eq!(
        world.lot_snapshot(&bundle.id).expect("lot").status,
        LotStatus::Live
    );
    assert_eq!(
        world.profile(&bob).expect("bob").balances.vault_cents,
        bob_balance_after_bid
    );
    assert_eq!(
        world
            .owned_stacks(&alice)
            .iter()
            .map(|stack| (stack.id.clone(), stack.sku.clone(), stack.qty))
            .collect::<Vec<_>>(),
        alice_stacks_before
    );
    assert_eq!(world.tape.entries.len(), tape_before);

    // Buy-now on the auction refunds the leader inside the settlement; the
    // injected failure must roll that refund back too.
    let err = world
        .buy_lot_now(&carol, &auction.id, T0)
        .expect_err("late auction buy-now failure");
    assert!(matches!(err, WorldError::InvalidSku(_)));
    assert_eq!(
        world.profile(&bob).expect("bob").balances.vault_cents,
        bob_balance_after_bid
    );
    assert_eq!(
        world.profile(&bob).expect("bob").escrow.vault_cents,
        bob_escrow
    );
    assert_eq!(
        world.profile(&carol).expect("carol").balances.vault_cents,
        carol_before
    );
    let after = world.lot_snapshot(&auction.id).expect("auction");
    assert_eq!(after.status, LotStatus::Live);
    assert_eq!(after.highest_bidder_id.as_deref(), Some(bob.as_str()));
    assert_eq!(
        after
            .bids
            .iter()
            .find(|bid| bid.bidder_id == bob)
            .expect("bob bid")
            .status,
        engine::lots::LotBidStatus::Active
    );
    assert_eq!(world.tape.entries.len(), tape_before);

    // Liquidation preview privacy: search must not leak hidden contents, and
    // locked viewers must not receive settlement allocations.
    let (mut world2, alice2) = setup("Alice");
    let bob2 = world2
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob2")
        .id;
    let (liq_sku, _) = skus(&world2);
    let firm = "firm_privacy";
    world2
        .mint_stack(firm, &liq_sku, 5, 100, "firm", None, None)
        .expect("mint firm");
    let liq = world2
        .create_liquidation_lot(
            firm,
            &CreateLiquidationRequest {
                title: "Hidden liquidation".to_string(),
                description: "Contents require preview access".to_string(),
                stacks: vec![StackLine {
                    sku: liq_sku.clone(),
                    qty: 1,
                }],
                start_price_cents: 500,
                buy_now_cents: Some(1_000),
                duration_ms: SIX_HOURS_MS,
                source: "liquidation:firm_privacy".to_string(),
                ..CreateLiquidationRequest::default()
            },
            T0,
        )
        .expect("liquidation");
    let search = LotFilter {
        kind: Some("liquidation".to_string()),
        search: Some(liq_sku.to_lowercase()),
        ..LotFilter::default()
    };
    assert!(
        world2
            .list_lots(None, &search)
            .expect("list anonymous")
            .is_empty()
    );
    unlock(&mut world2, &bob2, ContactId::EliasWard, 2);
    assert_eq!(
        world2
            .list_lots(Some(&bob2), &search)
            .expect("list viewer")
            .len(),
        1
    );
    world2
        .buy_lot_now(&bob2, &liq.id, T0)
        .expect("buy liquidation");
    let public_view = world2.lot_detail(None, &liq.id).expect("public view");
    assert!(public_view.preview_locked);
    assert!(public_view.items.is_empty());
    assert!(public_view.settlement.is_none());
    assert!(
        world2
            .list_lots(None, &search)
            .expect("list anonymous after")
            .is_empty()
    );
    let viewer_view = world2
        .lot_detail(Some(&bob2), &liq.id)
        .expect("viewer view");
    assert!(!viewer_view.preview_locked);
    let settlement = viewer_view.settlement.expect("viewer settlement");
    assert_eq!(settlement.allocations.len(), 1);
    assert_eq!(settlement.allocations[0].sku, liq_sku);
    let _ = alice2;
}
