//! Task 7 Quiet Desk engine tests: Cipher gating, private indications,
//! private settlement privacy (no tape/FVM/public signals), cut tiers,
//! cost basis, limits, exposure/cooling-off, deterministic leaks, privacy
//! access control and counterparty capital limits.

#![allow(clippy::too_many_lines, clippy::similar_names)]

mod common;

use domain::enums::{ContactId, Difficulty, LockScope, Wallet};
use engine::WorldError;
use engine::quiet::{
    QuietDealRequest, QuietDealStatus, QuietHistoryFilter, QuietIndicationRequest,
    QuietIndicationSide, QuietLeakTier,
};
use engine::venues::StackLine;
use engine::world::World;

const T0: i64 = 1_700_006_400_000;

fn setup(name: &str) -> (World, String) {
    let (mut world, _) = common::market_world(T0);
    let id = world
        .create_profile(name, Difficulty::Casual, None, T0)
        .expect("profile")
        .id;
    (world, id)
}

fn unlock_cipher(world: &mut World, profile: &str, level: u8) {
    let state = world
        .profile_mut(profile)
        .expect("profile")
        .contacts
        .get_mut(&ContactId::CipherNowak)
        .expect("cipher");
    state.unlocked = true;
    state.level = level;
}

fn cheapest_stack(world: &World) -> String {
    let mut skus: Vec<(String, i64)> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.stackable)
        .map(|(id, meta)| (id.clone(), meta.seed_price_cents))
        .collect();
    skus.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    skus.first().expect("stackable sku").0.clone()
}

#[test]
fn quiet_gate_indications_cut_basis_and_no_public_prints() {
    let (mut world, alice) = setup("Alice");
    let err = world.quiet_indications(&alice).expect_err("cipher locked");
    assert!(matches!(err, WorldError::ContactLocked { .. }));
    unlock_cipher(&mut world, &alice, 1);
    let indications = world.quiet_indications(&alice).expect("indications");
    assert!(indications.len() >= 5);
    for indication in &indications {
        let expected = world.catalog.display_name_for_sku(&indication.sku);
        assert_eq!(
            indication.display_name, expected,
            "quiet indication should expose catalog display name"
        );
        assert!(indication.display_name.is_some());
    }
    let counterparties = world
        .quiet_counterparty_inventories(&alice)
        .expect("counterparty inventories");
    for item in counterparties.iter().flat_map(|cp| cp.items.iter()) {
        assert_eq!(
            item.display_name,
            world.catalog.display_name_for_sku(&item.sku),
            "quiet counterparty item should expose catalog display name"
        );
    }
    assert!(
        indications
            .iter()
            .any(|indication| indication.side == QuietIndicationSide::Ask)
    );
    assert!(
        indications
            .iter()
            .any(|indication| indication.side == QuietIndicationSide::Bid)
    );
    // Pick a quantity-1 ask indication (profile buys from counterparty).
    let ask = indications
        .iter()
        .find(|indication| indication.side == QuietIndicationSide::Ask)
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
    assert_eq!(preview.cut_bps, 400);
    let expected_cut = engine::valuation::mul_div_sat(preview.receive_fvm_cents, 400, 10_000);
    assert_eq!(preview.cut_cents, expected_cut);
    assert_eq!(preview.profile_topup_cents, preview.receive_value_cents);
    assert_eq!(
        preview.profile_required_vault_cents,
        preview.receive_value_cents + preview.cut_cents
    );
    let tape_before = world.tape.entries.clone();
    let market_before = world.market.skus.get(&ask.sku).cloned();
    let pending_before = world.mib.pending.clone();
    let balance_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let cp_before = world.venue_balance(&format!("quiet_{}", ask.counterparty_id), Wallet::Vault);
    let deal = world
        .execute_quiet_indication(&alice, &request, T0)
        .expect("execute indication");
    assert_eq!(deal.status, QuietDealStatus::Settled);
    let settlement = deal.settlement.clone().expect("settlement");
    assert_eq!(settlement.cut_cents, preview.cut_cents);
    assert_eq!(settlement.profile_topup_cents, preview.receive_value_cents);
    // No public tape prints, no market state change and no MIB signals.
    assert_eq!(world.tape.entries, tape_before);
    assert_eq!(world.market.skus.get(&ask.sku).cloned(), market_before);
    assert_eq!(world.mib.pending, pending_before);
    // Vault balance and counterparty capital moved as expected.
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        balance_before - preview.receive_value_cents - preview.cut_cents
    );
    assert_eq!(
        world.venue_balance(&format!("quiet_{}", ask.counterparty_id), Wallet::Vault),
        cp_before + preview.receive_value_cents
    );
    // Received items carry 30m lock and cost basis = topup + cut.
    let expected_basis = preview.receive_value_cents + preview.cut_cents;
    if ask.stackable {
        let stack = world
            .owned_stacks(&alice)
            .into_iter()
            .find(|stack| stack.sku == ask.sku)
            .expect("received stack");
        assert_eq!(stack.qty, 1);
        assert_eq!(stack.cost_basis_total_cents, expected_basis);
        assert!(stack.unlock_at_ms.unwrap_or(0) > world.world_time_ms);
        assert_eq!(stack.lock_scope, LockScope::Market);
    } else {
        let instance = world
            .inventory
            .instances
            .values()
            .find(|instance| instance.owner_id == alice && instance.sku == ask.sku)
            .expect("received instance");
        assert_eq!(instance.cost_basis_cents, expected_basis);
        assert!(instance.unlock_at_ms.unwrap_or(0) > world.world_time_ms);
        assert_eq!(instance.lock_scope, LockScope::Market);
    }
    // Private ledger/history own only.
    let history = world.quiet_history(&alice).expect("history");
    assert_eq!(history.len(), 1);
    assert!(!history[0].leaked);
    assert_eq!(history[0].cut_bps, 400);
    if !ask.stackable {
        assert_eq!(deal.receive_instance_summaries.len(), 1);
        let summary = &deal.receive_instance_summaries[0];
        assert_eq!(summary.sku, ask.sku);
        assert_eq!(summary.qty, 1);
        assert!(summary.display_name.is_some());
        assert_ne!(summary.display_name.as_deref(), Some(summary.sku.as_str()));
        assert_eq!(history[0].receive_instance_summaries.len(), 1);
        assert_eq!(history[0].receive_instance_summaries[0].sku, ask.sku);
        assert!(
            history[0].receive_instance_summaries[0]
                .display_name
                .is_some()
        );
        let listed = world
            .quiet_deals(&alice, &QuietHistoryFilter::default())
            .expect("deals");
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].receive_instance_summaries.len(), 1);
    }
    let exposure = world.quiet_exposure(&alice).expect("exposure");
    assert!(exposure.exposure > 0);
    // Another profile cannot read the deal or history (privacy).
    let bob = world
        .create_profile("Bob", Difficulty::Casual, None, T0)
        .expect("bob")
        .id;
    let err = world.quiet_history(&bob).expect_err("bob locked");
    assert!(matches!(err, WorldError::ContactLocked { .. }));
    unlock_cipher(&mut world, &bob, 1);
    assert!(world.quiet_history(&bob).expect("bob history").is_empty());
    let err = world.quiet_deal(&bob, &deal.id).expect_err("foreign deal");
    assert!(matches!(err, WorldError::QuietDealNotFound));
    let bob_deals = world
        .quiet_deals(&bob, &QuietHistoryFilter::default())
        .expect("bob deals");
    assert!(bob_deals.is_empty());
}

