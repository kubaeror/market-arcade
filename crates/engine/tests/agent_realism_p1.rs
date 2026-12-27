//! Task T32: firm personalities/careers/ownership/reputation and NPC rivalries.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::BTreeSet;

use domain::enums::{Difficulty, Venue};
use engine::economy::money_supply;
use engine::sim::bots::{
    AgentCareerEvent, AgentRebrandRecord, MAX_ALIAS_HISTORY, MAX_CAREER_EVENTS,
    MAX_NPC_CHALLENGE_SERIAL, MAX_REBRAND_HISTORY,
};
use engine::tape::TapePrintInput;
use engine::world::World;
use engine::world_events::state::{MAX_NPC_CHALLENGES, NpcChallengeRecord};

const T0: i64 = 1_700_006_400_000;
const TICK_MS: i64 = 1_000;
const DAY_MS: i64 = 86_400_000;

fn enabled_world(
    seed: u64,
    config: impl FnOnce(&mut domain::content::config::GameConfig),
) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.clock.tick_ms = u64::try_from(TICK_MS).unwrap_or(1_000);
    content.config.simulation.population.enabled = true;
    content.config.simulation.population.include_founders = false;
    content.config.simulation.population.bands = [
        "market_maker",
        "flipper",
        "sniper",
        "collector_fund",
        "whale",
        "casual_cohort",
        "unboxer_alchemist",
        "analyst",
    ]
    .into_iter()
    .map(|archetype| (archetype.to_string(), 2_u32))
    .collect();
    content.config.simulation.population.stress_multiplier_bps = 10_000;
    content.config.simulation.population.max_active = 80;
    content.config.simulation.population.max_archived = 80;
    config(&mut content.config);
    let config = content.config.clone();
    engine::world::initialize_new_world(&catalog, &content, &config, seed, T0).expect("world")
}

fn assert_conserved(world: &mut World, label: &str) {
    let supply = money_supply(world);
    assert_eq!(
        supply.conservation_residual_cents, 0,
        "{label}: cash conservation residual"
    );
    assert_eq!(
        supply.total_cents, supply.external_net_inflow_cents,
        "{label}: total cash equals tracked external inflow"
    );
    world
        .validate_supply_ledger()
        .unwrap_or_else(|err| panic!("{label}: supply ledger invalid: {err:?}"));
}

fn tape_print(buyer: &str, seller: &str, price: i64) -> TapePrintInput {
    TapePrintInput {
        sku: "crate-4090_stack".to_string(),
        qty: 1,
        unit_price_cents: price,
        gross_cents: price,
        venue: Venue::Market,
        buyer_id: buyer.to_string(),
        seller_id: seller.to_string(),
        side: Some(engine::market::OrderSide::Buy),
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        fee_cents: 0,
    }
}

#[test]
fn generated_same_archetype_firms_have_distinct_metadata_and_behavior_profiles() {
    let world = enabled_world(730, |_| {});
    let flippers: Vec<_> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "flipper" && bot.id.starts_with("firm_"))
        .cloned()
        .collect();
    assert!(flippers.len() >= 2, "at least two same-archetype firms");
    let metadata_sets: BTreeSet<(String, i64, u32)> = flippers
        .iter()
        .map(|bot| {
            (
                bot.strategy_style.clone(),
                bot.risk_tolerance_bps,
                bot.horizon_ticks,
            )
        })
        .collect();
    assert!(
        metadata_sets.len() > 1,
        "same-archetype generated firms must differ in risk/horizon/style metadata"
    );
    for bot in &flippers {
        assert!(!bot.strategy_traits.is_empty());
        assert!(!bot.strategy_style.is_empty());
        assert!((1_000..=9_000).contains(&bot.risk_tolerance_bps));
        assert!((4..=2_880).contains(&bot.horizon_ticks));
        assert!((1..=5).contains(&bot.career_tier));
        assert!((0..=10_000).contains(&bot.trust_bps));
    }
    let profiles: BTreeSet<String> = flippers
        .iter()
        .filter_map(|bot| world.agent_behavior_profile(&bot.id))
        .map(|profile| format!("{profile:?}"))
        .collect();
    assert!(
        profiles.len() > 1,
        "T43 behavior profiles must differ across same-archetype generated firms"
    );
    let view = world
        .agent_public_profile(&flippers[0].id, T0 + 1_000)
        .expect("profile");
    assert!(!view.strategy_style.is_empty());
    assert!(view.risk_tolerance_bps > 0);
    assert!(view.horizon_ticks > 0);
    assert!(view.trust_bps >= 0 && view.trust_bps <= 10_000);
    assert!(view.reputation >= -1_000 && view.reputation <= 1_000);
}

