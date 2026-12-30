use std::collections::BTreeMap;

use domain::catalog::parse_catalog;
use domain::content::{CONTENT_FILES, parse_content};
use domain::enums::Difficulty;

use super::*;
use crate::sim::bots::BotFirm;
use crate::world::initialize_new_world;

const T0: i64 = 1_700_006_400_000;

fn test_world() -> World {
    let data_dir =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
    let catalog_text =
        std::fs::read_to_string(data_dir.join("catalog.json")).expect("read curated catalog");
    let catalog = parse_catalog(&catalog_text).expect("catalog parses");
    let documents = CONTENT_FILES
        .into_iter()
        .map(|stem| {
            let path = data_dir.join("content").join(format!("{stem}.json"));
            let text = std::fs::read_to_string(&path)
                .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
            (stem.to_string(), text)
        })
        .collect::<BTreeMap<_, _>>();
    let content = parse_content(&documents).expect("content parses");
    let config = content.config.clone();
    let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
    world.ensure_bots_initialized(T0);
    world
}

#[test]
fn bot_firm_id_for_actor_indexes_exact_active_lookup_with_fallback() {
    let mut world = test_world();
    let bot = world
        .bots
        .bots
        .values()
        .find(|bot| bot.is_active() && bot.archetype != "market_maker")
        .cloned()
        .expect("active bot");
    assert_eq!(
        world.bot_firm_id_for_actor(&bot.actor_id),
        Some(bot.id.clone())
    );
    assert_eq!(
        world.bot_firm_id_for_actor(&bot.id),
        None,
        "firm id is not an exact actor id"
    );
    assert!(world.is_registered_bot_actor(&bot.actor_id));
    assert_eq!(world.agent_actor_index.get(&bot.actor_id), Some(&bot.id));
    assert_eq!(
        world.firm_id_for_actor_alias(&bot.id).as_deref(),
        Some(bot.id.as_str())
    );

    for (firm_id, actor_id) in [
        ("firm_manual_helper_a32", "bot_manual_helper_a32"),
        ("firm_custom_helper_a32", "custom_manual_helper_a32"),
    ] {
        let bot = BotFirm {
            id: firm_id.to_string(),
            actor_id: actor_id.to_string(),
            name: firm_id.to_string(),
            archetype: "flipper".to_string(),
            status: "active".to_string(),
            ..BotFirm::default()
        };
        world.bots.bots.insert(firm_id.to_string(), bot);
        assert_eq!(
            world.bot_firm_id_for_actor(actor_id),
            Some(firm_id.to_string())
        );
        assert!(world.is_registered_bot_actor(actor_id));
    }

    let profile = world
        .create_profile("Helper Trader", Difficulty::Standard, None, T0)
        .expect("profile")
        .id;
    assert_eq!(world.bot_firm_id_for_actor(&profile), None);
    for non_bot in [
        "bot_collector",
        "bot_whale",
        "contact_someone",
        "vault_house",
        "unknown_helper_actor",
    ] {
        assert_eq!(world.bot_firm_id_for_actor(non_bot), None);
        assert!(!world.is_registered_bot_actor(non_bot));
    }

    let actor = bot.actor_id.clone();
    assert!(world.retire_agent(&bot.id, T0 + 1_000));
    assert!(world.bots.former_agents.contains_key(&bot.id));
    assert_eq!(world.bot_firm_id_for_actor(&actor), None);
    assert!(!world.is_registered_bot_actor(&actor));
    assert_eq!(
        world.firm_id_for_actor_alias(&actor).as_deref(),
        Some(bot.id.as_str())
    );

    // A stale/corrupted index entry is trusted and rejected without a
    // linear fallback scan.
    world.agent_actor_index.insert(
        "stale_missing_firm_actor".to_string(),
        "missing_firm".to_string(),
    );
    assert_eq!(
        world.bot_firm_id_for_actor("stale_missing_firm_actor"),
        None
    );
    world
        .agent_actor_index
        .insert("stale_mismatched_actor".to_string(), bot.id.clone());
    assert_eq!(world.bot_firm_id_for_actor("stale_mismatched_actor"), None);
}
