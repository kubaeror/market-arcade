//! Public actor label aliasing and non-profile market/wanted/lot participant
//! settlement accounting scenarios.

use domain::enums::{ContactId, Difficulty, Venue, Wallet};
use engine::WorldError;
use engine::credit::HOUSE_LIQUIDATION_ACTOR;
use engine::economy::{open_venue_account, public_actor_label};
use engine::exchange::StackLine;
use engine::ledger::LedgerKind;
use engine::lots::{CreateAuctionRequest, CreateLiquidationRequest, LotStatus};
use engine::market::MARKET_MAKER_ACTOR_ID;
use engine::wanted::{
    WantedAdRequest, WantedCriteria, WantedFulfillRequest, WantedStatus, stack_line,
};

use super::support::*;

#[test]
fn public_labels_alias_house_market_maker_liquidation_seeded_and_unknown_actors() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000, 0);
    assert_eq!(
        public_actor_label(&world, MARKET_MAKER_ACTOR_ID),
        "Backed Market Maker"
    );
    assert_eq!(
        public_actor_label(&world, HOUSE_LIQUIDATION_ACTOR),
        "VAULT730 Liquidation Desk"
    );
    assert_eq!(
        public_actor_label(&world, "bot:seed_maker"),
        "VAULT730 Liquidity Desk"
    );
    assert_eq!(public_actor_label(&world, "vault_retail"), "VAULT730 Store");
    assert_eq!(
        public_actor_label(&world, "vault_treasury"),
        "VAULT730 Treasury"
    );
    for raw in [
        "unknown_actor_987",
        "bot_unknown_firm",
        "bot:unknown_maker",
        "contact_unknown_person",
        "quiet_unknown",
        "vault_unknown",
    ] {
        let label = public_actor_label(&world, raw);
        assert!(!label.is_empty());
        assert_ne!(label, raw, "label must not fall back to raw actor id");
        assert!(!label.contains(raw), "label must not embed raw actor id");
    }
}

#[test]
fn market_maker_fill_labels_and_ledger_copy_use_public_alias() {
    let (mut world, bob) = setup("Bob");
    fund(&mut world, &bob, 0, 100_000);
    open_venue_account(&mut world, MARKET_MAKER_ACTOR_ID).expect("explicit zero mm account");
    world
        .mint_stack(MARKET_MAKER_ACTOR_ID, STICKER, 2, 200, "mm", None, None)
        .expect("mm inventory");
    world
        .place_order(
            MARKET_MAKER_ACTOR_ID,
            &engine::market::OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: STICKER.to_string(),
                price_cents: Some(100),
                qty: 1,
                ..engine::market::OrderRequest::default()
            },
            T0,
        )
        .expect("mm ask");
    let cash_before = total_cash(&world);
    let buy = world
        .place_order(
            &bob,
            &engine::market::OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: STICKER.to_string(),
                price_cents: Some(100),
                qty: 1,
                ..engine::market::OrderRequest::default()
            },
            T0,
        )
        .expect("hit mm ask");
    assert_eq!(buy.trades.len(), 1);
    let print = world.tape.entries.last().expect("mm tape print");
    assert_eq!(print.buyer_label.as_deref(), Some("Bob"));
    assert_eq!(print.seller_label.as_deref(), Some("Backed Market Maker"));
    assert_ne!(print.seller_label.as_deref(), Some(MARKET_MAKER_ACTOR_ID));
    let buyer_ledger: Vec<_> = world
        .ledger
        .iter()
        .rev()
        .take_while(|entry| entry.profile_id == bob)
        .filter(|entry| entry.kind != LedgerKind::StartingBalance)
        .collect();
    assert!(!buyer_ledger.is_empty());
    for entry in buyer_ledger {
        assert!(
            !entry.note.contains(MARKET_MAKER_ACTOR_ID),
            "ledger note leaked raw market maker id: {}",
            entry.note
        );
    }
    let note = world
        .ledger
        .iter()
        .rev()
        .find(|entry| {
            entry.profile_id == bob
                && entry.kind == LedgerKind::MarketSettlement
                && entry.amount_cents < 0
        })
        .expect("buyer fill ledger");
    assert!(note.note.contains("Backed Market Maker"));
    assert_eq!(total_cash(&world), cash_before);
}

