//! Task T32: firm personalities/careers/ownership/reputation and NPC rivalries.

#![allow(clippy::too_many_lines, clippy::assert_is_empty)]

mod common;

use std::collections::BTreeSet;

use domain::enums::Venue;
use engine::economy::money_supply;
use engine::sim::bots::{
    AgentCareerEvent, AgentRebrandRecord, MAX_CAREER_EVENTS, MAX_REBRAND_HISTORY,
};
use engine::tape::TapePrintInput;
use engine::world::World;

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
fn generated_same_archetype_firms_have_distinct_metadata_and_behavior() {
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
