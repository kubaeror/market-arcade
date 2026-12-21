//! Campaign "The Vault Files": shared chapters 1–12 (Acts I–III), campaign
//! metadata and the world-flag vocabulary.

use super::{
    ActMeta, CampaignMeta, ChapterMeta, Choice, FlagDef, Quest, cash, effect_flag, effect_reward,
    effect_trust, filter_article, filter_category, filter_contact, filter_container_kind,
    filter_event, filter_promo, filter_quest_category, filter_rarity, filter_source,
    filter_sticker_count, filter_venue, loot_category, loot_sku, obj, obj_filter, obj_filter_value,
    obj_scaled_value, obj_value, q, title_reward, trust_reward, unlock_contact_reward, xp,
};
use std::collections::BTreeMap;

#[path = "quests_campaign/chapters_a.rs"]
mod chapters_a;
#[path = "quests_campaign/chapters_b.rs"]
mod chapters_b;
#[path = "quests_campaign/chapters_c.rs"]
mod chapters_c;

pub(super) fn campaign_meta() -> CampaignMeta {
    CampaignMeta {
        id: "vault_files".to_owned(),
        title: "The Vault Files".to_owned(),
        description: "A four-act campaign following the money through the house of VAULT730. Chapters 1-12 are shared; chapters 13-16 branch by skill path.".to_owned(),
        acts: vec![
            ActMeta {
                number: 1,
                title: "Entry".to_owned(),
                chapters: vec![
                    chapter(1, "First Deposits", "First buys and sells on Market and in the Vault; resting orders, promos and the newsroom."),
                    chapter(2, "The Spread", "Flip the spread between Steam Price, Market and Vault; first promo and buyback."),
                    chapter(3, "Sealed & Unsealed", "Containers, keys, trade-up contracts and the first sticker craft."),
                    chapter(4, "Social Capital", "Exchange with the Trade Desk, the Wanted Board and a net-worth milestone."),
                ],
            },
            ActMeta {
                number: 2,
                title: "Order Flow".to_owned(),
                chapters: vec![
                    chapter(5, "Tape Reading", "Reading the Global Tape, candles and venues; spotting big prints."),
                    chapter(6, "Signal & Noise", "Rumors, the calendar, predictions and the first daily contracts."),
                    chapter(7, "The Quiet Invitation", "Cipher's invitation and the first Quiet Desk trades."),
                    chapter(8, "The First Corner", "Build a position, hold a share of float and exit with profit. Paths open at the end of this act."),
                ],
            },
            ActMeta {
                number: 3,
                title: "The Great Game".to_owned(),
                chapters: vec![
                    chapter(9, "Terminal Velocity", "The Armory cycle: pass, credits, redemptions and rotation flips."),
                    chapter(10, "Paper Crowns", "Major season: capsules, sticker crafts and collector demand."),
                    chapter(11, "Distressed Assets", "Bankruptcy waves and liquidation lots; choose who to rescue."),
                    chapter(12, "The Vault Files", "The investigation into the house and Mara's past; choices echo into Act IV."),
                ],
            },
            ActMeta {
                number: 4,
                title: "Closing Bell".to_owned(),
                chapters: vec![
                    path_chapter(13, &[
                        ("architect", "Brick by Brick"),
                        ("curator", "The Hunt"),
                        ("syndicate", "Shadow Entry"),
                        ("signal", "Antenna"),
                    ], "Three path chapters with four variants each, one per skill path."),
                    path_chapter(14, &[
                        ("architect", "The Block"),
                        ("curator", "The Craft"),
                        ("syndicate", "The Pump"),
                        ("signal", "The Window"),
                    ], "Mid-capstone operations in each path's element."),
                    path_chapter(15, &[
                        ("architect", "The House Edge"),
                        ("curator", "The Showcase"),
                        ("syndicate", "Exposé"),
                        ("signal", "The Call"),
                    ], "Final preparations before the closing bell."),
                    path_chapter(16, &[
                        ("architect", "The House Always Wins"),
                        ("curator", "Signature Piece"),
                        ("syndicate", "Shadow Cycle"),
                        ("signal", "Call the Cycle"),
                    ], "The finale: a path-specific capstone cycle and the epilogue."),
                ],
            },
        ],
    }
}

