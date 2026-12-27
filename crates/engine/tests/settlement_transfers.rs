//! Task T10: unified settlement transfers, recipient credit and conservation.
//!
//! Every cash leg in a settlement must move real money between existing
//! accounts: recipient balances/net worth increase immediately, fees are
//! credited to the house, no top-up vanishes, and total cash is conserved.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{ContactId, Difficulty, Venue, Wallet};
use engine::WorldError;
use engine::credit::HOUSE_LIQUIDATION_ACTOR;
use engine::economy::{open_venue_account, post_transfer, public_actor_label};
use engine::exchange::{
    ExchangeOfferRequest, OfferStatus, PartnerItemSide, PartnerModel, StackLine, partner_inventory,
    partner_line_value_cents, resolve_partner,
};
use engine::ledger::LedgerKind;
use engine::lots::{
    CreateAuctionRequest, CreateBundleRequest, CreateLiquidationRequest, LotStatus,
};
use engine::market::MARKET_MAKER_ACTOR_ID;
use engine::quiet::{
    QuietDealRequest, QuietDealStatus, QuietIndicationRequest, QuietIndicationSide,
};
use engine::vault::state::HOUSE_RETAIL_ACTOR;
use engine::vault::{BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest};
use engine::wanted::{
    WantedAdRequest, WantedCriteria, WantedFulfillRequest, WantedStatus, stack_line,
};
use engine::world::World;

const T0: i64 = 1_700_006_400_000;
const STICKER: &str = "sticker-34_stack";

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    world.rules.booms.enabled = false;
    world.world_events.boom_bootstrapped = true;
    world.world_events.active_booms.clear();
    world.world_events.content.promo_campaigns.clear();
    world.world_events.content.boom_events.clear();
    world
        .world_events
        .events
        .retain(|event| event.tier != "boom");
    world.vault.promo_campaigns.clear();
    world.vault.promos.clear();
    world.vault.promo_overhangs.clear();
    world.vault.next_promo_serial = 1;
    world.world_time_ms = T0;
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn fund(world: &mut World, profile: &str, vault: i64, market: i64) {
    let profile = world.profile_mut(profile).expect("profile");
    profile.balances.vault_cents = vault;
    profile.balances.market_cents = market;
}

fn ensure_house_stack(world: &mut World, sku: &str, qty: u64) {
    let meta = world.catalog.sku(sku).expect("sku meta").clone();
    let price = meta.seed_price_cents.max(1);
    world
        .mint_stack(
            HOUSE_RETAIL_ACTOR,
            sku,
            qty,
            price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX)),
            "vault_initial",
            None,
            None,
        )
        .expect("house stack");
    world.vault_adjust_stock(sku, i64::try_from(qty).unwrap_or(i64::MAX));
}

/// Sum of all cash held by profiles, non-profile venue accounts, order/wanted
/// escrow ledgers and the house books (Treasury reserve, Retail Book cash,
/// Trade Desk cash). Used to assert settlement transfers conserve money.
fn total_cash(world: &World) -> i64 {
    let mut total = 0i64;
    for profile in &world.profiles {
        total = total
            .saturating_add(profile.balances.vault_cents)
            .saturating_add(profile.balances.market_cents)
            .saturating_add(profile.escrow.vault_cents)
            .saturating_add(profile.escrow.market_cents);
    }
    for account in world.venue_accounts.accounts.values() {
        total = total
            .saturating_add(account.vault_cents)
            .saturating_add(account.market_cents);
    }
    for (actor_id, cash) in &world.market.actor_cash {
        if !world.venue_accounts.accounts.contains_key(actor_id) {
            total = total.saturating_add(*cash);
        }
    }
    total = total
        .saturating_add(world.vault.house.treasury.reserve_cents)
        .saturating_add(world.vault.house.retail.cash_cents)
        .saturating_add(world.vault.house.trade_desk.cash_cents);
    for ad in world.wanted.ads.values() {
        if ad.poster_profile_id.is_none() {
            total = total.saturating_add(ad.escrow_remaining_cents);
        }
    }
    for order in world.market.orders.values() {
        if world.profile(&order.owner_id).is_none() {
            total = total.saturating_add(order.escrow.cash_cents);
        }
    }
    for lot in world.lots.lots.values() {
        for bid in &lot.bids {
            if bid.status == engine::lots::LotBidStatus::Active
                && world.profile(&bid.bidder_id).is_none()
            {
                total = total.saturating_add(bid.amount_cents);
            }
        }
    }
    total
}

