//! Venue checkout/buyback, shop trade, exchange commission, market fee, quiet
//! cut and direct transfer conservation scenarios.

use domain::enums::{ContactId, Difficulty, Wallet};
use engine::WorldError;
use engine::economy::{post_transfer, public_actor_label};
use engine::exchange::{
    ExchangeOfferRequest, PartnerItemSide, PartnerModel, StackLine, partner_line_value_cents,
    resolve_partner,
};
use engine::ledger::LedgerKind;
use engine::quiet::{QuietDealStatus, QuietIndicationRequest, QuietIndicationSide};
use engine::vault::{BuybackLineRequest, BuybackRequest, CheckoutLineRequest, CheckoutRequest};

use super::support::*;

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
