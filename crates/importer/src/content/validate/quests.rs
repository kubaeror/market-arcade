//! Validation for `data/content/quests.json`.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Context, Result, bail};

use crate::content::quests::{LootSpec, Quest, Quests};
use crate::content::{
    CHOICE_EFFECT_KINDS, ContentEnvelope, DIFFICULTIES, NEWS_CHANNELS, OBJECTIVE_KINDS, PATHS,
    QUEST_CATEGORIES, REWARD_KINDS, VENUES,
};
use crate::model::{Catalog, FLOAT_MICRO_MAX};

use super::common::{
    MAX_DESCRIPTION_LEN, MAX_JOURNAL_LEN, MAX_TITLE_LEN, check_envelope, check_text, is_safe_id,
    unique_ids,
};
use super::events::EventsContext;
use super::{
    MIN_ARMORY, MIN_CAMPAIGN_CHOICES, MIN_CAMPAIGN_QUESTS, MIN_CONTACT_QUESTS, MIN_DAILY,
    MIN_JOBS_PER_PATH, MIN_LEGACY, MIN_TOTAL_QUESTS, MIN_WEEKLY, QuestCounts, REQUIRED_CONTACTS,
};

const BOARDS: [&str; 9] = [
    "campaign",
    "newsroom",
    "weekly_board",
    "daily_board",
    "job_board",
    "armory_board",
    "legacy_board",
    "trade_desk",
    "house",
];
const SOURCES: [&str; 8] = [
    "quiet",
    "container",
    "armory",
    "liquidation",
    "trade_up",
    "craft",
    "wanted",
    "lot",
];
const WEARS: [&str; 5] = ["fn", "mw", "ft", "ww", "bs"];
const EDITIONS: [&str; 3] = ["normal", "stattrak", "souvenir"];
const CONTAINER_KINDS: [&str; 4] = [
    "case",
    "sticker_capsule",
    "souvenir_package",
    "pins_capsule",
];
const VISIBILITIES: [&str; 2] = ["auto", "board"];

/// Result context: quest counts plus the number of campaign quests with
/// branching choices (two or more options).
#[derive(Debug, Clone)]
pub(crate) struct QuestContext {
    pub counts: QuestCounts,
    pub campaign_quests_with_choices: usize,
}

/// Validates the quests payload against the catalog, contacts and events.
pub(crate) fn validate(
    catalog: &Catalog,
    envelope: &ContentEnvelope<Quests>,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
) -> Result<QuestContext> {
    check_envelope(envelope, "quests.json")?;
    let quests = &envelope.payload;
    check_text(&quests.campaign.title, "campaign title", 120)?;
    check_text(&quests.campaign.description, "campaign description", 320)?;
    validate_campaign_meta(&quests.campaign)?;
    let capstones = check_paths(quests, contact_ids, events)?;
    let flag_ids = check_flags(quests)?;
    let quest_ids = unique_ids(quests.quests.iter().map(|quest| quest.id.as_str()), "quest")?;
    let mut counts = QuestCounts {
        total: quests.quests.len(),
        campaign: 0,
        contact: 0,
        weekly: 0,
        daily: 0,
        job: 0,
        armory: 0,
        legacy: 0,
    };
    let mut campaign_choices = 0_usize;
    let mut chapter_paths: BTreeMap<u8, BTreeSet<String>> = BTreeMap::new();
    let mut contact_milestones: BTreeMap<String, BTreeSet<u8>> = BTreeMap::new();
    for quest in &quests.quests {
        validate_quest_structure(quest)?;
        *match quest.category.as_str() {
            "campaign" => &mut counts.campaign,
            "contact" => &mut counts.contact,
            "weekly" => &mut counts.weekly,
            "daily" => &mut counts.daily,
            "job" => &mut counts.job,
            "armory" => &mut counts.armory,
            "legacy" => &mut counts.legacy,
            _ => unreachable!("category vocabulary checked in validate_quest_structure"),
        } += 1;
        if quest.category == "campaign" && quest.choices.len() >= 2 {
            campaign_choices += 1;
        }
        if quest.category == "campaign" {
            let chapter = quest.chapter.expect("campaign chapter checked");
            if let Some(path) = &quest.path {
                chapter_paths
                    .entry(chapter)
                    .or_default()
                    .insert(path.clone());
            }
        }
        validate_quest_refs(catalog, quest, &quest_ids, &flag_ids, contact_ids, events)?;
        if let Some((contact, milestone)) = quest.contact_questline.as_deref().zip(quest.milestone)
        {
            contact_milestones
                .entry(contact.to_owned())
                .or_default()
                .insert(milestone);
        }
    }
    check_minimums(&counts, campaign_choices)?;
    check_coverage(quests, &chapter_paths, &contact_milestones, &capstones)?;
    Ok(QuestContext {
        counts,
        campaign_quests_with_choices: campaign_choices,
    })
}