#[test]
fn vault_checkout_conserves_cash_and_credits_house_reserve() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 50_000, 0);
    ensure_house_stack(&mut world, STICKER, 5);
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
        .expect("preview");
    let cash_before = total_cash(&world);
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let result = world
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
        .expect("checkout");
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before + result.total_cents,
        "buyer checkout payment must credit the house reserve once"
    );
    assert_eq!(
        result.profile_balance_delta_cents,
        Some(-result.total_cents)
    );
    assert_eq!(
        result.counterparty_balance_delta_cents,
        Some(result.total_cents)
    );
    assert_eq!(
        result.counterparty_label.as_deref(),
        Some("VAULT730 Treasury")
    );
    let print = world.tape.entries.last().expect("checkout tape print");
    assert_eq!(print.buyer_label.as_deref(), Some("Alice"));
    assert_eq!(print.seller_label.as_deref(), Some("VAULT730 Store"));
    assert_eq!(
        total_cash(&world),
        cash_before,
        "checkout must conserve cash"
    );
}

#[test]
fn vault_buyback_conserves_cash_and_debits_house_reserve() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 0, 0);
    world
        .mint_stack(&alice, STICKER, 3, 300, "test", None, None)
        .expect("mint");
    let request = BuybackRequest {
        items: vec![BuybackLineRequest {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(2),
            stack_id: None,
        }],
    };
    let preview = world.preview_buyback(&alice, &request).expect("preview");
    let cash_before = total_cash(&world);
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let result = world
        .execute_buyback(&alice, &request, T0)
        .expect("buyback");
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before - result.total_cents
    );
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        preview.total_cents
    );
    assert_eq!(result.profile_balance_delta_cents, Some(result.total_cents));
    assert_eq!(
        result.counterparty_balance_delta_cents,
        Some(-result.total_cents)
    );
    assert_eq!(
        result.counterparty_label.as_deref(),
        Some("VAULT730 Treasury")
    );
    let print = world.tape.entries.last().expect("buyback tape print");
    assert_eq!(print.seller_label.as_deref(), Some("Alice"));
    assert_eq!(print.buyer_label.as_deref(), Some("VAULT730 Store"));
    assert_eq!(
        total_cash(&world),
        cash_before,
        "buyback must conserve cash"
    );
}

#[test]
fn shop_trade_topup_conserves_cash_and_credits_house() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 100_000, 0);
    ensure_house_stack(&mut world, STICKER, 10);
    world
        .mint_stack(&alice, STICKER, 2, 200, "test", None, None)
        .expect("mint give");
    let request = engine::exchange::ShopTradeRequest {
        give_instances: Vec::new(),
        give_stacks: vec![engine::exchange::ShopGiveStackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_items: vec![engine::exchange::ShopReceiveLine {
            instance_id: None,
            sku: Some(STICKER.to_string()),
            qty: Some(3),
            expected_unit_price_cents: None,
        }],
        expected_give_value_cents: None,
        expected_receive_value_cents: None,
        expected_topup_cents: None,
    };
    let preview = world.preview_shop_trade(&alice, &request).expect("preview");
    assert!(preview.required_topup_cents > 0);
    let cash_before = total_cash(&world);
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let result = world
        .execute_shop_trade(&alice, &request, T0)
        .expect("shop");
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before + result.required_topup_cents
    );
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        preview.wallet_vault_cents - result.required_topup_cents
    );
    assert_eq!(
        result.profile_balance_delta_cents,
        Some(-result.required_topup_cents)
    );
    assert_eq!(
        result.counterparty_balance_delta_cents,
        Some(result.required_topup_cents)
    );
    assert_eq!(
        result.counterparty_label.as_deref(),
        Some("VAULT730 Treasury")
    );
    assert_eq!(
        total_cash(&world),
        cash_before,
        "shop trade must conserve cash"
    );
}

#[test]
fn exchange_commission_is_credited_to_house_and_cash_conserved() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 500_000, 0);
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("partner");
    let inventory = engine::exchange::partner_inventory(&world, &partner);
    let item = inventory
        .iter()
        .find(|item| item.kind == "stack" && item.qty > 0)
        .expect("desk stack");
    let unit_value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &item.sku,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    let margin = partner.model.margin_bps();
    let topup = engine::valuation::mul_div_sat(unit_value, 10_000 + margin, 10_000);
    let request = ExchangeOfferRequest {
        partner_id: "trade_desk".to_string(),
        receive_stacks: vec![StackLine {
            sku: item.sku.clone(),
            qty: 1,
        }],
        profile_topup_cents: topup,
        ..ExchangeOfferRequest::default()
    };
    let cash_before = total_cash(&world);
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let offer = world
        .create_exchange_offer(&alice, &request, T0)
        .expect("offer");
    let settlement = offer.settlement.expect("settlement");
    assert!(settlement.commission_cents > 0);
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before + settlement.commission_cents,
        "exchange commission must be credited to the house"
    );
    assert_eq!(
        total_cash(&world),
        cash_before,
        "exchange settlement must conserve cash"
    );
}

