#![allow(clippy::too_many_lines)]

//! Task 9 social systems tests: rivals, Rivalry Ledger, challenges, analyst
//! consensus/sentiment and trader leagues.

mod common;

use std::collections::BTreeMap;

use domain::enums::{Difficulty, ObjectiveKind};
use engine::market::requests::OrderRequest;
use engine::progression::events::ProgressEvent;
use engine::progression::time::{DAY_MS, day_index, week_index};
use engine::tape::TapePrintInput;
use engine::world::{World, initialize_new_world};
use engine::world_events::analyst::{ANALYST_NOISE_BPS, ANALYST_TARGET_BOUND_BPS};
use engine::world_events::leagues::{LEAGUE_WEEK_MS, league_score_cents};

const TICK: i64 = 300_000;
const T0: i64 = 7 * DAY_MS * 1000;

fn new_world_at(now_ms: i64, seed: u64) -> World {
    let data_dir = common::curated_data_dir();
    let (catalog, content) = common::load_catalog_and_content(&data_dir);
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, seed, now_ms).expect("world")
}

fn new_world() -> World {
    new_world_at(T0, 730)
}

fn profile(world: &mut World, name: &str) -> String {
    world
        .create_profile(name, Difficulty::Standard, None, T0)
        .expect("profile")
        .id
}

#[test]
fn rivals_assign_deterministically_from_public_data_only() {
    let mut a = new_world();
    let alice_a = profile(&mut a, "Alice");
    let rivals_a = a.ensure_rivals_for_profile(&alice_a, T0);
    assert!(!rivals_a.is_empty() && rivals_a.len() <= 3);
    for assignment in &rivals_a {
        assert!(a.leagues.content.firm(&assignment.firm_id).is_some());
        assert!(!assignment.firm_id.starts_with("contact_"));
    }
    let mut b = new_world();
    let alice_b = profile(&mut b, "Alice");
    let rivals_b = b.ensure_rivals_for_profile(&alice_b, T0);
    let ids_a: Vec<_> = rivals_a.iter().map(|r| r.firm_id.clone()).collect();
    let ids_b: Vec<_> = rivals_b.iter().map(|r| r.firm_id.clone()).collect();
    assert_eq!(ids_a, ids_b);
    // Welcome message and initial offer exist in inbox/state.
    assert!(!a.leagues.rival_messages.is_empty());
    assert!(!a.leagues.rival_challenges.is_empty());
    // Public rival view exposes capital condition and no private profile fields.
    let view = a.rivals_view(Some(&alice_a), T0);
    assert_eq!(view.rivals.len(), rivals_a.len());
    for rival in &view.rivals {
        assert!(["deep", "stretching", "thin"].contains(&rival.capital_condition.as_str()));
        assert!(rival.capital_tier >= 1);
        assert!(!rival.bio.is_empty());
    }
    // Public-only ledger: watchlist / private notifications never affect it.
    let before_ledger = a.compute_rivalry_ledger(&alice_a, &ids_a[0]);
    if let Some(profile) = a.profile_mut(&alice_a) {
        profile.watchlist.insert("crate-4090_stack".to_string());
        profile.journal.push(engine::profile::JournalEntry {
            id: 1,
            at_ms: T0,
            world_time_ms: T0,
            kind: "private".to_string(),
            text: "private note".to_string(),
        });
    }
    let after_ledger = a.compute_rivalry_ledger(&alice_a, &ids_a[0]);
    assert_eq!(before_ledger, after_ledger);
    // Public tape prints feed shared SKUs and volumes.
    let sku = a.market.seeds.keys().next().cloned().expect("sku");
    let rival_actor = format!("bot_{}", ids_a[0]);
    let _ = a.record_tape_print(TapePrintInput {
        sku: sku.clone(),
        qty: 1,
        unit_price_cents: 5_000,
        gross_cents: 5_000,
        venue: domain::enums::Venue::Market,
        buyer_id: alice_a.clone(),
        seller_id: "vault_retail".to_string(),
        side: Some(engine::market::OrderSide::Buy),
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    });
    let _ = a.record_tape_print(TapePrintInput {
        sku: sku.clone(),
        qty: 1,
        unit_price_cents: 5_500,
        gross_cents: 5_500,
        venue: domain::enums::Venue::Market,
        buyer_id: rival_actor,
        seller_id: "vault_retail".to_string(),
        side: Some(engine::market::OrderSide::Buy),
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    });
    let ledger = a.compute_rivalry_ledger(&alice_a, &ids_a[0]);
    assert_eq!(ledger.shared_skus, vec![sku.clone()]);
    assert_eq!(ledger.profile_volume_cents, 5_000);
    assert_eq!(ledger.rival_volume_cents, 5_500);
    // Capital condition hook feeds public indicator.
    a.update_rival_capital_observation(&ids_a[0], 10_000, 100, 9_000, 5_000, "bot", T0);
    assert_eq!(a.rival_capital_condition(&ids_a[0]), "thin");
    // Outbid hook records ledger action + inbox message.
    let messages_before = a.leagues.rival_messages.len();
    a.record_rival_outbid(&alice_a, &ids_a[0], "auction", Some(&sku), 25_000, T0);
    assert!(a.leagues.rival_messages.len() > messages_before);
    assert!(
        a.leagues
            .rivalry_actions
            .iter()
            .any(|action| action.kind == "outbid")
    );
    // Bankrupt rival frees slot and writes exactly one obituary/wire even if
    // the hook is repeated.
    a.record_firm_bankruptcy(&ids_a[0], 2, T0);
    assert!(a.leagues.bankrupt_firms.contains(&ids_a[0]));
    let obituary_count = a
        .world_events
        .obituaries
        .iter()
        .filter(|obituary| obituary.firm_id == ids_a[0])
        .count();
    let wire_count = a.world_events.wires.len();
    assert_eq!(obituary_count, 1);
    a.record_firm_bankruptcy(&ids_a[0], 2, T0 + 100);
    assert_eq!(
        a.world_events
            .obituaries
            .iter()
            .filter(|obituary| obituary.firm_id == ids_a[0])
            .count(),
        1
    );
    assert_eq!(a.world_events.wires.len(), wire_count);
    let reassigned = a.ensure_rivals_for_profile(&alice_a, T0);
    assert!(
        reassigned
            .iter()
            .all(|assignment| assignment.firm_id != ids_a[0])
    );
}