fn check_paths(
    quests: &Quests,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
) -> Result<BTreeMap<String, String>> {
    let path_ids = unique_ids(quests.paths.iter().map(|path| path.id.as_str()), "path")?;
    if path_ids.len() != 4 || !PATHS.iter().all(|path| path_ids.contains(*path)) {
        bail!("paths must define exactly the four skill paths");
    }
    let mut capstones = BTreeMap::new();
    for path in &quests.paths {
        check_text(&path.name, "path name", 60)?;
        check_text(&path.description, "path description", 240)?;
        check_text(&path.fantasy, "path fantasy", 240)?;
        for patron in path.patrons.iter().chain(path.allies.iter()) {
            if !contact_ids.contains(patron) {
                bail!("path `{}` references unknown contact `{patron}`", path.id);
            }
        }
        if !events.title_ids.contains(&path.title_reward) {
            bail!(
                "path `{}` references missing title `{}`",
                path.id,
                path.title_reward
            );
        }
        if !is_safe_id(&path.capstone_quest) {
            bail!("path `{}` capstone quest id is not safe", path.id);
        }
        capstones.insert(path.id.clone(), path.capstone_quest.clone());
    }
    Ok(capstones)
}

fn check_flags(quests: &Quests) -> Result<BTreeSet<String>> {
    let flag_ids = unique_ids(quests.flags.iter().map(|flag| flag.id.as_str()), "flag")?;
    for flag in &quests.flags {
        check_text(&flag.description, "flag description", 240)?;
    }
    Ok(flag_ids)
}

fn check_minimums(counts: &QuestCounts, campaign_choices: usize) -> Result<()> {
    if counts.total < MIN_TOTAL_QUESTS {
        bail!(
            "total quest definitions {} below minimum {MIN_TOTAL_QUESTS}",
            counts.total
        );
    }
    if counts.campaign < MIN_CAMPAIGN_QUESTS {
        bail!(
            "campaign definitions {} below minimum {MIN_CAMPAIGN_QUESTS}",
            counts.campaign
        );
    }
    if counts.contact < MIN_CONTACT_QUESTS {
        bail!(
            "contact definitions {} below minimum {MIN_CONTACT_QUESTS}",
            counts.contact
        );
    }
    if counts.weekly < MIN_WEEKLY {
        bail!(
            "weekly templates {} below minimum {MIN_WEEKLY}",
            counts.weekly
        );
    }
    if counts.daily < MIN_DAILY {
        bail!("daily templates {} below minimum {MIN_DAILY}", counts.daily);
    }
    if counts.armory < MIN_ARMORY {
        bail!(
            "armory challenges {} below minimum {MIN_ARMORY}",
            counts.armory
        );
    }
    if counts.legacy < MIN_LEGACY {
        bail!(
            "legacy contracts {} below minimum {MIN_LEGACY}",
            counts.legacy
        );
    }
    if campaign_choices < MIN_CAMPAIGN_CHOICES {
        bail!(
            "campaign quests with branching choices {campaign_choices} below minimum {MIN_CAMPAIGN_CHOICES}"
        );
    }
    Ok(())
}

