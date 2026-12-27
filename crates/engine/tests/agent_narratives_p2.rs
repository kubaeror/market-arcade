//! Task T33: config-gated syndicates/factions, legacy hall and narrative arcs.

#![allow(clippy::too_many_lines)]

mod common;

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::Venue;
use engine::economy::money_supply;
use engine::tape::TapePrintInput;
use engine::world::World;
use engine::world_events::state::{
    MAX_FACTION_MEMBERS, MAX_FACTIONS, MAX_INTER_FACTION_FLOWS, MAX_LEGACY_HALL_ENTRIES,
    MAX_NARRATIVE_ARCS,
};

const T0: i64 = 1_700_006_400_000;
const DAY_MS: i64 = 86_400_000;

fn enabled_world(seed: u64, narratives_enabled: bool) -> World {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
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
    content.config.simulation.narratives_enabled = narratives_enabled;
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
fn factions_form_deterministically_bounded_with_separate_accounts_and_real_stats() {
    let mut first = enabled_world(730, true);
    let mut twin = enabled_world(730, true);
    let now = T0 + DAY_MS;
    let actors: Vec<(String, String)> = first
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .map(|bot| (bot.id.clone(), bot.actor_id.clone()))
        .collect();
    assert!(actors.len() >= 4);
    // Real trades inside/outside the population.
    let _ = first.record_tape_print(tape_print(&actors[0].1, &actors[1].1, 7_000));
    let _ = first.record_tape_print(tape_print(&actors[1].1, "vault_retail", 3_000));
    let _ = first.record_tape_print(tape_print(&actors[2].1, &actors[3].1, 5_000));
    let _ = twin.record_tape_print(tape_print(&actors[0].1, &actors[1].1, 7_000));
    let _ = twin.record_tape_print(tape_print(&actors[1].1, "vault_retail", 3_000));
    let _ = twin.record_tape_print(tape_print(&actors[2].1, &actors[3].1, 5_000));
    first.refresh_narratives(now);
    twin.refresh_narratives(now);

    let view = first.narratives_view();
    assert!(view.enabled);
    assert!(!view.factions.is_empty());
    assert!(view.factions.len() <= MAX_FACTIONS);
    assert_eq!(view.factions, twin.narratives_view().factions);
    assert_eq!(
        view.inter_faction_flows,
        twin.narratives_view().inter_faction_flows
    );
    for faction in &view.factions {
        assert!(faction.member_count > 0);
        assert!(faction.member_ids.len() <= MAX_FACTION_MEMBERS);
        assert_eq!(
            faction.member_ids.len(),
            usize::try_from(faction.member_count).unwrap_or(usize::MAX)
        );
        assert!(
            faction.member_ids.iter().collect::<BTreeSet<_>>().len() == faction.member_ids.len(),
            "membership must be deduplicated"
        );
        // Metadata only: no pooled/shared faction account or balance exists.
        assert!(!first.venue_accounts.accounts.contains_key(&faction.id));
        assert!(!first.market.actor_cash.contains_key(&faction.id));
        let mut distinct_actors = BTreeSet::new();
        for member_id in &faction.member_ids {
            if let Some(bot) = first.bots.bots.get(member_id) {
                assert!(bot.is_active());
                assert!(distinct_actors.insert(bot.actor_id.clone()));
                assert!(first.venue_accounts.accounts.contains_key(&bot.actor_id));
            }
        }
    }
    // Faction public stats align with the real tape flows of member actors.
    let member_actors: BTreeMap<String, String> = view
        .factions
        .iter()
        .flat_map(|faction| {
            faction.member_ids.iter().filter_map(|member| {
                first
                    .bots
                    .bots
                    .get(member)
                    .map(|bot| (bot.actor_id.clone(), faction.id.clone()))
            })
        })
        .collect();
    for faction in &view.factions {
        let expected_volume: i64 = first
            .tape
            .entries
            .iter()
            .filter(|entry| {
                member_actors
                    .get(&entry.buyer_id)
                    .is_some_and(|faction_id| faction_id == &faction.id)
                    || member_actors
                        .get(&entry.seller_id)
                        .is_some_and(|faction_id| faction_id == &faction.id)
            })
            .map(|entry| entry.gross_cents)
            .sum();
        assert_eq!(
            faction.public_volume_cents, expected_volume,
            "faction stats must reflect real public trades, not synthetic values"
        );
    }
    // Inter-faction flows only contain real cross-faction tape flow.
    let expected_cross = first
        .tape
        .entries
        .iter()
        .filter_map(|entry| {
            let buyer = member_actors.get(&entry.buyer_id)?;
            let seller = member_actors.get(&entry.seller_id)?;
            (buyer != seller).then_some(entry.gross_cents)
        })
        .sum::<i64>();
    let flow_sum: i64 = view
        .inter_faction_flows
        .iter()
        .map(|flow| flow.volume_cents)
        .sum();
    assert_eq!(flow_sum, expected_cross);
    assert!(view.inter_faction_flows.len() <= MAX_INTER_FACTION_FLOWS);
    assert_conserved(&mut first, "narratives factions");
}

#[test]
fn legacy_hall_shows_archived_stats_obituaries_aliases_and_arcs() {
    let mut world = enabled_world(731, true);
    let bot = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .cloned()
        .expect("firm");
    let id = bot.id.clone();
    let actor = bot.actor_id.clone();
    let old_name = bot.name.clone();
    let old_slug = bot.slug.clone();
    let _ = world.record_tape_print(tape_print(&actor, "vault_retail", 9_500));
    let rebrand = world
        .rebrand_agent(&id, T0 + 1_000)
        .expect("rebrand before archive");
    assert!(world.retire_agent(&id, T0 + 2_000));
    let now = T0 + 3_000;
    world.refresh_narratives(now);
    let hall = world.legacy_hall_view(now);
    assert!(hall.enabled);
    assert!(!hall.entries.is_empty());
    assert!(hall.entries.len() <= MAX_LEGACY_HALL_ENTRIES);
    let entry = hall
        .entries
        .iter()
        .find(|entry| entry.firm_id == id)
        .expect("archived firm entry");
    assert_eq!(entry.name, rebrand.new_name);
    assert_eq!(entry.status, "retired");
    assert_eq!(entry.public_volume_cents, 9_500);
    assert_eq!(entry.public_prints, 1);
    assert!(
        entry
            .aliases
            .iter()
            .any(|alias| alias == &old_name || alias == &old_slug)
    );
    // Old refs still resolve after archive + legacy hall read.
    let old_profile = world
        .agent_public_profile(&old_slug, now)
        .expect("old slug resolves to archived firm");
    assert_eq!(old_profile.id, id);
    assert_eq!(old_profile.public_stats.volume_cents, 9_500);
    // Seasonal arcs derived from real season metadata and bounded.
    assert!(!hall.seasonal_arcs.is_empty());
    assert!(hall.seasonal_arcs.len() <= MAX_NARRATIVE_ARCS);
    let arc = &hall.seasonal_arcs[0];
    assert!(!arc.title.is_empty());
    assert!(!arc.theme.is_empty());
    assert!(!arc.summary.is_empty());
    // An archived firm also appears as an archived faction member when assigned.
    if let Some(faction) = world.narratives_view().factions.iter().find(|faction| {
        faction.member_ids.contains(&id) || faction.archived_member_ids.contains(&id)
    }) {
        assert!(faction.archived_member_ids.contains(&id));
        assert!(!faction.member_ids.contains(&id));
    }
    assert_conserved(&mut world, "legacy hall");
}

#[test]
fn narratives_disabled_leaves_state_snapshot_api_and_revision_clean() {
    let mut world = enabled_world(732, false);
    world.world_time_ms = T0 + 2 * DAY_MS;
    let before_snapshot = world.to_snapshot_value().expect("snapshot before");
    let before_revision = world.revision;
    let before_ledger = world.ledger.len();
    let before_accounts = world.venue_accounts.accounts.clone();
    world.refresh_narratives(T0 + DAY_MS);
    world.refresh_narratives(T0 + 2 * DAY_MS);
    let view = world.narratives_view();
    assert!(!view.enabled);
    assert!(view.factions.is_empty());
    assert!(view.inter_faction_flows.is_empty());
    assert!(view.arcs.is_empty());
    let hall = world.legacy_hall_view(T0 + 2 * DAY_MS);
    assert!(!hall.enabled);
    assert!(hall.entries.is_empty());
    assert!(hall.obituaries.is_empty());
    assert!(hall.seasonal_arcs.is_empty());
    assert_eq!(
        world.revision, before_revision,
        "disabled narratives do not mutate"
    );
    assert_eq!(world.ledger.len(), before_ledger);
    assert_eq!(world.venue_accounts.accounts, before_accounts);
    let after_snapshot = world.to_snapshot_value().expect("snapshot after");
    assert_eq!(
        before_snapshot, after_snapshot,
        "disabled narratives leave snapshot clean"
    );
    let text = serde_json::to_string(&after_snapshot).expect("json");
    assert!(!text.contains("\"narratives\""));
    assert_conserved(&mut world, "disabled narratives");
}

#[test]
fn narratives_disable_clears_populated_state_and_re_enable_rebuilds_deterministically() {
    let mut world = enabled_world(734, true);
    let now = T0 + DAY_MS;
    world.world_time_ms = now;
    let actors: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .take(2)
        .map(|bot| bot.actor_id.clone())
        .collect();
    assert_eq!(actors.len(), 2);
    let _ = world.record_tape_print(tape_print(&actors[0], &actors[1], 8_000));
    world.refresh_narratives(now);
    assert!(!world.narratives_view().factions.is_empty());
    let populated_snapshot = world.to_snapshot_value().expect("snapshot");
    let populated_text = serde_json::to_string(&populated_snapshot).expect("json");
    assert!(populated_text.contains("\"narratives\""));

    let ledger_before = world.ledger.len();
    let accounts_before = world.venue_accounts.accounts.clone();
    let revision_before_disable = world.revision;
    world.rules.simulation.narratives_enabled = false;
    // Even before refresh/tick, snapshots omit narrative state while disabled.
    let early_clean = world.to_snapshot_value().expect("snapshot");
    assert!(
        !serde_json::to_string(&early_clean)
            .expect("json")
            .contains("\"narratives\"")
    );
    world.refresh_narratives(now + 1_000);
    assert!(world.leagues.narratives.is_empty());
    assert_eq!(world.revision, revision_before_disable.saturating_add(1));
    let view = world.narratives_view();
    assert!(!view.enabled);
    assert!(view.factions.is_empty());
    assert!(view.inter_faction_flows.is_empty());
    assert!(view.arcs.is_empty());
    let hall = world.legacy_hall_view(now);
    assert!(!hall.enabled);
    assert!(hall.entries.is_empty());
    assert!(hall.obituaries.is_empty());
    assert!(hall.seasonal_arcs.is_empty());
    let clean_snapshot = world.to_snapshot_value().expect("clean snapshot");
    assert!(
        !serde_json::to_string(&clean_snapshot)
            .expect("json")
            .contains("\"narratives\"")
    );
    assert_eq!(world.ledger.len(), ledger_before);
    assert_eq!(world.venue_accounts.accounts, accounts_before);
    // Disabled refresh on already-empty state does not mutate revision.
    let revision_clean = world.revision;
    world.refresh_narratives(now + 2_000);
    assert_eq!(world.revision, revision_clean);

    // Re-enabling rebuilds the metadata deterministically from current state.
    world.rules.simulation.narratives_enabled = true;
    world.refresh_narratives(now + 3_000);
    assert!(world.narratives_view().enabled);
    assert!(!world.narratives_view().factions.is_empty());
    assert!(
        world
            .to_snapshot_value()
            .expect("reenabled snapshot")
            .to_string()
            .contains("\"narratives\"")
    );

    // Populated state reloaded under a disabled config is cleared by hydration
    // (including the raw serde snapshot that still contains the state).
    world.rules.simulation.narratives_enabled = false;
    let raw_populated = serde_json::to_value(&world).expect("raw snapshot");
    assert!(raw_populated.to_string().contains("\"narratives\""));
    let mut decoded = World::from_snapshot_value(raw_populated).expect("decode disabled");
    assert!(decoded.leagues.narratives.is_empty());
    assert!(decoded.narratives_view().factions.is_empty());
    assert!(
        !decoded
            .to_snapshot_value()
            .expect("disabled snapshot")
            .to_string()
            .contains("\"narratives\"")
    );
    decoded.refresh_narratives(now + 4_000);
    assert!(decoded.leagues.narratives.is_empty());
    assert_conserved(&mut decoded, "disabled populated narrative reload");
    assert_conserved(&mut world, "disabled populated narrative state");
}

#[test]
fn narratives_storage_is_bounded_and_conserves_with_snapshot_roundtrip() {
    let (catalog, mut content) = common::load_catalog_and_content(&common::curated_data_dir());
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
    content.config.simulation.narratives_enabled = true;
    let config = content.config.clone();
    let mut world =
        engine::world::initialize_new_world(&catalog, &content, &config, 733, T0).expect("world");
    // Generate repeated tape flow and retirements across several days.
    let actors: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .map(|bot| bot.actor_id.clone())
        .collect();
    for day in 1..=6_i64 {
        for index in 0..actors.len() {
            let buyer = &actors[index];
            let seller = &actors[(index + 1) % actors.len()];
            let _ = world.record_tape_print(tape_print(buyer, seller, 1_000 + day * 10));
        }
        world.on_tick(T0 + day * DAY_MS);
        world.world_time_ms = T0 + day * DAY_MS;
        world.refresh_narratives(T0 + day * DAY_MS);
    }
    let retired_targets: Vec<String> = world
        .bots
        .bots
        .values()
        .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
        .map(|bot| bot.id.clone())
        .take(10)
        .collect();
    for (index, firm_id) in retired_targets.iter().enumerate() {
        let _ = world.retire_agent(firm_id, T0 + 7 * DAY_MS + i64::try_from(index).unwrap_or(0));
    }
    world.refresh_narratives(T0 + 8 * DAY_MS);
    let view = world.narratives_view();
    assert!(view.factions.len() <= MAX_FACTIONS);
    assert!(view.inter_faction_flows.len() <= MAX_INTER_FACTION_FLOWS);
    assert!(view.arcs.len() <= MAX_NARRATIVE_ARCS);
    let hall = world.legacy_hall_view(T0 + 8 * DAY_MS);
    assert!(hall.entries.len() <= MAX_LEGACY_HALL_ENTRIES);
    assert!(hall.seasonal_arcs.len() <= MAX_NARRATIVE_ARCS);
    assert_conserved(&mut world, "narratives bounded");

    let value = world.to_snapshot_value().expect("snapshot");
    let mut decoded = World::from_snapshot_value(value).expect("decode");
    decoded
        .hydrate_loaded_snapshot(&catalog, &content)
        .expect("hydrate");
    assert_eq!(
        decoded.narratives_view().factions,
        world.narratives_view().factions
    );
    assert_eq!(
        decoded.legacy_hall_view(T0 + 8 * DAY_MS).entries,
        world.legacy_hall_view(T0 + 8 * DAY_MS).entries
    );
    assert!(
        decoded.leagues.npc_challenges.len() <= engine::world_events::state::MAX_NPC_CHALLENGES
    );
    assert_conserved(&mut decoded, "narratives snapshot");
}