#[test]
fn seeded_actor_trade_labels_and_ledger_copy_use_public_alias() {
    let (mut world, bob) = setup("Bob");
    fund(&mut world, &bob, 0, 1_000_000);
    assert_eq!(
        world
            .seed_deterministic_liquidity(1, 1, T0)
            .expect("seed liquidity"),
        1
    );
    let ask = world
        .market
        .orders
        .values()
        .find(|order| {
            order.owner_id == "bot:seed_maker" && order.side == engine::market::OrderSide::Sell
        })
        .cloned()
        .expect("seeded ask");
    let price = ask.price_cents.expect("ask price");
    let cash_before = total_cash(&world);
    let buy = world
        .place_order(
            &bob,
            &engine::market::OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: ask.sku.clone(),
                price_cents: Some(price),
                qty: 1,
                ..engine::market::OrderRequest::default()
            },
            T0,
        )
        .expect("hit seeded ask");
    assert_eq!(buy.trades.len(), 1);
    let print = world.tape.entries.last().expect("seeded tape print");
    assert_eq!(print.buyer_label.as_deref(), Some("Bob"));
    assert_eq!(
        print.seller_label.as_deref(),
        Some("VAULT730 Liquidity Desk")
    );
    for entry in world.ledger.iter().rev().take(4) {
        assert!(!entry.note.contains("bot:seed_maker"));
    }
    assert_eq!(total_cash(&world), cash_before);
}

#[test]
fn liquidation_lot_credits_house_seller_refunds_bid_and_uses_public_labels() {
    let (mut world, bob) = setup("Bob");
    fund(&mut world, &bob, 200_000, 0);
    {
        let state = world
            .profile_mut(&bob)
            .unwrap()
            .contacts
            .get_mut(&ContactId::EliasWard)
            .expect("elias");
        state.unlocked = true;
        state.level = 2;
    }
    assert!(
        !world
            .venue_accounts
            .accounts
            .contains_key(HOUSE_LIQUIDATION_ACTOR)
    );
    world
        .mint_stack(
            HOUSE_LIQUIDATION_ACTOR,
            STICKER,
            2,
            200,
            "liquidation",
            None,
            None,
        )
        .expect("liquidator inventory");
    let lot = world
        .create_liquidation_lot(
            HOUSE_LIQUIDATION_ACTOR,
            &CreateLiquidationRequest {
                title: "Liquidation lot".to_string(),
                description: String::new(),
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 2,
                }],
                start_price_cents: 500,
                reserve_price_cents: None,
                buy_now_cents: Some(1_500),
                duration_ms: 21_600_000,
                source: "liquidation:firm_solvent".to_string(),
                ..CreateLiquidationRequest::default()
            },
            T0,
        )
        .expect("liquidation lot");
    let seller_account = world
        .venue_accounts
        .accounts
        .get(HOUSE_LIQUIDATION_ACTOR)
        .copied()
        .expect("liquidation seller account registered");
    assert_eq!(seller_account.vault_cents, 0);
    assert_eq!(seller_account.market_cents, 0);
    let ledger_len = world.ledger.len();
    let cash_before = total_cash(&world);
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let bob_before = world.profile(&bob).unwrap().balances.vault_cents;
    world
        .place_lot_bid(&bob, &lot.id, 600, T0)
        .expect("liquidation bid");
    assert_eq!(world.profile(&bob).unwrap().escrow.vault_cents, 600);
    let settled = world
        .buy_lot_now(&bob, &lot.id, T0)
        .expect("buy liquidation now");
    assert_eq!(settled.status, LotStatus::Settled);
    let settlement = settled.settlement.expect("liquidation settlement");
    assert_eq!(settlement.commission_cents, 75);
    assert_eq!(settlement.seller_proceeds_cents, 1_425);
    assert_eq!(settlement.buyer_label.as_deref(), Some("Bob"));
    assert_eq!(
        settlement.seller_label.as_deref(),
        Some("VAULT730 Liquidation Desk")
    );
    assert_eq!(settlement.buyer_balance_delta_cents, Some(-1_500));
    assert_eq!(settlement.seller_balance_delta_cents, Some(1_425));
    assert_eq!(
        world.venue_balance(HOUSE_LIQUIDATION_ACTOR, Wallet::Vault),
        1_425
    );
    assert_eq!(
        world.profile(&bob).unwrap().balances.vault_cents,
        bob_before - 1_500
    );
    assert_eq!(world.profile(&bob).unwrap().escrow.vault_cents, 0);
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before + 75
    );
    assert_eq!(total_cash(&world), cash_before);
    let prints = world
        .tape
        .entries
        .iter()
        .skip_while(|entry| entry.venue != Venue::Liquidation)
        .collect::<Vec<_>>();
    assert!(!prints.is_empty());
    for print in &prints {
        assert_eq!(print.buyer_label.as_deref(), Some("Bob"));
        assert_eq!(
            print.seller_label.as_deref(),
            Some("VAULT730 Liquidation Desk")
        );
    }
    for entry in world.ledger.iter().skip(ledger_len) {
        assert!(
            !entry.note.contains(HOUSE_LIQUIDATION_ACTOR),
            "ledger note leaked raw liquidation actor id: {}",
            entry.note
        );
    }
}

