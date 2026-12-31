use std::collections::BTreeMap;

use super::stats::{assign_ranked_skus, trim_npc_rivalry_daily_guards};
use crate::sim::bots::{AgentStatus, BotFirm, FormerAgent, FrozenAgentMarker};
use crate::world::{World, initialize_new_world};
use crate::world_events::content::FirmProfile;
use crate::world_events::state::{MAX_NPC_RIVALRY_DAILY_GUARDS, NpcRivalryDailyGuard};

const T0: i64 = 1_700_006_400_000;

fn curated_world() -> World {
    let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
    let config = content.config.clone();
    initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
}

#[test]
fn daily_guard_cap_trim_matches_legacy_sort_and_remove() {
    for extra in [1usize, 17, 113] {
        let mut guards: BTreeMap<String, NpcRivalryDailyGuard> = BTreeMap::new();
        let total = MAX_NPC_RIVALRY_DAILY_GUARDS + extra;
        for index in 0..total {
            let key = format!("firm_{:04}|firm_{:04}", index % 257, index / 257);
            guards.insert(
                key,
                NpcRivalryDailyGuard {
                    last_seen_ms: i64::try_from(index % 29).unwrap_or(0),
                    last_effect_day: (index % 3 == 0).then_some(index as u64),
                    last_story_day: (index % 5 == 0).then_some(index as u64),
                    last_challenge_day: None,
                },
            );
        }
        let mut legacy = guards.clone();
        let mut legacy_keys: Vec<(i64, String)> = legacy
            .iter()
            .map(|(key, guard)| (guard.last_seen_ms, key.clone()))
            .collect();
        legacy_keys.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, key) in legacy_keys.into_iter().take(extra) {
            legacy.remove(&key);
        }
        trim_npc_rivalry_daily_guards(&mut guards);
        assert_eq!(guards.len(), MAX_NPC_RIVALRY_DAILY_GUARDS);
        assert_eq!(guards, legacy, "cap trim differs for extra={extra}");
    }
}

#[test]
fn borrowing_firm_display_name_matches_legacy_display_name() {
    let mut world = curated_world();
    world.bots.bots.insert(
        "firm_named".to_string(),
        BotFirm {
            id: "firm_named".to_string(),
            name: "  Named Firm  ".to_string(),
            status: "active".to_string(),
            ..BotFirm::default()
        },
    );
    world.bots.bots.insert(
        "firm_blank".to_string(),
        BotFirm {
            id: "firm_blank".to_string(),
            name: "   ".to_string(),
            status: "active".to_string(),
            ..BotFirm::default()
        },
    );
    world.leagues.content.firms.push(FirmProfile {
        id: "content_firm".to_string(),
        name: "Content Firm".to_string(),
        ..FirmProfile::default()
    });
    for (former_id, name) in [("former_named", " Former Firm "), ("former_blank", "   ")] {
        let former = FormerAgent::from_bot(
            &BotFirm {
                id: former_id.to_string(),
                actor_id: format!("actor_{former_id}"),
                name: name.to_string(),
                status: "former".to_string(),
                ..BotFirm::default()
            },
            AgentStatus::Former,
            T0,
        );
        world.bots.former_agents.insert(former.id.clone(), former);
    }
    for (frozen_id, name) in [("frozen_named", " Frozen Firm "), ("frozen_blank", "   ")] {
        world.bots.frozen_agents.insert(
            frozen_id.to_string(),
            FrozenAgentMarker {
                id: frozen_id.to_string(),
                actor_id: format!("actor_{frozen_id}"),
                name: name.to_string(),
                status: AgentStatus::Retired,
                is_analyst: false,
                archived_at_ms: T0,
            },
        );
    }
    for firm_id in [
        "firm_named",
        "firm_blank",
        "content_firm",
        "former_named",
        "former_blank",
        " frozen_named ",
        "frozen_named",
        "frozen_blank",
        "missing_firm",
        " missing_firm ",
        "",
    ] {
        assert_eq!(
            world.rivalry_firm_display_name(firm_id).as_ref(),
            world.firm_display_name(firm_id),
            "display name parity failed for {firm_id:?}"
        );
    }
}

#[test]
fn assign_ranked_skus_matches_collect_reference_and_reuses_slots() {
    let pair_skus: Vec<String> = (0..12).map(|index| format!("sku_{index:02}")).collect();
    let mut target = vec!["old_a".to_string(), "old_b".to_string()];
    target.reserve(16);
    for indices in [vec![0u8, 2, 4], vec![], vec![11u8, 3, 7, 1], vec![5u8]] {
        assign_ranked_skus(&mut target, &indices, &pair_skus);
        let expected: Vec<String> = indices
            .iter()
            .map(|&index| pair_skus[usize::from(index)].clone())
            .collect();
        assert_eq!(target, expected);
    }
}