#[test]
fn quiet_bid_indication_sell_and_cut_tiers_by_trust() {
    let (mut world, alice) = setup("Alice");
    unlock_cipher(&mut world, &alice, 3);
    let indications = world.quiet_indications(&alice).expect("indications");
    let bid = indications
        .iter()
        .find(|indication| indication.side == QuietIndicationSide::Bid)
        .expect("bid")
        .clone();
    let qty = bid.qty_remaining.min(2);
    world
        .mint_stack(&alice, &bid.sku, qty + 2, 100, "test", None, None)
        .expect("mint");
    let request = QuietIndicationRequest {
        indication_id: bid.id.clone(),
        qty,
        give_instances: Vec::new(),
        give_stacks: vec![StackLine {
            sku: bid.sku.clone(),
            qty,
        }],
    };
    let preview = world
        .preview_quiet_indication(&alice, &request)
        .expect("preview");
    // Trust 3 cut is 300 bps.
    assert_eq!(preview.cut_bps, 300);
    let balance_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let deal = world
        .execute_quiet_indication(&alice, &request, T0)
        .expect("execute");
    assert_eq!(deal.status, QuietDealStatus::Settled);
    let settlement = deal.settlement.expect("settlement");
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        balance_before + preview.give_value_cents - preview.cut_cents
    );
    let basis_removed = domain::money::mul_div_half_up(
        100,
        i64::try_from(qty).unwrap_or(1),
        i64::try_from(qty + 2).unwrap_or(1),
    )
    .unwrap_or(0);
    assert_eq!(
        settlement.realized_pnl_cents,
        preview.give_value_cents - basis_removed
    );
    assert!(world.tape.entries.is_empty());
    // Trust 5 cut preview is 200 bps.
    unlock_cipher(&mut world, &alice, 5);
    let indications = world.quiet_indications(&alice).expect("indications 5");
    let bid = indications
        .iter()
        .find(|indication| indication.side == QuietIndicationSide::Bid)
        .expect("bid 5");
    world
        .mint_stack(&alice, &bid.sku, 1, 0, "test", None, None)
        .expect("mint");
    let preview = world
        .preview_quiet_indication(
            &alice,
            &QuietIndicationRequest {
                indication_id: bid.id.clone(),
                qty: 1,
                give_instances: Vec::new(),
                give_stacks: vec![StackLine {
                    sku: bid.sku.clone(),
                    qty: 1,
                }],
            },
        )
        .expect("preview 5");
    assert_eq!(preview.cut_bps, 200);
}