#[test]
fn non_profile_market_participants_adopt_mirror_cash_without_funding_or_mint() {
    let (mut world, bob) = setup("Bob");
    fund(&mut world, &bob, 0, 100_000);
    // Non-profile seller: only a mirrored actor_cash entry exists beforehand.
    let seller = "bot:adopt_seller";
    world.adjust_actor_cash(seller, 10_000);
    assert!(!world.venue_accounts.accounts.contains_key(seller));
    world
        .mint_stack(seller, STICKER, 2, 200, "adopt", None, None)
        .expect("seller inventory");
    let cash_before = total_cash(&world);
    world
        .place_order(
            seller,
            &engine::market::OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: STICKER.to_string(),
                price_cents: Some(200),
                qty: 1,
                ..engine::market::OrderRequest::default()
            },
            T0,
        )
        .expect("adopt seller on order");
    let account = world
        .venue_accounts
        .accounts
        .get(seller)
        .copied()
        .expect("seller account adopted");
    assert_eq!(account.market_cents, 10_000);
    assert_eq!(account.vault_cents, 0);
    assert_eq!(total_cash(&world), cash_before);
    let buy = world
        .place_order(
            &bob,
            &engine::market::OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: STICKER.to_string(),
                price_cents: Some(200),
                qty: 1,
                ..engine::market::OrderRequest::default()
            },
            T0,
        )
        .expect("buy from adopted seller");
    assert_eq!(buy.trades.len(), 1);
    let fee = buy.trades[0].fee_cents;
    assert_eq!(
        world.venue_balance(seller, Wallet::Market),
        10_000 + 200 - fee
    );
    assert_eq!(total_cash(&world), cash_before);
    let print = world.tape.entries.last().expect("adopted seller print");
    assert_eq!(print.seller_label.as_deref(), Some("Firm desk"));
    assert_eq!(print.buyer_label.as_deref(), Some("Bob"));
    assert!(
        world
            .ledger
            .iter()
            .filter(|entry| entry.profile_id == bob)
            .all(|entry| !entry.note.contains(seller))
    );

    // Non-profile taker buyer: mirror cash is adopted after validation and
    // can fill against a resting profile ask.
    let buyer = "bot:adopt_buyer";
    world.adjust_actor_cash(buyer, 5_000);
    assert!(!world.venue_accounts.accounts.contains_key(buyer));
    world
        .mint_stack(&bob, STICKER, 1, 100, "adopt", None, None)
        .expect("bob inventory");
    world
        .place_order(
            &bob,
            &engine::market::OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: STICKER.to_string(),
                price_cents: Some(100),
                qty: 1,
                ..engine::market::OrderRequest::default()
            },
            T0,
        )
        .expect("bob ask");
    let cash_before = total_cash(&world);
    let buy = world
        .place_order(
            buyer,
            &engine::market::OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: STICKER.to_string(),
                price_cents: Some(100),
                qty: 1,
                ..engine::market::OrderRequest::default()
            },
            T0,
        )
        .expect("adopt buyer fill");
    assert_eq!(buy.trades.len(), 1);
    let account = world
        .venue_accounts
        .accounts
        .get(buyer)
        .copied()
        .expect("buyer account adopted");
    assert_eq!(account.market_cents, 4_900);
    assert_eq!(total_cash(&world), cash_before);
}

