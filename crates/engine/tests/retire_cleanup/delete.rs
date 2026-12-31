//! Profile deletion: session cleanup, terminal public history and blockers.

use domain::enums::{ContactId, Difficulty};
use engine::WorldError;
use engine::credit::CreditBorrowRequest;
use engine::exchange::{ExchangeOfferRequest, OfferStatus};
use engine::idempotency::{IdempotencyEntry, IdempotencyState};
use engine::lots::{CreateAuctionRequest, CreateBundleRequest, LotStatus};
use engine::market::requests::OrderRequest;
use engine::predictions::{OutcomeSide, PredictionMarketStatus, PredictionTradeRequest};
use engine::trade_journal::TradeJournalNoteRequest;
use engine::vault::QuotaUsage;
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedStatus};
use engine::world::World;
use serde_json::json;

use super::support::*;

#[test]
fn delete_profile_active_session_ends_session_and_removes_private_state() {
    let (mut world, alice, bob) = setup();
    let (stack_sku, unique_sku) = skus(&world);
    world
        .mint_stack(&alice, &stack_sku, 10, 1_000, "test", None, None)
        .expect("alice stack");
    let collateral = world
        .mint_instance(
            &alice,
            &unique_sku,
            100_000,
            None,
            None,
            10_000,
            "test",
            None,
            None,
        )
        .expect("alice instance");
    world
        .mint_stack(&bob, &stack_sku, 5, 500, "test", None, None)
        .expect("bob stack");
    world.office_ensure(&alice).expect("office");
    world.join_league(&alice, T0).expect("league");
    world
        .upsert_trade_journal_note(
            &alice,
            "tape-1",
            &TradeJournalNoteRequest {
                tags: None,
                note: Some("private note".to_string()),
                thesis: None,
            },
            T0,
        )
        .expect("journal");
    world
        .select_session(&alice, false, T0)
        .expect("select alice");
    assert_eq!(
        world
            .active_session
            .as_ref()
            .map(|session| session.profile_id.as_str()),
        Some(alice.as_str())
    );
    let order = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: stack_sku.clone(),
                price_cents: Some(100),
                qty: 1,
                ..Default::default()
            },
            T0,
        )
        .expect("order");
    let wanted = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(DAY),
                title: "Open wanted".to_string(),
            },
            T0,
        )
        .expect("wanted ad");
    let exchange = world
        .create_exchange_offer(
            &alice,
            &ExchangeOfferRequest {
                partner_id: format!("profile_{bob}"),
                give_stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                partner_topup_cents: 1,
                ..ExchangeOfferRequest::default()
            },
            T0,
        )
        .expect("exchange offer");
    let quiet_id = quiet_open_deal(&mut world, &alice);
    // Alice owns an auction with Bob's active bid; Bob owns an auction with
    // Alice's active bid.
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    unlock(&mut world, &bob, ContactId::IrisChen, 3);
    let alice_lot = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Alice auction".to_string(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                start_price_cents: 100,
                duration_ms: DAY,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("alice lot");
    world
        .place_lot_bid(&bob, &alice_lot.id, 100, T0)
        .expect("bob bid");
    let bob_lot = world
        .create_auction_lot(
            &bob,
            &CreateAuctionRequest {
                title: "Bob auction".to_string(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                start_price_cents: 100,
                duration_ms: DAY,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("bob lot");
    world
        .place_lot_bid(&alice, &bob_lot.id, 100, T0)
        .expect("alice bid");
    world
        .add_credit_collateral(
            &alice,
            &engine::credit::CreditCollateralRequest {
                instance_ids: vec![collateral.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("collateral");
    world
        .borrow_credit(
            &alice,
            &CreditBorrowRequest {
                principal_cents: 100,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow");
    world.vault.quotas.insert(
        alice.clone(),
        vec![QuotaUsage {
            at_ms: T0,
            sku: stack_sku.clone(),
            units: 2,
            value_cents: 200,
        }],
    );
    let idem_key = IdempotencyState::map_key(&alice, "market.order.create", "delete-key");
    world.idempotency.insert(
        idem_key.clone(),
        IdempotencyEntry {
            profile_id: alice.clone(),
            scope: "market.order.create".to_string(),
            request_hash: 1,
            status: 200,
            response: json!({ "ok": true }),
            revision: 1,
            world_time_ms: T0,
            created_at_ms: T0,
        },
    );
    let revision_before = world.revision;
    let bob_profile_before = world.profile(&bob).cloned().expect("bob");
    let deleted = world.delete_profile(&alice, T0 + 1_000).expect("delete");
    assert_eq!(deleted.id, alice);
    assert_eq!(deleted.name, "Alice");

    assert!(world.profile(&alice).is_none());
    assert!(world.active_session.is_none());
    assert_eq!(world.speed, 1);
    assert_eq!(world.session_ended_at_ms, Some(T0 + 1_000));
    assert!(world.revision > revision_before);
    assert!(!world.profile_has_open_references(&alice));
    assert!(
        !world
            .inventory
            .instances
            .values()
            .any(|item| item.owner_id == alice)
    );
    assert!(
        !world
            .inventory
            .stacks
            .values()
            .any(|item| item.owner_id == alice)
    );
    assert!(!world.progression.players.contains_key(&alice));
    assert!(!world.office.offices.contains_key(&alice));
    assert!(!world.credit.accounts.contains_key(&alice));
    assert!(!world.vault.quotas.contains_key(&alice));
    assert!(!world.trade_journal.profiles.contains_key(&alice));
    assert!(!world.leagues.league.memberships.contains_key(&alice));
    assert!(!world.idempotency.entries.contains_key(&idem_key));
    assert_eq!(world.credit.house_credit_outstanding_cents, 0);
    // Open positions were cancelled/refunded before purge.
    assert_eq!(
        world.market.orders.get(&order.order.id),
        None,
        "private market order record is removed with the profile"
    );
    assert_eq!(world.wanted.ads[&wanted.id].status, WantedStatus::Cancelled);
    assert_eq!(world.wanted.ads[&wanted.id].escrow_remaining_cents, 0);
    assert_eq!(
        world.exchange.offers[&exchange.id].status,
        OfferStatus::Cancelled
    );
    assert!(
        !world.quiet.deals.contains_key(&quiet_id),
        "private Quiet deal history is removed with the profile"
    );
    let alice_lot_after = &world.lots.lots[&alice_lot.id];
    assert_eq!(alice_lot_after.status, LotStatus::Cancelled);
    assert_eq!(
        alice_lot_after.bids[0].status,
        engine::lots::LotBidStatus::Refunded
    );
    let bob_lot_after = &world.lots.lots[&bob_lot.id];
    assert_eq!(bob_lot_after.status, LotStatus::Live);
    assert!(
        bob_lot_after
            .bids
            .iter()
            .all(|bid| bid.bidder_id != alice
                || bid.status == engine::lots::LotBidStatus::Refunded)
    );
    assert!(!bob_lot_after.watchers.contains(&alice));
    // Bob's profile and balances remain untouched apart from expected bid
    // refunds/returns.
    assert!(world.profile(&bob).is_some());
    assert_eq!(
        world.profile(&bob).expect("bob").name,
        bob_profile_before.name
    );
    assert!(!world.profile(&bob).expect("bob").retired);
    // Idempotent cleanup: a second delete returns profile_not_found and does
    // not mutate the snapshot.
    let snapshot_before_repeat = world.to_snapshot_value().expect("snapshot");
    assert!(matches!(
        world.delete_profile(&alice, T0 + 2_000),
        Err(WorldError::ProfileNotFound)
    ));
    assert_eq!(
        world.to_snapshot_value().expect("snapshot"),
        snapshot_before_repeat
    );
}

#[test]
fn delete_profile_preserves_terminal_public_history_and_excludes_rankings() {
    let (mut world, alice, bob) = setup();
    let (stack_sku, _unique_sku) = skus(&world);
    world
        .mint_stack(&alice, &stack_sku, 20, 2_000, "test", None, None)
        .expect("alice stack");
    world
        .mint_stack(&bob, &stack_sku, 20, 2_000, "test", None, None)
        .expect("bob stack");

    // Wanted history: Alice buys from Bob (filled ad) and Bob buys from Alice
    // (fill whose seller is the later-deleted actor).
    let alice_ad = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Alice filled ad".to_string(),
            },
            T0,
        )
        .expect("alice ad");
    world
        .fulfill_wanted_ad(
            &bob,
            &alice_ad.id,
            &engine::wanted::WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
            },
            T0,
        )
        .expect("bob fills alice ad");
    let bob_ad = world
        .create_wanted_ad(
            &bob,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 120,
                partial_fill: false,
                duration_ms: Some(DAY),
                title: "Bob filled ad".to_string(),
            },
            T0,
        )
        .expect("bob ad");
    let alice_fill = world
        .fulfill_wanted_ad(
            &alice,
            &bob_ad.id,
            &engine::wanted::WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
            },
            T0,
        )
        .expect("alice fills bob ad");
    assert_eq!(alice_fill.seller_id, alice);

    // Lot settlement: Alice sells a bundle to Bob (settlement seller = Alice).
    let bundle = world
        .create_bundle_lot(
            &alice,
            &CreateBundleRequest {
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 2,
                }],
                price_cents: 500,
                duration_days: 2,
                title: "Alice bundle".to_string(),
                description: String::new(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle");
    let settled_lot = world
        .buy_lot_now(&bob, &bundle.id, T0)
        .expect("bob buys bundle");
    assert_eq!(settled_lot.status, LotStatus::Settled);
    let settlement = settled_lot.settlement.clone().expect("settlement");
    assert_eq!(settlement.seller_id, alice);

    // Terminal bid history: Alice bids on Bob's auction; deletion refunds the
    // active bid but keeps the cancelled/refunded bid record for the lot.
    unlock(&mut world, &bob, ContactId::IrisChen, 3);
    let bob_lot = world
        .create_auction_lot(
            &bob,
            &CreateAuctionRequest {
                title: "Bob auction".to_string(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                start_price_cents: 100,
                duration_ms: DAY,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("bob lot");
    world
        .place_lot_bid(&alice, &bob_lot.id, 100, T0)
        .expect("alice bid");

    // Prediction public tape history.
    world.rules.predictions.active_markets_range = vec![9, 9];
    world.ensure_prediction_markets(T0);
    let market_id = world
        .predictions
        .markets
        .values()
        .find(|market| market.status == PredictionMarketStatus::Open)
        .expect("open prediction market")
        .id
        .clone();
    {
        let market = world.predictions.markets.get_mut(&market_id).expect("m");
        market.resolve_kind = "regime_equals".to_string();
        market.params.regime = Some("calm".to_string());
        market.params.regime_source = Some("sim_regime".to_string());
    }
    world.bots.regime.current = "calm".to_string();
    world
        .execute_prediction_trade(
            &alice,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: OutcomeSide::Yes.as_str().to_string(),
                action: "buy".to_string(),
                amount_cents: Some(200),
                ..Default::default()
            },
            T0,
        )
        .expect("prediction trade");
    let prediction_tape_entries = world
        .predictions
        .tape
        .iter()
        .filter(|entry| entry.actor_id == alice)
        .count();
    assert!(prediction_tape_entries > 0);

    let tape_entries_before = world.tape.entries.len();
    let ledger_entries_before = world.ledger.len();
    let deleted = world.delete_profile(&alice, T0 + 1_000).expect("delete");
    assert_eq!(deleted.id, alice);
    assert!(world.profile(&alice).is_none());

    // Global Tape and ledger history are preserved (including deleted actor
    // ids), and public tape queries remain readable.
    assert_eq!(world.tape.entries.len(), tape_entries_before);
    assert!(
        world
            .tape
            .entries
            .iter()
            .any(|entry| { entry.buyer_id == alice || entry.seller_id == alice })
    );
    assert!(
        !world
            .tape_query(&engine::tape::TapeFilter {
                actor_id: Some(alice.clone()),
                limit: 500,
                ..engine::tape::TapeFilter::default()
            })
            .items
            .is_empty()
    );
    assert!(world.ledger.len() >= ledger_entries_before);
    assert!(world.ledger.iter().any(|entry| entry.profile_id == alice));

    // Wanted ads/fills and lots/bids/settlements stay readable publicly.
    let alice_ad_after = world.wanted_ad(None, &alice_ad.id).expect("alice ad view");
    assert_eq!(alice_ad_after.ad.status, WantedStatus::Filled);
    assert_eq!(alice_ad_after.ad.fills.len(), 1);
    let bob_ad_after = world.wanted_ad(None, &bob_ad.id).expect("bob ad view");
    assert_eq!(bob_ad_after.ad.fills.len(), 1);
    assert_eq!(bob_ad_after.ad.fills[0].seller_id, alice);
    assert!(
        world
            .wanted_ads(None, &engine::wanted::WantedFilter::default())
            .expect("wanted list")
            .iter()
            .any(|ad| ad.ad.id == bob_ad.id)
    );
    let settled_after = world.lot_detail(None, &bundle.id).expect("lot detail");
    assert_eq!(settled_after.status, LotStatus::Settled);
    assert_eq!(
        settled_after
            .settlement
            .as_ref()
            .expect("settlement")
            .seller_id,
        alice
    );
    let bob_lot_after = world.lot_detail(None, &bob_lot.id).expect("bob lot detail");
    assert_eq!(bob_lot_after.status, LotStatus::Live);
    assert!(bob_lot_after.bids.iter().any(|bid| {
        bid.bidder_id == alice && bid.status == engine::lots::LotBidStatus::Refunded
    }));
    assert!(
        world
            .list_lots(None, &engine::lots::LotFilter::default())
            .is_ok()
    );

    // Prediction tape history preserved; active positions removed.
    assert!(
        world
            .predictions
            .tape
            .iter()
            .any(|entry| entry.actor_id == alice)
    );
    assert!(world.predictions.markets.values().all(|market| {
        market
            .positions
            .get(&alice)
            .is_none_or(engine::predictions::PredictionPosition::is_empty)
    }));

    // Leaderboard/rankings exclude the deleted profile and snapshot round-trip
    // remains valid with retained history references.
    let leaderboard = world.leaderboard(Some("profiles"), None);
    assert!(
        leaderboard
            .items
            .iter()
            .all(|item| item.participant_id != alice)
    );
    let snapshot = world.to_snapshot_value().expect("snapshot");
    let restored = World::from_snapshot_value(snapshot).expect("snapshot validates");
    assert!(restored.profile(&alice).is_none());
    assert!(
        restored
            .ledger
            .iter()
            .any(|entry| entry.profile_id == alice)
    );

    // Already-retired profile can still be deleted; a repeat returns
    // profile_not_found.
    let carol = world
        .create_profile("Carol", Difficulty::Standard, None, T0)
        .expect("carol")
        .id;
    world
        .retire_profile(&carol, T0 + 2_000)
        .expect("retire carol");
    world
        .delete_profile(&carol, T0 + 3_000)
        .expect("delete retired carol");
    assert!(world.profile(&carol).is_none());
    assert!(matches!(
        world.delete_profile(&carol, T0 + 4_000),
        Err(WorldError::ProfileNotFound)
    ));
}

#[test]
fn delete_profile_blocker_is_explicit_and_leaves_state_unchanged() {
    let (mut world, alice, _bob) = setup();
    world
        .select_session(&alice, false, T0)
        .expect("select alice");
    // Simulate an inconsistent legacy/persisted state: profile marked retired
    // while an active session still references it. Delete must fail closed
    // with typed blockers and no partial mutation.
    world.profile_mut(&alice).expect("alice").retired = true;
    let snapshot_before = world.to_snapshot_value().expect("snapshot");
    let err = world
        .delete_profile(&alice, T0 + 1_000)
        .expect_err("blocked delete");
    match err {
        WorldError::ProfileDeleteBlocked { blockers } => {
            assert!(blockers.contains(&"active_session"), "{blockers:?}");
        }
        other => panic!("expected ProfileDeleteBlocked, got {other:?}"),
    }
    assert_eq!(
        world.to_snapshot_value().expect("snapshot"),
        snapshot_before,
        "blocked delete must not mutate any state"
    );
    assert!(world.profile(&alice).is_some());
    assert!(world.active_session.is_some());
    assert!(matches!(
        world.delete_profile("p_missing", T0 + 1_000),
        Err(WorldError::ProfileNotFound)
    ));
}