#[test]
fn careers_promote_demote_and_keep_bounded_history() {
    let mut world = enabled_world(731, |_| {});
    let firm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype != "analyst")
        .map(|bot| bot.id.clone())
        .expect("active firm");
    let before = world.bots.bots.get(&firm_id).expect("firm").clone();
    assert_eq!(before.career_tier, 1);
    // Strong real outcome reputation/trust enables a deterministic promotion.
    assert!(world.record_agent_behavior_outcome(&firm_id, 400, 3_000, T0 + 1));
    let now = T0 + DAY_MS + 1;
    let promoted = world.refresh_agent_careers(now);
    assert!(promoted >= 1);
    let after = world.bots.bots.get(&firm_id).expect("firm").clone();
    assert!(after.career_tier > before.career_tier);
    assert!(after.promotions >= 1);
    assert!(!after.career_history.is_empty());
    assert!(after.career_history.len() <= MAX_CAREER_EVENTS);
    assert!(
        after
            .career_history
            .iter()
            .any(|event| event.kind == "promotion")
    );
    let view = world.agent_public_profile(&firm_id, now).expect("profile");
    assert_eq!(view.career_tier, after.career_tier);
    assert!(!view.career_history.is_empty());

    // Direct demotion is bounded, auditable and never drops below tier 1.
    let event: AgentCareerEvent = world
        .demote_agent(&firm_id, now + 10)
        .expect("demotion event");
    assert_eq!(event.kind, "demotion");
    for _ in 0..16 {
        let _ = world.demote_agent(&firm_id, now + 20);
    }
    let demoted = world.bots.bots.get(&firm_id).expect("firm").clone();
    assert_eq!(demoted.career_tier, 1);
    assert!(demoted.demotions >= 1);
    assert!(demoted.career_history.len() <= MAX_CAREER_EVENTS);
    assert_conserved(&mut world, "career transitions");
}

#[test]
fn rebrand_preserves_id_actor_aliases_and_old_refs_resolve() {
    let mut world = enabled_world(732, |_| {});
    let bot = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .cloned()
        .expect("generated firm");
    let id = bot.id.clone();
    let actor = bot.actor_id.clone();
    let old_name = bot.name.clone();
    let old_slug = bot.slug.clone();
    let other_names: BTreeSet<String> = world
        .bots
        .bots
        .values()
        .filter(|candidate| candidate.id != id)
        .map(|candidate| candidate.name.to_ascii_lowercase())
        .collect();
    let other_slugs: BTreeSet<String> = world
        .bots
        .bots
        .values()
        .filter(|candidate| candidate.id != id)
        .map(|candidate| candidate.slug.to_ascii_lowercase())
        .collect();

    let record: AgentRebrandRecord = world
        .rebrand_agent(&id, T0 + 5_000)
        .expect("rebrand record");
    let rebranded = world.bots.bots.get(&id).expect("same id").clone();
    assert_eq!(rebranded.id, id);
    assert_eq!(rebranded.actor_id, actor);
    assert_ne!(rebranded.name, old_name);
    assert_ne!(rebranded.slug, old_slug);
    assert!(
        !other_names.contains(&rebranded.name.to_ascii_lowercase()),
        "rebrand name must be collision-safe"
    );
    assert!(
        !other_slugs.contains(&rebranded.slug.to_ascii_lowercase()),
        "rebrand slug must be collision-safe"
    );
    assert_eq!(record.old_name, old_name);
    assert_eq!(record.old_slug, old_slug);
    assert_eq!(record.new_name, rebranded.name);
    assert!(rebranded.former_names.iter().any(|name| name == &old_name));
    assert!(rebranded.former_slugs.iter().any(|slug| slug == &old_slug));

    // Old slug/name references still resolve to the stable id/profile/actor.
    let by_old_slug = world
        .agent_public_profile(&old_slug, T0 + 6_000)
        .expect("old slug resolves");
    assert_eq!(by_old_slug.id, id);
    assert_eq!(by_old_slug.name, rebranded.name);
    let by_old_name = world
        .agent_public_profile(&old_name, T0 + 6_000)
        .expect("old name resolves");
    assert_eq!(by_old_name.id, id);
    assert_eq!(world.firm_actor_id(&old_slug), Some(actor.clone()));
    assert_eq!(world.firm_actor_id(&old_name), Some(actor));
    assert!(
        by_old_slug
            .aliases
            .iter()
            .any(|alias| alias == &old_slug || alias == &old_name)
    );

    // Repeated rebrands stay bounded history; bounded aliases keep resolving
    // until their deterministic cap.
    for index in 0..(MAX_REBRAND_HISTORY + 4) {
        let _ = world.rebrand_agent(&id, T0 + 7_000 + i64::try_from(index).unwrap_or(0) * 100);
    }
    let final_bot = world.bots.bots.get(&id).expect("firm");
    assert!(final_bot.rebrand_history.len() <= MAX_REBRAND_HISTORY);
    assert!(final_bot.former_names.len() <= MAX_REBRAND_HISTORY);
    assert!(final_bot.former_slugs.len() <= MAX_REBRAND_HISTORY);
    if let Some(latest_alias) = final_bot.former_slugs.last() {
        assert_eq!(
            world.firm_actor_id(latest_alias),
            Some(final_bot.actor_id.clone())
        );
    }
    assert_conserved(&mut world, "rebrands");
}

