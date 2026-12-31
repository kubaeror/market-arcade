//! Validation for `data/content/firms.json`.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::config::Config;
use crate::content::firms::Firms;
use crate::content::{ContentEnvelope, FIRM_ARCHETYPES, NEWS_CHANNELS, PATHS};
use crate::model::Catalog;

use super::common::{
    MAX_BIO_LEN, MAX_TAGLINE_LEN, MAX_TEMPLATE_LEN, check_envelope, check_text, is_hex_color,
    is_safe_id, unique_ids,
};
use super::{MAX_FIRMS, MIN_FIRMS};

const RISK_PROFILES: [&str; 3] = ["conservative", "balanced", "aggressive"];
const ANALYST_STYLES: [&str; 5] = ["bullish", "bearish", "neutral", "value", "momentum"];
const REWARD_TIERS: [&str; 4] = ["champion", "top25", "promotion", "participation"];
const FLOW_KINDS: [&str; 5] = [
    "wholesale_supply",
    "bot_income",
    "casual_drops",
    "house_recapitalization",
    "external_demand",
];
const FLOW_TARGETS: [&str; 3] = ["house", "bots", "casual"];

/// Validates the firms payload against the catalog, config and events.
pub(crate) fn validate(
    catalog: &Catalog,
    envelope: &ContentEnvelope<Firms>,
    config: &ContentEnvelope<Config>,
) -> Result<()> {
    check_envelope(envelope, "firms.json")?;
    let firms = &envelope.payload;
    check_text(&firms.note, "firms.note", 400)?;
    let archetype_ids = check_archetypes(firms)?;
    check_bot_counts(config, &archetype_ids)?;
    let firm_ids = check_firms(
        catalog,
        firms,
        &archetype_ids,
        config.payload.bots.capital_tiers.len(),
    )?;
    check_rival_pools(firms, &firm_ids)?;
    check_analysts(catalog, firms)?;
    check_league_divisions(config, firms)?;
    check_authors_voices_flows(catalog, firms)?;
    Ok(())
}

fn check_archetypes(firms: &Firms) -> Result<BTreeSet<String>> {
    let archetype_ids = unique_ids(
        firms
            .archetypes
            .iter()
            .map(|archetype| archetype.id.as_str()),
        "archetype",
    )?;
    for archetype in FIRM_ARCHETYPES {
        if !archetype_ids.contains(archetype) {
            bail!("missing firm archetype `{archetype}`");
        }
    }
    for archetype in &firms.archetypes {
        check_text(&archetype.name, "archetype name", 60)?;
        check_text(&archetype.description, "archetype description", 240)?;
        check_text(&archetype.typical_behavior, "archetype behavior", 320)?;
    }
    Ok(archetype_ids)
}

fn check_bot_counts(
    config: &ContentEnvelope<Config>,
    archetype_ids: &BTreeSet<String>,
) -> Result<()> {
    for counts in config.payload.bots.counts.values() {
        for archetype in counts.keys() {
            if !archetype_ids.contains(archetype) {
                bail!("config bots.counts references unknown archetype `{archetype}`");
            }
        }
    }
    Ok(())
}

