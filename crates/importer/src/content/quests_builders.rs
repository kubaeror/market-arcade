//! Shared builders used by the quest data tables.

use std::collections::BTreeMap;

use super::quests_types::{
    ChoiceEffect, LootSpec, Objective, ObjectiveFilters, Prerequisites, Quest, Reward,
};

// ---------------------------------------------------------------------------
// Builders used by the data tables.
// ---------------------------------------------------------------------------

pub(crate) fn q(
    id: &str,
    category: &str,
    title: &str,
    description: &str,
    giver: &str,
    objectives: Vec<Objective>,
    rewards: Vec<Reward>,
) -> Quest {
    Quest {
        id: id.to_owned(),
        category: category.to_owned(),
        path: None,
        title: title.to_owned(),
        description: description.to_owned(),
        giver: giver.to_owned(),
        chapter: None,
        act: None,
        prerequisites: Prerequisites::default(),
        objectives,
        optional_objectives: Vec::new(),
        choices: Vec::new(),
        rewards,
        time_limit_ms: None,
        repeatable: false,
        reset_group: None,
        weight_bps: 1_000,
        visibility: "auto".to_owned(),
        precomplete_on_activate: false,
        requires_active_path: false,
        contact_questline: None,
        milestone: None,
        journal: String::new(),
        tags: Vec::new(),
    }
}

pub(crate) fn obj(kind: &str, count: u64) -> Objective {
    Objective {
        kind: kind.to_owned(),
        count,
        min_value_cents: None,
        filters: None,
        difficulty_scale_micro: None,
        description: None,
    }
}

pub(crate) fn obj_value(kind: &str, count: u64, min_value_cents: i64) -> Objective {
    let mut objective = obj(kind, count);
    objective.min_value_cents = Some(min_value_cents);
    objective
}

pub(crate) fn obj_filter(kind: &str, count: u64, filters: ObjectiveFilters) -> Objective {
    let mut objective = obj(kind, count);
    objective.filters = Some(filters);
    objective
}

pub(crate) fn obj_filter_value(
    kind: &str,
    count: u64,
    filters: ObjectiveFilters,
    min_value_cents: i64,
) -> Objective {
    let mut objective = obj_filter(kind, count, filters);
    objective.min_value_cents = Some(min_value_cents);
    objective
}

pub(crate) fn obj_scaled(
    kind: &str,
    count: u64,
    scale_casual: u64,
    scale_hardcore: u64,
) -> Objective {
    let mut objective = obj(kind, count);
    objective.difficulty_scale_micro = Some(BTreeMap::from([
        ("casual".to_owned(), scale_casual),
        ("standard".to_owned(), 1_000_000),
        ("hardcore".to_owned(), scale_hardcore),
    ]));
    objective
}

pub(crate) fn obj_scaled_value(
    kind: &str,
    count: u64,
    min_value_cents: i64,
    scale_casual: u64,
    scale_hardcore: u64,
) -> Objective {
    let mut objective = obj_scaled(kind, count, scale_casual, scale_hardcore);
    objective.min_value_cents = Some(min_value_cents);
    objective
}