#[test]
fn spin_off_inherits_bounded_traits_with_separate_accounts_and_conserved_ledger() {
    let mut world = enabled_world(733, |_| {});
    let parent = world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && bot.id.starts_with("firm_")
                && world.bot_balances_cents(&bot.actor_id).0 > 0
                && world.bot_balances_cents(&bot.actor_id).1 > 0
        })
        .cloned()
        .expect("funded generated parent");
    {
        let bot = world.bots.bots.get_mut(&parent.id).expect("parent");
        bot.strategy_traits = vec![
            "value_hunter".to_string(),
            "risk_averse".to_string(),
            "long_horizon".to_string(),
            "patient_entry".to_string(),
        ];
        bot.strategy_style = "value".to_string();
        bot.risk_tolerance_bps = 3_200;
        bot.horizon_ticks = 480;
        bot.career_tier = 3;
        bot.reputation = 250;
        bot.trust_bps = 7_500;
    }
    let before = money_supply(&world);
    let child_id = world
        .split_off_agent(&parent.id, T0 + 2_000)
        .expect("spin-off child");
    let child = world.bots.bots.get(&child_id).expect("child").clone();
    assert_eq!(child.parent_firm_id.as_deref(), Some(parent.id.as_str()));
    assert_eq!(child.lineage_root_id, parent.id);
    assert_eq!(child.spin_off_generation, 1);
    assert_ne!(child.actor_id, parent.actor_id);
    assert!(world.venue_accounts.accounts.contains_key(&child.actor_id));
    assert!(world.bots.bots.contains_key(&parent.id));
    assert!(
        child.strategy_traits.len() <= 4 && !child.strategy_traits.is_empty(),
        "bounded trait inheritance"
    );
    assert!(
        child
            .strategy_traits
            .iter()
            .any(|trait_id| parent.strategy_traits.iter().any(|p| p == trait_id)),
        "child inherits at least one parent trait"
    );
    assert!(child.risk_tolerance_bps >= 1_000 && child.risk_tolerance_bps <= 9_000);
    assert!(child.horizon_ticks >= 4 && child.horizon_ticks <= 2_880);
    let after = money_supply(&world);
    assert_eq!(after.total_cents, before.total_cents);
    assert_eq!(
        after.external_net_inflow_cents,
        before.external_net_inflow_cents
    );
    assert_conserved(&mut world, "spin-off");
    let view = world
        .agent_public_profile(&child_id, T0 + 2_500)
        .expect("child profile");
    assert_eq!(view.parent_firm_id.as_deref(), Some(parent.id.as_str()));
    assert_eq!(view.lineage_root_id, parent.id);
}

#[test]
fn reputation_updates_decay_and_affects_partner_credit_and_order_flow() {
    let mut world = enabled_world(734, |_| {});
    let ids: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
        .map(|bot| bot.id.clone())
        .collect();
    assert!(ids.len() >= 2);
    let high = ids[0].clone();
    let low = ids[1].clone();
    assert!(world.record_agent_behavior_outcome(&high, 450, 2_500, T0 + 1));
    assert!(world.record_agent_behavior_outcome(&low, -450, -2_500, T0 + 1));
    let high_bot = world.bots.bots.get(&high).expect("high").clone();
    let low_bot = world.bots.bots.get(&low).expect("low").clone();
    assert!(high_bot.reputation > 0 && high_bot.reputation <= 1_000);
    assert!(low_bot.reputation < 0 && low_bot.reputation >= -1_000);
    assert!(high_bot.trust_bps > 5_000 && high_bot.trust_bps <= 10_000);
    assert!(low_bot.trust_bps < 5_000 && low_bot.trust_bps >= 0);

    // Deterministic daily outcome-driven update + bounded decay.
    let before_rep = high_bot.reputation;
    {
        let bot = world.bots.bots.get_mut(&high).expect("high");
        bot.realized_pnl_cents = bot.initial_capital_cents.max(1) / 4;
    }
    let day1 = T0 + DAY_MS;
    let changed = world.refresh_agent_reputation(day1);
    assert!(changed >= 1);
    let after_day = world.bots.bots.get(&high).expect("high").clone();
    assert!(after_day.reputation >= before_rep || after_day.reputation > 0);
    assert!(after_day.reputation <= 1_000 && after_day.reputation >= -1_000);
    assert!((0..=10_000).contains(&after_day.trust_bps));
    // Idempotent per day.
    let snapshot = world.bots.bots.get(&high).expect("high").clone();
    let _ = world.refresh_agent_reputation(day1 + 10);
    assert_eq!(
        world.bots.bots.get(&high).expect("high").reputation,
        snapshot.reputation
    );
    // Partner preference: a neutral firm orders the trusted peer first.
    let peer_high_actor = high_bot.actor_id.clone();
    let peer_low_actor = low_bot.actor_id.clone();
    let neutral = world
        .bots
        .bots
        .values()
        .find(|bot| {
            bot.is_active()
                && bot.id != high
                && bot.id != low
                && bot.actor_id != peer_high_actor
                && bot.actor_id != peer_low_actor
        })
        .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
        .expect("neutral ordering firm");
    let peers = vec![peer_low_actor.clone(), peer_high_actor.clone()];
    let ordered = world.npc_partner_priority_order(&neutral.0, &neutral.1, &peers, 0, 6);
    assert_eq!(ordered.first(), Some(&peer_high_actor));
    assert!(ordered.contains(&peer_low_actor));
    let high_bonus = world.agent_partner_reliability_bonus_bps(&high);
    let low_bonus = world.agent_partner_reliability_bonus_bps(&low);
    assert!(high_bonus > low_bonus);

    // Credit pricing: better reputation/trust lowers deterministic risk premium.
    let principal = 100_000;
    let collateral = 100_000;
    let high_rate = world.interbank_quote_risk_rate(
        "house_treasury",
        &high_bot.actor_id,
        principal,
        collateral,
        100,
    );
    let low_rate = world.interbank_quote_risk_rate(
        "house_treasury",
        &low_bot.actor_id,
        principal,
        collateral,
        100,
    );
    assert!(
        high_rate <= low_rate,
        "reputation must not worsen credit rate"
    );
    assert!(
        world.agent_credit_reputation_adjustment_bps(&high)
            >= world.agent_credit_reputation_adjustment_bps(&low)
    );

    // Order-flow preference: reputation/trust changes deterministic flow bonus.
    assert!(world.agent_order_flow_bonus_bps(&high) >= world.agent_order_flow_bonus_bps(&low));
    assert!(world.agent_order_flow_bonus_bps(&high).abs() <= 40);

    // Decay toward neutral after many quiet days (no new realized edge).
    let mut late = day1;
    for _ in 0..200 {
        late += DAY_MS;
        let _ = world.refresh_agent_reputation(late);
    }
    let decayed = world.bots.bots.get(&high).expect("high").clone();
    assert!(decayed.reputation.abs() <= after_day.reputation.abs().max(0));
    assert_conserved(&mut world, "reputation");
}