#[test]
fn quiet_builder_counter_accept_cancel_limits_and_cooling_off() {
    let (mut world, alice) = setup("Alice");
    unlock_cipher(&mut world, &alice, 1);
    let _ = world.quiet_indications(&alice).expect("seed books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    let holdings = world.quiet_counterparty_holdings(&cp.id);
    let (sku, _qty) = holdings
        .iter()
        .find(|(sku, qty)| **qty >= 2 && sku.ends_with("_stack"))
        .map(|(sku, qty)| (sku.clone(), *qty))
        .expect("counterparty stack");
    let receive_fvm = world.venue_unit_fvm_cents(&sku, None);
    let archetype = cp.archetype;
    let receive_pct = archetype.default_receive_pct_bps();
    let receive_value = engine::valuation::mul_div_sat(receive_fvm, receive_pct, 10_000);
    let margin = archetype.margin_bps();
    let required = engine::valuation::mul_div_sat(receive_value, 10_000 + margin, 10_000);
    // Offer 80% of required: within the 25% counter window.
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
    assert!(preview.counter_profile_topup_cents.unwrap_or(0) > low_topup);
    let balance_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let countered = world
        .create_quiet_deal(&alice, &request, T0)
        .expect("countered");
    assert_eq!(countered.status, QuietDealStatus::Countered);
    assert!(countered.escrow.is_some());
    // Escrow locked topup + cut out of available balance.
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        balance_before - low_topup - preview.cut_cents
    );
    // Cancel releases escrow fully.
    let cancelled = world
        .cancel_quiet_deal(&alice, &countered.id, T0)
        .expect("cancel");
    assert_eq!(cancelled.status, QuietDealStatus::Cancelled);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        balance_before
    );
    // Accept the counteroffer: extra top-up is debited at settlement.
    let countered2 = world
        .create_quiet_deal(&alice, &request, T0)
        .expect("countered2");
    let counter_topup = countered2
        .counter_profile_topup_cents
        .expect("counter topup");
    let accepted = world
        .accept_quiet_deal(&alice, &countered2.id, T0)
        .expect("accept counter");
    assert_eq!(accepted.status, QuietDealStatus::Settled);
    let settlement = accepted.settlement.expect("settlement");
    assert_eq!(settlement.profile_topup_cents, counter_topup);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        balance_before - counter_topup - preview.cut_cents
    );
    let stack = world
        .owned_stacks(&alice)
        .into_iter()
        .find(|stack| stack.sku == sku)
        .expect("received stack");
    assert_eq!(
        stack.cost_basis_total_cents,
        counter_topup + preview.cut_cents
    );
    // Counterparty capital is finite: drain it and ensure an oversized deal fails.
    let actor = cp.actor_id.clone();
    if let Some(account) = world.venue_accounts.accounts.get_mut(&actor) {
        account.vault_cents = 0;
    }
    let drain_request = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        receive_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 1,
        }],
        profile_topup_cents: required,
        counterparty_topup_cents: 100,
        ..QuietDealRequest::default()
    };
    let err = world
        .create_quiet_deal(&alice, &drain_request, T0)
        .expect_err("counterparty capital");
    assert!(matches!(err, WorldError::QuietLimit(_)));
    // Limits: depth per SKU/counterparty/day rejects quantity 25 at trust 1.
    let depth_request = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        receive_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 25,
        }],
        profile_topup_cents: required * 25,
        ..QuietDealRequest::default()
    };
    let err = world
        .preview_quiet_deal(&alice, &depth_request)
        .expect_err("depth limit");
    assert!(matches!(err, WorldError::QuietLimit(_)));
    // Cooling-off blocks new deals until decay below resume threshold.
    {
        let day = u64::try_from(world.world_time_ms.div_euclid(86_400_000)).unwrap_or(0);
        let state = world
            .quiet
            .exposures
            .get_mut(&alice)
            .expect("exposure entry");
        state.exposure = 86;
        state.cooling_off = true;
        state.last_decay_day = day;
    }
    let err = world
        .preview_quiet_deal(&alice, &request)
        .expect_err("cooling off");
    assert!(matches!(err, WorldError::QuietCoolingOff { .. }));
    // 5 game days of decay at 4/day brings 86 down to 66 (< 70 resume).
    world.advance_ticks(288 * 5 + 1);
    let exposure = world.quiet_exposure(&alice).expect("exposure");
    assert!(exposure.exposure < 70);
    assert!(!exposure.cooling_off);
    let _ = world.preview_quiet_deal(&alice, &request).expect("resumed");
}

