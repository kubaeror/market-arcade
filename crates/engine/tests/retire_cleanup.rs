//! Complete profile retirement cleanup, purge/quiescence and retention tests.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{ContactId, Difficulty};
use engine::WorldError;
use engine::credit::CreditBorrowRequest;
use engine::exchange::{ExchangeOfferRequest, OfferStatus};
use engine::lots::{CreateAuctionRequest, CreateBundleRequest, LotStatus};
use engine::market::OrderRequest;
use engine::predictions::{OutcomeSide, PredictionTradeRequest};
use engine::quiet::{QuietDealRequest, QuietDealStatus};
use engine::trade_journal::TradeJournalNoteRequest;
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedStatus};
use engine::world::{DEFAULT_RETIRED_PROFILE_RETENTION_MS, World};

const T0: i64 = 1_700_006_400_000;
const DAY: i64 = 86_400_000;

fn setup() -> (World, String, String) {
    let (mut world, _) = common::market_world(T0);
    let alice = world
        .create_profile("Alice", Difficulty::Standard, None, T0)
        .expect("alice")
        .id;
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    (world, alice, bob)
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

fn quiet_open_deal(world: &mut World, profile: &str) -> String {
    unlock(world, profile, ContactId::CipherNowak, 1);
    let cp = world.quiet.counterparties.get("qc_1").expect("cp").clone();
    let holdings = world.quiet_counterparty_holdings(&cp.id);
    let (sku, _) = holdings
        .iter()
        .find(|(sku, qty)| sku.ends_with("_stack") && **qty >= 2)
        .map(|(sku, qty)| (sku.clone(), *qty))
        .expect("counterparty stack");
    let receive_fvm = world.venue_unit_fvm_cents(&sku, None);
    let receive_value =
        engine::valuation::mul_div_sat(receive_fvm, cp.archetype.default_receive_pct_bps(), 10_000);
    let required =
        engine::valuation::mul_div_sat(receive_value, 10_000 + cp.archetype.margin_bps(), 10_000);
    let request = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        receive_stacks: vec![StackLine { sku, qty: 1 }],
        profile_topup_cents: required * 80 / 100,
        ..QuietDealRequest::default()
    };
    let deal = world
        .create_quiet_deal(profile, &request, T0)
        .expect("countered quiet deal");
    assert_eq!(deal.status, QuietDealStatus::Countered);
    assert!(deal.escrow.is_some());
    deal.id
}