fn check_coverage(
    quests: &Quests,
    chapter_paths: &BTreeMap<u8, BTreeSet<String>>,
    contact_milestones: &BTreeMap<String, BTreeSet<u8>>,
    capstones: &BTreeMap<String, String>,
) -> Result<()> {
    for chapter in 1..=16_u8 {
        if chapter <= 12 {
            if !quests
                .quests
                .iter()
                .any(|quest| quest.chapter == Some(chapter))
            {
                bail!("campaign chapter {chapter} has no quests");
            }
        } else if chapter_paths
            .get(&chapter)
            .is_none_or(|paths| paths.len() != 4)
        {
            bail!("campaign chapter {chapter} must have quests for all four paths");
        }
    }
    for path in PATHS {
        let jobs = quests
            .quests
            .iter()
            .filter(|quest| quest.category == "job" && quest.path.as_deref() == Some(path))
            .count();
        if jobs < MIN_JOBS_PER_PATH {
            bail!("path `{path}` has {jobs} jobs, minimum {MIN_JOBS_PER_PATH}");
        }
    }
    for contact in REQUIRED_CONTACTS {
        let milestones = contact_milestones.get(contact).cloned().unwrap_or_default();
        for milestone in 0..=5_u8 {
            if !milestones.contains(&milestone) {
                bail!("contact `{contact}` is missing questline milestone {milestone}");
            }
        }
    }
    for (path_id, capstone_id) in capstones {
        let capstone = quests
            .quests
            .iter()
            .find(|quest| quest.id == *capstone_id)
            .ok_or_else(|| {
                anyhow::anyhow!("path `{path_id}` capstone `{capstone_id}` does not exist")
            })?;
        if capstone.path.as_deref() != Some(path_id.as_str()) || capstone.chapter != Some(16) {
            bail!("path `{path_id}` capstone must be a chapter-16 quest of that path");
        }
    }
    Ok(())
}

fn validate_campaign_meta(campaign: &crate::content::quests::CampaignMeta) -> Result<()> {
    if campaign.id != "vault_files" {
        bail!("campaign id must be `vault_files`");
    }
    if campaign.acts.len() != 4 {
        bail!("campaign must define four acts");
    }
    let mut chapter_numbers = BTreeSet::new();
    for (act_index, act) in campaign.acts.iter().enumerate() {
        let expected_act = u8::try_from(act_index)
            .with_context(|| format!("act index {act_index} out of range"))?
            + 1;
        if act.number != expected_act {
            bail!("campaign act {} out of order", act.number);
        }
        check_text(&act.title, "act title", 60)?;
        for chapter in &act.chapters {
            check_text(&chapter.title, "chapter title", 60)?;
            check_text(&chapter.summary, "chapter summary", 240)?;
            if !chapter_numbers.insert(chapter.number) || chapter.number > 16 {
                bail!("campaign chapter {} invalid or duplicated", chapter.number);
            }
            if chapter.number >= 13 && chapter.path_titles.len() != 4 {
                bail!("chapter {} must carry four path titles", chapter.number);
            }
            if chapter.number <= 12 && !chapter.path_titles.is_empty() {
                bail!(
                    "shared chapter {} must not carry path titles",
                    chapter.number
                );
            }
            for path in chapter.path_titles.keys() {
                if !PATHS.contains(&path.as_str()) {
                    bail!(
                        "chapter {} path title for unknown path `{path}`",
                        chapter.number
                    );
                }
            }
        }
    }
    if chapter_numbers.len() != 16 {
        bail!("campaign must define chapters 1..=16 exactly");
    }
    Ok(())
}

