//! Retired-profile purge, retention, quiescence and prediction subject scenarios.

use domain::enums::{Difficulty, Wallet};
use engine::codes::NewCode;
use engine::idempotency::{IdempotencyEntry, IdempotencyState};
use engine::mib::MibSignal;
use engine::predictions::{OutcomeSide, PredictionMarketStatus, PredictionTradeRequest};
use engine::quiet::QuietExposureState;
use engine::sim::offline::OfflineReport;
use engine::trade_journal::TradeJournalNoteRequest;
use engine::vault::QuotaUsage;
use engine::wanted::{WantedAdRequest, WantedCriteria, WantedStatus};
use engine::world::DEFAULT_RETIRED_PROFILE_RETENTION_MS;
use serde_json::json;

use super::support::*;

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
    world.vault.quotas.insert(
        gone.clone(),
        vec![QuotaUsage {
            at_ms: T0,
            sku: stack_sku.clone(),
            units: 2,
            value_cents: 200,
        }],
    );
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
    assert!(!world.vault.quotas.contains_key(&gone));
    assert!(!world.progression.players.contains_key(&gone));
    assert!(!world.office.offices.contains_key(&gone));
    assert!(!world.trade_journal.profiles.contains_key(&gone));
    assert!(!world.offline_reports.contains_key(&gone));
    assert!(!world.leagues.league.memberships.contains_key(&gone));
    assert!(!world.leagues.rival_assignments.contains_key(&gone));
    // Terminal Wanted ads/fills and the ledger tail are preserved public history.
    let preserved_ad = world
        .wanted
        .ads
        .get(&wanted_gone.id)
        .expect("terminal wanted ad preserved");
    assert_eq!(preserved_ad.status, WantedStatus::Cancelled);
    assert_eq!(preserved_ad.escrow_remaining_cents, 0);
    assert_eq!(
        preserved_ad.poster_profile_id.as_deref(),
        Some(gone.as_str())
    );
    assert!(world.ledger.iter().any(|entry| entry.profile_id == gone));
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
    // Snapshot no longer contains the profile row or its private state, but
    // retained public history still references the stable id.
    let snapshot = world.to_snapshot_value().expect("snapshot");
    assert!(
        snapshot["profiles"]
            .as_array()
            .is_some_and(|profiles| profiles.iter().all(|p| p["id"] != gone))
    );
    assert!(
        !snapshot["progression"]["players"]
            .as_object()
            .is_some_and(|players| players.contains_key(&gone))
    );
    assert!(snapshot.to_string().contains(&format!("\"{gone}\"")));
    // Other active profile untouched.
    assert_eq!(
        world.profile(&bob).cloned().expect("bob"),
        bob_profile_before
    );
    assert_eq!(world.profile(&bob).expect("bob").balances, bob_balance);
    // Second purge is a no-op.
    assert!(world.purge_retired_profiles(retired_at, 10).is_empty());
    assert_eq!(world.retired_profile_count(), 0);

    // Batching + retention bound: many retired profiles purge deterministically.
    // Snapshot growth is bounded to the retained public ledger entries; all
    // private per-profile state (including vault intake quotas) is removed.
    let baseline_len = world.to_snapshot_value().expect("snap").to_string().len();
    let baseline_ledger_entries = world.ledger.len();
    let mut ids = Vec::new();
    for index in 0..20 {
        let id = world
            .create_profile(&format!("Smoke {index}"), Difficulty::Casual, None, T0)
            .expect("smoke")
            .id;
        world
            .mint_stack(&id, &stack_sku, 1, 100, "test", None, None)
            .expect("smoke item");
        world.vault.quotas.insert(
            id.clone(),
            vec![QuotaUsage {
                at_ms: T0,
                sku: stack_sku.clone(),
                units: 1,
                value_cents: 100,
            }],
        );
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
    // Private per-profile state is gone for every smoke profile; retained
    // terminal ledger entries are the only expected history growth.
    for id in &ids {
        assert!(world.profile(id).is_none());
        assert!(!world.progression.players.contains_key(id));
        assert!(
            !world
                .inventory
                .instances
                .values()
                .any(|item| item.owner_id == *id)
        );
        assert!(
            !world
                .inventory
                .stacks
                .values()
                .any(|item| item.owner_id == *id)
        );
        assert!(!world.vault.quotas.contains_key(id));
        assert!(world.ledger.iter().any(|entry| entry.profile_id == *id));
    }
    let retained_ledger_entries = world.ledger.len().saturating_sub(baseline_ledger_entries);
    assert_eq!(
        retained_ledger_entries,
        ids.len() * 4,
        "two starting-balance entries plus two external-remittance entries per purged profile remain"
    );
    assert_eq!(
        engine::economy::money_supply(&world).conservation_residual_cents,
        0,
        "purge must remit residual balances with exact conservation"
    );
    let after_len = world.to_snapshot_value().expect("snap").to_string().len();
    assert!(
        after_len > baseline_len,
        "retained public ledger history should grow the snapshot: {baseline_len} -> {after_len}"
    );
    assert!(
        after_len <= baseline_len + retained_ledger_entries * 512 + 1_024,
        "snapshot growth must stay bounded to retained ledger history: {baseline_len} -> {after_len} ({retained_ledger_entries} ledger entries)"
    );
    // Default retention constant is documented and positive (30 days).
    assert_eq!(DEFAULT_RETIRED_PROFILE_RETENTION_MS, 30 * DAY);

    // Active profile cannot be purged.
    assert!(!world.purge_retired_profile(&bob));
    assert!(world.profile(&bob).is_some());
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