#[test]
fn npc_rivalries_and_challenges_are_bounded_archived_and_profile_visible() {
    let mut world = enabled_world(735, |_| {});
    let firms: Vec<(String, String)> = world
        .bots
        .bots
        .values()
        .filter(|bot| {
            bot.is_active() && bot.id.starts_with("firm_") && bot.archetype == "market_maker"
        })
        .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
        .take(2)
        .collect();
    assert_eq!(firms.len(), 2);
    let (firm_a, actor_a) = firms[0].clone();
    let (firm_b, actor_b) = firms[1].clone();
    let now = T0 + 10 * TICK_MS;
    world.world_time_ms = now;
    let _ = world.record_tape_print(tape_print(&actor_a, &actor_b, 5_000));
    let _ = world.record_tape_print(tape_print(&actor_a, "external_sector", 5_500));
    let _ = world.record_tape_print(tape_print(&actor_b, "external_sector", 5_200));
    world.refresh_npc_rivalries(now);
    assert!(!world.leagues.npc_rivalries.is_empty());
    let view = world.rivals_view(None, now);
    assert!(!view.npc_rivalries.is_empty());
    assert!(view.npc_rivalries.iter().any(|row| row.history_points <= 8
        && row.a_liquidity_share_bps + row.b_liquidity_share_bps == 10_000));
    assert!(
        !view.npc_challenges.is_empty(),
        "NPC-vs-NPC challenges must be generated from active rivalries"
    );
    let max_challenges = engine::world_events::state::MAX_NPC_CHALLENGES;
    assert!(world.leagues.npc_challenges.len() <= max_challenges);
    let profile = world.rival_profile_view(&firm_a, now).expect("profile");
    assert!(!profile.npc_rivalries.is_empty());
    assert!(!profile.npc_challenges.is_empty());
    assert!(
        profile
            .npc_challenges
            .iter()
            .all(|challenge| challenge.challenger == firm_a
                || challenge.challenged == firm_a
                || challenge.firm_a == firm_a
                || challenge.firm_b == firm_a)
    );

    // Retiring a participant archives rivalry and challenges; old refs remain.
    assert!(world.retire_agent(&firm_b, now + TICK_MS));
    world.world_time_ms = now + 2 * TICK_MS;
    world.refresh_npc_rivalries(now + 2 * TICK_MS);
    let archived = world.rivals_view(None, now + 2 * TICK_MS);
    assert!(
        archived
            .npc_rivalries
            .iter()
            .any(|row| row.status == "archived" && (row.firm_a == firm_b || row.firm_b == firm_b))
    );
    assert!(
        world.leagues.npc_challenges.iter().any(|challenge| {
            challenge.status == "archived"
                && (challenge.firm_a == firm_b || challenge.firm_b == firm_b)
        }),
        "challenges involving archived firm must be archived"
    );
    let old_profile = world
        .rival_profile_view(&firm_b, now + 3 * TICK_MS)
        .expect("archived profile resolves");
    assert_eq!(old_profile.firm.status, "retired");
    assert_conserved(&mut world, "npc rivalry challenge archive");
}

