//! Complete profile retirement cleanup, purge/quiescence and retention tests.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::Wallet;
use domain::enums::{ContactId, Difficulty};
use engine::WorldError;
use engine::codes::NewCode;
use engine::credit::CreditBorrowRequest;
use engine::exchange::{ExchangeOfferRequest, OfferStatus};
use engine::idempotency::{IdempotencyEntry, IdempotencyState};
use engine::lots::{CreateAuctionRequest, CreateBundleRequest, LotStatus};
use engine::market::requests::{LadderRequest, OrderRequest};
use engine::market::state::{IcebergStatus, OrderStatus};
use engine::mib::MibSignal;
use engine::office::OfficeGuestNote;
use engine::predictions::{OutcomeSide, PredictionMarketStatus, PredictionTradeRequest};
use engine::quiet::{QuietDealRequest, QuietDealStatus, QuietExposureState};
use engine::sim::offline::OfflineReport;
use engine::trade_journal::TradeJournalNoteRequest;
use engine::venues::StackLine;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedStatus};
use engine::world::{DEFAULT_RETIRED_PROFILE_RETENTION_MS, World};
use serde_json::json;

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
    unlock(&mut world, &bob, ContactId::IrisChen, 3);
    world
        .mint_stack(&bob, &stack_sku, 5, 500, "test", None, None)
        .expect("bob stack");
    // Offer where the retired profile is the partner side.
    let partner_offer = world
        .create_exchange_offer(
            &bob,
            &ExchangeOfferRequest {
                partner_id: format!("profile_{alice}"),
                give_stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                partner_topup_cents: 1,
                ..ExchangeOfferRequest::default()
            },
            T0,
        )
        .expect("partner offer");
    assert_eq!(partner_offer.status, OfferStatus::Pending);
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

    // Populate watchlist/cache/favorites, Quiet counters and a guestbook note
    // authored by Alice so retirement cleanup is observable.
    {
        let profile = world.profile_mut(&alice).expect("alice");
        profile.watchlist.insert(stack_sku.clone());
        profile.trade_favorites.insert(stack_sku.clone());
        profile
            .watchlist_last_price_cents
            .insert(stack_sku.clone(), 123);
        profile.watchlist_seen_promos.insert("promo-x".to_string());
        profile.price_alerts.insert(
            stack_sku.clone(),
            engine::profile::PriceAlert {
                sku: stack_sku.clone(),
                above_cents: Some(500),
                below_cents: Some(100),
                above_triggered: false,
                below_triggered: false,
            },
        );
    }
    world
        .quiet
        .exposures
        .insert(alice.clone(), QuietExposureState::default());
    let day = u64::try_from(world.world_time_ms.div_euclid(DAY)).unwrap_or(0);
    world
        .quiet
        .depth_usage
        .insert(format!("{alice}|qc_1|{stack_sku}|{day}"), 1);
    world.office_ensure(&bob).expect("bob office");
    world
        .office
        .offices
        .get_mut(&bob)
        .expect("bob office")
        .guestbook
        .push(OfficeGuestNote {
            id: 1,
            author_id: alice.clone(),
            author_name: "Alice".to_string(),
            author_kind: "profile".to_string(),
            tone: "friendly".to_string(),
            text: "hi".to_string(),
            at_ms: T0,
            template_id: String::new(),
        });
    world.offline_reports.insert(
        alice.clone(),
        OfflineReport {
            profile_id: alice.clone(),
            ..OfflineReport::default()
        },
    );

    // Snapshot exact pre-retirement amounts for accounting assertions.
    let vault_before_retire = world.profile(&alice).expect("alice").balances.vault_cents;
    let market_before_retire = world.profile(&alice).expect("alice").balances.market_cents;
    let wanted_refund = world.wanted.ads[&wanted.id].escrow_remaining_cents;
    let quiet_refund = world.quiet.deals[&quiet_id]
        .escrow
        .as_ref()
        .expect("quiet escrow")
        .locked_cash_cents;
    let order_escrow_cash = world.market.orders[&order.order.id].escrow.cash_cents;
    let prediction_payout = world.prediction_position_value_cents(&alice);
    let prediction_pool_before = world.predictions.markets[&market_id].pool_cash_cents;
    let prediction_bankroll_before = world.predictions.markets[&market_id].house_bankroll_cents;
    let prediction_total_payout_before = world.predictions.markets[&market_id].total_payout_cents;
    let prediction_global_payout_before = world.predictions.total_payouts_cents;
    let bob_vault_before_retire = world.profile(&bob).expect("bob").balances.vault_cents;
    let bob_escrow_before_retire = world.profile(&bob).expect("bob").escrow.vault_cents;
    let credit_debt_before = world
        .credit
        .accounts
        .get(&alice)
        .and_then(|account| account.loan.as_ref())
        .map_or(0, engine::credit::CreditLoan::debt_cents);
    let bad_debt_before = world.credit.total_bad_debt_cents;
    let outstanding_before = world.credit.house_credit_outstanding_cents;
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
    assert_eq!(
        world.exchange.offers[&partner_offer.id].status,
        OfferStatus::Cancelled
    );
    assert!(
        world
            .exchange
            .offers
            .values()
            .all(|offer| { !offer.status.is_open() || !offer.involves_profile(&alice) })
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

    // Escrow fully returned, retired profile has zero escrow, exact cash:
    // Vault = pre + Wanted refund + Quiet refund + bid refund + prediction
    // payout - credit repayment (principal + 0 interest at T0+1s).
    let alice_after = world.profile(&alice).expect("alice");
    assert_eq!(alice_after.escrow.vault_cents, 0);
    assert_eq!(alice_after.escrow.market_cents, 0);
    let expected_vault =
        vault_before_retire + wanted_refund + quiet_refund + 100 + prediction_payout
            - credit_debt_before;
    assert_eq!(alice_after.balances.vault_cents, expected_vault);
    assert_eq!(
        alice_after.balances.market_cents,
        market_before_retire + order_escrow_cash
    );
    assert!(alice_after.watchlist.is_empty());
    assert!(alice_after.price_alerts.is_empty());
    assert!(alice_after.trade_favorites.is_empty());
    assert!(alice_after.watchlist_last_price_cents.is_empty());
    assert!(alice_after.watchlist_seen_promos.is_empty());
    // Credit accounting exact: debt repaid, no bad debt, outstanding cleared.
    assert_eq!(world.credit.total_bad_debt_cents, bad_debt_before);
    assert_eq!(world.credit.house_credit_outstanding_cents, 0);
    assert_eq!(credit_debt_before, 100);
    assert_eq!(outstanding_before, 100);
    // Prediction payout and cumulative counters exact.
    let payout = prediction_payout;
    let from_pool = payout.min(prediction_pool_before);
    let from_house = payout.saturating_sub(from_pool);
    let market_after = &world.predictions.markets[&market_id];
    assert_eq!(
        market_after.pool_cash_cents,
        prediction_pool_before - from_pool
    );
    assert_eq!(
        market_after.house_bankroll_cents,
        prediction_bankroll_before - from_house
    );
    assert_eq!(
        market_after.total_payout_cents,
        prediction_total_payout_before + payout
    );
    assert_eq!(
        world.predictions.total_payouts_cents,
        prediction_global_payout_before + payout
    );
    // Quiet exposure/depth cleaned; catalog count back to all 30 free units
    // (bundle/auction returned + released collateral).
    let available_stacks = world.available_units(&alice, &stack_sku, true);
    assert_eq!(available_stacks, 30);
    // Bob got his bid refunded and his original balances/items back.
    let bob_after = world.profile(&bob).expect("bob");
    assert_eq!(bob_after.escrow.vault_cents, 0);
    assert_eq!(bob_escrow_before_retire, 100);
    assert_eq!(
        bob_after.balances.vault_cents,
        bob_vault_before_retire + 100
    );
    assert_eq!(bob_lot.status, LotStatus::Live);
    assert_eq!(bob_lot.current_price_cents, bob_lot.start_price_cents);
    // Office/league/rivals cleaned safely.
    assert!(!world.office.offices.contains_key(&alice));
    assert!(
        world.office.offices[&bob]
            .guestbook
            .iter()
            .all(|note| note.author_id != alice)
    );
    assert!(!world.leagues.league.memberships.contains_key(&alice));
    assert!(!world.leagues.rival_assignments.contains_key(&alice));
    assert!(
        !world.leagues.rival_challenges.iter().any(|c| {
            c.profile_id == alice && matches!(c.status.as_str(), "offered" | "active")
        })
    );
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
    let wanted_gone = world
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
    let code = world
        .create_code(
            &NewCode {
                code: Some("GONE-CODE".to_string()),
                wallet: Wallet::Vault,
                amount_cents: 100,
                max_redemptions: Some(2),
                per_profile_once: Some(false),
                expires_at_ms: None,
                note: None,
            },
            T0,
        )
        .expect("code");
    world
        .redeem_code("GONE-CODE", &gone, T0)
        .expect("redeem gone");
    world.offline_reports.insert(
        gone.clone(),
        OfflineReport {
            profile_id: gone.clone(),
            ..OfflineReport::default()
        },
    );
    world
        .trade_lock_notified
        .insert(format!("{instance}:{}", T0 + 123_000));
    world.emit_mib(MibSignal::ReputationSignal {
        profile_id: Some(gone.clone()),
        delta: 1,
        reason: "test".to_string(),
        source: "test".to_string(),
    });
    world
        .quiet
        .exposures
        .insert(gone.clone(), QuietExposureState::default());
    world
        .quiet
        .depth_usage
        .insert(format!("{gone}|qc_1|{stack_sku}|0"), 1);
    let gone_idem_key = IdempotencyState::map_key(&gone, "market.order.create", "gone-key");
    world.idempotency.insert(
        gone_idem_key.clone(),
        IdempotencyEntry {
            profile_id: gone.clone(),
            scope: "market.order.create".to_string(),
            request_hash: 1,
            status: 200,
            response: json!({ "profile": gone }),
            revision: 1,
            world_time_ms: T0,
            created_at_ms: T0,
        },
    );
    let bob_idem_key = IdempotencyState::map_key(&bob, "market.order.create", "bob-key");
    world.idempotency.insert(
        bob_idem_key.clone(),
        IdempotencyEntry {
            profile_id: bob.clone(),
            scope: "market.order.create".to_string(),
            request_hash: 2,
            status: 200,
            response: json!({ "ok": true }),
            revision: 1,
            world_time_ms: T0,
            created_at_ms: T0 + 1,
        },
    );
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
    assert!(!world.offline_reports.contains_key(&gone));
    assert!(!world.quiet.exposures.contains_key(&gone));
    assert!(
        !world
            .quiet
            .depth_usage
            .keys()
            .any(|key| key.starts_with(&format!("{gone}|")))
    );
    assert!(
        !world
            .trade_lock_notified
            .iter()
            .any(|key| key.split(':').any(|token| token == instance))
    );
    let code_after = &world.codes["GONE-CODE"];
    assert_eq!(code_after.redemptions, 1);
    assert!(code_after.redeemed_by.is_empty());
    assert!(!world.idempotency.entries.contains_key(&gone_idem_key));
    assert!(
        world
            .idempotency
            .entries
            .values()
            .all(|entry| entry.profile_id != gone)
    );
    assert!(world.idempotency.entries.contains_key(&bob_idem_key));
    assert!(world.mib.pending.iter().chain(&world.mib.collected).all(|signal| {
        !matches!(signal, MibSignal::ReputationSignal { profile_id: Some(id), .. } if id == &gone)
    }));
    let _ = &code;
    assert_eq!(world.wanted.ads.get(&wanted_gone.id), None);
    // Snapshot no longer contains the purged id.
    let snapshot_text = world.to_snapshot_value().expect("snapshot").to_string();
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

#[test]
fn retire_cancels_ladders_icebergs_and_refunds_all_escrow() {
    let (mut world, alice, _bob) = setup();
    let (stack_sku, _) = skus(&world);
    world
        .mint_stack(&alice, &stack_sku, 10, 100, "test", None, None)
        .expect("stack");
    let start_market = world.profile(&alice).expect("alice").balances.market_cents;
    let ladder = world
        .create_ladder(
            &alice,
            &LadderRequest {
                side: "buy".to_string(),
                sku: stack_sku.clone(),
                total_qty: 2,
                start_price_cents: Some(10),
                end_price_cents: Some(20),
                steps: 2,
                distribution: "equal".to_string(),
                ..LadderRequest::default()
            },
            T0,
        )
        .expect("ladder");
    let ladder_id = ladder.ladder.id.clone();
    let mut ice_req = OrderRequest {
        kind: "iceberg".to_string(),
        side: "sell".to_string(),
        sku: stack_sku.clone(),
        price_cents: Some(10_000),
        qty: 4,
        tip_qty: Some(1),
        ..OrderRequest::default()
    };
    ice_req.tip_qty = Some(1);
    let iceberg = world.place_order(&alice, &ice_req, T0).expect("iceberg");
    let iceberg_id = iceberg.iceberg.as_ref().expect("iceberg group").id.clone();
    assert_eq!(
        world.profile(&alice).expect("alice").escrow.market_cents,
        30
    );
    assert_eq!(world.available_units(&alice, &stack_sku, true), 6);

    world.retire_profile(&alice, T0 + 1).expect("retire");
    assert!(world.market.ladders[&ladder_id].cancelled);
    assert!(
        world.market.ladders[&ladder_id]
            .child_order_ids
            .iter()
            .all(|id| world.market.orders[id].status == OrderStatus::Cancelled)
    );
    assert_eq!(
        world.market.icebergs[&iceberg_id].status,
        IcebergStatus::Cancelled
    );
    let alice_after = world.profile(&alice).expect("alice");
    assert_eq!(alice_after.escrow.market_cents, 0);
    assert_eq!(alice_after.escrow.vault_cents, 0);
    assert_eq!(alice_after.balances.market_cents, start_market);
    assert_eq!(world.available_units(&alice, &stack_sku, true), 10);
}

#[test]
fn retire_underfunded_credit_books_bounded_bad_debt_and_releases_collateral() {
    let (mut world, alice, _bob) = setup();
    let (_stack_sku, unique_sku) = skus(&world);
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
        .expect("instance");
    let added = world
        .add_credit_collateral(
            &alice,
            &engine::credit::CreditCollateralRequest {
                instance_ids: vec![collateral.clone()],
                stacks: Vec::new(),
            },
            T0,
        )
        .expect("collateral");
    assert!(added.collateral_value_cents > 0);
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
    // Remove available Vault funds so retirement cannot repay the principal.
    world
        .profile_mut(&alice)
        .expect("alice")
        .balances
        .vault_cents = 25;
    let bad_debt_before = world.credit.total_bad_debt_cents;
    let liquidation_before = world.credit.total_liquidations;
    let notifications_before = world.profile(&alice).expect("alice").notifications.len();

    world.retire_profile(&alice, T0 + 1_000).expect("retire");
    let account = world.credit.accounts.get(&alice).expect("account");
    assert!(account.loan.is_none());
    assert!(account.collateral_instances.is_empty());
    assert!(account.collateral_stacks.is_empty());
    assert_eq!(world.credit.house_credit_outstanding_cents, 0);
    assert_eq!(world.credit.total_bad_debt_cents, bad_debt_before + 75);
    assert_eq!(world.credit.total_liquidations, liquidation_before);
    assert_eq!(world.profile(&alice).expect("alice").debt_cents, 0);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        0
    );
    assert_eq!(
        world.instance(&collateral).expect("instance").collateral_id,
        None
    );
    assert_eq!(
        world.profile(&alice).expect("alice").notifications.len(),
        notifications_before
    );
}