fn check_firms(
    catalog: &Catalog,
    firms: &Firms,
    archetype_ids: &BTreeSet<String>,
    tier_count: usize,
) -> Result<BTreeSet<String>> {
    if !(MIN_FIRMS..=MAX_FIRMS).contains(&firms.firms.len()) {
        bail!(
            "firms must define {MIN_FIRMS}..={MAX_FIRMS} named firms, found {}",
            firms.firms.len()
        );
    }
    let firm_ids = unique_ids(firms.firms.iter().map(|firm| firm.id.as_str()), "firm")?;
    for firm in &firms.firms {
        check_text(&firm.name, "firm name", 60)?;
        check_text(&firm.tagline, "firm tagline", MAX_TAGLINE_LEN)?;
        check_text(&firm.bio, "firm bio", MAX_BIO_LEN)?;
        if firm.initials.chars().count() > 4 {
            bail!("firm `{}` initials too long", firm.id);
        }
        if !is_hex_color(&firm.avatar_color) {
            bail!("firm `{}` avatar color must be #rrggbb", firm.id);
        }
        if !archetype_ids.contains(&firm.archetype) {
            bail!(
                "firm `{}` has unknown archetype `{}`",
                firm.id,
                firm.archetype
            );
        }
        for category in &firm.home_categories {
            if !catalog.categories.iter().any(|c| c.id == *category) {
                bail!(
                    "firm `{}` references missing category `{category}`",
                    firm.id
                );
            }
        }
        if !RISK_PROFILES.contains(&firm.risk_profile.as_str()) {
            bail!("firm `{}` has unknown risk profile", firm.id);
        }
        if firm.capital_tier == 0 || usize::from(firm.capital_tier) > tier_count {
            bail!("firm `{}` capital tier out of range", firm.id);
        }
        check_text(&firm.voice_tone, "firm voice tone", 24)?;
    }
    Ok(firm_ids)
}

fn check_rival_pools(firms: &Firms, firm_ids: &BTreeSet<String>) -> Result<()> {
    let mut seen_pools = BTreeSet::new();
    for pool in &firms.rival_pools {
        if !PATHS.contains(&pool.path.as_str()) {
            bail!("rival pool has unknown path `{}`", pool.path);
        }
        if !(1..=3).contains(&pool.tier) {
            bail!("rival pool tier must be 1..=3");
        }
        if !seen_pools.insert((pool.path.clone(), pool.tier)) {
            bail!("duplicate rival pool {} tier {}", pool.path, pool.tier);
        }
        if pool.candidate_ids.is_empty() {
            bail!(
                "rival pool {} tier {} has no candidates",
                pool.path,
                pool.tier
            );
        }
        for candidate in &pool.candidate_ids {
            if !firm_ids.contains(candidate) {
                bail!("rival pool references unknown firm `{candidate}`");
            }
        }
    }
    if seen_pools.len() != PATHS.len() * 3 {
        bail!("rival pools must cover all four paths and three tiers");
    }
    Ok(())
}

fn check_analysts(catalog: &Catalog, firms: &Firms) -> Result<()> {
    if firms.analysts.len() < 4 {
        bail!("firms must define at least four analysts");
    }
    unique_ids(firms.analysts.iter().map(|a| a.id.as_str()), "analyst")?;
    for analyst in &firms.analysts {
        if !is_safe_id(&analyst.id) {
            bail!("analyst id `{}` is not safe", analyst.id);
        }
        if analyst.initials.chars().count() > 4 {
            bail!("analyst `{}` initials too long", analyst.id);
        }
        check_text(&analyst.name, "analyst name", 60)?;
        check_text(&analyst.tagline, "analyst tagline", MAX_TAGLINE_LEN)?;
        if !ANALYST_STYLES.contains(&analyst.style.as_str()) {
            bail!("analyst `{}` has unknown style", analyst.id);
        }
        for category in &analyst.home_categories {
            if !catalog.categories.iter().any(|c| c.id == *category) {
                bail!("analyst `{}` references missing category", analyst.id);
            }
        }
        if !is_hex_color(&analyst.avatar_color) {
            bail!("analyst `{}` avatar color must be #rrggbb", analyst.id);
        }
    }
    Ok(())
}