fn validate_quest_structure(quest: &Quest) -> Result<()> {
    if !is_safe_id(&quest.id) {
        bail!("quest id `{}` is not safe", quest.id);
    }
    if !QUEST_CATEGORIES.contains(&quest.category.as_str()) {
        bail!(
            "quest `{}` has unknown category `{}`",
            quest.id,
            quest.category
        );
    }
    check_text(&quest.title, "quest title", MAX_TITLE_LEN)?;
    check_text(&quest.description, "quest description", MAX_DESCRIPTION_LEN)?;
    if quest.category == "campaign" || quest.category == "contact" {
        check_text(&quest.journal, "quest journal", MAX_JOURNAL_LEN)?;
    } else if !quest.journal.trim().is_empty() {
        check_text(&quest.journal, "quest journal", MAX_JOURNAL_LEN)?;
    }
    if !BOARDS.contains(&quest.giver.as_str()) && !REQUIRED_CONTACTS.contains(&quest.giver.as_str())
    {
        bail!("quest `{}` has unknown giver `{}`", quest.id, quest.giver);
    }
    if !VISIBILITIES.contains(&quest.visibility.as_str()) {
        bail!("quest `{}` has unknown visibility", quest.id);
    }
    if let Some(path) = quest.path.as_deref().filter(|path| !PATHS.contains(path)) {
        bail!("quest `{}` has unknown path `{path}`", quest.id);
    }
    check_quest_scope(quest)?;
    if quest.time_limit_ms.is_some_and(|limit| limit == 0) {
        bail!("quest `{}` time limit must be positive", quest.id);
    }
    if quest.weight_bps == 0 {
        bail!("quest `{}` weight must be positive", quest.id);
    }
    if quest.objectives.is_empty() {
        bail!("quest `{}` has no objectives", quest.id);
    }
    for objective in quest
        .objectives
        .iter()
        .chain(quest.optional_objectives.iter())
    {
        validate_objective(objective, &quest.id)?;
    }
    check_choices(quest)?;
    check_questline_milestone(quest)?;
    Ok(())
}

/// Checks category-specific scope rules: chapter/act placement, active-path
/// requirements and reset-group membership.
fn check_quest_scope(quest: &Quest) -> Result<()> {
    match quest.category.as_str() {
        "campaign" => {
            let chapter_ok = quest
                .chapter
                .is_some_and(|chapter| (1..=16).contains(&chapter));
            let act_ok = quest.act.is_some_and(|act| (1..=4).contains(&act));
            if !chapter_ok || !act_ok {
                bail!(
                    "campaign quest `{}` chapter/act missing or out of range",
                    quest.id
                );
            }
        }
        _ => {
            if quest.chapter.is_some() || quest.act.is_some() {
                bail!("non-campaign quest `{}` must not set chapter/act", quest.id);
            }
        }
    }
    match quest.category.as_str() {
        "job" => {
            if quest.path.is_none() || !quest.requires_active_path {
                bail!("job `{}` must carry its path and require it", quest.id);
            }
        }
        "campaign" => {
            if quest.chapter.is_some_and(|chapter| chapter <= 12) && quest.path.is_some() {
                bail!(
                    "shared campaign quest `{}` (chapters 1-12) must not set a path",
                    quest.id
                );
            }
            if quest.chapter.is_some_and(|chapter| chapter >= 13)
                && (quest.path.is_none() || !quest.requires_active_path)
            {
                bail!(
                    "path-chapter campaign quest `{}` needs path + active-path flag",
                    quest.id
                );
            }
        }
        _ => {
            if quest.requires_active_path {
                bail!("quest `{}` must not require an active path", quest.id);
            }
        }
    }
    let expected_reset = match quest.category.as_str() {
        "weekly" | "job" => Some("weekly"),
        "daily" => Some("daily"),
        "armory" => Some("armory_rotation"),
        _ => None,
    };
    match (expected_reset, quest.reset_group.as_deref()) {
        (Some(expected), actual) if actual != Some(expected) => {
            bail!(
                "quest `{}` (category {}) must reset with group `{expected}`",
                quest.id,
                quest.category
            );
        }
        (None, Some(_)) => bail!("quest `{}` must not set a reset group", quest.id),
        _ => {}
    }
    Ok(())
}

fn check_questline_milestone(quest: &Quest) -> Result<()> {
    if quest.contact_questline.is_some() && quest.milestone.is_some_and(|milestone| milestone > 5) {
        bail!("quest `{}` milestone out of range", quest.id);
    }
    if quest.milestone.is_some() && quest.contact_questline.is_none() {
        bail!(
            "quest `{}` has a milestone without a contact questline",
            quest.id
        );
    }
    Ok(())
}

