use std::collections::{BTreeMap, BTreeSet};

use super::state::bounded_push;
use crate::sim::bots::BotFirm;
use crate::world::World;
use crate::world_events::state::{
    FactionRecord, InterFactionFlowRecord, MAX_FACTION_ARCHIVED_MEMBERS, MAX_FACTION_MEMBERS,
    MAX_FACTIONS, MAX_INTER_FACTION_FLOWS,
};

const T0: i64 = 1_700_006_400_000;

fn test_world() -> World {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let config = content.config.clone();
    crate::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
}

fn tape_entry(
    id: u64,
    world_time_ms: i64,
    sku: &str,
    gross_cents: i64,
    buyer: &str,
    seller: &str,
) -> crate::tape::TapeEntry {
    crate::tape::TapeEntry {
        id,
        world_time_ms,
        revision: 0,
        sku: sku.to_string(),
        qty: 1,
        unit_price_cents: gross_cents,
        gross_cents,
        venue: domain::enums::Venue::Market,
        buyer_id: buyer.to_string(),
        buyer_label: None,
        seller_id: seller.to_string(),
        seller_label: None,
        side: None,
        trade_id: None,
        order_id: None,
        maker_order_id: None,
        related_ids: Vec::new(),
        big_print: false,
        fee_cents: 0,
    }
}

fn faction(id: &str, members: &[&str], archived: &[&str]) -> FactionRecord {
    FactionRecord {
        id: id.to_string(),
        name: id.to_string(),
        member_ids: members.iter().map(|member| (*member).to_string()).collect(),
        archived_member_ids: archived
            .iter()
            .map(|member| (*member).to_string())
            .collect(),
        ..FactionRecord::default()
    }
}

