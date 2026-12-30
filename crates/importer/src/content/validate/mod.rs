//! Content validation: loads all seven `data/content/*.json` files plus the
//! catalog and enforces schema, references, vocabulary and count minimums.
//!
//! Used by `vault730-importer validate-content`, by `gen-content` before
//! writing, and by the negative tests in `tests/content_validation.rs`.

mod agent_identities;
mod common;
mod config;
mod contacts;
mod containers;
mod events;
mod firms;
mod office;
mod quests;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, bail};

pub use containers::validate_container_ev_ceilings;
pub use quests::validate_loot_value_bounds;

use crate::content::generate::ContentBundle;
use crate::model::Catalog;

/// Minimum total quest/contract definitions.
pub const MIN_TOTAL_QUESTS: usize = 200;
/// Minimum campaign quest definitions (incl. path variants).
pub const MIN_CAMPAIGN_QUESTS: usize = 60;
/// Minimum contact questline definitions (12 contacts × intro + 5 milestones).
pub const MIN_CONTACT_QUESTS: usize = 72;
/// Minimum weekly mission templates.
pub const MIN_WEEKLY: usize = 18;
/// Minimum daily contract templates.
pub const MIN_DAILY: usize = 24;
/// Minimum job board templates per path.
pub const MIN_JOBS_PER_PATH: usize = 6;
/// Minimum Armory challenges.
pub const MIN_ARMORY: usize = 12;
/// Minimum Legacy contracts.
pub const MIN_LEGACY: usize = 8;
/// Minimum campaign quests carrying at least one choice.
pub const MIN_CAMPAIGN_CHOICES: usize = 8;
/// The twelve required contact ids.
pub const REQUIRED_CONTACTS: [&str; 12] = [
    "mara_voss",
    "snipe_hale",
    "mina_park",
    "boris_volkov",
    "iris_chen",
    "nadia_reyes",
    "theo_ghost",
    "viktor_orlov",
    "cipher_nowak",
    "elias_ward",
    "hana_sato",
    "mira_okafor",
];
/// Minimum named bot firms.
pub const MIN_FIRMS: usize = 20;
/// Maximum named bot firms.
pub const MAX_FIRMS: usize = 40;

/// Aggregated counts reported by `validate-content` and CI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContentSummary {
    pub quests: QuestCounts,
    pub contacts: usize,
    pub perks: usize,
    pub paths: usize,
    pub world_events: usize,
    pub flash_events: usize,
    pub macro_events: usize,
    pub promo_campaigns: usize,
    pub boom_events: usize,
    pub news_channels: usize,
    pub wire_templates: usize,
    pub headline_templates: usize,
    pub rumors: usize,
    pub titles: usize,
    pub prediction_templates: usize,
    pub rival_challenges: usize,
    pub market_events: usize,
    pub office_themes: usize,
    pub office_items: usize,
    pub firms: BTreeMap<String, usize>,
    pub analysts: usize,
    pub league_divisions: usize,
    pub newsroom_authors: usize,
    pub external_flows: usize,
    pub campaign_quests_with_choices: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestCounts {
    pub total: usize,
    pub campaign: usize,
    pub contact: usize,
    pub weekly: usize,
    pub daily: usize,
    pub job: usize,
    pub armory: usize,
    pub legacy: usize,
}

/// Deserializes all seven content files from `content_dir`.
///
/// # Errors
///
/// Returns an error when a file is missing or fails to decode.
pub fn load_content(content_dir: &Path) -> Result<ContentBundle> {
    Ok(ContentBundle {
        config: load_one(content_dir, "config.json")?,
        contacts: load_one(content_dir, "contacts.json")?,
        quests: load_one(content_dir, "quests.json")?,
        events: load_one(content_dir, "events.json")?,
        office: load_one(content_dir, "office.json")?,
        firms: load_one(content_dir, "firms.json")?,
        agent_identities: load_one(content_dir, "agent_identities.json")?,
    })
}

fn load_one<T: serde::de::DeserializeOwned>(content_dir: &Path, name: &str) -> Result<T> {
    let path = content_dir.join(name);
    let text = std::fs::read_to_string(&path)
        .with_context(|| format!("failed to read content file `{}`", path.display()))?;
    serde_json::from_str(&text)
        .with_context(|| format!("failed to decode content file `{}`", path.display()))
}

/// Loads and validates `data/catalog.json` plus `data/content/*.json`.
///
/// # Errors
///
/// Returns the first violated invariant with a descriptive message.
pub fn validate_content_dir(data_dir: &Path) -> Result<ContentSummary> {
    let catalog = crate::validate::load_catalog(data_dir)?;
    let content_dir = data_dir.join("content");
    let bundle = load_content(&content_dir)?;
    let summary = validate_bundle(&catalog, &bundle)?;
    let pricebook_path = data_dir.join("pricebook.json");
    if pricebook_path.is_file() {
        let pricebook = crate::validate::load_pricebook_file(&pricebook_path)?;
        containers::validate_container_ev_ceilings(
            &catalog,
            &bundle.config.payload,
            Some(&pricebook),
        )?;
        let domain_crafting = containers::domain_crafting(&bundle.config.payload.crafting);
        quests::validate_loot_value_bounds(
            &catalog,
            &bundle.quests.payload,
            Some(&pricebook),
            &domain_crafting,
        )?;
    }
    Ok(summary)
}