fn check_choices(quest: &Quest) -> Result<()> {
    for choice in &quest.choices {
        check_text(&choice.prompt, "choice prompt", 240)?;
        check_text(&choice.journal, "choice journal", MAX_JOURNAL_LEN)?;
        for effect in &choice.effects {
            if !CHOICE_EFFECT_KINDS.contains(&effect.kind.as_str()) {
                bail!("quest `{}` choice has unknown effect kind", quest.id);
            }
            match effect.kind.as_str() {
                "trust" => {
                    if effect.contact.is_none() || effect.delta.is_none() || effect.delta == Some(0)
                    {
                        bail!(
                            "quest `{}` trust effect needs contact and nonzero delta",
                            quest.id
                        );
                    }
                }
                "set_flag" => {
                    if effect.flag.is_none() {
                        bail!("quest `{}` set_flag effect needs a flag", quest.id);
                    }
                }
                "reward" => {
                    let reward = effect.reward.as_ref().ok_or_else(|| {
                        anyhow::anyhow!("quest `{}` reward effect needs a reward", quest.id)
                    })?;
                    validate_reward_shape(reward, &quest.id)?;
                }
                _ => {}
            }
        }
    }
    Ok(())
}

fn validate_objective(objective: &crate::content::quests::Objective, owner: &str) -> Result<()> {
    if !OBJECTIVE_KINDS.contains(&objective.kind.as_str()) {
        bail!(
            "quest `{owner}` has unknown objective kind `{}`",
            objective.kind
        );
    }
    if objective.count == 0 {
        bail!(
            "quest `{owner}` objective `{}` count must be positive",
            objective.kind
        );
    }
    if objective.min_value_cents.is_some_and(|value| value <= 0) {
        bail!("quest `{owner}` objective min_value_cents must be positive");
    }
    if let Some(scaling) = &objective.difficulty_scale_micro {
        for difficulty in DIFFICULTIES {
            if !scaling.contains_key(difficulty) {
                bail!("quest `{owner}` difficulty scale misses `{difficulty}`");
            }
            if scaling[difficulty] == 0 {
                bail!("quest `{owner}` difficulty scale must be positive");
            }
        }
    }
    if let Some(description) = &objective.description {
        check_text(description, "objective description", 200)?;
    }
    Ok(())
}

fn validate_reward_shape(reward: &crate::content::quests::Reward, owner: &str) -> Result<()> {
    if !REWARD_KINDS.contains(&reward.kind.as_str()) {
        bail!("quest `{owner}` has unknown reward kind `{}`", reward.kind);
    }
    if reward.kind == "title" && reward.title_id.is_none() {
        bail!("quest `{owner}` title reward needs a title id");
    }
    if reward.kind == "unlock_contact" && reward.contact.is_none() {
        bail!("quest `{owner}` unlock_contact reward needs a contact");
    }
    match reward.kind.as_str() {
        "cash" => {
            if reward
                .wallet
                .as_deref()
                .is_none_or(|wallet| wallet != "market" && wallet != "vault")
            {
                bail!("quest `{owner}` cash reward has invalid wallet");
            }
            if reward.amount_cents.is_none_or(|amount| amount <= 0) {
                bail!("quest `{owner}` cash reward amount must be positive");
            }
        }
        "xp" => {
            if reward.xp.is_none_or(|amount| amount == 0) {
                bail!("quest `{owner}` xp reward must be positive");
            }
        }
        "trust" => {
            if reward.contact.is_none() || reward.trust_amount.is_none_or(|amount| amount == 0) {
                bail!("quest `{owner}` trust reward needs contact and positive amount");
            }
        }
        "loot" => {
            if reward.loot.is_none() {
                bail!("quest `{owner}` loot reward needs a loot spec");
            }
            validate_loot_shape(reward.loot.as_ref().expect("checked above"), owner)?;
        }
        "armory_credits" if reward.credits.is_none_or(|amount| amount == 0) => {
            bail!("quest `{owner}` armory_credits reward must be positive");
        }
        _ => {}
    }
    Ok(())
}

fn validate_loot_shape(loot: &LootSpec, owner: &str) -> Result<()> {
    if loot.quantity == 0 {
        bail!("quest `{owner}` loot quantity must be positive");
    }
    if loot.sku.is_some() && loot.base_id.is_some() {
        bail!("quest `{owner}` loot must not mix sku and base_id");
    }
    if loot.sku.is_some() && (loot.category.is_some() || loot.rarity.is_some()) {
        bail!("quest `{owner}` explicit loot must not mix generic specs");
    }
    if let Some(note) = &loot.note {
        check_text(note, "loot note", 160)?;
    }
    Ok(())
}