#[test]
fn non_profile_wanted_participants_credit_existing_accounts_without_mint() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000, 0);
    world.rules.fees.wanted_commission_bps = 500;
    // Non-profile seller adoption: zero account registered then credited net.
    let ad = world
        .create_wanted_ad(
            &alice,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(STICKER.to_string()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(86_400_000),
                title: "Actor seller ad".to_string(),
            },
            T0,
        )
        .expect("ad");
    let seller = "bot:wanted_adopt_seller";
    assert!(!world.venue_accounts.accounts.contains_key(seller));
    world
        .mint_stack(seller, STICKER, 1, 30, "wanted", None, None)
        .expect("seller inventory");
    let cash_before = total_cash(&world);
    let fill = world
        .fulfill_wanted_ad_as(
            seller,
            &ad.id,
            &WantedFulfillRequest {
                instance_ids: Vec::new(),
                stacks: vec![stack_line(STICKER, 1)],
            },
            T0,
        )
        .expect("actor sell");
    assert_eq!(fill.commission_cents, 5);
    assert_eq!(
        world
            .venue_accounts
            .accounts
            .get(seller)
            .map(|account| account.vault_cents),
        Some(95)
    );
    assert_eq!(
        world
            .venue_accounts
            .accounts
            .get(seller)
            .map(|account| account.market_cents),
        Some(0)
    );
    assert_eq!(total_cash(&world), cash_before);
    assert_eq!(fill.counterparty_label.as_deref(), Some("Alice"));
    let print = world.tape.entries.last().expect("actor wanted print");
    assert_eq!(print.seller_label.as_deref(), Some("Firm desk"));
    assert_eq!(print.buyer_label.as_deref(), Some("Alice"));

    // Non-profile poster expiry via direct expiry check (entry path).
    let poster = "bot:wanted_adopt_poster";
    open_venue_account(&mut world, poster).expect("open poster account");
    engine::economy::fund_external_contribution(
        &mut world,
        poster,
        Wallet::Vault,
        1_000,
        engine::economy::ExternalFundingKind::VenueSeed,
        None,
        "explicit poster fixture funding",
        T0,
    )
    .expect("fund poster");
    let expiring = world
        .create_actor_wanted_ad(
            poster,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(STICKER.to_string()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(600_000),
                title: "Actor expiry".to_string(),
            },
            T0,
        )
        .expect("actor ad");
    let expected_actor_price = world.automated_max_buy_price(STICKER, 100);
    assert_eq!(
        expiring.price_per_unit_cents, expected_actor_price,
        "non-profile wanted ads cap their price at the conservative automated retail ask"
    );
    assert_eq!(
        world.venue_balance(poster, Wallet::Vault),
        1_000 - expected_actor_price
    );
    world.world_time_ms = expiring.expires_at_ms + 1;
    let err = world
        .fulfill_wanted_ad_as(
            "bot:unused_bidder",
            &expiring.id,
            &WantedFulfillRequest::default(),
            world.world_time_ms,
        )
        .expect_err("expired actor ad");
    assert!(matches!(err, WorldError::WantedAdClosed));
    assert_eq!(world.venue_balance(poster, Wallet::Vault), 1_000);
    assert_eq!(
        world.wanted.ads.get(&expiring.id).unwrap().status,
        WantedStatus::Expired
    );
    let cash_after_expiry = total_cash(&world);
    // Repeated expiry check is idempotent.
    let _ = world
        .fulfill_wanted_ad_as(
            "bot:unused_bidder",
            &expiring.id,
            &WantedFulfillRequest::default(),
            world.world_time_ms,
        )
        .expect_err("already expired");
    assert_eq!(world.venue_balance(poster, Wallet::Vault), 1_000);
    assert_eq!(total_cash(&world), cash_after_expiry);

    // Non-profile poster expiry via venues tick sweep (manage path).
    let tick_ad = world
        .create_actor_wanted_ad(
            poster,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(STICKER.to_string()),
                    ..WantedCriteria::default()
                },
                quantity: 1,
                price_per_unit_cents: 100,
                partial_fill: true,
                duration_ms: Some(600_000),
                title: "Actor tick expiry".to_string(),
            },
            world.world_time_ms,
        )
        .expect("tick ad");
    let expected_tick_price = world.automated_max_buy_price(STICKER, 100);
    assert_eq!(tick_ad.price_per_unit_cents, expected_tick_price);
    assert_eq!(
        world.venue_balance(poster, Wallet::Vault),
        1_000 - expected_tick_price
    );
    let tick_end = tick_ad.expires_at_ms + 1;
    world.world_time_ms = tick_end;
    world.on_venues_tick(tick_end);
    assert_eq!(world.venue_balance(poster, Wallet::Vault), 1_000);
    assert_eq!(
        world.wanted.ads.get(&tick_ad.id).unwrap().status,
        WantedStatus::Expired
    );
    world.on_venues_tick(tick_end + 300_000);
    assert_eq!(world.venue_balance(poster, Wallet::Vault), 1_000);
}