#[test]
fn market_seller_fee_is_credited_to_house_and_cash_conserved() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    fund(&mut world, &alice, 0, 100_000);
    fund(&mut world, &bob, 0, 100_000);
    world
        .mint_stack(&alice, STICKER, 3, 300, "test", None, None)
        .expect("mint");
    let cash_before = total_cash(&world);
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let sell = world
        .place_order(
            &alice,
            &engine::market::OrderRequest {
                kind: "limit".to_string(),
                side: "sell".to_string(),
                sku: STICKER.to_string(),
                price_cents: Some(200),
                qty: 2,
                ..engine::market::OrderRequest::default()
            },
            T0,
        )
        .expect("sell");
    let buy = world
        .place_order(
            &bob,
            &engine::market::OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: STICKER.to_string(),
                price_cents: Some(200),
                qty: 2,
                ..engine::market::OrderRequest::default()
            },
            T0,
        )
        .expect("buy");
    assert_eq!(buy.trades.len(), 1);
    let gross = buy.trades[0].gross_cents;
    let fee = buy.trades[0].fee_cents;
    assert!(fee > 0);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.market_cents,
        100_000 + gross - fee
    );
    assert_eq!(
        world.profile(&bob).expect("bob").balances.market_cents,
        100_000 - gross
    );
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before + fee,
        "market seller fee must be credited to the house"
    );
    assert_eq!(total_cash(&world), cash_before);
    let _ = sell;
}

#[test]
fn quiet_cut_is_credited_to_house_and_cash_conserved() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 500_000, 0);
    let state = world
        .profile_mut(&alice)
        .expect("alice")
        .contacts
        .get_mut(&ContactId::CipherNowak)
        .expect("cipher");
    state.unlocked = true;
    state.level = 1;
    let indications = world.quiet_indications(&alice).expect("indications");
    let ask = indications
        .iter()
        .find(|ind| ind.side == QuietIndicationSide::Ask)
        .expect("ask")
        .clone();
    let request = QuietIndicationRequest {
        indication_id: ask.id.clone(),
        qty: 1,
        give_instances: Vec::new(),
        give_stacks: Vec::new(),
    };
    let preview = world
        .preview_quiet_indication(&alice, &request)
        .expect("preview");
    assert!(preview.cut_cents > 0);
    let cash_before = total_cash(&world);
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let deal = world
        .execute_quiet_indication(&alice, &request, T0)
        .expect("execute");
    assert_eq!(deal.status, QuietDealStatus::Settled);
    let settlement = deal.settlement.expect("settlement");
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before + settlement.cut_cents,
        "quiet cut must be credited to the house"
    );
    assert!(
        settlement
            .counterparty_label
            .as_deref()
            .is_some_and(|label| !label.is_empty() && label != ask.counterparty_id),
        "quiet settlement exposes an anonymous counterparty label"
    );
    assert_eq!(
        settlement.counterparty_balance_delta_cents,
        Some(preview.receive_value_cents)
    );
    assert_eq!(
        settlement.profile_balance_delta_cents,
        Some(-preview.receive_value_cents - preview.cut_cents)
    );
    assert_eq!(total_cash(&world), cash_before);
}