#[test]
fn retire_cleans_every_subsystem_and_is_idempotent() {
    let (mut world, alice, bob) = setup();
    let (stack_sku, unique_sku) = skus(&world);
    world
        .mint_stack(&alice, &stack_sku, 30, 3_000, "test", None, None)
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
        .expect("collateral instance");

    // Market open buy order escrowing cash.
    let order = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: stack_sku.clone(),
                price_cents: Some(100),
                qty: 2,
                ..Default::default()
            },
            T0,
        )
        .expect("order");

    // Exchange pending offer from Alice to Bob (local profile partner).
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
    assert_eq!(exchange.status, OfferStatus::Pending);

    // Wanted ad escrowing Vault cash.
    let wanted = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 2,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(DAY),
                title: "Wanted".to_string(),
            },
            T0,
        )
        .expect("wanted ad");

    // Quiet Desk countered deal holding escrow.
    let quiet_id = quiet_open_deal(&mut world, &alice);

    // Lot House: Alice owns a bundle + auction with Bob's bid; Alice bids on
    // Bob's auction too (covers both owner and bidder retirement paths).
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
                title: "Bundle".to_string(),
                description: String::new(),
                ..CreateBundleRequest::default()
            },
            T0,
        )
        .expect("bundle");
    unlock(&mut world, &alice, ContactId::IrisChen, 3);
    let alice_auction = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Alice auction".to_string(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 2,
                }],
                start_price_cents: 100,
                duration_ms: DAY,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("alice auction");
    world
        .place_lot_bid(&bob, &alice_auction.id, 100, T0)
        .expect("bob bid");
    let bob_before_retire = world.profile(&bob).expect("bob").clone();
    unlock(&mut world, &bob, ContactId::IrisChen, 3);
    world
        .mint_stack(&bob, &stack_sku, 5, 500, "test", None, None)
        .expect("bob stack");
    let bob_auction = world
        .create_auction_lot(
            &bob,
            &CreateAuctionRequest {
                title: "Bob auction".to_string(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 2,
                }],
                start_price_cents: 100,
                duration_ms: DAY,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("bob auction");
    world
        .place_lot_bid(&alice, &bob_auction.id, 100, T0)
        .expect("alice bid");
    world
        .set_lot_watch(&alice, &bob_auction.id, true)
        .expect("watch");

    // Credit loan with collateral.
    let collateral_summary = world
        .preview_credit_collateral_add(
            &alice,
            &engine::credit::CreditCollateralRequest {
                instance_ids: vec![collateral.clone()],
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 2,
                }],
            },
        )
        .expect("collateral preview");
    assert!(collateral_summary.collateral_value_cents > 0);
    let credit_added = world
        .add_credit_collateral(
            &alice,
            &engine::credit::CreditCollateralRequest {
                instance_ids: vec![collateral.clone()],
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 2,
                }],
            },
            T0,
        )
        .expect("collateral add");
    assert!(credit_added.collateral_value_cents > 0);
    let loan = world
        .borrow_credit(
            &alice,
            &CreditBorrowRequest {
                principal_cents: 100,
                ..Default::default()
            },
            T0,
        )
        .expect("borrow");
    assert!(
        world
            .credit
            .accounts
            .get(&alice)
            .is_some_and(|a| a.loan.is_some())
    );

    // Prediction position.
    world.ensure_prediction_markets(T0);
    let market_id = world
        .predictions
        .markets
        .values()
        .find(|market| market.status == engine::predictions::PredictionMarketStatus::Open)
        .expect("open market")
        .id
        .clone();
    world
        .execute_prediction_trade(
            &alice,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: OutcomeSide::Yes.as_str().to_string(),
                action: "buy".to_string(),
                amount_cents: Some(500),
                ..Default::default()
            },
            T0,
        )
        .expect("prediction buy");
    assert!(
        world.predictions.markets[&market_id]
            .positions
            .contains_key(&alice)
    );

    // Office, league, rivals, trade journal.
    world.office_ensure(&alice).expect("office");
    let _ = world.refresh_office_guestbook(&alice, T0 + 1);
    world.join_league(&alice, T0).expect("league");
    let assignments = world.ensure_rivals_for_profile(&alice, T0);
    assert!(!assignments.is_empty());
    world
        .upsert_trade_journal_note(
            &alice,
            "tape-1",
            &TradeJournalNoteRequest {
                tags: Some(vec!["retire".to_string()]),
                note: Some("note".to_string()),
                thesis: None,
            },
            T0,
        )
        .expect("journal");

    let vault_before_retire = world.profile(&alice).expect("alice").balances.vault_cents;
    let market_before_retire = world.profile(&alice).expect("alice").balances.market_cents;
    let liquidation_before = world.credit.total_liquidations;
    let revision_before = world.revision;

    let retired = world.retire_profile(&alice, T0 + 1_000).expect("retire");
    assert!(retired.retired);
    assert!(world.revision > revision_before);

    // No open records remain for the retired profile.
    assert!(!world.profile_has_open_references(&alice));
    let order_view = world.order_view_by_id(&order.order.id).expect("order");
    assert_eq!(order_view.status, engine::market::OrderStatus::Cancelled);
    assert_eq!(
        world.exchange.offers[&exchange.id].status,
        OfferStatus::Cancelled
    );
    assert_eq!(world.wanted.ads[&wanted.id].status, WantedStatus::Cancelled);
    assert_eq!(world.wanted.ads[&wanted.id].escrow_remaining_cents, 0);
    assert_eq!(
        world.quiet.deals[&quiet_id].status,
        QuietDealStatus::Cancelled
    );
    assert!(world.quiet.deals[&quiet_id].escrow.is_none());
    assert!(!world.quiet.exposures.contains_key(&alice));
    assert!(
        !world
            .quiet
            .depth_usage
            .keys()
            .any(|k| k.starts_with(&format!("{alice}|")))
    );
    assert_eq!(world.lots.lots[&bundle.id].status, LotStatus::Cancelled);
    assert_eq!(
        world.lots.lots[&alice_auction.id].status,
        LotStatus::Cancelled
    );
    assert_eq!(
        world.lots.lots[&alice_auction.id].bids[0].status,
        engine::lots::LotBidStatus::Refunded
    );
    let bob_lot = world.lot_snapshot(&bob_auction.id).expect("bob lot");
    assert_eq!(bob_lot.status, LotStatus::Live);
    assert!(bob_lot.highest_bid_id.is_none());
    assert!(bob_lot.bids.iter().all(|bid| bid.bidder_id != alice || bid.status == engine::lots::LotBidStatus::Refunded));
    assert!(!bob_lot.watchers.contains(&alice));

    // Credit closed, collateral released, no liquidation/notification path.
    let alice_account = world.credit.accounts.get(&alice).expect("credit account");
    assert!(alice_account.loan.is_none());
    assert!(alice_account.collateral_instances.is_empty());
    assert!(alice_account.collateral_stacks.is_empty());
    assert_eq!(world.credit.total_liquidations, liquidation_before);
    assert_eq!(world.profile(&alice).expect("alice").debt_cents, 0);
    assert_eq!(
        world.instance(&collateral).expect("instance").collateral_id,
        None
    );

    // Predictions: no position rows for Alice anywhere, value zero.
    for market in world.predictions.markets.values() {
        assert!(!market.positions.contains_key(&alice));
    }
    assert_eq!(
        world.profile(&alice).expect("alice").prediction_value_cents,
        0
    );

    // Escrow fully returned, retired profile has zero escrow, all cash intact.
    let alice_after = world.profile(&alice).expect("alice");
    assert_eq!(alice_after.escrow.vault_cents, 0);
    assert_eq!(alice_after.escrow.market_cents, 0);
    assert!(alice_after.balances.vault_cents >= vault_before_retire - 100);
    assert!(alice_after.balances.market_cents >= market_before_retire - 200);
    assert!(alice_after.watchlist.is_empty());
    // Bob got his bid refunded and his original balances/items back.
    let bob_after = world.profile(&bob).expect("bob");
    assert_eq!(bob_after.escrow.vault_cents, 0);
    assert_eq!(
        bob_after.balances.vault_cents,
        bob_before_retire.balances.vault_cents - 200 + 100
    );
    assert_eq!(bob_lot.status, LotStatus::Live);
    // Office/league/rivals cleaned safely.
    assert!(!world.office.offices.contains_key(&alice));
    assert!(!world.leagues.league.memberships.contains_key(&alice));
    assert!(!world.leagues.rival_assignments.contains_key(&alice));
    assert!(
        !world.leagues.rival_challenges.iter().any(|c| {
            c.profile_id == alice && matches!(c.status.as_str(), "offered" | "active")
        })
    );
    // Returned lot/bundle/quiet items are free in Alice's inventory (minus collateral? collateral released too).
    let available_stacks = world.available_units(&alice, &stack_sku, true);
    assert!(available_stacks > 0);

    // Second retirement is rejected without any state mutation/refund.
    let snapshot_before_second = world.to_snapshot_value().expect("snapshot");
    assert!(matches!(
        world.retire_profile(&alice, T0 + 9_000),
        Err(WorldError::ProfileAlreadyRetired)
    ));
    assert_eq!(
        world.to_snapshot_value().expect("snapshot"),
        snapshot_before_second
    );
    let _ = loan;
}