#[test]
fn non_profile_bidder_winning_settlement_and_refund_release_credit_exact_accounts() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    fund(&mut world, &alice, 1_000, 0);
    fund(&mut world, &bob, 100_000, 0);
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
    world
        .mint_stack(&alice, STICKER, 4, 400, "lots", None, None)
        .expect("alice inventory");
    let bidder = "bot:lot_bidder";
    world.venue_accounts.accounts.insert(
        bidder.to_string(),
        engine::venues::ActorVenueAccount {
            market_cents: 0,
            vault_cents: 5_000,
        },
    );
    // Winning actor bidder: bid escrow is released to an existing account,
    // then split seller proceeds/commission.
    let auction = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Actor wins".to_string(),
                description: String::new(),
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 1,
                }],
                start_price_cents: 500,
                reserve_price_cents: None,
                buy_now_cents: None,
                duration_ms: 21_600_000,
                ..CreateAuctionRequest::default()
            },
            T0,
        )
        .expect("auction");
    world
        .place_lot_bid(bidder, &auction.id, 500, T0)
        .expect("actor bid");
    assert_eq!(world.venue_balance(bidder, Wallet::Vault), 4_500);
    let cash_before = total_cash(&world);
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let seller_before = world.profile(&alice).unwrap().balances.vault_cents;
    let tick_end = T0 + 21_600_000 + 1;
    world.world_time_ms = tick_end;
    world.on_venues_tick(tick_end);
    let won = world.lot_snapshot(&auction.id).expect("won lot");
    assert_eq!(won.status, LotStatus::Settled);
    let settlement = won.settlement.expect("settlement");
    assert_eq!(settlement.buyer_id, bidder);
    assert_eq!(settlement.buyer_label.as_deref(), Some("Firm desk"));
    assert_eq!(settlement.seller_label.as_deref(), Some("Alice"));
    assert_eq!(settlement.commission_cents, 25);
    assert_eq!(settlement.seller_proceeds_cents, 475);
    assert_eq!(world.venue_balance(bidder, Wallet::Vault), 4_500);
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        seller_before + 475
    );
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before + 25
    );
    assert_eq!(total_cash(&world), cash_before);
    let print = world.tape.entries.last().expect("actor win print");
    assert_eq!(print.buyer_label.as_deref(), Some("Firm desk"));
    assert_eq!(print.seller_label.as_deref(), Some("Alice"));

    // Outbid/refund actor bidder: buy-now refunds exact escrow once.
    let bidder2 = "bot:lot_refunded";
    world.venue_accounts.accounts.insert(
        bidder2.to_string(),
        engine::venues::ActorVenueAccount {
            market_cents: 0,
            vault_cents: 5_000,
        },
    );
    let refund_lot = world
        .create_auction_lot(
            &alice,
            &CreateAuctionRequest {
                title: "Actor refund".to_string(),
                description: String::new(),
                stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 1,
                }],
                start_price_cents: 500,
                reserve_price_cents: None,
                buy_now_cents: Some(1_000),
                duration_ms: 21_600_000,
                ..CreateAuctionRequest::default()
            },
            world.world_time_ms,
        )
        .expect("refund auction");
    world
        .place_lot_bid(bidder2, &refund_lot.id, 500, world.world_time_ms)
        .expect("actor bid 2");
    assert_eq!(world.venue_balance(bidder2, Wallet::Vault), 4_500);
    let cash_before = total_cash(&world);
    let bought = world
        .buy_lot_now(&bob, &refund_lot.id, world.world_time_ms)
        .expect("bob buy now");
    assert_eq!(bought.status, LotStatus::Settled);
    assert_eq!(world.venue_balance(bidder2, Wallet::Vault), 5_000);
    assert_eq!(
        world
            .lots
            .lots
            .get(&refund_lot.id)
            .and_then(|lot| lot.bids.iter().find(|bid| bid.bidder_id == bidder2))
            .map(|bid| bid.status),
        Some(engine::lots::LotBidStatus::Refunded)
    );
    assert_eq!(total_cash(&world), cash_before);
}