#[test]
fn retire_mid_deferred_catchup_preserves_remaining_ticks_exactly_once() {
    let (mut world, alice, bob) = setup();
    let select_at = T0 + DAY;
    let (start, _) = world
        .select_session_deferred(&alice, false, select_at)
        .expect("deferred catchup");
    assert!(start.session.catching_up);
    let progress_before = world.catchup_progress.clone().expect("progress");
    assert_eq!(progress_before.target_world_time_ms, T0 + DAY);
    // Process only one chunk tick before retirement.
    let step = world.advance_catchup_step(1);
    assert_eq!(step.processed_ticks, 1);
    assert!(!step.done);
    let world_time_after_one = world.world_time_ms;
    let ticks_after_one = world.ticks_processed;
    assert_eq!(ticks_after_one, 1);
    let retire_at = select_at + 1_000;
    let retired = world.retire_profile(&alice, retire_at).expect("retire");
    assert!(retired.retired);
    assert!(world.catchup_progress.is_none());
    assert!(world.active_session.is_none());
    assert_eq!(world.speed, 1);
    assert_eq!(world.world_time_ms, world_time_after_one);
    assert_eq!(world.ticks_processed, 1);
    // The real-clock anchor is rebased so the next session catches up the
    // remaining original deferred interval plus later elapsed time.
    let remaining_game = progress_before.target_world_time_ms - world_time_after_one;
    assert_eq!(world.last_clock_real_ms, select_at - remaining_game);

    let next_select_at = select_at + 5_000;
    let (next_start, _) = world
        .select_session_deferred(&bob, false, next_select_at)
        .expect("bob session after retire");
    assert!(next_start.session.catching_up);
    let progress_next = world.catchup_progress.clone().expect("bob progress");
    assert_eq!(progress_next.profile_id, bob);
    assert_eq!(progress_next.target_world_time_ms, T0 + DAY + 5_000);
    let remaining_ticks = progress_next.total_ticks;
    assert_eq!(remaining_ticks, 287);
    let _report = world
        .run_full_deferred_catchup(10, next_select_at)
        .expect("bob report");
    assert_eq!(world.world_time_ms, T0 + DAY + 5_000);
    assert_eq!(world.ticks_processed, 1 + remaining_ticks);
    assert!(world.catchup_progress.is_none());
    let active = world.active_session.as_ref().expect("bob active");
    assert_eq!(active.profile_id, bob);
    assert!(!active.catching_up);
    assert_eq!(world.speed, 1);
    assert!(world.profile(&alice).expect("alice").retired);
    assert!(!world.profile_has_open_references(&alice));
}