#[test]
fn quiet_builder_ignores_client_percentage_override_fields() {
    let (mut world, alice) = setup("Alice");
    unlock_cipher(&mut world, &alice, 1);
    let _ = world.quiet_indications(&alice).expect("seed books");
    let cp = world.quiet.counterparties.get("qc_1").expect("cp").clone();
    let holdings = world.quiet_counterparty_holdings(&cp.id);
    let (sku, _) = holdings
        .iter()
        .find(|(sku, qty)| sku.ends_with("_stack") && **qty >= 2)
        .map(|(sku, qty)| (sku.clone(), *qty))
        .expect("counterparty stack");
    let expected_give_pct = cp.archetype.default_give_pct_bps();
    let expected_receive_pct = cp.archetype.default_receive_pct_bps();
    let receive_fvm = world.venue_unit_fvm_cents(&sku, None).max(1);

    for exploit_pct in [1i64, 30_000] {
        let request: QuietDealRequest = serde_json::from_value(serde_json::json!({
            "counterparty_id": cp.id,
            "receive_stacks": [{ "sku": sku, "qty": 1 }],
            "give_pct_bps": exploit_pct,
            "receive_pct_bps": exploit_pct
        }))
        .expect("client percentage fields are ignored");
        assert_eq!(
            request,
            QuietDealRequest {
                counterparty_id: Some(cp.id.clone()),
                receive_stacks: vec![StackLine {
                    sku: sku.clone(),
                    qty: 1,
                }],
                ..QuietDealRequest::default()
            }
        );
        let preview = world
            .preview_quiet_deal(&alice, &request)
            .expect("buy preview");
        assert_eq!(preview.give_pct_bps, expected_give_pct);
        assert_eq!(preview.receive_pct_bps, expected_receive_pct);
        let expected_receive_value =
            engine::valuation::mul_div_sat(receive_fvm, expected_receive_pct, 10_000).max(1);
        assert_eq!(preview.receive_value_cents, expected_receive_value);
        assert!(
            preview.receive_value_cents >= receive_fvm,
            "receive override {exploit_pct} must not buy below FVM ({} < {receive_fvm})",
            preview.receive_value_cents
        );
    }

    world
        .mint_stack(&alice, &sku, 1, receive_fvm, "test", None, None)
        .expect("mint give stack");
    let give_fvm = world.venue_unit_fvm_cents(&sku, None).max(1);
    for exploit_pct in [1i64, 30_000] {
        let request: QuietDealRequest = serde_json::from_value(serde_json::json!({
            "counterparty_id": cp.id,
            "give_stacks": [{ "sku": sku, "qty": 1 }],
            "give_pct_bps": exploit_pct,
            "receive_pct_bps": exploit_pct
        }))
        .expect("client percentage fields are ignored");
        let preview = world
            .preview_quiet_deal(&alice, &request)
            .expect("sell preview");
        assert_eq!(preview.give_pct_bps, expected_give_pct);
        assert_eq!(preview.receive_pct_bps, expected_receive_pct);
        let expected_give_value =
            engine::valuation::mul_div_sat(give_fvm, expected_give_pct, 10_000).max(1);
        assert!(preview.give_value_cents <= expected_give_value);
        assert!(
            preview.give_value_cents <= give_fvm,
            "give override {exploit_pct} must not return above FVM ({} > {give_fvm})",
            preview.give_value_cents
        );
    }
}

fn fake_indication_trade(
    world: &mut World,
    profile: &str,
    counterparty_id: &str,
    sku: &str,
) -> engine::quiet::QuietDeal {
    world.quiet.depth_usage.clear();
    let request = QuietDealRequest {
        counterparty_id: Some(counterparty_id.to_string()),
        give_stacks: vec![StackLine {
            sku: sku.to_string(),
            qty: 1,
        }],
        ..QuietDealRequest::default()
    };
    world
        .create_quiet_deal(profile, &request, T0)
        .expect("fake quiet trade")
}

fn force_leak_at_exposure(
    world: &mut World,
    profile: &str,
    counterparty_id: &str,
    sku: &str,
    exposure_before: i64,
    max_trades: usize,
) -> (engine::quiet::QuietDeal, engine::quiet::QuietLeak) {
    world
        .mint_stack(profile, sku, max_trades as u64 + 4, 1, "test", None, None)
        .expect("mint");
    let day = u64::try_from(world.world_time_ms.div_euclid(86_400_000)).unwrap_or(0);
    for _ in 0..max_trades {
        {
            let state = world
                .quiet
                .exposures
                .entry(profile.to_string())
                .or_default();
            state.exposure = exposure_before;
            state.cooling_off = false;
            state.last_decay_day = day;
        }
        let deal = fake_indication_trade(world, profile, counterparty_id, sku);
        if let Some(settlement) = &deal.settlement
            && let Some(leak_id) = &settlement.leak_id
        {
            let leak = world
                .quiet
                .leaks
                .iter()
                .find(|leak| &leak.id == leak_id)
                .expect("leak record")
                .clone();
            return (deal, leak);
        }
    }
    panic!("expected a deterministic leak within {max_trades} trades");
}