#[allow(clippy::too_many_lines)]
fn legacy_form_factions_reference(world: &World, now_ms: i64) -> (Vec<FactionRecord>, bool, bool) {
    let defs = World::faction_defs();
    let old: BTreeMap<String, FactionRecord> = world
        .leagues
        .narratives
        .factions
        .iter()
        .map(|faction| (faction.id.clone(), faction.clone()))
        .collect();
    let mut factions: Vec<FactionRecord> = defs
        .into_iter()
        .take(MAX_FACTIONS)
        .map(|(id, name, kind, motto, alignment)| {
            let created_at_ms = old
                .get(id)
                .map_or(now_ms, |existing| existing.created_at_ms);
            FactionRecord {
                id: id.to_string(),
                name: name.to_string(),
                kind: kind.to_string(),
                motto: motto.to_string(),
                alignment_traits: alignment.iter().map(|value| (*value).to_string()).collect(),
                member_ids: Vec::new(),
                archived_member_ids: Vec::new(),
                leader_id: None,
                created_at_ms,
                updated_at_ms: now_ms,
            }
        })
        .collect();
    let faction_index: BTreeMap<String, usize> = factions
        .iter()
        .enumerate()
        .map(|(index, faction)| (faction.id.clone(), index))
        .collect();
    let mut assigned: BTreeMap<String, String> = old
        .iter()
        .flat_map(|(faction_id, record)| {
            record
                .member_ids
                .iter()
                .chain(record.archived_member_ids.iter())
                .map(move |member| (member.clone(), faction_id.clone()))
        })
        .collect();
    let active: Vec<_> = {
        let mut values: Vec<_> = world
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active())
            .collect();
        values.sort_by(|a, b| a.id.cmp(&b.id));
        values
    };
    let mut saw_tie = false;
    let mut saw_capacity_skip = false;
    for bot in active {
        if let Some(parent) = bot.parent_firm_id.as_deref()
            && let Some(parent_faction) = assigned.get(parent)
            && bot
                .id
                .bytes()
                .fold(0_u64, |acc, byte| acc.wrapping_add(u64::from(byte)))
                % 4
                != 0
            && let Some(index) = faction_index.get(parent_faction).copied()
            && factions[index].member_ids.len() < MAX_FACTION_MEMBERS
        {
            factions[index].member_ids.push(bot.id.clone());
            assigned.insert(bot.id.clone(), parent_faction.clone());
            continue;
        }
        let mut scored: Vec<(i64, String)> = factions
            .iter()
            .map(|faction| {
                let score = world.score_faction_for_bot(
                    &bot.id,
                    &bot.strategy_style,
                    &bot.strategy_traits,
                    &bot.archetype,
                    &faction.alignment_traits,
                );
                let ownership_bonus = if assigned
                    .get(bot.parent_firm_id.as_deref().unwrap_or(""))
                    .is_some_and(|parent_faction| parent_faction == &faction.id)
                {
                    25
                } else {
                    0
                };
                (score.saturating_add(ownership_bonus), faction.id.clone())
            })
            .collect();
        scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        if scored.windows(2).any(|pair| pair[0].0 == pair[1].0) {
            saw_tie = true;
        }
        for (_, faction_id) in scored {
            if let Some(index) = faction_index.get(&faction_id).copied() {
                if factions[index].member_ids.len() >= MAX_FACTION_MEMBERS {
                    saw_capacity_skip = true;
                    continue;
                }
                factions[index].member_ids.push(bot.id.clone());
                assigned.insert(bot.id.clone(), faction_id);
                break;
            }
        }
    }
    let former_ids: BTreeSet<String> = world.bots.former_agents.keys().cloned().collect();
    for faction in &mut factions {
        let previous: Vec<String> = old.get(&faction.id).map_or_default(|record| {
            record
                .member_ids
                .iter()
                .chain(record.archived_member_ids.iter())
                .cloned()
                .collect()
        });
        for member in previous {
            if former_ids.contains(&member) && !faction.archived_member_ids.contains(&member) {
                bounded_push(
                    &mut faction.archived_member_ids,
                    member,
                    MAX_FACTION_ARCHIVED_MEMBERS,
                );
            }
        }
        if faction
            .leader_id
            .as_ref()
            .is_none_or(|leader| !faction.member_ids.contains(leader))
        {
            faction.leader_id = faction.member_ids.first().cloned();
        }
    }
    factions.retain(|faction| {
        !faction.member_ids.is_empty() || !faction.archived_member_ids.is_empty()
    });
    for faction in &mut factions {
        faction.member_ids.sort();
        faction.member_ids.dedup();
        faction.archived_member_ids.sort();
        faction.archived_member_ids.dedup();
    }
    factions.sort_by(|a, b| a.id.cmp(&b.id));
    (factions, saw_tie, saw_capacity_skip)
}

#[test]
fn form_factions_matches_legacy_sorted_selection_with_capacity_and_ties() {
    let mut world = test_world();
    let now_ms = T0 + 86_400_000;
    world.bots.bots.clear();
    world.bots.former_agents.clear();
    world.leagues.narratives.factions = vec![FactionRecord {
        id: "faction_foundry".to_string(),
        member_ids: vec!["parent_owner".to_string()],
        ..FactionRecord::default()
    }];
    let owner_id = (0..10_000)
        .map(|index| format!("firm_owner_{index:04}"))
        .find(|id| {
            id.bytes()
                .fold(0_u64, |acc, byte| acc.wrapping_add(u64::from(byte)))
                % 4
                == 0
        })
        .expect("ownership test firm id");
    world.bots.bots.insert(
        owner_id.clone(),
        BotFirm {
            id: owner_id,
            status: "active".to_string(),
            parent_firm_id: Some("parent_owner".to_string()),
            strategy_style: "value".to_string(),
            archetype: "collector_fund".to_string(),
            ..BotFirm::default()
        },
    );
    for index in 0..70 {
        let id = format!("firm_cap_{index:03}");
        world.bots.bots.insert(
            id.clone(),
            BotFirm {
                id,
                status: "active".to_string(),
                strategy_style: "liquidity".to_string(),
                strategy_traits: vec!["liquidity".to_string()],
                archetype: "market_maker".to_string(),
                ..BotFirm::default()
            },
        );
    }
    let defs = World::faction_defs();
    let tie_id = (0..10_000)
        .map(|index| format!("firm_tie_{index:04}"))
        .find(|id| {
            let mut scores: Vec<i64> = defs
                .iter()
                .map(|(_, _, _, _, alignment)| {
                    let alignment: Vec<String> =
                        alignment.iter().map(|value| (*value).to_string()).collect();
                    world.score_faction_for_bot(id, "", &[], "", &alignment)
                })
                .collect();
            scores.sort_unstable_by(|a, b| b.cmp(a));
            scores[0] == scores[1]
        })
        .expect("tie test firm id");
    world.bots.bots.insert(
        tie_id.clone(),
        BotFirm {
            id: tie_id,
            status: "active".to_string(),
            ..BotFirm::default()
        },
    );

    let actual = world.form_factions(now_ms);
    let (expected, saw_tie, saw_capacity_skip) = legacy_form_factions_reference(&world, now_ms);
    assert!(saw_tie, "test must exercise a faction score tie");
    assert!(
        saw_capacity_skip,
        "test must exercise a full-capacity faction skip"
    );
    assert_eq!(
        actual
            .iter()
            .find(|faction| faction.id == "faction_obsidian")
            .map(|faction| faction.member_ids.len()),
        Some(MAX_FACTION_MEMBERS)
    );
    assert_eq!(actual, expected);
}