#[test]
fn hostile_snapshot_hydration_clamps_t32_state_and_bounds_dtos() {
    let (catalog, content) = common::load_catalog_and_content(&common::curated_data_dir());
    let mut world = enabled_world(736, |_| {});
    let active_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .map(|bot| bot.id.clone())
        .expect("active firm");
    let retired_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.id.starts_with("firm_") && bot.id != active_id)
        .map(|bot| bot.id.clone())
        .expect("retire candidate");
    assert!(world.retire_agent(&retired_id, T0 + 100));
    let future_ms = T0 + 100 * DAY_MS;
    {
        let bot = world.bots.bots.get_mut(&active_id).expect("active bot");
        bot.reputation = 999_999;
        bot.trust_bps = -50_000;
        bot.career_tier = 250;
        bot.risk_tolerance_bps = 1_000_000;
        bot.horizon_ticks = u32::MAX;
        bot.spin_off_generation = 255;
        bot.strategy_style = "x".repeat(500);
        bot.last_reputation_day = Some(u64::MAX);
        bot.last_career_review_day = Some(u64::MAX);
        for index in 0..40 {
            bot.former_names.push(if index % 2 == 0 {
                "HOSTILE ALIAS".to_string()
            } else {
                format!("Alias {index}")
            });
            bot.former_slugs.push(if index % 3 == 0 {
                "same-slug".to_string()
            } else {
                format!("slug-{index}")
            });
            bot.rebrand_history.push(AgentRebrandRecord {
                at_ms: future_ms + i64::try_from(index).unwrap_or(0),
                old_name: format!("Old {index}"),
                old_slug: format!("old-{index}"),
                new_name: "New".to_string(),
                new_slug: "new".to_string(),
            });
            bot.career_history.push(AgentCareerEvent {
                at_ms: future_ms + i64::try_from(index).unwrap_or(0),
                kind: if index % 4 == 0 {
                    "bogus".to_string()
                } else if index % 2 == 0 {
                    "promotion".to_string()
                } else {
                    "demotion".to_string()
                },
                from_tier: 200,
                to_tier: 200,
                note: "n".repeat(300),
            });
        }
    }
    {
        let former = world
            .bots
            .former_agents
            .get_mut(&retired_id)
            .expect("archived former");
        former.reputation = -99_999;
        former.trust_bps = 99_999;
        former.career_tier = 200;
        former.risk_tolerance_bps = 99_999;
        former.horizon_ticks = 99_999;
        former.spin_off_generation = 200;
        former.former_names = (0..40).map(|i| format!("Former {i}")).collect();
        former.former_slugs = (0..40).map(|i| format!("former-{i}")).collect();
        former.rebrand_history = (0..30)
            .map(|i| AgentRebrandRecord {
                at_ms: future_ms,
                old_name: format!("Old {i}"),
                old_slug: format!("old-{i}"),
                new_name: "New".to_string(),
                new_slug: "new".to_string(),
            })
            .collect();
        former.career_history = (0..30)
            .map(|_| AgentCareerEvent {
                at_ms: future_ms,
                kind: "promotion".to_string(),
                from_tier: 99,
                to_tier: 99,
                note: "x".repeat(300),
            })
            .collect();
    }
    let mut hostile: Vec<NpcChallengeRecord> = Vec::new();
    for index in 0..(MAX_NPC_CHALLENGES + 80) {
        let id = if index % 5 == 0 {
            "npc_chal_1".to_string()
        } else {
            format!("npc_chal_{}", index + 10)
        };
        hostile.push(NpcChallengeRecord {
            id,
            key: format!("pair-{index}"),
            firm_a: "firm_a".to_string(),
            firm_b: "firm_b".to_string(),
            challenger: "firm_a".to_string(),
            challenged: "firm_b".to_string(),
            kind: "k".repeat(100),
            status: match index % 4 {
                0 => "active".to_string(),
                1 => "offered".to_string(),
                2 => "resolved".to_string(),
                _ => "bogus".to_string(),
            },
            target_bps: 99_999_999,
            challenger_value_bps: -5,
            challenged_value_bps: 99_999,
            created_at_ms: future_ms,
            resolved_at_ms: Some(future_ms),
            updated_at_ms: future_ms + i64::try_from(index).unwrap_or(0),
            resolution: "r".repeat(500),
        });
    }
    world.leagues.npc_challenges = hostile;
    world.leagues.next_npc_challenge_serial = u64::MAX;
    for index in 0..5_000 {
        world.leagues.npc_rivalry_daily_guards.insert(
            format!("guard-{index}"),
            engine::world_events::state::NpcRivalryDailyGuard {
                last_effect_day: Some(u64::MAX),
                last_story_day: Some(u64::MAX),
                last_challenge_day: Some(u64::MAX),
                last_seen_ms: future_ms,
            },
        );
    }

    let raw_snapshot = world.to_snapshot_value().expect("hostile snapshot");
    let mut decoded = World::from_snapshot_value(raw_snapshot).expect("hostile snapshot decodes");
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hostile snapshot hydrates");
    let bot = decoded.bots.bots.get(&active_id).expect("bot");
    assert_eq!(bot.reputation, 1_000);
    assert!((0..=10_000).contains(&bot.trust_bps));
    assert!((1..=5).contains(&bot.career_tier));
    assert!((1_000..=9_000).contains(&bot.risk_tolerance_bps));
    assert!((4..=2_880).contains(&bot.horizon_ticks));
    assert!(bot.spin_off_generation <= 8);
    assert!(bot.strategy_style.len() <= 32);
    assert!(bot.former_names.len() <= MAX_ALIAS_HISTORY);
    assert!(bot.former_slugs.len() <= MAX_ALIAS_HISTORY);
    assert!(bot.rebrand_history.len() <= MAX_REBRAND_HISTORY);
    assert!(bot.career_history.len() <= MAX_CAREER_EVENTS);
    assert!(
        bot.rebrand_history
            .iter()
            .all(|r| r.at_ms <= T0 && r.at_ms >= 0)
    );
    assert!(bot.career_history.iter().all(|e| {
        e.at_ms <= T0
            && (e.kind == "promotion" || e.kind == "demotion")
            && e.from_tier <= 5
            && e.to_tier <= 5
            && e.note.len() <= 160
    }));
    assert!(bot.last_reputation_day.is_none());
    assert!(bot.last_career_review_day.is_none());
    let former = decoded.bots.former_agents.get(&retired_id).expect("former");
    assert_eq!(former.reputation, -1_000);
    assert_eq!(former.trust_bps, 10_000);
    assert_eq!(former.career_tier, 5);
    assert!((1_000..=9_000).contains(&former.risk_tolerance_bps));
    assert!((4..=2_880).contains(&former.horizon_ticks));
    assert!(former.spin_off_generation <= 8);
    assert!(former.former_names.len() <= MAX_ALIAS_HISTORY);
    assert!(former.rebrand_history.len() <= MAX_REBRAND_HISTORY);
    assert!(former.career_history.len() <= MAX_CAREER_EVENTS);
    assert!(decoded.leagues.npc_challenges.len() <= MAX_NPC_CHALLENGES);
    assert!(
        decoded.leagues.next_npc_challenge_serial >= 1
            && decoded.leagues.next_npc_challenge_serial <= MAX_NPC_CHALLENGE_SERIAL
    );
    let ids: BTreeSet<_> = decoded
        .leagues
        .npc_challenges
        .iter()
        .map(|challenge| challenge.id.clone())
        .collect();
    assert_eq!(ids.len(), decoded.leagues.npc_challenges.len());
    for challenge in &decoded.leagues.npc_challenges {
        assert!(matches!(
            challenge.status.as_str(),
            "active" | "offered" | "resolved" | "archived" | "declined"
        ));
        assert!((1..=5_000).contains(&challenge.target_bps));
        assert!((0..=10_000).contains(&challenge.challenger_value_bps));
        assert!((0..=10_000).contains(&challenge.challenged_value_bps));
        assert!(challenge.created_at_ms <= T0);
        assert!(challenge.updated_at_ms <= T0);
        assert!(challenge.resolution.len() <= 64);
    }
    assert!(decoded.leagues.npc_rivalry_daily_guards.len() <= 4_096);
    assert!(
        decoded
            .leagues
            .npc_rivalry_daily_guards
            .values()
            .all(|guard| guard.last_effect_day.is_none()
                && guard.last_story_day.is_none()
                && guard.last_challenge_day.is_none()
                && guard.last_seen_ms <= T0)
    );
    let profile = decoded
        .agent_public_profile(&active_id, T0)
        .expect("profile DTO");
    assert!(profile.rebrand_history.len() <= MAX_REBRAND_HISTORY);
    assert!(profile.career_history.len() <= MAX_CAREER_EVENTS);
    assert!(profile.aliases.len() <= 16);
    assert!(profile.npc_challenges.len() <= 6);
    let rival_view = decoded
        .rival_profile_view(&active_id, T0)
        .expect("rival DTO");
    assert!(rival_view.firm.aliases.len() <= 16);
    let bounded_snapshot = decoded.to_snapshot_value().expect("bounded snapshot");
    let bot_json = &bounded_snapshot["bots"]["bots"][&active_id];
    assert!(
        bot_json["career_history"]
            .as_array()
            .is_some_and(|items| items.len() <= MAX_CAREER_EVENTS)
    );
    assert!(
        bot_json["rebrand_history"]
            .as_array()
            .is_some_and(|items| items.len() <= MAX_REBRAND_HISTORY)
    );
    assert!(
        bounded_snapshot["leagues"]["npc_challenges"]
            .as_array()
            .is_some_and(|items| items.len() <= MAX_NPC_CHALLENGES)
    );
    let mut decoded_twice =
        World::from_snapshot_value(bounded_snapshot).expect("bounded snapshot decodes");
    decoded_twice
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("bounded snapshot hydrates");
    assert_eq!(decoded.bots.bots, decoded_twice.bots.bots);
    assert_eq!(decoded.bots.former_agents, decoded_twice.bots.former_agents);
    assert_eq!(
        decoded.leagues.npc_challenges,
        decoded_twice.leagues.npc_challenges
    );
    assert_conserved(&mut decoded, "hostile hydration");
}