#[test]
fn quiet_exposure_leak_tiers_deterministic_rng_privacy_and_terms_worsen() {
    let (mut world, alice) = setup("Alice");
    unlock_cipher(&mut world, &alice, 1);
    let _ = world.quiet_indications(&alice).expect("seed books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    let sku = cheapest_stack(&world);
    world
        .mint_stack(&alice, &sku, 1, 1, "test", None, None)
        .expect("mint preview stack");
    // Leak chance formula visible in preview: base 500 + 100 per point over 50.
    {
        let day = u64::try_from(world.world_time_ms.div_euclid(86_400_000)).unwrap_or(0);
        let state = world.quiet.exposures.entry(alice.clone()).or_default();
        state.exposure = 75;
        state.cooling_off = false;
        state.last_decay_day = day;
    }
    let request = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        give_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 1,
        }],
        ..QuietDealRequest::default()
    };
    let preview = world.preview_quiet_deal(&alice, &request).expect("preview");
    assert!(preview.exposure_after > 75);
    let expected_chance = 500 + (preview.exposure_after - 50).max(0) * 100;
    assert_eq!(preview.leak_chance_bps, expected_chance.min(10_000));

    // Rumor tier at low exposure (<35 after).
    let sku_name = world.player_item_name(&sku);
    let (_deal_r, leak_r) = force_leak_at_exposure(&mut world, &alice, &cp.id, &sku, 20, 400);
    assert_eq!(leak_r.tier, QuietLeakTier::Rumor);
    assert!(leak_r.profile_id.is_none());
    assert!(leak_r.headline.contains(&sku_name));
    assert!(leak_r.body.contains(&sku_name));
    assert!(leak_r.body.contains("quietly"));
    assert!(!leak_r.headline.contains(&sku));
    assert!(!leak_r.body.contains(&sku));
    // Whale Watch tier at medium exposure.
    let (_deal_w, leak_w) = force_leak_at_exposure(&mut world, &alice, &cp.id, &sku, 50, 400);
    assert_eq!(leak_w.tier, QuietLeakTier::WhaleWatch);
    assert!(leak_w.profile_id.is_none());
    assert!(leak_w.headline.contains(&sku_name));
    assert!(leak_w.body.contains(&sku_name));
    assert!(!leak_w.headline.contains(&sku));
    assert!(!leak_w.body.contains(&sku));
    // Exposé tier at high exposure; names profile, emits leak/rumor/attention
    // and a partial reference drift hook without a tape print.
    let tape_before = world.tape.entries.clone();
    let reference_before = world.sku_fvm_cents(&sku);
    let (_deal_e, leak_e) = force_leak_at_exposure(&mut world, &alice, &cp.id, &sku, 80, 400);
    assert_eq!(leak_e.tier, QuietLeakTier::Expose);
    assert_eq!(leak_e.profile_id.as_deref(), Some(alice.as_str()));
    assert!(leak_e.headline.contains("Exposé"));
    assert!(leak_e.headline.contains(&sku_name));
    assert!(leak_e.body.contains(&sku_name));
    assert!(!leak_e.headline.contains(&sku));
    assert!(!leak_e.body.contains(&sku));
    assert!(leak_e.body.contains('$'));
    assert!(!leak_e.body.to_ascii_lowercase().contains("cents"));
    assert!(leak_e.reference_drift_bps != 0);
    assert_eq!(world.tape.entries, tape_before);
    assert!(
        world
            .mib
            .pending
            .iter()
            .any(|signal| matches!(signal, engine::mib::MibSignal::LeakSignal { .. }))
    );
    assert!(
        world
            .mib
            .pending
            .iter()
            .any(|signal| matches!(signal, engine::mib::MibSignal::RumorSignal { .. }))
    );
    assert!(
        world
            .mib
            .pending
            .iter()
            .any(|signal| matches!(signal, engine::mib::MibSignal::AttentionSignal { .. }))
    );
    assert!(world.mib.pending.iter().any(|signal| matches!(
        signal,
        engine::mib::MibSignal::ExternalFlow { delta_bps, .. } if *delta_bps != 0
    )));
    // Terms worsen after leaks (penalty accrued).
    let exposure = world.quiet_exposure(&alice).expect("exposure");
    assert!(exposure.penalty_bps > 0);
    assert!(exposure.leak_count >= 3);
    // Applying the drift through the full deterministic tick pipeline moves
    // the reference without adding public prints. Disable bot ecosystem
    // initialization for this isolated assertion so unrelated bot/Vault prints
    // cannot mask the leak channel; all other hooks still run in pipeline order.
    world.bots.initialized = true;
    world.bots.bots.clear();
    world.world_time_ms = world
        .world_time_ms
        .saturating_add(world.rules.tick_ms.max(1));
    engine::sim::advance_ticks(&mut world, 1);
    let reference_after = world.sku_fvm_cents(&sku);
    assert_ne!(reference_before, reference_after);
    assert_eq!(world.tape.entries, tape_before);

    // Determinism: identical fresh world + same sequence yields the same leak.
    let (mut world2, alice2) = setup("Alice");
    unlock_cipher(&mut world2, &alice2, 1);
    let _ = world2.quiet_indications(&alice2).expect("seed books");
    let cp2 = world2
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    let sku2 = cheapest_stack(&world2);
    let (_deal_e2, leak_e2) = force_leak_at_exposure(&mut world2, &alice2, &cp2.id, &sku2, 80, 400);
    // Re-run world1's first leak at exposure 20 deterministically: check same
    // tier/trade data in both worlds for the high exposure setup.
    assert_eq!(leak_e2.tier, QuietLeakTier::Expose);
    assert_eq!(leak_e2.sku, leak_e.sku);
    assert_eq!(leak_e2.qty, leak_e.qty);
    assert_eq!(leak_e2.pct_bps, leak_e.pct_bps);
    assert_eq!(leak_e2.reference_drift_bps, leak_e.reference_drift_bps);
}