#[test]
fn rival_challenges_offers_progress_claim_rewards_limits_and_inbox() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let assignments = world.ensure_rivals_for_profile(&alice, T0);
    let rival_id = assignments[0].firm_id.clone();
    // Decline all auto-generated offers first.
    let offered: Vec<_> = world
        .leagues
        .rival_challenges
        .iter()
        .filter(|challenge| challenge.profile_id == alice && challenge.status == "offered")
        .map(|challenge| challenge.id.clone())
        .collect();
    for id in &offered {
        let declined = world
            .decline_rival_challenge(&alice, id, T0)
            .expect("decline");
        assert_eq!(declined.status, "declined");
    }
    // Choose a free cash template not on cooldown.
    let candidates = [
        "rival_pnl_category",
        "rival_auction_week",
        "rival_promo_sprint",
        "rival_quiet_discipline",
        "rival_cycle_call",
    ];
    let mut selected = None;
    for template in candidates {
        match world.offer_rival_challenge(&alice, &rival_id, template, T0) {
            Ok(challenge) => {
                selected = Some(challenge);
                break;
            }
            Err(engine::WorldError::ChallengeLimit { .. }) => {}
            Err(err) => panic!("unexpected offer error: {err}"),
        }
    }
    let challenge = selected.expect("a cash template offer");
    assert_eq!(challenge.status, "offered");
    // Second open offer for the same rival is limited.
    let another_template = candidates
        .iter()
        .find(|template| **template != challenge.template_id.as_str())
        .expect("other template");
    let limit = world
        .offer_rival_challenge(&alice, &rival_id, another_template, T0)
        .expect_err("one open challenge per rival");
    assert!(matches!(limit, engine::WorldError::ChallengeLimit { .. }));
    let accepted = world
        .accept_rival_challenge(&alice, &challenge.id, T0)
        .expect("accept");
    assert_eq!(accepted.status, "active");
    assert!(accepted.ends_at_ms.is_some());
    assert_eq!(accepted.ends_at_ms.expect("ends") - T0, 7 * DAY_MS);
    let progress = world.challenge_progress_view(&accepted, T0);
    assert!(!progress.can_claim);
    // Satisfy the objective through real progression stats.
    let required = progress.required_value;
    let objective_kind = accepted.objective.kind.as_str();
    match objective_kind {
        "realized_profit" => {
            world.record_progress_event(
                &alice,
                ProgressEvent::new(ObjectiveKind::RealizedProfit, 1).with_realized(required + 100),
            );
        }
        "vault_purchase" => {
            world.record_progress_event(
                &alice,
                ProgressEvent::new(
                    ObjectiveKind::VaultPurchase,
                    required.max(1).cast_unsigned(),
                ),
            );
        }
        "quiet_trade" => {
            world.record_progress_event(
                &alice,
                ProgressEvent::new(ObjectiveKind::QuietTrade, required.max(1).cast_unsigned()),
            );
        }
        "auction_win" => {
            world.record_progress_event(
                &alice,
                ProgressEvent::new(ObjectiveKind::AuctionWin, required.max(1).cast_unsigned()),
            );
        }
        "hold_float_percent" => {
            world.record_progress_event(&alice, ProgressEvent::new(ObjectiveKind::AuctionWin, 1));
        }
        _ => panic!("unexpected objective {objective_kind}"),
    }
    let before_vault = world.profile(&alice).expect("profile").balances.vault_cents;
    let before_market = world
        .profile(&alice)
        .expect("profile")
        .balances
        .market_cents;
    let before_ext = world
        .profile(&alice)
        .expect("profile")
        .external_inflow_cents;
    let progress = world.challenge_progress_view(&accepted, T0 + TICK);
    assert!(
        progress.current_value >= progress.required_value,
        "{progress:?}"
    );
    assert!(progress.can_claim);
    let claimed = world
        .claim_rival_challenge(&alice, &challenge.id, T0 + TICK)
        .expect("claim");
    assert_eq!(claimed.status, "claimed");
    let reward_cash: i64 = claimed
        .rewards
        .iter()
        .filter(|reward| reward.kind == "cash")
        .filter_map(|reward| reward.amount_cents)
        .sum();
    let after_profile = world.profile(&alice).expect("profile");
    assert_eq!(
        after_profile.balances.vault_cents + after_profile.balances.market_cents,
        before_vault + before_market + reward_cash
    );
    assert_eq!(
        after_profile.external_inflow_cents,
        before_ext + reward_cash
    );
    let after_ext = after_profile.external_inflow_cents;
    // Claiming again is rejected and rewards are not duplicated.
    let err = world
        .claim_rival_challenge(&alice, &challenge.id, T0 + TICK)
        .expect_err("double claim");
    assert!(matches!(err, engine::WorldError::ChallengeNotAvailable(_)));
    assert_eq!(
        world
            .profile(&alice)
            .expect("profile")
            .external_inflow_cents,
        after_ext
    );
    // Rival inbox has messages about the challenge lifecycle.
    let inbox = world.rivals_view(Some(&alice), T0 + TICK).inbox;
    assert!(
        inbox
            .iter()
            .any(|message| message.subject.contains("Challenge"))
    );
    assert!(inbox.iter().any(|message| message.rival_id == rival_id));
}