#[test]
fn legacy_former_tape_stats_match_rival_public_tape_stats() {
    let mut world = test_world();
    let firm_ids = ["legacy_firm_a", "legacy_firm_b"];
    let aliases: Vec<Vec<String>> = firm_ids
        .iter()
        .map(|firm_id| world.firm_actor_aliases(firm_id))
        .collect();
    assert!(aliases.iter().all(|aliases| aliases.len() >= 3));
    let a0 = aliases[0][0].as_str();
    let a1 = aliases[0][1].as_str();
    let b0 = aliases[1][0].as_str();
    let b1 = aliases[1][1].as_str();
    world.tape.entries = vec![
        tape_entry(1, T0, "sku-1", 100, a0, b0),
        tape_entry(2, T0 + 1, "sku-2", 250, b0, a0),
        tape_entry(3, T0 + 2, "sku-3", 40, a0, a0),
        tape_entry(4, T0 + 3, "sku-1", 70, a1, "unrelated"),
        tape_entry(5, T0 + 4, "sku-2", 90, b1, b1),
        tape_entry(6, T0 + 5, "sku-2", 30, "unrelated", b0),
    ]
    .into();
    let expected: Vec<(i64, u64)> = firm_ids
        .iter()
        .map(|firm_id| {
            let stats = world.rival_public_tape_stats(firm_id);
            (stats.volume_cents, stats.prints)
        })
        .collect();
    assert_eq!(world.legacy_former_tape_stats(&aliases), expected);
}