#[test]
fn purge_keeps_active_prediction_subject_resolving_no_not_void() {
    let (mut world, alice, bob) = setup();
    world.rules.predictions.active_markets_range = vec![9, 9];
    let created = world.ensure_prediction_markets(T0);
    assert!(created >= 1);
    let market_id = world
        .predictions
        .markets
        .values()
        .find(|market| market.resolve_kind == "profile_upper_half")
        .expect("profile_upper_half market")
        .id
        .clone();
    {
        let market = world.predictions.markets.get_mut(&market_id).expect("m");
        market.params.profile_id = Some(alice.clone());
        market.status = PredictionMarketStatus::Open;
    }
    let value_before = world.profile(&bob).expect("bob").balances.vault_cents;
    world
        .execute_prediction_trade(
            &bob,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: OutcomeSide::No.as_str().to_string(),
                action: "buy".to_string(),
                amount_cents: Some(200),
                ..Default::default()
            },
            T0,
        )
        .expect("bob buys NO");
    let retired_at = T0 + 1_000;
    world.retire_profile(&alice, retired_at).expect("retire");
    assert_eq!(
        world.purge_retired_profiles(retired_at, 10),
        vec![alice.clone()]
    );
    assert!(world.profile(&alice).is_none());
    // Active market keeps the subject reference so resolver yields NO.
    assert_eq!(
        world.predictions.markets[&market_id]
            .params
            .profile_id
            .as_deref(),
        Some(alice.as_str())
    );
    let bob_before_settle = world.profile(&bob).expect("bob").balances.vault_cents;
    world.settle_prediction_market(&market_id, T0 + DAY * 7);
    let settled = &world.predictions.markets[&market_id];
    assert_eq!(settled.status, PredictionMarketStatus::Resolved);
    assert_eq!(settled.resolved_outcome, Some(false));
    let settle_payout = settled.total_payout_cents;
    assert!(settle_payout > 0);
    assert!(
        world.predictions.markets[&market_id]
            .positions
            .get(&bob)
            .is_none_or(engine::predictions::PredictionPosition::is_empty)
    );
    assert_eq!(
        world.profile(&bob).expect("bob").balances.vault_cents,
        bob_before_settle + settle_payout
    );
    assert!(world.profile(&bob).expect("bob").balances.vault_cents > value_before - 300);
}

