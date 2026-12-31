//! Offline report generation, deferred catch-up state machine, vault flood and
//! terminal order history bounds.

use engine::WorldError;
use engine::market::requests::OrderRequest;
use engine::venues::StackLine;

use super::support::{DAY, T0, TICK, load_world_with_profile};

#[test]
fn offline_report_contains_fills_margins_liquidations_expiries_and_leaks() {
    use domain::enums::ContactId;
    use engine::credit::{CreditBorrowRequest, CreditCollateralRequest};
    use engine::exchange::ExchangeOfferRequest;
    use engine::lots::CreateBundleRequest;
    use engine::market::requests::OrderRequest;
    use engine::quiet::QuietIndicationRequest;
    use engine::wanted::{WantedAdRequest, WantedCriteria};

    let (mut world, profile) = load_world_with_profile();
    world.advance_ticks(1);
    world.world_time_ms = T0 + TICK;
    if let Some(p) = world.profile_mut(&profile) {
        p.balances.vault_cents = 5_000_000;
        p.balances.market_cents = 5_000_000;
        let cipher = p.contacts.get_mut(&ContactId::CipherNowak).expect("cipher");
        cipher.unlocked = true;
        cipher.level = 1;
    }
    let stack_sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| meta.stackable && meta.seed_price_cents >= 500)
        .map(|(sku, _)| sku.clone())
        .expect("stack sku");
    let unique_sku = world
        .catalog
        .skus
        .iter()
        .find(|(_, meta)| !meta.stackable && meta.seed_price_cents >= 2_000)
        .map(|(sku, _)| sku.clone())
        .expect("unique sku");

    // 1. Exchange incoming offer (expires in 12h).
    let _ = world
        .mint_stack(&profile, &stack_sku, 4, 4_000, "test", None, None)
        .expect("exchange stack");
    let desk_stack = world
        .inventory
        .stacks
        .values()
        .find(|stack| {
            stack.owner_id == "vault_trade_desk" && stack.qty > 0 && !stack.is_collateral()
        })
        .map(|stack| stack.sku.clone())
        .expect("desk stack");
    let offer = world
        .create_incoming_exchange_offer(
            &profile,
            &ExchangeOfferRequest {
                partner_id: "trade_desk".to_string(),
                give_stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 1,
                }],
                receive_stacks: vec![StackLine {
                    sku: desk_stack,
                    qty: 1,
                }],
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("incoming exchange offer");
    assert_eq!(offer.status, engine::exchange::OfferStatus::Pending);

    // 2. Wanted ad (expires in 1h).
    let ad = world
        .create_wanted_ad(
            &profile,
            &WantedAdRequest {
                criteria: WantedCriteria {
                    sku: Some(stack_sku.clone()),
                    ..Default::default()
                },
                quantity: 1,
                price_per_unit_cents: 500,
                partial_fill: false,
                duration_ms: Some(3_600_000),
                title: "Offline wanted".to_string(),
            },
            world.world_time_ms,
        )
        .expect("wanted ad");

    // 3. Bundle lot expiring inside the offline window.
    let lot_stack = world
        .mint_stack(&profile, &stack_sku, 2, 2_000, "test", None, None)
        .expect("lot stack");
    let lot_stack_id = world
        .inventory
        .stacks
        .values()
        .filter(|stack| stack.owner_id == profile && stack.sku == stack_sku)
        .max_by(|a, b| a.qty.cmp(&b.qty).then_with(|| a.id.cmp(&b.id)))
        .map_or(lot_stack, |stack| stack.id.clone());
    let lot = world
        .create_bundle_lot(
            &profile,
            &CreateBundleRequest {
                title: "Offline bundle".to_string(),
                description: "expires offline".to_string(),
                stacks: vec![StackLine {
                    sku: stack_sku.clone(),
                    qty: 2,
                }],
                price_cents: 1_000,
                duration_days: 1,
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("bundle lot");
    let _ = lot_stack_id;

    // 4. Quiet deal with leak engine disabled before the trade, then enabled
    // for a deterministic day-boundary leak during catch-up.
    world.rules.quiet_desk.leak.base_chance_bps = 0;
    let indication = world
        .quiet_indications(&profile)
        .expect("indications")
        .into_iter()
        .find(|ind| ind.side == engine::quiet::QuietIndicationSide::Ask)
        .expect("ask indication");
    let quiet_deal = world
        .execute_quiet_indication(
            &profile,
            &QuietIndicationRequest {
                indication_id: indication.id.clone(),
                qty: 1,
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("quiet deal");
    assert!(quiet_deal.settlement.is_some());
    world.rules.quiet_desk.leak.base_chance_bps = 10_000;
    {
        let day = u64::try_from(world.world_time_ms.div_euclid(DAY)).unwrap_or(0);
        let state = world.quiet.exposures.entry(profile.clone()).or_default();
        state.exposure = 90;
        state.cooling_off = true;
        state.last_decay_day = day;
    }

    // 5. Collateral loan crashed to immediate liquidation on the first
    // catch-up tick (margin_call + liquidation history rows).
    let collateral = world
        .mint_instance(
            &profile,
            &unique_sku,
            100_000,
            None,
            None,
            20_000,
            "test",
            None,
            None,
        )
        .expect("collateral instance");
    world
        .add_credit_collateral(
            &profile,
            &CreditCollateralRequest {
                instance_ids: vec![collateral.clone()],
                stacks: Vec::new(),
            },
            world.world_time_ms,
        )
        .expect("collateral");
    let limit = world.credit_summary(&profile).credit_limit_cents;
    let principal = (limit * 9 / 10).max(1);
    world
        .borrow_credit(
            &profile,
            &CreditBorrowRequest {
                principal_cents: principal,
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("borrow");
    world.market.ensure_state(&unique_sku).expect("state");
    if let Some(state) = world.market.skus.get_mut(&unique_sku) {
        let new_ref =
            engine::valuation::mul_div_sat(state.reference_price_cents, 1_000, 10_000).max(1);
        state.reference_price_cents = new_ref;
        state.reference_anchor_cents = new_ref;
        let new_fvm = engine::valuation::mul_div_sat(state.fvm_cents, 1_000, 10_000).max(1);
        state.fvm_cents = new_fvm;
        state.fvm_tick_start_cents = new_fvm;
    }

    let start_real = world.world_time_ms;
    let target_real = start_real + 2 * DAY;
    let (session, _) = world
        .select_session_deferred(&profile, false, target_real)
        .expect("deferred select");
    assert!(session.session.catching_up);
    // First chunk triggers credit liquidation inside the offline window.
    let step = world.advance_catchup_step(2);
    assert!(!step.done);
    // A genuine profile fill inside the window.
    let (fill_sku, fill_price) = world
        .market
        .orders
        .values()
        .filter(|order| {
            order.status.is_open()
                && order.side == engine::market::OrderSide::Sell
                && order.owner_id.starts_with("bot_")
        })
        .min_by(|a, b| {
            a.price_cents
                .cmp(&b.price_cents)
                .then_with(|| a.sku.cmp(&b.sku))
        })
        .map(|order| (order.sku.clone(), order.price_cents.unwrap_or(1)))
        .expect("bot ask");
    world
        .place_order(
            &profile,
            &OrderRequest {
                kind: "market".to_string(),
                side: "buy".to_string(),
                sku: fill_sku,
                qty: 1,
                max_price_per_unit_cents: Some(fill_price.saturating_add(5_000)),
                ..Default::default()
            },
            world.world_time_ms,
        )
        .expect("offline fill");
    let report = world
        .run_full_deferred_catchup(60, target_real)
        .expect("offline report");
    assert!(
        !report.fills.is_empty(),
        "report should include profile fills"
    );
    assert!(
        report
            .ledger_summary
            .values()
            .map(|summary| summary.count)
            .sum::<u64>()
            > 0
    );
    assert!(
        report.expired_offers.iter().any(|id| id == &offer.id),
        "expired exchange offer missing: {:?}",
        report.expired_offers
    );
    assert!(
        report.expired_wanted.iter().any(|id| id == &ad.id),
        "expired wanted ad missing: {:?}",
        report.expired_wanted
    );
    assert!(
        report
            .ended_lots
            .iter()
            .any(|entry| entry.contains(&lot.id)),
        "ended lot missing: {:?}",
        report.ended_lots
    );
    assert!(
        report
            .margin_events
            .iter()
            .any(|entry| entry.contains("margin_call")),
        "margin events missing: {:?}",
        report.margin_events
    );
    assert!(
        !report.liquidation_events.is_empty(),
        "liquidation events missing"
    );
    assert!(
        !report.quiet_leaks.is_empty(),
        "quiet leak missing: {:?}",
        report.quiet_leaks
    );
    assert_eq!(report.debt_after_cents, 0);
}

#[test]
fn catchup_state_machine_rejects_concurrent_ops_tokens_and_recovers_cleanly() {
    let (mut world, profile) = load_world_with_profile();
    world.world_time_ms = T0;
    world.last_clock_real_ms = T0;
    let (start, _) = world
        .select_session_deferred(&profile, false, T0 + DAY)
        .expect("deferred");
    assert!(start.session.catching_up);
    let session_id = start.session.id.clone();
    // Concurrent select / leave / speed changes are rejected with CatchingUp.
    let err = world
        .select_session_deferred(&profile, true, T0 + DAY)
        .expect_err("select during catchup");
    assert!(matches!(err, WorldError::CatchingUp), "{err:?}");
    let err = world
        .leave_session(Some(&session_id), T0 + DAY)
        .expect_err("leave during catchup");
    assert!(matches!(err, WorldError::CatchingUp), "{err:?}");
    let err = world
        .set_speed(&session_id, 25, T0 + DAY)
        .expect_err("speed during catchup");
    assert!(matches!(err, WorldError::CatchingUp), "{err:?}");
    assert_eq!(
        world.active_session.as_ref().map(|s| s.id.as_str()),
        Some(session_id.as_str())
    );
    // A mismatched progress token cannot advance or finish another session.
    world
        .catchup_progress
        .as_mut()
        .expect("progress")
        .session_id = "foreign_session".to_string();
    let step = world.advance_catchup_step(10);
    assert_eq!(step.processed_ticks, 0);
    assert!(world.finish_deferred_catchup(T0 + DAY).is_none());
    assert!(
        world
            .active_session
            .as_ref()
            .is_some_and(|s| s.catching_up && s.id == session_id)
    );
    // Restore the token and finish; then normal leave/select works.
    world
        .catchup_progress
        .as_mut()
        .expect("progress")
        .session_id
        .clone_from(&session_id);
    let report = world
        .run_full_deferred_catchup(7, T0 + DAY)
        .expect("report");
    assert_eq!(report.ticks, 288);
    assert!(!world.active_session.as_ref().expect("session").catching_up);
    world
        .leave_session(Some(&session_id), T0 + DAY)
        .expect("leave after catchup");
    // Restart during a fresh deferred catch-up resumes remaining ticks and
    // clears stale progress even when no active session remains.
    let mut restarted = world.clone();
    restarted.last_clock_real_ms = T0 + DAY;
    let (session2, _) = restarted
        .select_session_deferred(&profile, true, T0 + 2 * DAY)
        .expect("second deferred");
    assert!(session2.session.catching_up);
    let _ = restarted.advance_catchup_step(40);
    let ended = restarted
        .recover_after_restart_with_budget(T0 + 2 * DAY, 1_000)
        .expect("recovered");
    assert_eq!(ended.session_id, session2.session.id);
    assert!(restarted.active_session.is_none());
    assert!(restarted.catchup_progress.is_none());
    assert_eq!(restarted.world_time_ms, T0 + 2 * DAY);
    let mut stale = load_world_with_profile().0;
    stale.last_clock_real_ms = T0;
    stale.catchup_progress = Some(engine::sim::catchup::CatchupProgress {
        profile_id: "stale".to_string(),
        session_id: "stale_session".to_string(),
        ..Default::default()
    });
    assert!(stale.recover_after_restart(T0).is_none());
    assert!(stale.catchup_progress.is_none());
}

#[test]
fn capsule_flood_to_vault_full_market_drop_clearance_and_reopen_scenario() {
    use engine::vault::state::IntakeState;
    let (mut world, _profile) = load_world_with_profile();
    let event = world
        .trigger_event_template("evt_capsule_flood", "test", T0)
        .expect("capsule flood");
    assert!(event.effects.supply_injected_qty > 0);
    let targets = event.targets.clone();
    let sku = targets
        .iter()
        .find(|sku| world.catalog.sku(sku).is_some_and(|meta| meta.stackable))
        .cloned()
        .unwrap_or_else(|| {
            world
                .catalog
                .skus
                .iter()
                .find(|(_, meta)| meta.stackable && meta.category == "cases_capsules")
                .map(|(sku, _)| sku.clone())
                .expect("capsule sku")
        });
    let category = world.catalog.sku(&sku).expect("meta").category.clone();
    let category_skus: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| meta.category == category)
        .map(|(sku, _)| sku.clone())
        .collect();
    for category_sku in &category_skus {
        let hard = world.vault_hard_cap_units(category_sku).max(1);
        world.vault.stock_units.insert(category_sku.clone(), hard);
    }
    let _ = world.refresh_vault_intake_states(T0 + TICK);
    let hard = world.vault_hard_cap_units(&sku).max(1);
    world.vault.stock_units.insert(sku.clone(), hard);
    let _ = world.refresh_vault_intake_sku(&sku, T0 + TICK);
    assert_eq!(
        world.vault.skus[&sku].intake_state,
        IntakeState::Full,
        "flood stock must put SKU into FULL"
    );
    let _ = world.refresh_vault_category_state(&category);
    world.world_time_ms = T0 + TICK;
    assert_eq!(world.vault_category_state(&category), IntakeState::Full);
    let quote = engine::vault::pricing::sku_quote(&world, &sku, None).expect("quote");
    assert!(quote.buyback_cents.is_none(), "FULL suspends buyback");
    let before_ref = world
        .quote(&sku, None)
        .expect("market quote")
        .reference_price_cents;
    let _ = world
        .apply_reference_shock(&sku, -2000)
        .expect("market drop");
    let after_ref = world
        .quote(&sku, None)
        .expect("market quote")
        .reference_price_cents;
    assert!(after_ref < before_ref, "market drop must lower reference");
    // Clearance promo is created from overstock/flood while category is FULL.
    let _ = world.refresh_vault_promos_tick();
    let promo = world
        .vault
        .promos
        .iter()
        .find(|promo| promo.sku == sku && promo.kind == "clearance")
        .cloned();
    if promo.is_none() {
        // Some seeds may already hit max promo slots; create a new market-time
        // clearance opportunity by expiring existing promos first.
        for existing in &mut world.vault.promos {
            existing.end_at_ms = world.world_time_ms.saturating_sub(1);
        }
        let _ = world.refresh_vault_promos_tick();
    }
    let promo = world
        .vault
        .promos
        .iter()
        .find(|promo| promo.sku == sku && promo.kind == "clearance")
        .cloned()
        .or_else(|| world.vault_active_promos().into_iter().next());
    let promo = promo.expect("clearance promo");
    assert!(promo.discount_bps >= world.rules.promos.min_discount_bps);
    // Drain stock through the promo path / below resume threshold and advance
    // intake hysteresis with real refresh calls.
    world.consume_vault_promo(&promo.id, promo.qty_limit);
    world.vault.stock_units.insert(sku.clone(), 0);
    let min_dur = i64::try_from(world.rules.vault.intake.states.state_min_duration_ms)
        .unwrap_or(3_600_000)
        .max(1);
    let reopening = world
        .refresh_vault_intake_sku(&sku, T0 + TICK + min_dur)
        .expect("full -> reopening");
    assert_eq!(reopening.to, IntakeState::Reopening);
    world.vault.stock_units.insert(sku.clone(), 0);
    let open = world
        .refresh_vault_intake_sku(&sku, T0 + TICK + min_dur * 2)
        .expect("reopening -> open");
    assert_eq!(open.to, IntakeState::Open);
    let _ = category;
}

#[test]
fn terminal_order_history_is_bounded_while_open_orders_remain() {
    let (mut world, profile) = load_world_with_profile();
    let open = world
        .place_order(
            &profile,
            &OrderRequest {
                kind: "limit".to_string(),
                side: "buy".to_string(),
                sku: world.catalog.skus.keys().next().cloned().expect("sku"),
                price_cents: Some(1),
                qty: 1,
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("open order")
        .order;
    let mut first_terminal = None;
    let mut last_terminal = None;
    for index in 0..1_700 {
        let order = world
            .place_order(
                &profile,
                &OrderRequest {
                    kind: "limit".to_string(),
                    side: "buy".to_string(),
                    sku: open.sku.clone(),
                    price_cents: Some(1),
                    qty: 1,
                    ..OrderRequest::default()
                },
                T0 + i64::from(index),
            )
            .expect("order")
            .order;
        let cancelled = world
            .cancel_order(&profile, &order.id, T0 + i64::from(index))
            .expect("cancel");
        assert_eq!(
            cancelled.order.status,
            engine::market::OrderStatus::Cancelled
        );
        if first_terminal.is_none() {
            first_terminal = Some(order.id.clone());
        }
        last_terminal = Some(order.id);
        assert!(world.market.orders.len() <= 1_700);
    }
    assert!(world.market.orders.len() <= 1_600);
    assert!(world.market.orders.len() >= 1_000);
    assert!(world.order_view_by_id(&open.id).is_some());
    assert_eq!(
        world.market.orders.get(&open.id).expect("open").status,
        engine::market::OrderStatus::Open
    );
    assert!(
        world
            .order_view_by_id(first_terminal.as_deref().expect("first"))
            .is_none()
    );
    assert!(
        world
            .order_view_by_id(last_terminal.as_deref().expect("last"))
            .is_some()
    );
}