#[test]
#[allow(clippy::too_many_lines)]
fn compute_faction_flows_matches_reference_including_fallback_actor_resolution() {
    let mut world = test_world();
    world.agent_alias_index = std::collections::HashMap::from([
        ("actor_a".to_string(), "firm_a".to_string()),
        ("actor_b".to_string(), "firm_b".to_string()),
    ])
    .into();
    let fallback_bot = BotFirm {
        id: "firm_c".to_string(),
        actor_id: "actor_c".to_string(),
        status: "active".to_string(),
        ..BotFirm::default()
    };
    world.bots.bots.insert("firm_c".to_string(), fallback_bot);
    let factions = vec![
        faction("faction_a", &["firm_a"], &[]),
        faction("faction_b", &["firm_b"], &["firm_c"]),
    ];
    world.tape.entries = vec![
        tape_entry(1, T0, "sku-1", 100, "actor_a", "actor_b"),
        tape_entry(2, T0 + 5, "sku-2", 250, "actor_b", "actor_c"),
        tape_entry(3, T0 + 7, "sku-3", 40, "actor_a", "actor_a"),
        tape_entry(4, T0 + 11, "sku-1", 70, "actor_c", "unknown"),
        tape_entry(5, T0 + 20, "sku-2", 90, "actor_b", "actor_a"),
    ]
    .into();
    let (totals, flows) = world.compute_faction_flows(&factions);

    let mut firm_to_faction: BTreeMap<String, String> = BTreeMap::new();
    for faction in &factions {
        for member_id in faction
            .member_ids
            .iter()
            .chain(faction.archived_member_ids.iter())
        {
            firm_to_faction.insert(member_id.clone(), faction.id.clone());
        }
    }
    let active_actor_to_firm: BTreeMap<String, String> = world
        .agent_alias_index
        .iter()
        .map(|(alias, firm)| (alias.clone(), firm.clone()))
        .collect();
    let resolve = |actor_id: &str| -> Option<String> {
        if let Some(firm) = active_actor_to_firm.get(actor_id) {
            return Some(firm.clone());
        }
        world
            .bots
            .bots
            .values()
            .find(|bot| bot.actor_id == actor_id)
            .map(|bot| bot.id.clone())
            .or_else(|| {
                world
                    .bots
                    .former_agents
                    .values()
                    .find(|former| former.actor_id == actor_id)
                    .map(|former| former.id.clone())
            })
    };
    let mut expected_totals: BTreeMap<String, (i64, u64)> = BTreeMap::new();
    let mut expected_flows: BTreeMap<String, InterFactionFlowRecord> = BTreeMap::new();
    for entry in &world.tape.entries {
        let buyer_firm = resolve(&entry.buyer_id);
        let seller_firm = resolve(&entry.seller_id);
        let buyer_faction = buyer_firm
            .as_deref()
            .and_then(|firm| firm_to_faction.get(firm))
            .cloned();
        let seller_faction = seller_firm
            .as_deref()
            .and_then(|firm| firm_to_faction.get(firm))
            .cloned();
        let mut involved: BTreeSet<String> = BTreeSet::new();
        if let Some(faction) = &buyer_faction {
            involved.insert(faction.clone());
        }
        if let Some(faction) = &seller_faction {
            involved.insert(faction.clone());
        }
        for faction_id in involved {
            let stats = expected_totals.entry(faction_id).or_insert((0, 0));
            stats.0 = stats.0.saturating_add(entry.gross_cents);
            stats.1 = stats.1.saturating_add(1);
        }
        if let (Some(a), Some(b)) = (buyer_faction, seller_faction)
            && a != b
        {
            let (key, first, second) = if a <= b {
                (format!("{a}|{b}"), a, b)
            } else {
                (format!("{b}|{a}"), b, a)
            };
            let flow =
                expected_flows
                    .entry(key.clone())
                    .or_insert_with(|| InterFactionFlowRecord {
                        key,
                        faction_a: first,
                        faction_b: second,
                        volume_cents: 0,
                        trade_count: 0,
                        last_trade_ms: 0,
                    });
            flow.volume_cents = flow.volume_cents.saturating_add(entry.gross_cents);
            flow.trade_count = flow.trade_count.saturating_add(1);
            flow.last_trade_ms = flow.last_trade_ms.max(entry.world_time_ms);
        }
    }
    let mut expected_flows: Vec<InterFactionFlowRecord> = expected_flows.into_values().collect();
    expected_flows.sort_by(|a, b| {
        b.volume_cents
            .cmp(&a.volume_cents)
            .then_with(|| b.trade_count.cmp(&a.trade_count))
            .then_with(|| a.key.cmp(&b.key))
    });
    expected_flows.truncate(MAX_INTER_FACTION_FLOWS);
    assert_eq!(totals, expected_totals);
    assert_eq!(flows, expected_flows);
    let flow = flows
        .iter()
        .find(|flow| flow.key == "faction_a|faction_b")
        .expect("cross faction flow");
    assert_eq!(flow.volume_cents, 100 + 90);
    assert_eq!(flow.trade_count, 2);
    assert_eq!(flow.last_trade_ms, T0 + 20);
}