#[test]
fn prediction_market_total_payout_accumulates_retirement_and_resolution() {
    let (mut world, alice, bob) = setup();
    world.ensure_prediction_markets(T0);
    let market_id = world
        .predictions
        .markets
        .values()
        .find(|market| market.status == PredictionMarketStatus::Open)
        .expect("open market")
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
        .expect("alice buy");
    world
        .execute_prediction_trade(
            &bob,
            &PredictionTradeRequest {
                market_id: market_id.clone(),
                side: OutcomeSide::Yes.as_str().to_string(),
                action: "buy".to_string(),
                amount_cents: Some(300),
                ..Default::default()
            },
            T0,
        )
        .expect("bob buy");
    let alice_payout = world.prediction_position_value_cents(&alice);
    assert!(alice_payout > 0);
    world
        .retire_profile(&alice, T0 + 1_000)
        .expect("retire alice");
    let after_retire = &world.predictions.markets[&market_id];
    assert_eq!(after_retire.total_payout_cents, alice_payout);
    assert!(!after_retire.positions.contains_key(&alice));
    let global_before_settle = world.predictions.total_payouts_cents;
    world.settle_prediction_market(&market_id, T0 + DAY * 7);
    let settled = &world.predictions.markets[&market_id];
    assert_eq!(settled.status, PredictionMarketStatus::Resolved);
    assert_eq!(settled.resolved_outcome, Some(true));
    let resolution_payout = world.predictions.total_payouts_cents - global_before_settle;
    assert_eq!(settled.total_payout_cents, alice_payout + resolution_payout);
}