#[test]
fn default_legacy_population_disabled_agents_get_daily_reputation_and_career_updates() {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
    content.config.clock.tick_ms = u64::try_from(TICK_MS).unwrap_or(1_000);
    content.config.simulation.population.enabled = false;
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 737, T0).expect("world");
    world
        .create_profile("Legacy Ticker", Difficulty::Standard, None, T0)
        .expect("profile");
    let now = world.world_time_ms;
    world.ensure_bots_initialized(now);
    assert!(!world.rules.simulation.population.enabled);
    let firm_id = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype != "analyst")
        .map(|bot| bot.id.clone())
        .expect("legacy active firm");
    assert!(world.record_agent_behavior_outcome(&firm_id, 400, 3_000, T0 + 1));
    let before = world.bots.bots.get(&firm_id).expect("firm").clone();
    let day_ms = T0 + DAY_MS + 1;
    world.on_sim_bots_maintenance(day_ms);
    let after = world.bots.bots.get(&firm_id).expect("firm").clone();
    assert!(
        after.career_tier > before.career_tier && after.promotions > before.promotions,
        "legacy population-disabled firm must receive daily career updates"
    );
    assert!(after.last_reputation_day.is_some());
    assert!(after.last_career_review_day.is_some());
    // Same-day repeat must not double-promote or double-apply outcomes.
    let promotions = after.promotions;
    let reputation = after.reputation;
    world.on_sim_bots_maintenance(day_ms + TICK_MS);
    let repeat = world.bots.bots.get(&firm_id).expect("firm").clone();
    assert_eq!(repeat.promotions, promotions);
    assert_eq!(repeat.reputation, reputation);

    // Population-enabled worlds still get exactly one daily update per day.
    let mut enabled = enabled_world(738, |_| {});
    let enabled_id = enabled
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .map(|bot| bot.id.clone())
        .expect("generated firm");
    assert!(enabled.record_agent_behavior_outcome(&enabled_id, 400, 3_000, T0 + 1));
    let before_enabled = enabled.bots.bots.get(&enabled_id).expect("firm").clone();
    enabled.on_sim_bots_maintenance(T0 + DAY_MS + 1);
    let after_enabled = enabled.bots.bots.get(&enabled_id).expect("firm").clone();
    assert_eq!(
        after_enabled.promotions,
        before_enabled.promotions.saturating_add(1),
        "enabled population must not double-apply realism refresh"
    );
    let promotions_enabled = after_enabled.promotions;
    enabled.on_sim_bots_maintenance(T0 + DAY_MS + 1 + TICK_MS);
    assert_eq!(
        enabled.bots.bots.get(&enabled_id).expect("firm").promotions,
        promotions_enabled
    );
    assert_conserved(&mut world, "legacy realism updates");
    assert_conserved(&mut enabled, "enabled realism updates");
}