fn validate_quest_refs(
    catalog: &Catalog,
    quest: &Quest,
    quest_ids: &BTreeSet<String>,
    flag_ids: &BTreeSet<String>,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
) -> Result<()> {
    for prerequisite in &quest.prerequisites.quests {
        if !quest_ids.contains(prerequisite) {
            bail!(
                "quest `{}` prerequisite quest `{prerequisite}` does not exist",
                quest.id
            );
        }
    }
    for flag in &quest.prerequisites.flags {
        if !flag_ids.contains(flag) {
            bail!(
                "quest `{}` prerequisite flag `{flag}` is not declared",
                quest.id
            );
        }
    }
    for trust in &quest.prerequisites.trust {
        if !contact_ids.contains(&trust.contact) {
            bail!("quest `{}` trust prerequisite contact unknown", quest.id);
        }
        if trust.min_level == 0 || trust.min_level > 5 {
            bail!("quest `{}` trust prerequisite level out of range", quest.id);
        }
    }
    for objective in quest
        .objectives
        .iter()
        .chain(quest.optional_objectives.iter())
    {
        if let Some(filters) = &objective.filters {
            validate_filters(
                catalog,
                filters,
                &objective.kind,
                contact_ids,
                events,
                &quest.id,
            )?;
        }
    }
    for choice in &quest.choices {
        for effect in &choice.effects {
            if let Some(contact) = effect
                .contact
                .as_deref()
                .filter(|contact| !contact_ids.contains(*contact))
            {
                bail!(
                    "quest `{}` choice references unknown contact `{contact}`",
                    quest.id
                );
            }
            if let Some(flag) = effect
                .flag
                .as_deref()
                .filter(|flag| !flag_ids.contains(*flag))
            {
                bail!("quest `{}` choice sets undeclared flag `{flag}`", quest.id);
            }
            if let Some(reward) = &effect.reward {
                validate_reward_refs(catalog, reward, contact_ids, events, &quest.id)?;
            }
        }
    }
    if let Some(contact) = quest
        .contact_questline
        .as_deref()
        .filter(|contact| !contact_ids.contains(*contact))
    {
        bail!(
            "quest `{}` contact questline for unknown contact `{contact}`",
            quest.id
        );
    }
    for reward in &quest.rewards {
        validate_reward_refs(catalog, reward, contact_ids, events, &quest.id)?;
    }
    Ok(())
}