#[test]
fn analyst_consensus_is_deterministic_bounded_and_ignores_private_or_future_data() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let now = T0 + DAY_MS + 60_000;
    let expected_consensus = world
        .catalog
        .skus
        .keys()
        .filter(|sku| world.is_sku_tradable(sku))
        .count();
    let items = world.analyst_consensus_list(now);
    assert_eq!(items.len(), expected_consensus);
    assert!(items.iter().all(|item| world.is_sku_tradable(&item.sku)));
    let again = world.analyst_consensus_list(now);
    assert_eq!(items, again);
    let mut other = new_world(); // fresh world with same seed, same time
    let other_alice = profile(&mut other, "Alice");
    assert_eq!(other_alice, alice);
    let other_items = other.analyst_consensus_list(now);
    assert_eq!(items, other_items);
    for item in &items {
        assert!(item.median_target_cents >= item.low_target_cents);
        assert!(item.median_target_cents <= item.high_target_cents);
        assert!(
            item.median_target_cents
                >= item.current_price_cents * (10_000 - ANALYST_TARGET_BOUND_BPS) / 10_000
        );
        assert!(
            item.median_target_cents
                <= item.current_price_cents * (10_000 + ANALYST_TARGET_BOUND_BPS) / 10_000 + 1
        );
        assert_eq!(
            item.bullish_bps + item.bearish_bps + item.neutral_bps,
            10_000
        );
        assert!(item.confidence_bps >= 1_000 && item.confidence_bps <= 9_500);
        assert_eq!(item.analyst_count, world.leagues.content.analysts.len());
        assert_eq!(item.estimates.len(), item.analyst_count);
        for estimate in &item.estimates {
            let diff_bps = (estimate.target_cents - item.current_price_cents) * 10_000
                / item.current_price_cents.max(1);
            assert!(diff_bps.abs() <= ANALYST_TARGET_BOUND_BPS + 1);
        }
    }
    // Private profile data / future scheduled events cannot influence consensus.
    let sample_sku = items[0].sku.clone();
    // Deterministic analyst noise is bounded by ANALYST_NOISE_BPS / 2 plus lag
    // across seeds (market state is identical before any tick).
    let other_seed = new_world_at(T0, 731);
    let day = day_index(now);
    for analyst in &world.leagues.content.analysts {
        let a = world
            .analyst_expected_return_bps(&sample_sku, day, &analyst.id)
            .expect("expected return");
        let b = other_seed
            .analyst_expected_return_bps(&sample_sku, day, &analyst.id)
            .expect("expected return other seed");
        let max_seed_difference = 2 * (ANALYST_NOISE_BPS / 2 + 120) + 2;
        assert!(
            (a - b).abs() <= max_seed_difference,
            "analyst {} diff {a} vs {b} exceeds noise bound {max_seed_difference}",
            analyst.id
        );
        assert!(a.abs() <= ANALYST_TARGET_BOUND_BPS);
    }
    let before = world
        .analyst_consensus_for_sku(&sample_sku, now)
        .expect("snapshot");
    if let Some(profile) = world.profile_mut(&alice) {
        profile.watchlist.insert(sample_sku.clone());
        profile
            .settings
            .insert("private".to_string(), serde_json::json!(1));
    }
    let after = world
        .analyst_consensus_for_sku(&sample_sku, now)
        .expect("snapshot");
    assert_eq!(before, after);
    // Day-boundary compute refreshes stored state and sentiment poll.
    let day_now = T0 + 2 * DAY_MS;
    world.on_day_boundary(day_now);
    assert_eq!(
        world.leagues.analyst.consensus_day,
        engine::progression::time::day_index(day_now)
    );
    let poll = world.analyst_sentiment_poll(day_now);
    assert_eq!(
        poll.bullish_bps + poll.bearish_bps + poll.neutral_bps,
        10_000
    );
    assert_eq!(poll.sample_size as usize, world.leagues.content.firms.len());
    let desk = world.analyst_gazette_desk(day_now);
    assert!(desk.sample_size > 0);
    assert!(!desk.summary.is_empty());
    let mut expected_changes: Vec<i64> = world
        .analyst_consensus_list(day_now)
        .iter()
        .map(|snapshot| snapshot.expected_change_bps)
        .collect();
    expected_changes.sort_unstable();
    assert_eq!(
        desk.median_change_bps,
        expected_changes[expected_changes.len() / 2]
    );
}