#[test]
fn post_transfer_requires_existing_accounts_and_conserves_cash_with_usd_notes() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    fund(&mut world, &alice, 10_000, 0);
    fund(&mut world, &bob, 0, 0);
    post_transfer(
        &mut world,
        &alice,
        &bob,
        Wallet::Vault,
        1_234,
        LedgerKind::ExchangeSettlement,
        Some("test_ref".to_string()),
        "Test transfer",
        T0,
    )
    .expect("transfer");
    assert_eq!(world.profile(&alice).unwrap().balances.vault_cents, 8_766);
    assert_eq!(world.profile(&bob).unwrap().balances.vault_cents, 1_234);
    let debit = world
        .ledger
        .iter()
        .rev()
        .find(|entry| entry.profile_id == alice && entry.amount_cents == -1_234)
        .expect("debit ledger");
    assert!(debit.note.contains("Bob"));
    assert!(debit.note.contains("$12.34"));
    assert!(!debit.note.to_ascii_lowercase().contains("cents"));
    let credit = world
        .ledger
        .iter()
        .rev()
        .find(|entry| entry.profile_id == bob && entry.amount_cents == 1_234)
        .expect("credit ledger");
    assert!(credit.note.contains("Alice"));
    assert!(credit.note.contains("+$12.34"));
    assert_eq!(public_actor_label(&world, &alice), "Alice");

    // Missing accounts are never auto-created/funded by the transfer helper.
    let accounts_before = world.venue_accounts.accounts.len();
    let err = post_transfer(
        &mut world,
        &alice,
        "ghost_actor",
        Wallet::Vault,
        100,
        LedgerKind::ExchangeSettlement,
        None,
        "ghost",
        T0,
    )
    .expect_err("missing recipient");
    assert!(matches!(err, WorldError::ProfileNotFound));
    assert_eq!(world.venue_accounts.accounts.len(), accounts_before);
    assert_eq!(world.profile(&alice).unwrap().balances.vault_cents, 8_766);
    // Overdraft and negative transfers leave state unchanged.
    let err = post_transfer(
        &mut world,
        &alice,
        &bob,
        Wallet::Vault,
        999_999,
        LedgerKind::ExchangeSettlement,
        None,
        "overdraft",
        T0,
    )
    .expect_err("overdraft");
    assert!(matches!(err, WorldError::InsufficientFunds { .. }));
    assert_eq!(world.profile(&alice).unwrap().balances.vault_cents, 8_766);
    assert_eq!(world.profile(&bob).unwrap().balances.vault_cents, 1_234);
    let err = post_transfer(
        &mut world,
        &alice,
        &bob,
        Wallet::Vault,
        -5,
        LedgerKind::ExchangeSettlement,
        None,
        "negative",
        T0,
    )
    .expect_err("negative");
    assert!(matches!(err, WorldError::InvalidAmount(_)));
    // Self-transfer is a no-op and does not create duplicate ledger churn.
    let ledger_len = world.ledger.len();
    post_transfer(
        &mut world,
        &alice,
        &alice,
        Wallet::Vault,
        500,
        LedgerKind::ExchangeSettlement,
        None,
        "self",
        T0,
    )
    .expect("self transfer");
    assert_eq!(world.ledger.len(), ledger_len);
    assert_eq!(world.profile(&alice).unwrap().balances.vault_cents, 8_766);
}