#[test]
fn npc_challenge_actions_resolve_decline_expire_and_preserve_accounts() {
    let mut world = enabled_world(739, |_| {});
    let firms: Vec<(String, String)> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
        .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
        .take(2)
        .collect();
    assert_eq!(firms.len(), 2);
    let (firm_a, actor_a) = firms[0].clone();
    let (firm_b, actor_b) = firms[1].clone();
    let firm_c = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.id != firm_a && bot.id != firm_b)
        .map(|bot| bot.id.clone())
        .expect("third firm");
    let now = T0 + 10 * TICK_MS;
    world.world_time_ms = now;
    let _ = world.record_tape_print(tape_print(&actor_a, &actor_b, 5_000));
    let _ = world.record_tape_print(tape_print(&actor_a, "external_sector", 5_500));
    let _ = world.record_tape_print(tape_print(&actor_b, "external_sector", 5_200));
    world.refresh_npc_rivalries(now);
    let initial = world
        .leagues
        .npc_challenges
        .iter()
        .find(|challenge| {
            (challenge.firm_a == firm_a && challenge.firm_b == firm_b)
                || (challenge.firm_a == firm_b && challenge.firm_b == firm_a)
        })
        .cloned()
        .expect("generated challenge for active pair");
    assert_eq!(initial.status, "active");
    let key = initial.key.clone();
    let challenge_id = initial.id.clone();
    let challenger = initial.challenger.clone();
    let challenged = initial.challenged.clone();
    let challenger_actor = world.firm_actor_id(&challenger).expect("challenger actor");
    let initial_accounts = world.venue_accounts.accounts.clone();
    let initial_ledger_len = world.ledger.len();
    let initial_supply = money_supply(&world);

    // Bias real public tape volume toward the challenger -> challenger_won.
    for _ in 0..8 {
        let _ = world.record_tape_print(tape_print(&challenger_actor, "external_sector", 60_000));
    }
    let resolve_at = now + TICK_MS;
    world.world_time_ms = resolve_at;
    world.refresh_npc_rivalries(resolve_at);
    world.refresh_npc_challenges(resolve_at);
    let resolved = world
        .leagues
        .npc_challenges
        .iter()
        .find(|challenge| challenge.id == challenge_id)
        .cloned()
        .expect("resolved challenge retained");
    assert_eq!(resolved.status, "resolved");
    assert_eq!(resolved.resolution, "challenger_won");
    assert!(resolved.resolved_at_ms.is_some());
    let resolved_snapshot = resolved.clone();
    world.refresh_npc_challenges(resolve_at + TICK_MS);
    let resolved_again = world
        .leagues
        .npc_challenges
        .iter()
        .find(|challenge| challenge.id == challenge_id)
        .cloned()
        .expect("resolved challenge retained");
    assert_eq!(
        (resolved_again.status, resolved_again.resolution),
        (resolved_snapshot.status, resolved_snapshot.resolution)
    );
    assert_eq!(
        world
            .npc_challenges_for_firm(&firm_a, 8)
            .iter()
            .filter(|challenge| challenge.id == challenge_id)
            .count(),
        1,
        "resolved challenge visible via profile/rival DTO"
    );
    assert_eq!(
        world
            .leagues
            .npc_challenges
            .iter()
            .filter(|challenge| challenge.key == key
                && (challenge.status == "active" || challenge.status == "offered"))
            .count(),
        0
    );

    // Propose + accept + deterministic challenged_won resolution from the
    // opposite side's real dominance (the original challenger now leads).
    let incoming = world
        .propose_npc_challenge(&challenged, &challenger, resolve_at + TICK_MS)
        .expect("proposed incoming challenge");
    assert_eq!(incoming.status, "offered");
    let accepted = world
        .accept_npc_challenge(&incoming.id, resolve_at + 2 * TICK_MS)
        .expect("accepted challenge");
    assert_eq!(accepted.status, "active");
    let revision_after_accept = world.revision;
    let accepted_again = world
        .accept_npc_challenge(&incoming.id, resolve_at + 2 * TICK_MS)
        .expect("idempotent accept");
    assert_eq!(accepted_again.status, "active");
    assert_eq!(world.revision, revision_after_accept);
    world.refresh_npc_challenges(resolve_at + 3 * TICK_MS);
    let challenged_won = world
        .leagues
        .npc_challenges
        .iter()
        .find(|challenge| challenge.id == incoming.id)
        .cloned()
        .expect("incoming challenge");
    assert_eq!(challenged_won.status, "resolved");
    assert_eq!(challenged_won.resolution, "challenged_won");

    // Accept/decline actions with idempotency (no ledger movement).
    let open = world
        .propose_npc_challenge(&firm_a, &firm_c, resolve_at + 4 * TICK_MS)
        .expect("open challenge");
    let active_open = world
        .accept_npc_challenge(&open.id, resolve_at + 4 * TICK_MS)
        .expect("accept open");
    assert_eq!(active_open.status, "active");
    let declined_offer = world
        .propose_npc_challenge(&firm_b, &firm_c, resolve_at + 5 * TICK_MS)
        .expect("declined offer");
    let declined = world
        .decline_npc_challenge(&declined_offer.id, resolve_at + 5 * TICK_MS)
        .expect("decline");
    assert_eq!(declined.status, "resolved");
    assert_eq!(declined.resolution, "declined");
    let revision_after_decline = world.revision;
    let declined_again = world
        .decline_npc_challenge(&declined_offer.id, resolve_at + 5 * TICK_MS)
        .expect("idempotent decline");
    assert_eq!(declined_again.resolution, "declined");
    assert_eq!(world.revision, revision_after_decline);
    assert!(
        world
            .accept_npc_challenge(&declined_offer.id, resolve_at + 5 * TICK_MS)
            .is_none()
    );
    assert!(
        world
            .propose_npc_challenge("missing_firm", &firm_a, resolve_at + 5 * TICK_MS)
            .is_none()
    );

    // Expire an active challenge past the 7-day TTL with no rivalry record.
    let active_expiring = active_open.clone();
    assert_eq!(active_expiring.status, "active");
    world.leagues.npc_rivalries.clear();
    let late = resolve_at + 8 * DAY_MS;
    world.world_time_ms = late;
    world.refresh_npc_challenges(late);
    let expired = world
        .leagues
        .npc_challenges
        .iter()
        .find(|challenge| challenge.id == active_expiring.id)
        .cloned()
        .expect("expired challenge retained");
    assert_eq!(expired.status, "resolved");
    assert!(
        expired.resolution == "expired" || expired.resolution == "expired_no_rivalry",
        "unexpected expiry resolution {}",
        expired.resolution
    );
    assert!(expired.resolved_at_ms.is_some());

    assert_eq!(world.venue_accounts.accounts, initial_accounts);
    assert_eq!(world.ledger.len(), initial_ledger_len);
    let supply_after = money_supply(&world);
    assert_eq!(supply_after.total_cents, initial_supply.total_cents);
    assert_eq!(
        supply_after.external_net_inflow_cents,
        initial_supply.external_net_inflow_cents
    );
    assert_eq!(supply_after.conservation_residual_cents, 0);
    assert!(world.leagues.npc_challenges.len() <= MAX_NPC_CHALLENGES);
    assert!(world.leagues.next_npc_challenge_serial <= MAX_NPC_CHALLENGE_SERIAL);
    assert!(
        world
            .venue_accounts
            .accounts
            .keys()
            .all(|actor| !actor.starts_with("npc_chal_"))
    );
    let reopened = world
        .rival_profile_view(&challenger, late)
        .expect("archived actor/ref still resolves");
    assert!(!reopened.npc_challenges.is_empty());
    assert_conserved(&mut world, "npc challenge actions");
}