#[test]
fn league_score_excludes_external_inflows_and_loans_r4() {
    assert_eq!(league_score_cents(100_000, 40_000), 60_000);
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let joined = world.join_league(&alice, T0).expect("join");
    assert_eq!(joined.division_id, "bronze");
    // Loan disbursement: balance +10k, debt +10k -> net worth unchanged and
    // loan is NOT external inflow (R4).
    {
        let profile = world.profile_mut(&alice).expect("profile");
        profile.balances.vault_cents += 10_000;
        profile.debt_cents += 10_000;
        // External sponsor inflow +5k.
        profile.balances.market_cents += 5_000;
        profile.external_inflow_cents += 5_000;
        // Trading profit +3k (no external inflow).
        profile.balances.market_cents += 3_000;
    }
    world.note_league_activity(&alice, 1);
    let record = world
        .league_settle_week(week_index(T0), T0 + LEAGUE_WEEK_MS)
        .expect("settled");
    let result = record.divisions.get("bronze").expect("division");
    let row = result
        .rows
        .iter()
        .find(|row| row.participant_id == alice)
        .expect("row");
    assert_eq!(row.status, "active");
    assert_eq!(row.delta_net_worth_cents, 8_000);
    assert_eq!(row.external_inflows_cents, 5_000);
    assert_eq!(row.score_cents, 3_000);
    // Explicit Task 11 hook values override settlement inputs.
    let mut world = new_world();
    let bob = profile(&mut world, "Bob");
    world.join_league(&bob, T0).expect("join");
    world.note_league_activity(&bob, 1);
    let start_nw = world.league_profile_net_worth_cents(&bob);
    let start_ext = world.league_profile_external_inflows_cents(&bob);
    let net_map = BTreeMap::from([(bob.clone(), start_nw + 100_000)]);
    let ext_map = BTreeMap::from([(bob.clone(), start_ext)]);
    let record = world
        .league_settle_week_with_values(
            week_index(T0),
            T0 + LEAGUE_WEEK_MS,
            Some(&net_map),
            Some(&ext_map),
        )
        .expect("settled with values");
    let row = record
        .divisions
        .get("bronze")
        .expect("division")
        .rows
        .iter()
        .find(|row| row.participant_id == bob)
        .expect("row");
    assert_eq!(row.score_cents, 100_000);
}