fn stack_for_actor(world: &mut World, actor: &str) -> (String, i64) {
    world
        .mint_stack(actor, STICKER, 3, 300, "test", None, None)
        .expect("mint partner stack");
    let value = partner_line_value_cents(
        world,
        PartnerModel::Generic,
        STICKER,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    (STICKER.to_string(), value)
}

#[test]
fn exchange_profile_to_profile_topups_credit_both_directions_and_receipt() {
    let (mut world, alice) = setup("Alice");
    let bob = world
        .create_profile("Bob", Difficulty::Standard, None, T0)
        .expect("bob")
        .id;
    fund(&mut world, &alice, 300_000, 0);
    fund(&mut world, &bob, 300_000, 0);
    world
        .mint_stack(&alice, STICKER, 4, 400, "test", None, None)
        .expect("alice stack");
    world
        .mint_stack(&bob, STICKER, 4, 400, "test", None, None)
        .expect("bob stack");
    let partner = format!("profile_{bob}");
    let request = ExchangeOfferRequest {
        partner_id: partner.clone(),
        give_stacks: vec![StackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_stacks: vec![StackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        profile_topup_cents: 500,
        ..ExchangeOfferRequest::default()
    };
    let alice_before = world.profile(&alice).unwrap().balances.vault_cents;
    let bob_before = world.profile(&bob).unwrap().balances.vault_cents;
    let offer = world
        .create_exchange_offer(&alice, &request, T0)
        .expect("pvp offer");
    assert_eq!(offer.status, OfferStatus::Pending);
    assert_eq!(
        world.profile(&bob).unwrap().balances.vault_cents,
        bob_before
    );
    let accepted = world
        .accept_exchange_offer(&bob, &offer.id, T0)
        .expect("bob accepts");
    let settlement = accepted.settlement.expect("settlement");
    let commission = settlement.commission_cents;
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_before - 500 - commission
    );
    assert_eq!(
        world.profile(&bob).unwrap().balances.vault_cents,
        bob_before + 500
    );
    assert_eq!(settlement.profile_label.as_deref(), Some("Alice"));
    assert_eq!(settlement.counterparty_label.as_deref(), Some("Bob"));
    assert_eq!(
        settlement.profile_balance_delta_cents,
        Some(-500 - commission)
    );
    assert_eq!(settlement.counterparty_balance_delta_cents, Some(500));
    let print = world
        .tape
        .entries
        .iter()
        .rev()
        .find(|entry| entry.venue == Venue::Exchange)
        .expect("exchange print");
    assert_eq!(print.buyer_label.as_deref(), Some("Alice"));
    assert_eq!(print.seller_label.as_deref(), Some("Bob"));

    // Opposite direction: partner pays an incoming top-up to the profile.
    let reverse = ExchangeOfferRequest {
        partner_id: partner,
        give_stacks: vec![StackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        receive_stacks: vec![StackLine {
            sku: STICKER.to_string(),
            qty: 1,
        }],
        partner_topup_cents: 300,
        ..ExchangeOfferRequest::default()
    };
    let alice_before = world.profile(&alice).unwrap().balances.vault_cents;
    let bob_before = world.profile(&bob).unwrap().balances.vault_cents;
    let offer = world
        .create_exchange_offer(&alice, &reverse, T0)
        .expect("reverse offer");
    let accepted = world
        .accept_exchange_offer(&bob, &offer.id, T0)
        .expect("bob accepts reverse");
    let settlement = accepted.settlement.expect("reverse settlement");
    let commission = settlement.commission_cents;
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_before + 300 - commission
    );
    assert_eq!(
        world.profile(&bob).unwrap().balances.vault_cents,
        bob_before - 300
    );
    assert_eq!(
        settlement.profile_balance_delta_cents,
        Some(300 - commission)
    );
    assert_eq!(settlement.counterparty_balance_delta_cents, Some(-300));
}

#[test]
fn exchange_topups_credit_contact_bot_and_trade_desk_accounts() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 2_000_000, 0);
    {
        let state = world
            .profile_mut(&alice)
            .unwrap()
            .contacts
            .get_mut(&ContactId::MaraVoss)
            .expect("mara");
        state.unlocked = true;
        state.level = 3;
    }
    // Contact account inventory is seeded, but ensure at least one stack.
    let contact = resolve_partner(&world, "contact_mara_voss", Some(&alice)).expect("contact");
    let mut partners = vec![("contact_mara_voss".to_string(), contact.actor_id.clone())];
    let bot = resolve_partner(&world, "bot_sniper", Some(&alice)).expect("bot");
    partners.push(("bot_sniper".to_string(), bot.actor_id.clone()));
    let desk = resolve_partner(&world, "trade_desk", Some(&alice)).expect("desk");
    partners.push(("trade_desk".to_string(), desk.actor_id.clone()));

    for (partner_id, actor_id) in partners {
        let partner = resolve_partner(&world, &partner_id, Some(&alice)).expect("resolve");
        let inventory = partner_inventory(&world, &partner);
        let have = inventory
            .iter()
            .find(|item| item.kind == "stack" && item.qty > 0)
            .map(|item| item.sku.clone());
        let sku = if let Some(sku) = have {
            sku
        } else {
            let (sku, _) = stack_for_actor(&mut world, &actor_id);
            sku
        };
        let value = partner_line_value_cents(
            &world,
            partner.model,
            &sku,
            None,
            1,
            PartnerItemSide::PartnerGives,
        );
        let topup = value.saturating_mul(3).max(1_000);
        let actor_before = world.venue_balance(&actor_id, Wallet::Vault);
        let alice_before = world.profile(&alice).unwrap().balances.vault_cents;
        let reserve_before = world.vault.house.treasury.reserve_cents;
        let request = ExchangeOfferRequest {
            partner_id: partner_id.clone(),
            receive_stacks: vec![StackLine { sku, qty: 1 }],
            profile_topup_cents: topup,
            ..ExchangeOfferRequest::default()
        };
        let preview = world
            .preview_exchange_offer(&alice, &request)
            .expect("preview");
        assert!(
            matches!(
                preview.decision,
                engine::exchange::PartnerDecision::Accept
                    | engine::exchange::PartnerDecision::Counter
            ),
            "partner {partner_id} decision"
        );
        let offer = world
            .create_exchange_offer(&alice, &request, T0)
            .expect("offer");
        let offer = if offer.status == OfferStatus::Countered {
            world
                .accept_exchange_offer(&alice, &offer.id, T0)
                .expect("accept counter")
        } else {
            offer
        };
        assert_eq!(offer.status, OfferStatus::Accepted, "partner {partner_id}");
        let settlement = offer.settlement.expect("settlement");
        let effective_topup = settlement.profile_topup_cents;
        assert_eq!(
            world.venue_balance(&actor_id, Wallet::Vault),
            actor_before + effective_topup,
            "recipient {partner_id} credited exact top-up"
        );
        assert_eq!(
            world.profile(&alice).unwrap().balances.vault_cents,
            alice_before - effective_topup - settlement.commission_cents
        );
        assert_eq!(
            world.vault.house.treasury.reserve_cents,
            reserve_before + settlement.commission_cents
        );
        assert_eq!(
            settlement.counterparty_balance_delta_cents,
            Some(effective_topup)
        );
        assert_eq!(
            settlement.counterparty_label.as_deref(),
            Some(public_actor_label(&world, &actor_id).as_str())
        );
    }
}