fn chapter(number: u8, title: &str, summary: &str) -> ChapterMeta {
    ChapterMeta {
        number,
        title: title.to_owned(),
        summary: summary.to_owned(),
        path_titles: BTreeMap::new(),
    }
}

fn path_chapter(number: u8, titles: &[(&str, &str)], summary: &str) -> ChapterMeta {
    ChapterMeta {
        number,
        title: "Path Chapters".to_owned(),
        summary: summary.to_owned(),
        path_titles: titles
            .iter()
            .map(|(path, title)| ((*path).to_owned(), (*title).to_owned()))
            .collect(),
    }
}

pub(super) fn flag_defs() -> Vec<FlagDef> {
    vec![
        flag(
            "warned_viktor",
            "You warned Viktor before taking profit on your first corner.",
        ),
        flag(
            "told_theo",
            "You shared the Vault Files evidence with Theo \"Ghost\".",
        ),
        flag(
            "warned_cipher",
            "You warned Cipher about the investigation instead of the press.",
        ),
        flag(
            "aided_firm",
            "You helped a drowning firm survive the bankruptcy wave.",
        ),
        flag(
            "took_lot",
            "You took over a failing firm's liquidation lot.",
        ),
        flag(
            "quiet_counterparty_premium",
            "You chose premium quiet counterparties over discount routes.",
        ),
        flag(
            "quiet_counterparty_discount",
            "You chose fast, cheap quiet counterparties.",
        ),
        flag(
            "sold_to_iris",
            "Your signature piece went to Iris' Collector Circle.",
        ),
        flag(
            "auctioned_piece",
            "Your signature piece sold at a Collector Auction.",
        ),
        flag(
            "quiet_exit",
            "You exited your shadow position through the Quiet Desk.",
        ),
        flag(
            "public_exit",
            "You exited your shadow position on the public tape.",
        ),
        flag(
            "signal_call_bull",
            "You called the cycle up and were graded on it.",
        ),
        flag(
            "signal_call_bear",
            "You called the cycle down and were graded on it.",
        ),
        flag(
            "exposed_and_recovered",
            "You survived an Expose and repaired your relationships.",
        ),
        flag(
            "kept_exposure_low",
            "You ran the whole shadow cycle without triggering a leak.",
        ),
    ]
}

fn flag(id: &str, description: &str) -> FlagDef {
    FlagDef {
        id: id.to_owned(),
        description: description.to_owned(),
    }
}

/// Assembles the 48 shared-chapter campaign quests (4 per chapter).
pub(super) fn shared_chapters() -> Vec<Quest> {
    let mut quests = Vec::new();
    quests.extend(chapters_a::chapter1());
    quests.extend(chapters_a::chapter2());
    quests.extend(chapters_a::chapter3());
    quests.extend(chapters_a::chapter4());
    quests.extend(chapters_c::chapter5());
    quests.extend(chapters_c::chapter6());
    quests.extend(chapters_c::chapter7());
    quests.extend(chapters_b::chapter8());
    quests.extend(chapters_b::chapter9());
    quests.extend(chapters_b::chapter10());
    quests.extend(chapters_b::chapter11());
    quests.extend(chapters_b::chapter12());
    quests
}

// Authored data-row builder: one parameter per column of the table.
#[allow(clippy::too_many_arguments)]
pub(super) fn campaign_quest(
    id: &str,
    chapter: u8,
    act: u8,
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
    quest.chapter = Some(chapter);
    quest.act = Some(act);
    quest.tags = vec![format!("act-{act}")];
    quest
}