fn validate_filters(
    catalog: &Catalog,
    filters: &crate::content::quests::ObjectiveFilters,
    objective_kind: &str,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
    owner: &str,
) -> Result<()> {
    if let Some(venues) = &filters.venue {
        for venue in venues {
            if !VENUES.contains(&venue.as_str()) {
                bail!("quest `{owner}` filter has unknown venue `{venue}`");
            }
        }
    }
    if let Some(category) = filters
        .category
        .as_deref()
        .filter(|category| !catalog.categories.iter().any(|c| c.id == *category))
    {
        bail!("quest `{owner}` filter references missing category `{category}`");
    }
    if let Some(rarity) = filters
        .rarity
        .as_deref()
        .filter(|rarity| !catalog.rarities.iter().any(|r| r.id == *rarity))
    {
        bail!("quest `{owner}` filter references missing rarity `{rarity}`");
    }
    if let Some(base_id) = filters
        .base_id
        .as_deref()
        .filter(|base_id| !catalog.base_items.iter().any(|b| b.id == *base_id))
    {
        bail!("quest `{owner}` filter references missing base item `{base_id}`");
    }
    if let Some(sku) = filters
        .sku
        .as_deref()
        .filter(|sku| !catalog.skus.iter().any(|s| s.id == *sku))
    {
        bail!("quest `{owner}` filter references missing SKU `{sku}`");
    }
    if let Some(wear) = filters.wear.as_deref().filter(|wear| !WEARS.contains(wear)) {
        bail!("quest `{owner}` filter has unknown wear `{wear}`");
    }
    if let Some(edition) = filters
        .edition
        .as_deref()
        .filter(|edition| !EDITIONS.contains(edition))
    {
        bail!("quest `{owner}` filter has unknown edition `{edition}`");
    }
    if let Some(contact) = filters
        .contact
        .as_deref()
        .filter(|contact| !contact_ids.contains(*contact) && *contact != "trade_desk")
    {
        bail!("quest `{owner}` filter references unknown contact `{contact}`");
    }
    if let Some(kinds) = &filters.event_kinds {
        for kind in kinds {
            if !events.event_kinds.contains(kind) {
                bail!("quest `{owner}` filter references unknown event kind `{kind}`");
            }
        }
    }
    if let Some(source) = filters
        .source
        .as_deref()
        .filter(|source| !SOURCES.contains(source))
    {
        bail!("quest `{owner}` filter has unknown source `{source}`");
    }
    if let Some(quest_category) = filters
        .quest_category
        .as_deref()
        .filter(|category| !QUEST_CATEGORIES.contains(category))
    {
        bail!("quest `{owner}` filter has unknown quest category `{quest_category}`");
    }
    if let Some(kind) = filters
        .container_kind
        .as_deref()
        .filter(|kind| !CONTAINER_KINDS.contains(kind))
    {
        bail!("quest `{owner}` filter has unknown container kind `{kind}`");
    }
    if let Some(channel) = filters
        .article_channel
        .as_deref()
        .filter(|channel| !NEWS_CHANNELS.contains(channel))
    {
        bail!("quest `{owner}` filter has unknown article channel `{channel}`");
    }
    if filters.min_sticker_count.is_some_and(|count| count > 4) {
        bail!("quest `{owner}` sticker count filter exceeds four slots");
    }
    let max_float = u64::try_from(FLOAT_MICRO_MAX).unwrap_or(1_000_000);
    if let Some(min) = filters.min_float_micro
        && min > max_float
    {
        bail!("quest `{owner}` min_float_micro must not exceed 1000000 micro");
    }
    if let Some(max) = filters.max_float_micro
        && max > max_float
    {
        bail!("quest `{owner}` max_float_micro must not exceed 1000000 micro");
    }
    if let (Some(min), Some(max)) = (filters.min_float_micro, filters.max_float_micro)
        && min > max
    {
        bail!("quest `{owner}` min_float_micro must not exceed max_float_micro");
    }
    if filters.promo == Some(true) && objective_kind != "vault_purchase" {
        bail!(
            "quest `{owner}` promo filter is only valid on vault_purchase objectives"
        );
    }
    Ok(())
}

fn validate_reward_refs(
    catalog: &Catalog,
    reward: &crate::content::quests::Reward,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
    owner: &str,
) -> Result<()> {
    validate_reward_shape(reward, owner)?;
    match reward.kind.as_str() {
        "trust" | "unlock_contact" => {
            let contact = reward.contact.as_deref().expect("checked shape");
            if !contact_ids.contains(contact) {
                bail!("quest `{owner}` reward references unknown contact `{contact}`");
            }
        }
        "title" => {
            let title = reward.title_id.as_deref().expect("checked shape");
            if !events.title_ids.contains(title) {
                bail!("quest `{owner}` reward references missing title `{title}`");
            }
        }
        "loot" => {
            let loot = reward.loot.as_ref().expect("checked shape");
            if let Some(sku) = &loot.sku {
                if !catalog.skus.iter().any(|s| s.id == *sku) {
                    bail!("quest `{owner}` loot references missing SKU `{sku}`");
                }
            } else if let Some(base_id) = &loot.base_id {
                if !catalog.base_items.iter().any(|b| b.id == *base_id) {
                    bail!("quest `{owner}` loot references missing base item `{base_id}`");
                }
            } else {
                if let Some(category) = loot
                    .category
                    .as_deref()
                    .filter(|category| !catalog.categories.iter().any(|c| c.id == *category))
                {
                    bail!("quest `{owner}` loot references missing category `{category}`");
                }
                if let Some(rarity) = loot
                    .rarity
                    .as_deref()
                    .filter(|rarity| !catalog.rarities.iter().any(|r| r.id == *rarity))
                {
                    bail!("quest `{owner}` loot references missing rarity `{rarity}`");
                }
            }
        }
        _ => {}
    }
    Ok(())
}
