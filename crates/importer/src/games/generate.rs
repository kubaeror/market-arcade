//! Deterministic games artifact generation and shared economic verification.
//!
//! Every case's expected intrinsic value is recomputed from the committed
//! catalog, usable `PriceBook` live-listing medians and engine float/pattern
//! valuation rules (passing `config.crafting`). Any drift between the blueprint
//! and recomputation fails loudly; no seed-price or suggested-price fallback is
//! ever used.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use domain::catalog::{BaseItem, Catalog};
use domain::content::config::GameConfig;
use domain::content::{CONTENT_FILES, ContentBundle, parse_content};
use domain::games::{
    EventTagPolicy, GAME_EVENT_MIN_DURATION_MS, GAME_RARITY_TIERS, GAME_STANDARD_TOP_CHANCE_BPS,
    GameCaseFamily, GameTitleDef, GamesArtifact, PRICE_BASIS_LIVE_MEDIAN, PoolType,
    event_tag_policy, validate_games_artifact, validate_games_catalog_refs,
    validate_games_event_tags,
};
use domain::pricebook::{PriceBook, validate_pricebook};
use engine::catalog_index::CatalogIndex;
use engine::games::value::{expected_intrinsic_sku_value_cents, usable_pricebook_reference_cents};
use engine::world_events::{EventsContent, parse_events_content};

use crate::games::blueprint::{GamesBlueprint, load_blueprint};
use crate::games::docs::render_games_doc;
use crate::games::progression::progression_definitions;

/// Deterministic summary returned by generation and validation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GamesValidationSummary {
    /// Total game cases (100).
    pub cases: usize,
    /// Percentage-based cases (chance/coinflip/ultra families; 56).
    pub percentage_bases: usize,
    /// Case counts by family wire string.
    pub families: BTreeMap<String, usize>,
    /// Case counts by case rarity tier.
    pub rarities: BTreeMap<String, usize>,
    /// Case counts by pool type.
    pub pool_types: BTreeMap<String, usize>,
    /// Season count (4).
    pub seasons: usize,
    /// Game-owned cosmetic title/badge count (42).
    pub game_titles: usize,
    /// Arcade Pass tier count (10).
    pub pass_tiers: usize,
    /// Season mission count (20).
    pub missions: usize,
    /// Lifetime achievement count (12).
    pub achievements: usize,
    /// Distinct SKU count across all drop tables (890).
    pub distinct_skus: usize,
    /// Minimum case purchase price in cents.
    pub min_price_cents: i64,
    /// Maximum case purchase price in cents.
    pub max_price_cents: i64,
    /// Minimum computed RTP in basis points.
    pub min_rtp_bps: i64,
    /// Maximum computed RTP in basis points.
    pub max_rtp_bps: i64,
}

/// Generates the full games artifact from blueprint, catalog, `PriceBook`,
/// config and event policy, recomputing and verifying every economic field.
///
/// # Errors
///
/// Returns an error when the blueprint drifts from recomputed expected values,
/// price/EV/RTP/top-chance rules, catalog references, event tags, `PriceBook`
/// usability/live-listing rules or progression references.
#[allow(clippy::too_many_lines)]
pub fn generate_games_artifact(
    catalog: &Catalog,
    pricebook: &PriceBook,
    blueprint: &GamesBlueprint,
    config: &GameConfig,
    events_policy: &EventTagPolicy,
) -> Result<(GamesArtifact, GamesValidationSummary)> {
    let (game_titles, pass_tiers, missions, achievements) =
        progression_definitions(&blueprint.seasons);
    let artifact = GamesArtifact {
        schema_version: blueprint.schema_version,
        games_version: blueprint.games_version.clone(),
        generated_at: blueprint.generated_at.clone(),
        seasons: blueprint.seasons.clone(),
        game_titles,
        pass_tiers,
        missions,
        achievements,
        cases: blueprint.cases.clone(),
    };
    let summary = verify_games_artifact_with_refs(
        &artifact,
        catalog,
        pricebook,
        config,
        events_policy,
        "generated games artifact",
    )?;
    Ok((artifact, summary))
}