#[test]
fn purge_retired_profiles_respects_retention_limit_quiescence_and_cleans_maps() {
    let (mut world, _alice, bob) = setup();
    let (stack_sku, _) = skus(&world);
    // Create a disposable profile with per-profile state across maps.
    let gone = world
        .create_profile("Gone", Difficulty::Standard, None, T0)
        .expect("gone")
        .id;
    let instance = world
        .mint_instance(
            &gone,
            &skus(&world).1,
            100_000,
            None,
            None,
            100,
            "test",
            None,
            None,
        )
        .expect("instance");
    world
        .mint_stack(&gone, &stack_sku, 3, 300, "test", None, None)
        .expect("stack");
    world.office_ensure(&gone).expect("office");
    world.join_league(&gone, T0).expect("league");
    world.ensure_rivals_for_profile(&gone, T0);
    world
        .upsert_trade_journal_note(
            &gone,
            "tape-1",
            &TradeJournalNoteRequest {
                tags: None,
                note: Some("gone".to_string()),
                thesis: None,
            },
            T0,
        )
        .expect("journal");
    world
        .create_wanted_ad(
            &gone,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(DAY),
                title: "Gone ad".to_string(),
            },
            T0,
        )
        .expect("ad");
    let retired_at = T0 + 1_000;
    world.retire_profile(&gone, retired_at).expect("retire");
    // Active Bob state must remain untouched.
    let bob_balance = world.profile(&bob).expect("bob").balances;
    let bob_profile_before = world.profile(&bob).cloned().expect("bob");

    // Retention window: before retired_at => not purged.
    assert!(world.purge_retired_profiles(retired_at - 1, 10).is_empty());
    assert!(world.profile(&gone).is_some());

    // Purge at retirement cutoff.
    let purged = world.purge_retired_profiles(retired_at, 10);
    assert_eq!(purged, vec![gone.clone()]);
    assert!(world.profile(&gone).is_none());
    assert!(!world.inventory.instances.contains_key(&instance));
    assert!(!world.inventory.stacks.values().any(|s| s.owner_id == gone));
    assert!(!world.progression.players.contains_key(&gone));
    assert!(!world.office.offices.contains_key(&gone));
    assert!(!world.trade_journal.profiles.contains_key(&gone));
    assert!(!world.offline_reports.contains_key(&gone));
    assert!(!world.leagues.league.memberships.contains_key(&gone));
    assert!(!world.leagues.rival_assignments.contains_key(&gone));
    assert!(
        !world
            .wanted
            .ads
            .values()
            .any(|ad| ad.poster_profile_id.as_deref() == Some(gone.as_str()))
    );
    assert!(world.ledger.iter().all(|entry| entry.profile_id != gone));
    // Snapshot no longer contains the purged id in any map key.
    let snapshot_text = world.to_snapshot_value().expect("snapshot").to_string();
    if snapshot_text.contains(&format!("\"{gone}\"")) {
        for part in snapshot_text
            .split("\",")
            .filter(|part| part.contains(&gone))
        {
            eprintln!("GONE PART: {part}");
        }
    }
    assert!(!snapshot_text.contains(&format!("\"{gone}\"")));
    // Other active profile untouched.
    assert_eq!(
        world.profile(&bob).cloned().expect("bob"),
        bob_profile_before
    );
    assert_eq!(world.profile(&bob).expect("bob").balances, bob_balance);
    // Second purge is a no-op.
    assert!(world.purge_retired_profiles(retired_at, 10).is_empty());
    assert_eq!(world.retired_profile_count(), 0);

    // Batching + retention bound: many retired profiles purge deterministically
    // and snapshot size returns near the pre-smoke baseline.
    let baseline_len = world.to_snapshot_value().expect("snap").to_string().len();
    let mut ids = Vec::new();
    for index in 0..20 {
        let id = world
            .create_profile(&format!("Smoke {index}"), Difficulty::Casual, None, T0)
            .expect("smoke")
            .id;
        world
            .mint_stack(&id, &stack_sku, 1, 100, "test", None, None)
            .expect("smoke item");
        world
            .retire_profile(&id, T0 + 10_000 + index)
            .expect("retire smoke");
        ids.push(id);
    }
    let cutoff = T0 + 10_000 + 21;
    let first = world.purge_retired_profiles(cutoff, 5);
    assert_eq!(first.len(), 5);
    assert_eq!(first, ids.iter().take(5).cloned().collect::<Vec<_>>());
    let rest = world.purge_retired_profiles(cutoff, 100);
    assert_eq!(rest.len(), 15);
    assert_eq!(world.retired_profile_count(), 0);
    assert_eq!(world.active_profile_count(), 2);
    let after_len = world.to_snapshot_value().expect("snap").to_string().len();
    assert!(
        after_len <= baseline_len + 2_048,
        "snapshot grew after purge: {baseline_len} -> {after_len}"
    );
    // Default retention constant is documented and positive (30 days).
    assert_eq!(DEFAULT_RETIRED_PROFILE_RETENTION_MS, 30 * DAY);

    // Active profile cannot be purged.
    assert!(!world.purge_retired_profile(&bob));
    assert!(world.profile(&bob).is_some());
}