#[test]
fn exchange_counter_effective_topup_decline_cancel_and_expiry_move_no_extra_cash() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 1_000_000, 0);
    let partner = resolve_partner(&world, "trade_desk", Some(&alice)).expect("desk");
    let inventory = partner_inventory(&world, &partner);
    let item = inventory
        .iter()
        .find(|item| item.kind == "stack" && item.qty > 0)
        .expect("desk stack");
    let value = partner_line_value_cents(
        &world,
        PartnerModel::TradeDesk,
        &item.sku,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    let required = engine::valuation::mul_div_sat(value, 10_100, 10_000);
    // Too low => declined, no cash moves.
    let alice_before = world.profile(&alice).unwrap().balances.vault_cents;
    let desk_before = world.venue_balance(&partner.actor_id, Wallet::Vault);
    let declined = world
        .create_exchange_offer(
            &alice,
            &ExchangeOfferRequest {
                partner_id: "trade_desk".to_string(),
                receive_stacks: vec![StackLine {
                    sku: item.sku.clone(),
                    qty: 1,
                }],
                profile_topup_cents: required / 10,
                ..ExchangeOfferRequest::default()
            },
            T0,
        )
        .expect("declined");
    assert_eq!(declined.status, OfferStatus::Declined);
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_before
    );
    assert_eq!(
        world.venue_balance(&partner.actor_id, Wallet::Vault),
        desk_before
    );
    // Close enough => countered; cancel moves no cash.
    let countered = world
        .create_exchange_offer(
            &alice,
            &ExchangeOfferRequest {
                partner_id: "trade_desk".to_string(),
                receive_stacks: vec![StackLine {
                    sku: item.sku.clone(),
                    qty: 1,
                }],
                profile_topup_cents: required * 9 / 10,
                ..ExchangeOfferRequest::default()
            },
            T0,
        )
        .expect("countered");
    assert_eq!(countered.status, OfferStatus::Countered);
    assert!(countered.counter_profile_topup_cents.unwrap_or(0) > required * 9 / 10);
    world
        .cancel_exchange_offer(&alice, &countered.id)
        .expect("cancel");
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_before
    );
    // Countered offer accepted later uses the effective counter amount and
    // credits the partner exactly that amount.
    let countered = world
        .create_exchange_offer(
            &alice,
            &ExchangeOfferRequest {
                partner_id: "trade_desk".to_string(),
                receive_stacks: vec![StackLine {
                    sku: item.sku.clone(),
                    qty: 1,
                }],
                profile_topup_cents: required * 9 / 10,
                ..ExchangeOfferRequest::default()
            },
            T0,
        )
        .expect("countered 2");
    let counter_topup = countered.counter_profile_topup_cents.expect("counter");
    let settled = world
        .accept_exchange_offer(&alice, &countered.id, T0)
        .expect("accept counter");
    let settlement = settled.settlement.expect("settlement");
    assert_eq!(settlement.profile_topup_cents, counter_topup);
    assert_eq!(
        world.venue_balance(&partner.actor_id, Wallet::Vault),
        desk_before + counter_topup
    );
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_before - counter_topup - settlement.commission_cents
    );
    // Pending incoming offer expiry never moves cash.
    let balance = world.profile(&alice).unwrap().balances.vault_cents;
    let incoming = world
        .create_incoming_exchange_offer(
            &alice,
            &ExchangeOfferRequest {
                partner_id: "contact_mara_voss".to_string(),
                receive_stacks: vec![StackLine {
                    sku: item.sku.clone(),
                    qty: 1,
                }],
                profile_topup_cents: 0,
                ..ExchangeOfferRequest::default()
            },
            T0,
        )
        .expect("incoming");
    world.world_time_ms = incoming.expires_at_ms + 1;
    world.on_venues_tick(incoming.expires_at_ms + 1);
    let expired = world.exchange_offer(&alice, &incoming.id).expect("offer");
    assert_eq!(expired.status, OfferStatus::Expired);
    assert_eq!(world.profile(&alice).unwrap().balances.vault_cents, balance);
}