#[test]
fn quiet_counterparty_initiated_offer_cut_paid_by_counterparty_and_ticket_cap() {
    let (mut world, alice) = setup("Alice");
    unlock_cipher(&mut world, &alice, 1);
    let _ = world.quiet_indications(&alice).expect("seed books");
    let cp = world
        .quiet
        .counterparties
        .values()
        .next()
        .expect("counterparty")
        .clone();
    let sku = cheapest_stack(&world);
    world
        .mint_stack(&alice, &sku, 1, 50, "test", None, None)
        .expect("mint");
    let request = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        give_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 1,
        }],
        ..QuietDealRequest::default()
    };
    let incoming = world
        .create_incoming_quiet_offer(&alice, &request, T0)
        .expect("incoming quiet offer");
    assert_eq!(incoming.status, QuietDealStatus::PendingProfile);
    assert_eq!(incoming.initiator, "counterparty");
    let profile_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let cp_before = world.venue_balance(&cp.actor_id, Wallet::Vault);
    let cut = engine::valuation::mul_div_sat(incoming.give_fvm_cents, 400, 10_000);
    let accepted = world
        .accept_quiet_deal(&alice, &incoming.id, T0)
        .expect("accept incoming quiet");
    assert_eq!(accepted.status, QuietDealStatus::Settled);
    let settlement = accepted.settlement.expect("settlement");
    // Counterparty initiated the deal so it pays the Cipher cut; profile
    // cost basis for received nothing is 0, and Vault Balance is unaffected.
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        profile_before
    );
    assert_eq!(
        world.venue_balance(&cp.actor_id, Wallet::Vault),
        cp_before - cut
    );
    assert_eq!(
        settlement.realized_pnl_cents,
        settlement.give_value_cents - 50
    );
    assert!(world.tape.entries.is_empty());

    // Ticket cap by trust for unique items: trust 1 allows 20% of estimated
    // float (25 units) = 5 units per SKU ticket, even though depth is 20.
    let unique_sku = world
        .quiet_counterparty_holdings(&cp.id)
        .keys()
        .find(|sku| !sku.ends_with("_stack"))
        .cloned()
        .expect("counterparty unique");
    let mut ids: Vec<String> = world
        .inventory
        .instances
        .values()
        .filter(|instance| instance.owner_id == cp.actor_id && instance.sku == unique_sku)
        .map(|instance| instance.id.clone())
        .collect();
    while ids.len() < 6 {
        let id = world
            .mint_instance(
                &cp.actor_id,
                &unique_sku,
                100_000,
                None,
                None,
                100,
                "test",
                None,
                None,
            )
            .expect("mint extra unique");
        ids.push(id);
    }
    ids.truncate(6);
    let ticket_request = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        receive_instances: ids,
        profile_topup_cents: 10_000_000,
        ..QuietDealRequest::default()
    };
    let err = world
        .preview_quiet_deal(&alice, &ticket_request)
        .expect_err("ticket cap");
    assert!(matches!(err, WorldError::QuietLimit(_)));
}

#[test]
fn quiet_fresh_world_preview_works_without_prior_indications_call() {
    let (mut world, alice) = setup("Alice");
    unlock_cipher(&mut world, &alice, 1);
    // Quiet books and initial indications are seeded at world init.
    assert!(!world.quiet.counterparties.is_empty());
    assert!(!world.quiet.indications.is_empty());
    let cp = world
        .quiet
        .counterparties
        .get("qc_1")
        .expect("qc_1 seeded")
        .clone();
    let holdings = world.quiet_counterparty_holdings(&cp.id);
    let (sku, _) = holdings
        .iter()
        .find(|(sku, qty)| sku.ends_with("_stack") && **qty >= 1)
        .map(|(sku, qty)| (sku.clone(), *qty))
        .expect("counterparty stack");
    let revision_before = world.revision;
    let request = QuietDealRequest {
        counterparty_id: Some(cp.id.clone()),
        receive_stacks: vec![StackLine { sku, qty: 1 }],
        ..QuietDealRequest::default()
    };
    let preview = world
        .preview_quiet_deal(&alice, &request)
        .expect("preview on fresh world");
    assert!(!preview.label.is_empty());
    assert_eq!(preview.cut_bps, 400);
    let ask = world
        .quiet
        .indications
        .values()
        .find(|indication| indication.side == QuietIndicationSide::Ask)
        .cloned()
        .expect("seeded ask indication");
    let preview = world
        .preview_quiet_indication(
            &alice,
            &QuietIndicationRequest {
                indication_id: ask.id,
                qty: 1,
                give_instances: Vec::new(),
                give_stacks: Vec::new(),
            },
        )
        .expect("indication preview is read-only and works fresh");
    assert_eq!(preview.cut_bps, 400);
    // Previews did not mutate the world.
    assert_eq!(world.revision, revision_before);
}

#[test]
fn quiet_countered_accept_rechecks_depth_limits() {
    let (mut world, alice) = setup("Alice");
    unlock_cipher(&mut world, &alice, 1);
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
        receive_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 1,
        }],
        profile_topup_cents: required * 80 / 100,
        ..QuietDealRequest::default()
    };
    let deal = world
        .create_quiet_deal(&alice, &request, T0)
        .expect("countered");
    assert_eq!(deal.status, QuietDealStatus::Countered);
    assert!(deal.escrow.is_some());
    let day = u64::try_from(world.world_time_ms.div_euclid(86_400_000)).unwrap_or(0);
    let key = format!("{}|{}|{sku}|{day}", alice, cp.id);
    world.quiet.depth_usage.insert(key, 20);
    let balance_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let escrow_before = world.profile(&alice).expect("alice").escrow.vault_cents;
    let err = world
        .accept_quiet_deal(&alice, &deal.id, T0)
        .expect_err("limit recheck");
    assert!(matches!(err, WorldError::QuietLimit(_)));
    let stored = world.quiet_deal(&alice, &deal.id).expect("still there");
    assert_eq!(stored.status, QuietDealStatus::Countered);
    assert!(stored.escrow.is_some());
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        balance_before
    );
    assert_eq!(
        world.profile(&alice).expect("alice").escrow.vault_cents,
        escrow_before
    );
    assert!(world.quiet_history(&alice).expect("history").is_empty());
}