/// Generates and writes `data_dir/games.json` and `docs_dir/GAMES.md`.
///
/// Never writes catalog, content or pricebook files.
///
/// # Errors
///
/// Returns an error if inputs fail to load/validate, recomputation fails, or a
/// target file cannot be written.
pub fn write_games_outputs(
    data_dir: &Path,
    docs_dir: &Path,
    blueprint_path: Option<&Path>,
) -> Result<GamesValidationSummary> {
    let blueprint = load_blueprint(blueprint_path)?;
    let catalog = crate::validate::load_catalog(data_dir)?;
    let pricebook = crate::validate::load_pricebook_file(&data_dir.join("pricebook.json"))?;
    let (content, events_policy) = load_games_content(data_dir)?;
    let (artifact, summary) = generate_games_artifact(
        &catalog,
        &pricebook,
        &blueprint,
        &content.config,
        &events_policy,
    )?;

    let json = serde_json::to_string_pretty(&artifact)
        .context("failed to serialize generated games artifact")?;
    let doc = render_games_doc(&artifact, &summary);
    std::fs::create_dir_all(data_dir)
        .with_context(|| format!("failed to create data dir `{}`", data_dir.display()))?;
    std::fs::create_dir_all(docs_dir)
        .with_context(|| format!("failed to create docs dir `{}`", docs_dir.display()))?;
    let games_path = data_dir.join("games.json");
    let docs_path = docs_dir.join("GAMES.md");
    std::fs::write(&games_path, format!("{json}\n"))
        .with_context(|| format!("failed to write `{}`", games_path.display()))?;
    std::fs::write(&docs_path, doc)
        .with_context(|| format!("failed to write `{}`", docs_path.display()))?;
    Ok(summary)
}

/// Loads the domain content bundle and extracts the games event tag policy.
///
/// Also runs the engine's typed `parse_events_content` and verifies every
/// allowed long-lived tag survived typed parsing with its minimum duration.
///
/// # Errors
///
/// Returns an error when content files are missing/malformed or the typed
/// events document disagrees with the long-lived event tag policy.
pub(crate) fn load_games_content(data_dir: &Path) -> Result<(ContentBundle, EventTagPolicy)> {
    let content_dir = data_dir.join("content");
    let mut documents = BTreeMap::new();
    for stem in CONTENT_FILES {
        let path = content_dir.join(format!("{stem}.json"));
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("failed to read content file `{}`", path.display()))?;
        documents.insert(stem.to_string(), text);
    }
    let content = parse_content(&documents).with_context(|| {
        format!(
            "failed to parse content pack `{}` for games generation",
            content_dir.display()
        )
    })?;
    let events_raw = content.raw("events").ok_or_else(|| {
        anyhow!(
            "content pack `{}` is missing `events` for games event tags",
            content_dir.display()
        )
    })?;
    let parsed_events = parse_events_content(events_raw);
    let policy = event_tag_policy(&content).map_err(|err| {
        anyhow!(
            "failed to derive games event tag policy from `{}`: {err}",
            content_dir.display()
        )
    })?;
    verify_parsed_events(&parsed_events, &policy, &content_dir)?;
    Ok((content, policy))
}

fn verify_parsed_events(
    parsed: &EventsContent,
    policy: &EventTagPolicy,
    content_dir: &Path,
) -> Result<()> {
    for (tag, minimum_ms) in &policy.allowed {
        let Some((prefix, kind)) = tag.split_once(':') else {
            bail!("event tag policy contains malformed tag `{tag}`");
        };
        let found = match prefix {
            "world_event" => parsed
                .world_events
                .iter()
                .any(|event| event.kind == kind && event.duration_ms >= *minimum_ms),
            "boom" => parsed.boom_events.iter().any(|event| {
                event.kind == kind
                    && event.duration_range_ms.first().copied().unwrap_or(0) >= *minimum_ms
            }),
            _ => false,
        };
        if !found {
            bail!(
                "events content `{}` long-lived tag `{tag}` (minimum {minimum_ms}ms, at least {GAME_EVENT_MIN_DURATION_MS}ms) failed typed parsing or is missing",
                content_dir.display()
            );
        }
    }
    Ok(())
}