#[test]
fn quiet_counter_credit_and_refund_paths_credit_exact_accounts_once() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 800_000, 0);
    {
        let state = world
            .profile_mut(&alice)
            .unwrap()
            .contacts
            .get_mut(&ContactId::CipherNowak)
            .expect("cipher");
        state.unlocked = true;
        state.level = 1;
    }
    let _ = world.quiet_indications(&alice).expect("seed books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("cp")
        .clone();
    let holdings = world.quiet_counterparty_holdings(&cp.id);
    let (sku, _) = holdings
        .iter()
        .find(|(sku, qty)| sku.ends_with("_stack") && **qty >= 2)
        .map(|(sku, qty)| (sku.clone(), *qty))
        .expect("cp stack");
    let receive_fvm = world.venue_unit_fvm_cents(&sku, None);
    let receive_value =
        engine::valuation::mul_div_sat(receive_fvm, cp.archetype.default_receive_pct_bps(), 10_000);
    let required =
        engine::valuation::mul_div_sat(receive_value, 10_000 + cp.archetype.margin_bps(), 10_000);
    let low_topup = required * 80 / 100;
    let request = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        receive_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 1,
        }],
        profile_topup_cents: low_topup,
        ..QuietDealRequest::default()
    };
    let preview = world.preview_quiet_deal(&alice, &request).expect("preview");
    assert_eq!(preview.decision, engine::quiet::QuietDecision::Counter);
    let alice_before = world.profile(&alice).unwrap().balances.vault_cents;
    let cp_before = world.venue_balance(&cp.actor_id, Wallet::Vault);
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let countered = world
        .create_quiet_deal(&alice, &request, T0)
        .expect("countered");
    assert_eq!(countered.status, QuietDealStatus::Countered);
    assert!(
        countered
            .escrow
            .as_ref()
            .is_some_and(|escrow| escrow.locked_cash_cents > 0)
    );
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_before - low_topup - preview.cut_cents
    );
    assert_eq!(world.venue_balance(&cp.actor_id, Wallet::Vault), cp_before);
    // Decline releases escrow exactly once.
    let declined = world
        .decline_quiet_deal(&alice, &countered.id, Some("changed mind"), T0)
        .expect("decline");
    assert_eq!(declined.status, QuietDealStatus::Declined);
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_before
    );
    assert_eq!(world.profile(&alice).unwrap().escrow.vault_cents, 0);
    let err = world
        .decline_quiet_deal(&alice, &countered.id, None, T0)
        .expect_err("idempotent decline");
    assert!(matches!(err, WorldError::QuietDealNotPending));
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_before
    );
    // Cancel releases escrow exactly once.
    let countered = world
        .create_quiet_deal(&alice, &request, T0)
        .expect("countered 2");
    world
        .cancel_quiet_deal(&alice, &countered.id, T0)
        .expect("cancel");
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_before
    );
    let err = world
        .cancel_quiet_deal(&alice, &countered.id, T0)
        .expect_err("second cancel");
    assert!(matches!(err, WorldError::QuietDealNotPending));
    // Expiry path releases escrow exactly once.
    let countered = world
        .create_quiet_deal(&alice, &request, T0)
        .expect("countered 3");
    world.world_time_ms = countered.expires_at_ms + 1;
    let err = world
        .accept_quiet_deal(&alice, &countered.id, T0)
        .expect_err("expired");
    assert!(matches!(err, WorldError::QuietDealNotPending));
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_before
    );
    assert_eq!(world.profile(&alice).unwrap().escrow.vault_cents, 0);
    // Accepting a counter credits the counterparty exact counter top-up and
    // the house exact cut.
    let countered = world
        .create_quiet_deal(&alice, &request, T0)
        .expect("countered 4");
    let counter_topup = countered.counter_profile_topup_cents.expect("counter");
    let accepted = world
        .accept_quiet_deal(&alice, &countered.id, T0)
        .expect("accept counter");
    let settlement = accepted.settlement.expect("settlement");
    assert_eq!(settlement.profile_topup_cents, counter_topup);
    assert_eq!(
        world.venue_balance(&cp.actor_id, Wallet::Vault),
        cp_before + counter_topup
    );
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before + preview.cut_cents
    );
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_before - counter_topup - preview.cut_cents
    );
    assert_eq!(
        settlement.profile_balance_delta_cents,
        Some(-counter_topup - preview.cut_cents)
    );
    assert_eq!(
        settlement.counterparty_balance_delta_cents,
        Some(counter_topup)
    );
    assert_eq!(
        settlement.counterparty_label.as_deref(),
        Some(cp.label.as_str())
    );
    let history = world.quiet_history(&alice).expect("history");
    let entry = history.first().expect("quiet receipt");
    assert_eq!(entry.counterparty_label.as_deref(), Some(cp.label.as_str()));
    assert_eq!(entry.counterparty_balance_delta_cents, Some(counter_topup));
    assert_eq!(
        entry.profile_balance_delta_cents,
        Some(-counter_topup - preview.cut_cents)
    );

    // Counterparty-paid top-up to the selling profile (bid indication).
    // Rewind the test clock to T0 so the original seeded indication window is
    // still active after the expiry-path time jump above.
    world.world_time_ms = T0;
    world.quiet.depth_usage.clear();
    let indications = world.quiet_indications(&alice).expect("indications");
    let bid = indications
        .iter()
        .find(|ind| ind.side == QuietIndicationSide::Bid)
        .expect("bid");
    world
        .mint_stack(&alice, &bid.sku, 2, 100, "test", None, None)
        .expect("mint bid stack");
    let bid_request = QuietIndicationRequest {
        indication_id: bid.id.clone(),
        qty: 1,
        give_instances: Vec::new(),
        give_stacks: vec![StackLine {
            sku: bid.sku.clone(),
            qty: 1,
        }],
    };
    let bid_preview = world
        .preview_quiet_indication(&alice, &bid_request)
        .expect("bid preview");
    assert_eq!(
        bid_preview.decision,
        engine::quiet::QuietDecision::Accept,
        "seeded bid indication should execute at default terms"
    );
    let bid_cp = world
        .quiet
        .counterparties
        .get(&bid.counterparty_id)
        .expect("bid counterparty")
        .clone();
    let profile_before = world.profile(&alice).unwrap().balances.vault_cents;
    let cp_before = world.venue_balance(&bid_cp.actor_id, Wallet::Vault);
    let reserve_before = world.vault.house.treasury.reserve_cents;
    let deal = world
        .execute_quiet_indication(&alice, &bid_request, T0)
        .expect("bid execute");
    let settlement = deal.settlement.expect("bid settlement");
    assert_eq!(
        world.venue_balance(&bid_cp.actor_id, Wallet::Vault),
        cp_before - settlement.counterparty_topup_cents
    );
    assert_eq!(
        world.vault.house.treasury.reserve_cents,
        reserve_before + settlement.cut_cents
    );
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        profile_before + bid_preview.give_value_cents - settlement.cut_cents
    );
    assert_eq!(
        settlement.profile_balance_delta_cents,
        Some(bid_preview.give_value_cents - settlement.cut_cents)
    );
    assert_eq!(
        settlement.counterparty_balance_delta_cents,
        Some(-settlement.counterparty_topup_cents)
    );
    assert_eq!(
        settlement.counterparty_label.as_deref(),
        Some(bid_cp.label.as_str())
    );
}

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

