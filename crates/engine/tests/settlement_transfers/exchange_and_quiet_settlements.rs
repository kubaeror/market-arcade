//! Exchange profile/partner top-up paths, counter/decline/cancel/expiry
//! lifecycle and quiet deal counter/refund accounting scenarios.

use domain::enums::{ContactId, Difficulty, Venue, Wallet};
use engine::WorldError;
use engine::economy::public_actor_label;
use engine::exchange::{
    ExchangeOfferRequest, OfferStatus, PartnerItemSide, PartnerModel, StackLine, partner_inventory,
    partner_line_value_cents, resolve_partner,
};
use engine::quiet::{
    QuietDealRequest, QuietDealStatus, QuietIndicationRequest, QuietIndicationSide,
};
use engine::world::World;

use super::support::*;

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