/// Validates a typed content bundle against the catalog.
///
/// # Errors
///
/// Returns the first violated invariant with a descriptive message.
pub fn validate_bundle(catalog: &Catalog, bundle: &ContentBundle) -> Result<ContentSummary> {
    crate::validate::ensure_catalog_quality(catalog)?;
    agent_identities::validate(&bundle.agent_identities)?;
    config::validate(catalog, &bundle.config)?;
    containers::validate_container_ev_ceilings(catalog, &bundle.config.payload, None)?;
    let contact_ids = contacts::validate(&bundle.contacts)?;
    let events_ctx = events::validate(
        catalog,
        &bundle.events,
        &contact_ids,
        &bundle.config.payload,
    )?;
    let quest_ctx = quests::validate(catalog, &bundle.quests, &contact_ids, &events_ctx)?;
    let domain_crafting = containers::domain_crafting(&bundle.config.payload.crafting);
    quests::validate_loot_value_bounds(catalog, &bundle.quests.payload, None, &domain_crafting)?;
    office::validate(&bundle.office, &contact_ids, &events_ctx)?;
    firms::validate(catalog, &bundle.firms, &bundle.config)?;
    check_placeholder_coverage(bundle)?;
    Ok(build_summary(bundle, &quest_ctx))
}

/// Cross-checks the news placeholder vocabulary: every `{placeholder}` used in
/// any template (events wires/headlines/rumors/predictions/rival challenges,
/// firm voices, office guestbook) must be declared with a rendering rule, and
/// every declared entry must actually be used by at least one template.
fn check_placeholder_coverage(bundle: &ContentBundle) -> Result<()> {
    let mut used = BTreeSet::new();
    for template in &bundle.events.payload.news.wire_templates {
        used.extend(common::placeholders_in(&template.template));
    }
    for template in &bundle.events.payload.news.headline_templates {
        used.extend(common::placeholders_in(&template.template));
    }
    for rumor in &bundle.events.payload.rumors {
        for template in &rumor.headline_templates {
            used.extend(common::placeholders_in(template));
        }
    }
    for template in &bundle.events.payload.predictions {
        used.extend(common::placeholders_in(&template.question_template));
    }
    for line in bundle
        .firms
        .payload
        .voices
        .unboxing_wire
        .iter()
        .chain(bundle.firms.payload.voices.armory_wire.iter())
        .chain(bundle.firms.payload.voices.liquidation_wire.iter())
        .chain(bundle.firms.payload.voices.market_wire.iter())
    {
        used.extend(common::placeholders_in(line));
    }
    for template in &bundle.office.payload.guestbook.comment_templates {
        used.extend(common::placeholders_in(&template.template));
    }
    for challenge in &bundle.events.payload.rival_challenges {
        used.extend(common::placeholders_in(&challenge.description));
    }
    let declared: BTreeSet<String> = bundle
        .events
        .payload
        .news
        .placeholder_vocabulary
        .keys()
        .cloned()
        .collect();
    for token in &used {
        if !declared.contains(token) {
            bail!("template placeholder `{token}` is missing from news.placeholder_vocabulary");
        }
    }
    for token in &declared {
        if !used.contains(token) {
            bail!(
                "placeholder `{token}` is declared in news.placeholder_vocabulary but never used by any template"
            );
        }
    }
    Ok(())
}

fn build_summary(bundle: &ContentBundle, quests: &quests::QuestContext) -> ContentSummary {
    let mut firm_counts = BTreeMap::new();
    for firm in &bundle.firms.payload.firms {
        *firm_counts.entry(firm.archetype.clone()).or_insert(0) += 1;
    }
    ContentSummary {
        quests: QuestCounts {
            total: quests.counts.total,
            campaign: quests.counts.campaign,
            contact: quests.counts.contact,
            weekly: quests.counts.weekly,
            daily: quests.counts.daily,
            job: quests.counts.job,
            armory: quests.counts.armory,
            legacy: quests.counts.legacy,
        },
        contacts: bundle.contacts.payload.contacts.len(),
        perks: bundle
            .contacts
            .payload
            .contacts
            .iter()
            .map(|contact| contact.perks.len())
            .sum(),
        paths: bundle.quests.payload.paths.len(),
        world_events: bundle.events.payload.world_events.len(),
        flash_events: bundle.events.payload.flash_events.len(),
        macro_events: bundle.events.payload.macro_events.len(),
        promo_campaigns: bundle.events.payload.promo_campaigns.len(),
        boom_events: bundle.events.payload.boom_events.len(),
        news_channels: bundle.events.payload.news.channels.len(),
        wire_templates: bundle.events.payload.news.wire_templates.len(),
        headline_templates: bundle.events.payload.news.headline_templates.len(),
        rumors: bundle.events.payload.rumors.len(),
        titles: bundle.events.payload.titles.len(),
        prediction_templates: bundle.events.payload.predictions.len(),
        rival_challenges: bundle.events.payload.rival_challenges.len(),
        market_events: bundle.events.payload.tournament_events.len()
            + bundle.events.payload.regulatory_events.len()
            + bundle.events.payload.narrative_events.len(),
        office_themes: bundle.office.payload.themes.len(),
        office_items: bundle.office.payload.furniture.len() + bundle.office.payload.decor.len(),
        firms: firm_counts,
        analysts: bundle.firms.payload.analysts.len(),
        league_divisions: bundle.firms.payload.league_divisions.len(),
        newsroom_authors: bundle.firms.payload.newsroom_authors.len(),
        external_flows: bundle.firms.payload.external_flows.casual.len()
            + bundle.firms.payload.external_flows.standard.len()
            + bundle.firms.payload.external_flows.hardcore.len(),
        campaign_quests_with_choices: quests.campaign_quests_with_choices,
    }
}