fn check_league_divisions(config: &ContentEnvelope<Config>, firms: &Firms) -> Result<()> {
    if firms.league_divisions.len() != 6 {
        bail!("firms must define six league divisions");
    }
    unique_ids(
        firms
            .league_divisions
            .iter()
            .map(|division| division.id.as_str()),
        "league division",
    )?;
    for division in &firms.league_divisions {
        if !is_safe_id(&division.id) {
            bail!("league division id `{}` is not safe", division.id);
        }
        let config_division = config
            .payload
            .leagues
            .divisions
            .iter()
            .find(|d| d.id == division.id)
            .ok_or_else(|| {
                anyhow::anyhow!("league division `{}` missing from config", division.id)
            })?;
        if u32::from(division.order) != config_division.order {
            bail!(
                "league division `{}` order disagrees with config",
                division.id
            );
        }
        check_text(&division.name, "division name", 40)?;
        if !is_hex_color(&division.color) {
            bail!("division `{}` color must be #rrggbb", division.id);
        }
        let (min, max) = (
            config.payload.leagues.cohort_size_range[0],
            config.payload.leagues.cohort_size_range[1],
        );
        if u16::from(division.cohort_min) != min || u16::from(division.cohort_max) != max {
            bail!(
                "division `{}` cohort sizes disagree with config",
                division.id
            );
        }
        for reward in &division.reward_table {
            if !REWARD_TIERS.contains(&reward.tier.as_str()) {
                bail!("division `{}` has unknown reward tier", division.id);
            }
            for text in &reward.rewards {
                check_text(text, "division reward text", 80)?;
            }
        }
    }
    Ok(())
}

fn check_authors_voices_flows(catalog: &Catalog, firms: &Firms) -> Result<()> {
    if firms.newsroom_authors.len() < 4 {
        bail!("firms must define at least four newsroom authors");
    }
    unique_ids(
        firms
            .newsroom_authors
            .iter()
            .map(|author| author.id.as_str()),
        "newsroom author",
    )?;
    for author in &firms.newsroom_authors {
        if !is_safe_id(&author.id) {
            bail!("author id `{}` is not safe", author.id);
        }
        check_text(&author.name, "author name", 60)?;
        if author.initials.chars().count() > 4 {
            bail!("author `{}` initials too long", author.id);
        }
        if !is_hex_color(&author.avatar_color) {
            bail!("author `{}` avatar color must be #rrggbb", author.id);
        }
        if !NEWS_CHANNELS.contains(&author.desk.as_str()) {
            bail!("author `{}` has unknown desk `{}`", author.id, author.desk);
        }
    }
    for (channel, lines) in [
        ("unboxing_wire", &firms.voices.unboxing_wire),
        ("armory_wire", &firms.voices.armory_wire),
        ("liquidation_wire", &firms.voices.liquidation_wire),
        ("market_wire", &firms.voices.market_wire),
    ] {
        if lines.len() < 3 {
            bail!("voice channel `{channel}` needs at least three snippets");
        }
        for line in lines {
            check_text(line, "voice snippet", MAX_TEMPLATE_LEN)?;
        }
    }
    unique_ids(
        firms
            .external_flows
            .casual
            .iter()
            .chain(firms.external_flows.standard.iter())
            .chain(firms.external_flows.hardcore.iter())
            .map(|flow| flow.id.as_str()),
        "external flow",
    )?;
    for (difficulty, flows) in [
        ("casual", &firms.external_flows.casual),
        ("standard", &firms.external_flows.standard),
        ("hardcore", &firms.external_flows.hardcore),
    ] {
        if flows.len() < 4 {
            bail!("external flows for `{difficulty}` need at least four entries");
        }
        for flow in flows {
            if !is_safe_id(&flow.id) {
                bail!("external flow id `{}` is not safe", flow.id);
            }
            if !FLOW_KINDS.contains(&flow.kind.as_str()) {
                bail!("external flow `{}` has unknown kind", flow.id);
            }
            if !FLOW_TARGETS.contains(&flow.target.as_str()) {
                bail!("external flow `{}` has unknown target", flow.id);
            }
            if flow.cadence_ms == 0
                || flow.amount_range_cents.len() != 2
                || flow.amount_range_cents[0] <= 0
                || flow.amount_range_cents[0] >= flow.amount_range_cents[1]
            {
                bail!("external flow `{}` has invalid cadence or range", flow.id);
            }
            for category in &flow.categories {
                if !catalog.categories.iter().any(|c| c.id == *category) {
                    bail!("external flow `{}` references missing category", flow.id);
                }
            }
            check_text(&flow.description, "external flow description", 240)?;
        }
    }
    Ok(())
}