pub(crate) fn filter_venue(venues: &[&str]) -> ObjectiveFilters {
    ObjectiveFilters {
        venue: Some(venues.iter().map(|v| (*v).to_owned()).collect()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_category(category: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        category: Some(category.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_promo() -> ObjectiveFilters {
    ObjectiveFilters {
        promo: Some(true),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_event(kinds: &[&str]) -> ObjectiveFilters {
    ObjectiveFilters {
        event_kinds: Some(kinds.iter().map(|k| (*k).to_owned()).collect()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_source(source: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        source: Some(source.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_contact(contact: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        contact: Some(contact.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_container_kind(kind: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        container_kind: Some(kind.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_article(channel: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        article_channel: Some(channel.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_quest_category(category: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        quest_category: Some(category.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_sticker_count(count: u8) -> ObjectiveFilters {
    ObjectiveFilters {
        min_sticker_count: Some(count),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn filter_rarity(rarity: &str) -> ObjectiveFilters {
    ObjectiveFilters {
        rarity: Some(rarity.to_owned()),
        ..ObjectiveFilters::default()
    }
}

pub(crate) fn cash(wallet: &str, amount_cents: i64) -> Reward {
    Reward {
        kind: "cash".to_owned(),
        wallet: Some(wallet.to_owned()),
        amount_cents: Some(amount_cents),
        xp: None,
        trust_amount: None,
        contact: None,
        loot: None,
        title_id: None,
        credits: None,
    }
}

pub(crate) fn xp(amount: u64) -> Reward {
    Reward {
        kind: "xp".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: Some(amount),
        trust_amount: None,
        contact: None,
        loot: None,
        title_id: None,
        credits: None,
    }
}

pub(crate) fn trust_reward(contact: &str, amount: u64) -> Reward {
    Reward {
        kind: "trust".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: None,
        trust_amount: Some(amount),
        contact: Some(contact.to_owned()),
        loot: None,
        title_id: None,
        credits: None,
    }
}

pub(crate) fn loot_sku(sku: &str, quantity: u64, note: &str) -> Reward {
    Reward {
        kind: "loot".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: None,
        trust_amount: None,
        contact: None,
        loot: Some(LootSpec {
            category: None,
            rarity: None,
            base_id: None,
            sku: Some(sku.to_owned()),
            quantity,
            note: Some(note.to_owned()),
        }),
        title_id: None,
        credits: None,
    }
}

pub(crate) fn loot_category(category: &str, rarity: &str, quantity: u64, note: &str) -> Reward {
    Reward {
        kind: "loot".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: None,
        trust_amount: None,
        contact: None,
        loot: Some(LootSpec {
            category: Some(category.to_owned()),
            rarity: Some(rarity.to_owned()),
            base_id: None,
            sku: None,
            quantity,
            note: Some(note.to_owned()),
        }),
        title_id: None,
        credits: None,
    }
}

pub(crate) fn title_reward(title_id: &str) -> Reward {
    Reward {
        kind: "title".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: None,
        trust_amount: None,
        contact: None,
        loot: None,
        title_id: Some(title_id.to_owned()),
        credits: None,
    }
}

pub(crate) fn credits_reward(credits: u64) -> Reward {
    Reward {
        kind: "armory_credits".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: None,
        trust_amount: None,
        contact: None,
        loot: None,
        title_id: None,
        credits: Some(credits),
    }
}

pub(crate) fn unlock_contact_reward(contact: &str) -> Reward {
    Reward {
        kind: "unlock_contact".to_owned(),
        wallet: None,
        amount_cents: None,
        xp: None,
        trust_amount: None,
        contact: Some(contact.to_owned()),
        loot: None,
        title_id: None,
        credits: None,
    }
}

pub(crate) fn effect_trust(contact: &str, delta: i64) -> ChoiceEffect {
    ChoiceEffect {
        kind: "trust".to_owned(),
        contact: Some(contact.to_owned()),
        delta: Some(delta),
        flag: None,
        reward: None,
    }
}

pub(crate) fn effect_flag(flag: &str) -> ChoiceEffect {
    ChoiceEffect {
        kind: "set_flag".to_owned(),
        contact: None,
        delta: None,
        flag: Some(flag.to_owned()),
        reward: None,
    }
}

pub(crate) fn effect_reward(reward: Reward) -> ChoiceEffect {
    ChoiceEffect {
        kind: "reward".to_owned(),
        contact: None,
        delta: None,
        flag: None,
        reward: Some(reward),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        cash, effect_trust, filter_sticker_count, filter_venue, loot_sku, obj_filter_value,
        obj_scaled, q, title_reward, xp,
    };

    #[test]
    fn quest_and_objective_builders_fill_documented_defaults() {
        let quest = q(
            "q1",
            "daily",
            "Daily",
            "Description",
            "daily_board",
            vec![obj_scaled("trade_count", 2, 1_500_000, 750_000)],
            vec![cash("market", 500), xp(100)],
        );
        assert_eq!(quest.id, "q1");
        assert_eq!(quest.weight_bps, 1_000);
        assert_eq!(quest.visibility, "auto");
        assert!(quest.path.is_none());
        assert!(quest.reset_group.is_none());
        let scale = quest.objectives[0]
            .difficulty_scale_micro
            .as_ref()
            .expect("scale");
        assert_eq!(scale["casual"], 1_500_000);
        assert_eq!(scale["standard"], 1_000_000);
        assert_eq!(scale["hardcore"], 750_000);
    }

    #[test]
    fn filter_reward_and_effect_builders_set_expected_variants() {
        let filter = filter_venue(&["market", "vault"]);
        assert_eq!(
            filter.venue.as_deref(),
            Some(&["market".to_owned(), "vault".to_owned()][..])
        );
        let sticker = filter_sticker_count(4);
        assert_eq!(sticker.min_sticker_count, Some(4));

        let with_value = obj_filter_value("trade_volume", 1, filter, 250_000);
        assert_eq!(with_value.min_value_cents, Some(250_000));
        assert!(with_value.filters.is_some());

        let title = title_reward("title_market_architect");
        assert_eq!(title.kind, "title");
        assert_eq!(title.title_id.as_deref(), Some("title_market_architect"));
        let loot = loot_sku("sku-1", 2, "Two units.");
        assert_eq!(loot.loot.expect("loot").sku.as_deref(), Some("sku-1"));
        let trust = effect_trust("mara_voss", 5);
        assert_eq!(trust.kind, "trust");
        assert_eq!(trust.delta, Some(5));
    }
}