#[test]
fn quiet_counter_preserves_old_deal_and_escrow_on_invalid_replacement() {
    let (mut world, alice) = setup("Alice");
    unlock_cipher(&mut world, &alice, 1);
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
        receive_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 1,
        }],
        profile_topup_cents: required * 80 / 100,
        ..QuietDealRequest::default()
    };
    let old = world
        .create_quiet_deal(&alice, &request, T0)
        .expect("countered");
    assert_eq!(old.status, QuietDealStatus::Countered);
    let old_snapshot = world.quiet_deal(&alice, &old.id).expect("old");
    let balance_before = world.profile(&alice).expect("alice").balances.vault_cents;
    let escrow_before = world.profile(&alice).expect("alice").escrow.vault_cents;
    let deals_before = world.quiet.deals.len();
    // Invalid replacement (unknown counterparty): old deal + escrow intact.
    let mut bad = request.clone();
    bad.counterparty_id = Some("missing_counterparty".to_string());
    let err = world
        .counter_quiet_deal(&alice, &old.id, &bad, T0)
        .expect_err("invalid counter");
    assert!(matches!(err, WorldError::InvalidQuietDeal(_)));
    assert_eq!(
        world.quiet_deal(&alice, &old.id).expect("old"),
        old_snapshot
    );
    assert_eq!(world.quiet.deals.len(), deals_before);
    assert_eq!(
        world.profile(&alice).expect("alice").balances.vault_cents,
        balance_before
    );
    assert_eq!(
        world.profile(&alice).expect("alice").escrow.vault_cents,
        escrow_before
    );
    assert_eq!(world.quiet.ledger.len(), 0);
    // Invalid replacement (bad item) also preserves old deal/escrow.
    let mut bad_item = request.clone();
    bad_item.counterparty_id = Some(cp.id.clone());
    bad_item.give_instances = vec!["inst_missing".to_string()];
    let err = world
        .counter_quiet_deal(&alice, &old.id, &bad_item, T0)
        .expect_err("invalid item counter");
    assert!(matches!(err, WorldError::InstanceNotFound { .. }));
    assert_eq!(
        world.quiet_deal(&alice, &old.id).expect("old"),
        old_snapshot
    );
    assert_eq!(world.quiet.deals.len(), deals_before);
    // Valid replacement: old is declined with escrow released and new counter
    // offer is created/escrowed.
    let replacement = world
        .counter_quiet_deal(&alice, &old.id, &request, T0)
        .expect("valid counter");
    assert_ne!(replacement.id, old.id);
    let old_after = world.quiet_deal(&alice, &old.id).expect("old after");
    assert_eq!(old_after.status, QuietDealStatus::Declined);
    assert!(old_after.escrow.is_none());
    assert_eq!(replacement.status, QuietDealStatus::Countered);
    assert!(replacement.escrow.is_some());
    assert_eq!(world.quiet.deals.len(), deals_before + 1);
}

#[test]
fn disabled_realism_quiet_counter_keeps_legacy_snapshot_without_counter_of() {
    let (mut world, alice) = setup("Alice");
    assert!(!world.rules.simulation.realism.enabled);
    unlock_cipher(&mut world, &alice, 1);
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
        receive_stacks: vec![StackLine {
            sku: sku.clone(),
            qty: 1,
        }],
        profile_topup_cents: required * 80 / 100,
        ..QuietDealRequest::default()
    };
    let old = world
        .create_quiet_deal(&alice, &request, T0)
        .expect("countered");
    assert_eq!(old.status, QuietDealStatus::Countered);
    let replacement = world
        .counter_quiet_deal(&alice, &old.id, &request, T0)
        .expect("valid counter");
    assert!(replacement.counter_of.is_none());
    assert!(
        world
            .quiet_deal(&alice, &replacement.id)
            .expect("stored")
            .counter_of
            .is_none()
    );
    assert!(world.realism.is_empty());
    let snapshot = world.to_snapshot_value().expect("snapshot");
    assert!(snapshot.get("realism").is_none());
    let deals = snapshot
        .get("quiet")
        .and_then(|quiet| quiet.get("deals"))
        .and_then(serde_json::Value::as_object)
        .expect("quiet deals");
    for (_, deal) in deals {
        assert!(
            deal.get("counter_of").is_none(),
            "disabled realism must not add counter_of snapshot delta: {deal}"
        );
    }
}