/// Validates a decoded artifact against all catalog/`PriceBook`/content/economic
/// references and returns its summary.
pub(crate) fn verify_games_artifact_with_refs(
    artifact: &GamesArtifact,
    catalog: &Catalog,
    pricebook: &PriceBook,
    config: &GameConfig,
    events_policy: &EventTagPolicy,
    label: &str,
) -> Result<GamesValidationSummary> {
    validate_games_artifact(artifact)
        .map_err(|err| anyhow!("{label} failed domain validation: {err}"))?;
    validate_games_event_tags(artifact, events_policy)
        .map_err(|err| anyhow!("{label} failed event tag validation: {err}"))?;
    validate_games_catalog_refs(artifact, catalog)
        .map_err(|err| anyhow!("{label} failed catalog reference validation: {err}"))?;
    validate_pricebook(pricebook).map_err(|err| anyhow!("pricebook failed validation: {err}"))?;
    verify_progression_refs(artifact, label)?;
    verify_economics_and_summary(artifact, catalog, pricebook, config, label)
}

fn verify_progression_refs(artifact: &GamesArtifact, label: &str) -> Result<()> {
    let title_ids: BTreeSet<&str> = artifact
        .game_titles
        .iter()
        .map(|title| title.id.as_str())
        .collect();
    if title_ids.len() != artifact.game_titles.len() {
        bail!("{label} contains duplicate game title ids");
    }
    for title in &artifact.game_titles {
        verify_title_ref(title, label)?;
    }
    for tier in &artifact.pass_tiers {
        if !title_ids.contains(tier.title_id.as_str()) {
            bail!(
                "{label} pass tier {} references unknown title_id `{}`",
                tier.tier,
                tier.title_id
            );
        }
    }
    for mission in &artifact.missions {
        if !title_ids.contains(mission.title_id.as_str()) {
            bail!(
                "{label} mission `{}` references unknown title_id `{}`",
                mission.id,
                mission.title_id
            );
        }
    }
    for achievement in &artifact.achievements {
        if !title_ids.contains(achievement.title_id.as_str()) {
            bail!(
                "{label} achievement `{}` references unknown title_id `{}`",
                achievement.id,
                achievement.title_id
            );
        }
    }
    Ok(())
}