#[test]
fn league_inactive_tiebreaks_promotion_relegation_and_no_duplicate_settlement() {
    // Inactive rule.
    let mut world = new_world();
    let carol = profile(&mut world, "Carol");
    world.join_league(&carol, T0).expect("join");
    let record = world
        .league_settle_week(week_index(T0), T0 + LEAGUE_WEEK_MS)
        .expect("settled");
    let bronze = record.divisions.get("bronze").expect("bronze");
    let row = bronze
        .rows
        .iter()
        .find(|row| row.participant_id == carol)
        .expect("row");
    assert_eq!(row.status, "inactive");
    assert!(!bronze.promotions.contains(&carol));
    assert!(!bronze.demotions.contains(&carol));
    assert!(!bronze.top_reward_ids.contains(&carol));
    let membership = world
        .leagues
        .league
        .memberships
        .get(&carol)
        .expect("membership returns next week");
    assert_eq!(membership.division_id, "bronze");
    assert_eq!(
        membership.current.as_ref().unwrap().week_index,
        week_index(T0) + 1
    );
    // Duplicate settlement is a no-op.
    assert_eq!(
        world.league_settle_week(week_index(T0), T0 + LEAGUE_WEEK_MS + TICK),
        None
    );
    assert_eq!(world.leagues.league.weeks.len(), 1);

    // Tiebreak order: liquidation value -> lower drawdown -> achieved earlier.
    let mut world = new_world();
    let mut profiles = Vec::new();
    for (index, name) in ["Alpha", "Bravo", "Charlie", "Delta"].iter().enumerate() {
        let id = world
            .create_profile(
                name,
                Difficulty::Standard,
                None,
                T0 + i64::try_from(index).unwrap_or(0),
            )
            .expect("profile")
            .id;
        if id == "p_0001" {
            // Highest liquidation value.
            world.profile_mut(&id).unwrap().inventory_fvm_cents = 20_000;
        }
        world
            .join_league(&id, T0 + i64::try_from(index).unwrap_or(0))
            .expect("join");
        world.note_league_activity(&id, 1);
        profiles.push(id);
    }
    // Bravo has higher drawdown; Charlie/Delta equal -> Delta joined later, so
    // Charlie ranks ahead by earlier achievement.
    {
        let memberships = &mut world.leagues.league.memberships;
        if let Some(snapshot) = memberships
            .get_mut(&profiles[1])
            .and_then(|m| m.current.as_mut())
        {
            snapshot.peak_net_worth_cents += 30_000;
            snapshot.low_net_worth_cents = snapshot.peak_net_worth_cents - 30_000;
        }
    }
    let week = week_index(T0);
    let mut net_map = BTreeMap::new();
    let mut ext_map = BTreeMap::new();
    for id in &profiles {
        let snapshot = world
            .leagues
            .league
            .memberships
            .get(id)
            .and_then(|membership| membership.current.clone())
            .expect("snapshot");
        net_map.insert(id.clone(), snapshot.net_worth_cents + 5_000_000);
        ext_map.insert(id.clone(), snapshot.external_inflow_cents);
    }
    let record = world
        .league_settle_week_with_values(week, T0 + LEAGUE_WEEK_MS, Some(&net_map), Some(&ext_map))
        .expect("settled");
    let rows = &record.divisions.get("bronze").expect("bronze").rows;
    let rank_of = |id: &str| {
        rows.iter()
            .find(|r| r.participant_id == id)
            .expect("row")
            .rank
    };
    assert!(
        rank_of(&profiles[0]) < rank_of(&profiles[2])
            && rank_of(&profiles[2]) < rank_of(&profiles[3])
            && rank_of(&profiles[3]) < rank_of(&profiles[1]),
        "ranks {:?}",
        profiles
            .iter()
            .map(|id| (id, rank_of(id)))
            .collect::<Vec<_>>()
    );
    assert!(rows.len() >= 20 && rows.len() <= 30);

    // Promotion and demotion across divisions.
    let mut world = new_world();
    let silver_profile = world
        .create_profile("SilverPromo", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world
        .profile_mut(&silver_profile)
        .unwrap()
        .balances
        .market_cents += 100_000;
    let joined = world.join_league(&silver_profile, T0).expect("join");
    assert_eq!(joined.division_id, "silver");
    world.note_league_activity(&silver_profile, 1);
    let snapshot = world
        .leagues
        .league
        .memberships
        .get(&silver_profile)
        .and_then(|m| m.current.clone())
        .unwrap();
    let net_map = BTreeMap::from([(silver_profile.clone(), snapshot.net_worth_cents + 5_000_000)]);
    let ext_map = BTreeMap::from([(silver_profile.clone(), snapshot.external_inflow_cents)]);
    let record = world
        .league_settle_week_with_values(
            week_index(T0),
            T0 + LEAGUE_WEEK_MS,
            Some(&net_map),
            Some(&ext_map),
        )
        .expect("settled");
    let silver = record.divisions.get("silver").expect("silver");
    assert!(silver.promotions.contains(&silver_profile));
    assert_eq!(
        world
            .leagues
            .league
            .memberships
            .get(&silver_profile)
            .expect("membership")
            .division_id,
        "gold"
    );
    // Demotion from silver to bronze.
    let mut world = new_world();
    let demo = world
        .create_profile("SilverDemo", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.profile_mut(&demo).unwrap().balances.market_cents += 100_000;
    assert_eq!(
        world.join_league(&demo, T0).expect("join").division_id,
        "silver"
    );
    world.note_league_activity(&demo, 1);
    let snapshot = world
        .leagues
        .league
        .memberships
        .get(&demo)
        .and_then(|m| m.current.clone())
        .unwrap();
    let net_map = BTreeMap::from([(demo.clone(), 0)]);
    let ext_map = BTreeMap::from([(demo.clone(), snapshot.external_inflow_cents)]);
    let record = world
        .league_settle_week_with_values(
            week_index(T0),
            T0 + LEAGUE_WEEK_MS,
            Some(&net_map),
            Some(&ext_map),
        )
        .expect("settled");
    let silver = record.divisions.get("silver").expect("silver");
    assert!(silver.demotions.contains(&demo));
    assert_eq!(
        world
            .leagues
            .league
            .memberships
            .get(&demo)
            .expect("membership")
            .division_id,
        "bronze"
    );
    // Top division cannot promote further.
    let mut world = new_world();
    let elite = world
        .create_profile("Elite", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.profile_mut(&elite).unwrap().balances.market_cents += 30_000_000;
    assert_eq!(
        world.join_league(&elite, T0).expect("join").division_id,
        "vault_elite"
    );
    world.note_league_activity(&elite, 1);
    let snapshot = world
        .leagues
        .league
        .memberships
        .get(&elite)
        .and_then(|m| m.current.clone())
        .unwrap();
    let net_map = BTreeMap::from([(elite.clone(), snapshot.net_worth_cents + 5_000_000)]);
    let ext_map = BTreeMap::from([(elite.clone(), snapshot.external_inflow_cents)]);
    let record = world
        .league_settle_week_with_values(
            week_index(T0),
            T0 + LEAGUE_WEEK_MS,
            Some(&net_map),
            Some(&ext_map),
        )
        .expect("settled");
    assert!(
        !record
            .divisions
            .get("vault_elite")
            .unwrap()
            .promotions
            .contains(&elite)
    );
}

#[test]
fn league_season_awards_once_leaderboard_join_leave_and_gazette_table() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let view = world.league_view(None, T0);
    assert_eq!(view.divisions.len(), 6);
    assert!(!view.joined);
    world.join_league(&alice, T0).expect("join");
    assert!(world.join_league(&alice, T0).is_err());
    let view = world.league_view(Some(&alice), T0);
    assert!(view.joined);
    assert_eq!(view.membership.as_ref().unwrap().division_id, "bronze");
    let tables = world.league_gazette_tables(week_index(T0), T0);
    let bronze = tables
        .iter()
        .find(|t| t.division_id == "bronze")
        .expect("bronze");
    assert!(bronze.rows.len() >= 20 && bronze.rows.len() <= 30);
    let leaderboard = world.leaderboard(None, None);
    assert!(leaderboard.profiles_count >= 1);
    assert!(leaderboard.bots_count >= 1);
    assert_eq!(leaderboard.items.len(), leaderboard.total);
    let bots_only = world.leaderboard(Some("bots"), None);
    assert_eq!(bots_only.profiles_count, 0);
    // Leave and rejoin (progress hook still available).
    let left = world.leave_league(&alice, T0 + 10).expect("leave");
    assert_eq!(left.profile_id, alice);
    assert!(
        world
            .league_view(Some(&alice), T0 + 10)
            .membership
            .is_none()
    );
    assert!(world.leave_league(&alice, T0 + 10).is_err());

    // Season (8 weeks) champion title awarded exactly once.
    let mut world = new_world();
    let elite = world
        .create_profile("Champion", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    world.profile_mut(&elite).unwrap().balances.market_cents += 30_000_000;
    assert_eq!(
        world.join_league(&elite, T0).expect("join").division_id,
        "vault_elite"
    );
    let base_week = week_index(T0);
    for offset in 0..8u64 {
        let week = base_week + offset;
        world.note_league_activity(&elite, 1);
        let snapshot = world
            .leagues
            .league
            .memberships
            .get(&elite)
            .and_then(|m| m.current.clone())
            .expect("snapshot");
        let net_map = BTreeMap::from([(elite.clone(), snapshot.net_worth_cents + 5_000_000)]);
        let ext_map = BTreeMap::from([(elite.clone(), snapshot.external_inflow_cents)]);
        let now = T0 + i64::try_from(offset).unwrap() * LEAGUE_WEEK_MS;
        assert!(
            world
                .league_settle_week_with_values(week, now, Some(&net_map), Some(&ext_map))
                .is_some()
        );
    }
    assert_eq!(
        world
            .profile(&elite)
            .expect("profile")
            .titles
            .iter()
            .filter(|title| *title == "title_vault_champion")
            .count(),
        1
    );
    let season_index = base_week / 8;
    let season = world
        .leagues
        .league
        .seasons
        .iter()
        .find(|season| season.season_index == season_index)
        .expect("season");
    assert!(season.completed);
    assert!(season.rewards_granted);
    assert_eq!(
        season
            .champions
            .get("vault_elite")
            .and_then(|champion| champion.profile_id.as_deref()),
        Some(elite.as_str())
    );
    // Idempotent re-settlement / season update does not duplicate title or trophy.
    let trophies_before = world
        .leagues
        .league
        .trophies
        .get(&elite)
        .map_or(0, Vec::len);
    assert!(
        world
            .league_settle_week_with_values(base_week + 7, T0 + 8 * LEAGUE_WEEK_MS, None, None)
            .is_none()
    );
    world.league_on_week_boundary_after_settle(base_week + 7, T0 + 8 * LEAGUE_WEEK_MS);
    assert_eq!(
        world
            .profile(&elite)
            .expect("profile")
            .titles
            .iter()
            .filter(|title| *title == "title_vault_champion")
            .count(),
        1
    );
    assert_eq!(
        world
            .leagues
            .league
            .trophies
            .get(&elite)
            .map_or(0, Vec::len),
        trophies_before
    );
}

#[test]
fn league_tick_path_settles_real_trade_net_worth_change_active_and_promotes() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let bob = profile(&mut world, "Bob");
    let sku = world
        .catalog
        .skus
        .iter()
        .filter(|(_, meta)| !meta.stackable && meta.seed_price_cents <= 5_000)
        .min_by_key(|(_, meta)| meta.seed_price_cents)
        .map(|(id, _)| id.clone())
        .expect("cheap unique sku");
    let meta = world.catalog.sku(&sku).expect("meta").clone();
    let instance = world
        .mint_instance(
            &alice,
            &sku,
            meta.min_float_micro.unwrap_or(0),
            meta.wear.clone(),
            meta.edition.clone(),
            1_000,
            "test",
            None,
            None,
        )
        .expect("mint instance");
    world
        .refresh_profile_inventory_fvm(&alice)
        .expect("refresh alice fvm");
    let joined = world.join_league(&alice, T0).expect("join");
    assert_eq!(joined.division_id, "bronze");
    let start_snapshot = joined.current.clone().expect("snapshot");
    // Bob is a non-league counterparty funded as test setup; Alice sells her
    // item to him through the real Market fill engine during the week.
    world.profile_mut(&bob).expect("bob").balances.market_cents = 5_000_000;
    let price = 2_000_000i64;
    let sell = world
        .place_order(
            &alice,
            &OrderRequest {
                kind: "limit".into(),
                side: "sell".into(),
                sku: sku.clone(),
                price_cents: Some(price),
                qty: 1,
                instance_ids: Some(vec![instance.clone()]),
                ..OrderRequest::default()
            },
            T0,
        )
        .expect("sell rests");
    assert!(sell.trades.is_empty());
    let buy = world
        .place_order(
            &bob,
            &OrderRequest {
                kind: "limit".into(),
                side: "buy".into(),
                sku: sku.clone(),
                price_cents: Some(price),
                qty: 1,
                ..OrderRequest::default()
            },
            T0 + 1_000,
        )
        .expect("buy fills");
    assert!(!buy.trades.is_empty());
    world
        .refresh_profile_inventory_fvm(&alice)
        .expect("refresh alice fvm after fill");
    let end_net_worth = world.league_profile_net_worth_cents(&alice);
    assert!(
        end_net_worth > start_snapshot.net_worth_cents,
        "real trade must change net worth during the week"
    );
    assert_eq!(
        start_snapshot.external_inflow_cents,
        world.league_profile_external_inflows_cents(&alice)
    );
    // Cross the week boundary through the real tick path.
    let boundary = T0 + 7 * DAY_MS;
    world.world_time_ms = boundary - TICK;
    world.advance_ticks(1);
    let record = world
        .leagues
        .league
        .weeks
        .get(&week_index(T0))
        .expect("week settled through on_world_events_tick");
    let bronze = record.divisions.get("bronze").expect("bronze result");
    let row = bronze
        .rows
        .iter()
        .find(|row| row.participant_id == alice)
        .expect("alice row");
    assert_eq!(
        row.status, "active",
        "profile with a real trade must be active"
    );
    assert!(row.delta_net_worth_cents > 0);
    assert_eq!(
        row.delta_net_worth_cents,
        end_net_worth - start_snapshot.net_worth_cents
    );
    assert_eq!(row.score_cents, row.delta_net_worth_cents);
    assert!(
        bronze.promotions.contains(&alice),
        "top-25% profile promoted"
    );
    assert!(bronze.top_reward_ids.contains(&alice));
    let membership = world
        .leagues
        .league
        .memberships
        .get(&alice)
        .expect("membership");
    assert_eq!(membership.division_id, "silver");
    assert_eq!(
        membership.current.as_ref().expect("snapshot").week_index,
        week_index(T0) + 1
    );
    // Running the next full tick (not a direct hook call) must not duplicate
    // the already-settled week or reset the membership snapshot.
    let weeks_len = world.leagues.league.weeks.len();
    let membership_before = world.leagues.league.memberships.get(&alice).cloned();
    world.world_time_ms = boundary + TICK;
    engine::sim::advance_ticks(&mut world, 1);
    assert_eq!(world.leagues.league.weeks.len(), weeks_len);
    assert_eq!(
        world.leagues.league.memberships.get(&alice).cloned(),
        membership_before,
        "next tick must keep the settled week/membership without duplicate settlement"
    );
    // Catching up multiple week boundaries directly settles each missed week
    // once and advances the snapshot/membership consistently.
    let current_week = week_index(world.world_time_ms);
    let target = i64::try_from(current_week + 2).expect("target week") * LEAGUE_WEEK_MS;
    world.world_time_ms = target;
    world.on_week_boundary(target);
    assert!(world.leagues.league.weeks.contains_key(&(current_week)));
    assert!(world.leagues.league.weeks.contains_key(&(current_week + 1)));
    assert_eq!(
        world
            .leagues
            .league
            .memberships
            .get(&alice)
            .and_then(|membership| membership.current.as_ref())
            .map(|snapshot| snapshot.week_index),
        Some(current_week + 2)
    );
    let settled = world.leagues.league.weeks.len();
    world.on_week_boundary(target);
    assert_eq!(world.leagues.league.weeks.len(), settled);
}

#[test]
fn league_day_boundary_before_week_settlement_preserves_ended_snapshot() {
    let mut world = new_world();
    let alice = profile(&mut world, "Alice");
    let joined = world.join_league(&alice, T0).expect("join");
    let start_nw = joined.current.expect("snapshot").net_worth_cents;
    world
        .profile_mut(&alice)
        .expect("profile")
        .balances
        .market_cents += 25_000;
    world.note_league_activity(&alice, 1);
    let boundary = T0 + 7 * DAY_MS;
    world.world_time_ms = boundary;
    // Simulate a direct caller invoking day boundary before week boundary.
    world.on_day_boundary(boundary);
    assert_eq!(
        world
            .leagues
            .league
            .memberships
            .get(&alice)
            .and_then(|membership| membership.current.as_ref())
            .map(|snapshot| snapshot.week_index),
        Some(week_index(T0)),
        "day boundary must not overwrite the ended week snapshot"
    );
    world.on_week_boundary(boundary);
    let record = world
        .leagues
        .league
        .weeks
        .get(&week_index(T0))
        .expect("settled week");
    let row = record
        .divisions
        .get("bronze")
        .expect("bronze")
        .rows
        .iter()
        .find(|row| row.participant_id == alice)
        .expect("row");
    assert_eq!(row.status, "active");
    assert_eq!(
        row.delta_net_worth_cents,
        world.league_profile_net_worth_cents(&alice) - start_nw
    );
    assert!(row.score_cents > 0);
}
