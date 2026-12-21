//! Campaign Act IV: path variants for chapters 13–15 and the chapter 16
//! finale (two quests per path per chapter), plus the path definitions.

#[path = "quests_paths/architect.rs"]
mod architect;
#[path = "quests_paths/curator.rs"]
mod curator;
#[path = "quests_paths/signal.rs"]
mod signal;
#[path = "quests_paths/syndicate.rs"]
mod syndicate;

use super::{
    Choice, PathDef, Prerequisites, Quest, TrustPrerequisite, cash, effect_flag, effect_trust,
    filter_contact, filter_event, filter_source, filter_venue, loot_sku, obj, obj_filter,
    obj_filter_value, obj_scaled_value, obj_value, q, title_reward, trust_reward, xp,
};

pub(super) fn path_defs() -> Vec<PathDef> {
    vec![
        PathDef {
            id: "architect".to_owned(),
            name: "The Architect".to_owned(),
            description: "The liquidity architect builds the market's structure: two-sided quotes, block exits and distressed-asset operations.".to_owned(),
            fantasy: "Animate the spread, move blocks and keep the market liquid when everyone else runs.".to_owned(),
            title_reward: "title_market_architect".to_owned(),
            patrons: vec!["mara_voss".to_owned(), "mina_park".to_owned(), "elias_ward".to_owned()],
            allies: vec!["snipe_hale".to_owned()],
            capstone_quest: "path_architect_16_2".to_owned(),
        },
        PathDef {
            id: "curator".to_owned(),
            name: "The Curator".to_owned(),
            description: "The curator hunts rarity: floats, patterns, sticker crafts and the five-into-one Covert contract.".to_owned(),
            fantasy: "Find the missing piece, craft the signature and place it where collectors pay premiums.".to_owned(),
            title_reward: "title_the_curator".to_owned(),
            patrons: vec!["iris_chen".to_owned(), "mira_okafor".to_owned(), "boris_volkov".to_owned()],
            allies: Vec::new(),
            capstone_quest: "path_curator_16_2".to_owned(),
        },
        PathDef {
            id: "syndicate".to_owned(),
            name: "The Syndicate".to_owned(),
            description: "The shadow operator accumulates quietly, rides the pump and exits without footprints — managing Exposure all the way.".to_owned(),
            fantasy: "Build the position in the dark, sell into the light, and survive the Expose.".to_owned(),
            title_reward: "title_shadow_baron".to_owned(),
            patrons: vec!["viktor_orlov".to_owned(), "cipher_nowak".to_owned()],
            allies: vec!["nadia_reyes".to_owned()],
            capstone_quest: "path_syndicate_16_2".to_owned(),
        },
        PathDef {
            id: "signal".to_owned(),
            name: "The Signal".to_owned(),
            description: "The cycle caller reads the calendar: Armory rotations, Operations, Majors and the rumor mill — and trades the windows between them.".to_owned(),
            fantasy: "Position before the rotation, bank the event window, and close your own call.".to_owned(),
            title_reward: "title_the_signal".to_owned(),
            patrons: vec!["theo_ghost".to_owned(), "nadia_reyes".to_owned(), "hana_sato".to_owned()],
            allies: Vec::new(),
            capstone_quest: "path_signal_16_2".to_owned(),
        },
    ]
}

pub(super) fn path_chapters() -> Vec<Quest> {
    let mut quests = Vec::new();
    quests.extend(architect::architect());
    quests.extend(curator::curator());
    quests.extend(syndicate::syndicate());
    quests.extend(signal::signal());
    quests
}

// Authored data-row builder: one parameter per column of the table.
#[allow(clippy::too_many_arguments)]
pub(super) fn path_quest(
    id: &str,
    path: &str,
    chapter: u8,
    title: &str,
    description: &str,
    giver: &str,
    objectives: Vec<super::Objective>,
    rewards: Vec<super::Reward>,
) -> Quest {
    let mut quest = q(
        id,
        "campaign",
        title,
        description,
        giver,
        objectives,
        rewards,
    );
    quest.path = Some(path.to_owned());
    quest.chapter = Some(chapter);
    quest.act = Some(4);
    quest.requires_active_path = true;
    quest.tags = vec![format!("path-{path}")];
    quest
}

pub(super) fn prereq_quest(quest: &mut Quest, previous: &str) {
    quest.prerequisites = Prerequisites {
        quests: vec![previous.to_owned()],
        flags: Vec::new(),
        trust: Vec::new(),
    };
}

pub(super) fn prereq_trust(quest: &mut Quest, previous: &str, contact: &str, min_level: u8) {
    quest.prerequisites = Prerequisites {
        quests: vec![previous.to_owned()],
        flags: Vec::new(),
        trust: vec![TrustPrerequisite {
            contact: contact.to_owned(),
            min_level,
        }],
    };
}