fn verify_title_ref(title: &GameTitleDef, label: &str) -> Result<()> {
    if title.id.is_empty() {
        bail!("{label} contains a game title with an empty id");
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn verify_economics_and_summary(
    artifact: &GamesArtifact,
    catalog: &Catalog,
    pricebook: &PriceBook,
    config: &GameConfig,
    label: &str,
) -> Result<GamesValidationSummary> {
    let index = CatalogIndex::from_catalog(catalog);
    let bases: BTreeMap<&str, &BaseItem> = catalog
        .base_items
        .iter()
        .map(|base| (base.id.as_str(), base))
        .collect();
    let ensure_not_souvenir_only = |context: &str, field: &str, sku_id: &str| -> Result<()> {
        if let Some(meta) = index.sku(sku_id)
            && bases
                .get(meta.base_id.as_str())
                .is_some_and(|base| base.souvenir_only)
        {
            bail!(
                "{context} {field} sku `{sku_id}` is a souvenir-only sticker excluded from game pools"
            );
        }
        Ok(())
    };
    let mut value_cache: BTreeMap<String, i64> = BTreeMap::new();
    let mut distinct_skus = BTreeSet::new();
    let mut families: BTreeMap<String, usize> = GameCaseFamily::ALL
        .iter()
        .map(|family| (family.as_str().to_owned(), 0_usize))
        .collect();
    let mut rarities: BTreeMap<String, usize> = GAME_RARITY_TIERS
        .iter()
        .map(|rarity| (rarity.as_str().to_owned(), 0_usize))
        .collect();
    let mut pool_types: BTreeMap<String, usize> = PoolType::ALL
        .iter()
        .map(|pool_type| (pool_type.as_str().to_owned(), 0_usize))
        .collect();
    let mut percentage_bases = 0_usize;
    let mut min_price_cents = i64::MAX;
    let mut max_price_cents = i64::MIN;
    let mut min_rtp_bps = i64::MAX;
    let mut max_rtp_bps = i64::MIN;

    for case in &artifact.cases {
        let context = format!("{label} case `{}`", case.id);
        if case.price_basis != PRICE_BASIS_LIVE_MEDIAN {
            bail!(
                "{context} price_basis is `{}`, expected `{PRICE_BASIS_LIVE_MEDIAN}`",
                case.price_basis
            );
        }
        let mut weighted_sum = 0_i128;
        let mut top_chance_sum = 0_i128;
        let mut top_values = Vec::new();
        let mut non_top_values = Vec::new();
        for entry in &case.drop_table {
            distinct_skus.insert(entry.sku.clone());
            ensure_not_souvenir_only(&context, "drop_table", &entry.sku)?;
            let meta = index.sku(&entry.sku).ok_or_else(|| {
                anyhow!(
                    "{context} drop_table sku `{}` is missing from the catalog",
                    entry.sku
                )
            })?;
            let reference = usable_pricebook_reference_cents(pricebook, meta).ok_or_else(|| {
                anyhow!(
                    "{context} drop_table sku `{}` has no usable PriceBook live-listing reference (requires live_listing, quantity > 0, positive median_price_cents)",
                    entry.sku
                )
            })?;
            let value = if let Some(cached) = value_cache.get(entry.sku.as_str()) {
                *cached
            } else {
                let value = expected_intrinsic_sku_value_cents(
                    &index,
                    &config.crafting,
                    &entry.sku,
                    reference,
                )
                .map_err(|err| {
                    anyhow!(
                        "{context} failed expected intrinsic valuation for sku `{}`: {err}",
                        entry.sku
                    )
                })?;
                value_cache.insert(entry.sku.clone(), value);
                value
            };
            weighted_sum += i128::from(entry.probability_bps) * i128::from(value);
            if entry.is_top_tier {
                top_chance_sum += i128::from(entry.probability_bps);
                top_values.push(value);
            } else {
                non_top_values.push(value);
            }
        }
        for hero_sku in &case.theme.hero_skus {
            ensure_not_souvenir_only(&context, "theme.hero_skus", hero_sku)?;
            let meta = index.sku(hero_sku).ok_or_else(|| {
                anyhow!("{context} theme.hero_skus sku `{hero_sku}` is missing from the catalog")
            })?;
            if usable_pricebook_reference_cents(pricebook, meta).is_none() {
                bail!(
                    "{context} theme.hero_skus sku `{hero_sku}` has no usable PriceBook live-listing reference"
                );
            }
        }

        let reference_ev = i64::try_from(weighted_sum / 10_000)
            .map_err(|_| anyhow!("{context} reference EV exceeds i64"))?;
        if case.reference_ev_cents != reference_ev {
            bail!(
                "{context} reference_ev_cents is {}, expected recomputed floor(sum(probability_bps * expected_value_cents) / 10000) = {reference_ev}",
                case.reference_ev_cents
            );
        }
        let numerator = i128::from(reference_ev)
            .checked_mul(10_000)
            .ok_or_else(|| anyhow!("{context} RTP arithmetic overflow"))?;
        let target = i128::from(case.target_rtp_bps);
        if target <= 0 {
            bail!("{context} target_rtp_bps must be positive");
        }
        let expected_price = i64::try_from((numerator + target - 1) / target)
            .map_err(|_| anyhow!("{context} price exceeds i64"))?;
        if case.price_cents != expected_price {
            bail!(
                "{context} price_cents is {}, expected recomputed ceil(reference_ev_cents * 10000 / target_rtp_bps) = {expected_price}",
                case.price_cents
            );
        }
        if case.price_cents < reference_ev {
            bail!(
                "{context} price_cents {} must be >= reference_ev_cents {reference_ev}",
                case.price_cents
            );
        }
        let computed_rtp = i64::try_from(numerator / i128::from(case.price_cents))
            .map_err(|_| anyhow!("{context} RTP exceeds i64"))?;
        if case.computed_rtp_bps != computed_rtp {
            bail!(
                "{context} computed_rtp_bps is {}, expected recomputed floor(reference_ev_cents * 10000 / price_cents) = {computed_rtp}",
                case.computed_rtp_bps
            );
        }
        if i128::from(case.top_chance_bps) != top_chance_sum {
            bail!(
                "{context} top_chance_bps is {}, expected top-tier probability sum {top_chance_sum}",
                case.top_chance_bps
            );
        }
        match case.family {
            GameCaseFamily::Coinflip50_50 => {
                if case.drop_table.len() != 2
                    || case
                        .drop_table
                        .iter()
                        .any(|entry| entry.probability_bps != 5_000)
                {
                    bail!(
                        "{context} coinflip_50_50 drop_table must have exactly 2 entries of 5000 bps each"
                    );
                }
                if top_chance_sum != 5_000 {
                    bail!(
                        "{context} coinflip_50_50 top-tier probability sum is {top_chance_sum}, expected 5000"
                    );
                }
            }
            GameCaseFamily::Chance1 => require_top_sum(&context, top_chance_sum, 100)?,
            GameCaseFamily::Chance5 => require_top_sum(&context, top_chance_sum, 500)?,
            GameCaseFamily::Chance10 => require_top_sum(&context, top_chance_sum, 1_000)?,
            GameCaseFamily::Ultra0_1 => require_top_sum(&context, top_chance_sum, 10)?,
            GameCaseFamily::Standard | GameCaseFamily::Seasonal => {
                let expected = GAME_STANDARD_TOP_CHANCE_BPS
                    .iter()
                    .find(|(rarity, _)| *rarity == case.rarity)
                    .map(|(_, bps)| *bps)
                    .ok_or_else(|| {
                        anyhow!(
                            "{context} has no standard/seasonal top-chance mapping for rarity `{}`",
                            case.rarity.as_str()
                        )
                    })?;
                if top_chance_sum != i128::from(expected) || case.top_chance_bps != expected {
                    bail!(
                        "{context} {} rarity top_chance_bps is {top_chance_sum}, expected {expected} bps for {}",
                        case.family.as_str(),
                        case.rarity.as_str()
                    );
                }
            }
        }
        let min_top = top_values
            .iter()
            .copied()
            .min()
            .ok_or_else(|| anyhow!("{context} requires at least one top-tier entry"))?;
        if let Some(max_non_top) = non_top_values.iter().copied().max()
            && min_top <= max_non_top
        {
            bail!(
                "{context} top-tier entries must have strictly higher expected intrinsic value than non-top entries (top min {min_top} <= non-top max {max_non_top})"
            );
        }

        *families
            .get_mut(case.family.as_str())
            .expect("family summary key") += 1;
        *rarities
            .get_mut(case.rarity.as_str())
            .expect("rarity summary key") += 1;
        *pool_types
            .get_mut(case.pool_type.as_str())
            .expect("pool summary key") += 1;
        if !matches!(
            case.family,
            GameCaseFamily::Standard | GameCaseFamily::Seasonal
        ) {
            percentage_bases += 1;
        }
        min_price_cents = min_price_cents.min(case.price_cents);
        max_price_cents = max_price_cents.max(case.price_cents);
        min_rtp_bps = min_rtp_bps.min(case.computed_rtp_bps);
        max_rtp_bps = max_rtp_bps.max(case.computed_rtp_bps);
    }

    Ok(GamesValidationSummary {
        cases: artifact.cases.len(),
        percentage_bases,
        families,
        rarities,
        pool_types,
        seasons: artifact.seasons.len(),
        game_titles: artifact.game_titles.len(),
        pass_tiers: artifact.pass_tiers.len(),
        missions: artifact.missions.len(),
        achievements: artifact.achievements.len(),
        distinct_skus: distinct_skus.len(),
        min_price_cents: if artifact.cases.is_empty() {
            0
        } else {
            min_price_cents
        },
        max_price_cents: if artifact.cases.is_empty() {
            0
        } else {
            max_price_cents
        },
        min_rtp_bps: if artifact.cases.is_empty() {
            0
        } else {
            min_rtp_bps
        },
        max_rtp_bps: if artifact.cases.is_empty() {
            0
        } else {
            max_rtp_bps
        },
    })
}

fn require_top_sum(context: &str, actual: i128, expected: i128) -> Result<()> {
    if actual != expected {
        bail!("{context} top-tier probability sum is {actual} bps, expected {expected}");
    }
    Ok(())
}