#[test]
fn quiet_tick_leak_marks_entry_and_never_repeats_for_same_trade() {
    let (mut world, alice) = setup("Alice");
    unlock_cipher(&mut world, &alice, 5);
    let cp = world.quiet.counterparties.get("qc_1").expect("cp").clone();
    let sku = cheapest_stack(&world);
    world
        .mint_stack(&alice, &sku, 60, 60, "test", None, None)
        .expect("mint");
    let mut target: Option<engine::quiet::QuietDeal> = None;
    for _ in 0..20 {
        world.quiet.depth_usage.clear();
        let deal = world
            .create_quiet_deal(
                &alice,
                &QuietDealRequest {
                    counterparty_id: Some(cp.id.clone()),
                    give_stacks: vec![StackLine {
                        sku: sku.clone(),
                        qty: 1,
                    }],
                    ..QuietDealRequest::default()
                },
                T0,
            )
            .expect("deal");
        if deal
            .settlement
            .as_ref()
            .is_some_and(|settlement| settlement.leak_id.is_none())
        {
            target = Some(deal);
            break;
        }
    }
    let target = target.expect("an un-leaked private trade");
    let target_entry = world
        .quiet
        .ledger
        .iter()
        .rev()
        .find(|entry| entry.deal_id == target.id)
        .cloned()
        .expect("ledger entry");
    assert!(!target_entry.leaked);
    assert!(target_entry.leaked_at_ms.is_none());
    let day_base = world.world_time_ms.div_euclid(86_400_000);
    let mut leaked_once = false;
    for step in 1..=60u64 {
        let day = day_base + i64::try_from(step).unwrap_or(1);
        world.world_time_ms = day * 86_400_000 - 300_000;
        {
            let entry = world.quiet.exposures.entry(alice.clone()).or_default();
            entry.exposure = 100;
            entry.cooling_off = true;
            entry.last_decay_day = u64::try_from(day).unwrap_or(0);
        }
        world.advance_ticks(1);
        if world
            .quiet
            .leaks
            .iter()
            .any(|leak| leak.deal_id == target.id)
        {
            leaked_once = true;
            break;
        }
    }
    assert!(leaked_once, "deterministic tick leak should fire");
    let tick_leak = world
        .quiet
        .leaks
        .iter()
        .find(|leak| leak.deal_id == target.id)
        .cloned()
        .expect("tick leak record");
    let sku_name = world.player_item_name(&sku);
    assert!(tick_leak.headline.contains(&sku_name));
    assert!(tick_leak.body.contains(&sku_name));
    assert!(!tick_leak.headline.contains(&sku));
    assert!(!tick_leak.body.contains(&sku));
    assert!(tick_leak.body.contains('$'));
    assert!(!tick_leak.body.to_ascii_lowercase().contains("cents"));
    let updated = world
        .quiet
        .ledger
        .iter()
        .find(|entry| entry.id == target_entry.id)
        .cloned()
        .expect("entry");
    assert!(updated.leaked);
    assert!(updated.leak_tier.is_some());
    assert!(updated.leaked_at_ms.is_some());
    assert_eq!(
        world
            .quiet
            .leaks
            .iter()
            .filter(|leak| leak.deal_id == target.id)
            .count(),
        1
    );
    // Further day-boundary ticks must never leak the same marked entry again.
    for step in 61..=100u64 {
        let day = day_base + i64::try_from(step).unwrap_or(1);
        world.world_time_ms = day * 86_400_000 - 300_000;
        {
            let entry = world.quiet.exposures.entry(alice.clone()).or_default();
            entry.exposure = 100;
            entry.cooling_off = true;
            entry.last_decay_day = u64::try_from(day).unwrap_or(0);
        }
        world.advance_ticks(1);
    }
    assert_eq!(
        world
            .quiet
            .leaks
            .iter()
            .filter(|leak| leak.deal_id == target.id)
            .count(),
        1
    );
}

#[test]
fn quiet_legacy_snapshot_hydration_seeds_books_and_indications() {
    let (mut world, alice) = setup("Alice");
    unlock_cipher(&mut world, &alice, 1);
    let mut snapshot = world.to_snapshot_value().expect("snapshot");
    snapshot.as_object_mut().expect("object").remove("quiet");
    let mut legacy = World::from_snapshot_value(snapshot).expect("legacy decode");
    assert!(!legacy.quiet.books_seeded);
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    legacy
        .hydrate_legacy_market(&catalog, &content.config)
        .expect("hydrate");
    assert!(legacy.quiet.books_seeded);
    assert!(!legacy.quiet.counterparties.is_empty());
    assert!(!legacy.quiet.indications.is_empty());
    let cp = legacy
        .quiet
        .counterparties
        .get("qc_1")
        .expect("hydrated qc_1")
        .clone();
    let (sku, _) = legacy
        .quiet_counterparty_holdings(&cp.id)
        .into_iter()
        .find(|(sku, qty)| sku.ends_with("_stack") && *qty > 0)
        .expect("hydrated counterparty stack");
    let preview = legacy
        .preview_quiet_deal(
            &alice,
            &QuietDealRequest {
                counterparty_id: Some(cp.id),
                receive_stacks: vec![StackLine { sku, qty: 1 }],
                ..QuietDealRequest::default()
            },
        )
        .expect("preview works after legacy hydration");
    assert_eq!(preview.cut_bps, 400);
}