#[test]
fn exchange_generated_agent_recipient_is_credited() {
    let (mut world, alice) = setup("Alice");
    fund(&mut world, &alice, 1_000_000, 0);
    world.ensure_bots_initialized(T0);
    let firm = world
        .bots
        .bots
        .values()
        .find(|firm| {
            firm.is_active()
                && firm.actor_id.starts_with("bot_")
                && !matches!(
                    firm.actor_id.as_str(),
                    "bot_collector" | "bot_flipper" | "bot_whale" | "bot_sniper"
                )
        })
        .cloned()
        .expect("generated bot firm");
    assert_ne!(firm.actor_id, "bot_flipper");
    world
        .mint_stack(&firm.actor_id, STICKER, 3, 300, "test", None, None)
        .expect("firm stock");
    let partner = resolve_partner(&world, &firm.actor_id, Some(&alice)).expect("firm partner");
    assert_eq!(partner.actor_id, firm.actor_id);
    let value = partner_line_value_cents(
        &world,
        partner.model,
        STICKER,
        None,
        1,
        PartnerItemSide::PartnerGives,
    );
    let topup = value.saturating_mul(3).max(1_000);
    let actor_before = world.venue_balance(&firm.actor_id, Wallet::Vault);
    let alice_before = world.profile(&alice).unwrap().balances.vault_cents;
    let offer = world
        .create_exchange_offer(
            &alice,
            &ExchangeOfferRequest {
                partner_id: firm.actor_id.clone(),
                receive_stacks: vec![StackLine {
                    sku: STICKER.to_string(),
                    qty: 1,
                }],
                profile_topup_cents: topup,
                ..ExchangeOfferRequest::default()
            },
            T0,
        )
        .expect("generated partner offer");
    let offer = if offer.status == OfferStatus::Countered {
        world
            .accept_exchange_offer(&alice, &offer.id, T0)
            .expect("accept generated counter")
    } else {
        offer
    };
    assert_eq!(offer.status, OfferStatus::Accepted);
    let settlement = offer.settlement.expect("settlement");
    let effective = settlement.profile_topup_cents;
    assert_eq!(
        world.venue_balance(&firm.actor_id, Wallet::Vault),
        actor_before + effective
    );
    assert_eq!(
        world.profile(&alice).unwrap().balances.vault_cents,
        alice_before - effective - settlement.commission_cents
    );
    assert_eq!(
        settlement.counterparty_label.as_deref(),
        Some(firm.name.as_str())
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
    ensure_house_stack(&mut world, STICKER, 500);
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
    let expected_actor_price = engine::vault::sku_quote(&world, STICKER, None)
        .expect("sticker quote")
        .sale_cents
        .clamp(1, 100);
    assert_eq!(
        expiring.price_per_unit_cents, expected_actor_price,
        "non-profile wanted ads cap their price at the current Vault retail ask"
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
    let expected_tick_price = engine::vault::sku_quote(&world, STICKER, None)
        .expect("sticker quote")
        .sale_cents
        .clamp(1, 100);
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
