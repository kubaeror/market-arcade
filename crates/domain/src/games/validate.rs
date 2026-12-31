//! Structural, economic and catalog-reference validators for the games artifact.

use std::collections::{BTreeMap, BTreeSet};

use crate::catalog::{BaseItem, Catalog, Sku};
use crate::error::DomainError;

use super::event_tags::validate_event_tag_grammar;
use super::progression::validate_progression;
use super::types::{
    BPS_DENOMINATOR, ELIGIBLE_GAME_CATEGORIES, EXPECTED_FAMILY_COUNTS,
    EXPECTED_STANDARD_POOL_COUNTS, GAME_CASE_COUNT, GAME_CASE_DROP_MAX_ENTRIES, GAME_EVENT_TAG_MAX,
    GAME_EVENT_TAGS_PER_SEASON_MAX, GAME_MAX_CASE_TAGS, GAME_MAX_DESCRIPTION_CHARS,
    GAME_MAX_HERO_SKUS, GAME_MAX_ID_CHARS, GAME_MAX_NAME_CHARS, GAME_MAX_SKU_CHARS,
    GAME_MAX_TAG_CHARS, GAME_MAX_THEME_FIELD_CHARS, GAME_MIN_ALWAYS_PURCHASABLE, GAME_RARITY_TIERS,
    GAME_SEASON_COUNT, GAME_SEASONAL_CASES_PER_SEASON, GAME_STANDARD_TOP_CHANCE_BPS,
    GAMES_SCHEMA_VERSION, GAMES_VERSION, GameCaseDef, GameCaseFamily, GameCaseRarity,
    GamesArtifact, PRICE_BASIS_LIVE_MEDIAN, PoolType, RTP_MAX_BPS, RTP_MIN_BPS, SeasonDef,
    TARGET_RTP_BPS,
};

/// Validates all structural, economic, season/event and progression invariants
/// of a games artifact without consulting the catalog.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] with a deterministic message naming the
/// failing case id/field, or [`DomainError::Arithmetic`] if checked math fails.
#[allow(clippy::too_many_lines)]
pub fn validate_games_artifact(artifact: &GamesArtifact) -> Result<(), DomainError> {
    validate_games_header(artifact)?;
    let season_ids = validate_seasons(&artifact.seasons)?;

    if artifact.cases.len() != GAME_CASE_COUNT {
        return Err(DomainError::Validation(format!(
            "games artifact case count is {}, expected {GAME_CASE_COUNT}",
            artifact.cases.len()
        )));
    }
    validate_case_ids_and_names(&artifact.cases)?;

    let mut family_counts = [0_usize; GameCaseFamily::ALL.len()];
    let mut rarity_counts = [[0_usize; GameCaseRarity::ALL.len()]; GameCaseFamily::ALL.len()];
    let mut standard_pool_counts = [0_usize; PoolType::ALL.len()];
    for case in &artifact.cases {
        family_counts[case.family.index()] += 1;
        rarity_counts[case.family.index()][case.rarity.index()] += 1;
        if case.family == GameCaseFamily::Standard {
            standard_pool_counts[case.pool_type.index()] += 1;
        }
    }
    for (index, family) in GameCaseFamily::ALL.iter().enumerate() {
        let actual = family_counts[index];
        let expected = EXPECTED_FAMILY_COUNTS[index];
        if actual != expected {
            return Err(DomainError::Validation(format!(
                "games artifact family count for {} is {actual}, expected {expected}",
                family.as_str()
            )));
        }
    }
    let percentage_cases = family_counts[GameCaseFamily::Chance1.index()]
        + family_counts[GameCaseFamily::Chance5.index()]
        + family_counts[GameCaseFamily::Chance10.index()]
        + family_counts[GameCaseFamily::Coinflip50_50.index()]
        + family_counts[GameCaseFamily::Ultra0_1.index()];
    if percentage_cases != 56 {
        return Err(DomainError::Validation(format!(
            "games artifact family count for percentage families is {percentage_cases}, expected 56"
        )));
    }
    for (rarity_index, rarity) in GAME_RARITY_TIERS.iter().enumerate() {
        let count = rarity_counts[GameCaseFamily::Standard.index()][rarity_index];
        if count != 4 {
            return Err(DomainError::Validation(format!(
                "games artifact standard rarity count for {} is {count}, expected 4",
                rarity.as_str()
            )));
        }
    }
    for family in GameCaseFamily::ALL {
        if family == GameCaseFamily::Standard {
            continue;
        }
        for (rarity_index, rarity) in GAME_RARITY_TIERS.iter().enumerate() {
            let count = rarity_counts[family.index()][rarity_index];
            if count == 0 {
                return Err(DomainError::Validation(format!(
                    "games artifact family {} rarity count for {} is 0, expected at least 1",
                    family.as_str(),
                    rarity.as_str()
                )));
            }
        }
    }
    for (rarity_index, rarity) in GAME_RARITY_TIERS.iter().enumerate() {
        let overall: usize = rarity_counts.iter().map(|row| row[rarity_index]).sum();
        if overall == 0 {
            return Err(DomainError::Validation(format!(
                "games artifact overall rarity count for {} is 0, expected at least 1",
                rarity.as_str()
            )));
        }
    }
    for (index, pool_type) in PoolType::ALL.iter().enumerate() {
        let actual = standard_pool_counts[index];
        let expected = EXPECTED_STANDARD_POOL_COUNTS[index];
        if actual != expected {
            return Err(DomainError::Validation(format!(
                "games artifact standard pool_type count for {} is {actual}, expected {expected}",
                pool_type.as_str()
            )));
        }
    }

    let mut seasonal_counts: BTreeMap<&str, usize> =
        season_ids.iter().map(|id| (*id, 0_usize)).collect();
    let mut event_tag_total = 0_usize;
    let mut event_tags_per_season: BTreeMap<&str, usize> = BTreeMap::new();
    for case in &artifact.cases {
        let context = format!("games artifact case `{}`", case.id);
        validate_text_field(
            &case.description,
            &context,
            "description",
            GAME_MAX_DESCRIPTION_CHARS,
        )?;
        validate_case_tags(case, &context)?;
        validate_drop_table(case, &context)?;

        match (case.family, case.season_id.as_deref()) {
            (GameCaseFamily::Seasonal, Some(season_id)) => {
                if !season_ids.contains(season_id) {
                    return Err(DomainError::Validation(format!(
                        "{context} references unknown season_id `{season_id}`"
                    )));
                }
                *seasonal_counts.entry(season_id).or_insert(0) += 1;
            }
            (GameCaseFamily::Seasonal, None) => {
                return Err(DomainError::Validation(format!(
                    "{context} seasonal case must declare season_id"
                )));
            }
            (_, Some(season_id)) => {
                return Err(DomainError::Validation(format!(
                    "{context} season_id `{season_id}` is only allowed on seasonal cases"
                )));
            }
            (_, None) => {}
        }

        if let Some(event_tag) = case.event_tag.as_deref() {
            if case.family != GameCaseFamily::Seasonal || case.season_id.is_none() {
                return Err(DomainError::Validation(format!(
                    "{context} event_tag `{event_tag}` is only allowed on seasonal cases"
                )));
            }
            validate_event_tag_grammar(event_tag, &context)?;
            event_tag_total += 1;
            if let Some(season_id) = case.season_id.as_deref() {
                *event_tags_per_season.entry(season_id).or_insert(0) += 1;
            }
        }

        validate_case_theme(case, &context)?;
        validate_case_price(case, &context)?;
    }

    for season in &artifact.seasons {
        let count = seasonal_counts
            .get(season.id.as_str())
            .copied()
            .unwrap_or(0);
        if count != GAME_SEASONAL_CASES_PER_SEASON {
            return Err(DomainError::Validation(format!(
                "games artifact season `{}` seasonal case count is {count}, expected {GAME_SEASONAL_CASES_PER_SEASON}",
                season.id
            )));
        }
    }
    if event_tag_total > GAME_EVENT_TAG_MAX {
        return Err(DomainError::Validation(format!(
            "games artifact event_tag count is {event_tag_total}, max {GAME_EVENT_TAG_MAX}"
        )));
    }
    for season in &artifact.seasons {
        let count = event_tags_per_season
            .get(season.id.as_str())
            .copied()
            .unwrap_or(0);
        if count > GAME_EVENT_TAGS_PER_SEASON_MAX {
            return Err(DomainError::Validation(format!(
                "games artifact season `{}` has {count} event_tag cases, max {GAME_EVENT_TAGS_PER_SEASON_MAX}",
                season.id
            )));
        }
    }

    let non_seasonal_always = artifact
        .cases
        .iter()
        .filter(|case| case.season_id.is_none() && case.event_tag.is_none())
        .count();
    for season in &artifact.seasons {
        let seasonal_always = artifact
            .cases
            .iter()
            .filter(|case| {
                case.season_id.as_deref() == Some(season.id.as_str()) && case.event_tag.is_none()
            })
            .count();
        let always_purchasable = non_seasonal_always + seasonal_always;
        if always_purchasable < GAME_MIN_ALWAYS_PURCHASABLE {
            return Err(DomainError::Validation(format!(
                "games artifact always-purchasable case count for season `{}` is {always_purchasable}, expected at least {GAME_MIN_ALWAYS_PURCHASABLE}",
                season.id
            )));
        }
    }

    validate_progression(artifact, &season_ids)
}

fn validate_games_header(artifact: &GamesArtifact) -> Result<(), DomainError> {
    if artifact.schema_version != GAMES_SCHEMA_VERSION {
        return Err(DomainError::Validation(format!(
            "games artifact schema_version is {}, expected {GAMES_SCHEMA_VERSION}",
            artifact.schema_version
        )));
    }
    if artifact.games_version != GAMES_VERSION {
        return Err(DomainError::Validation(format!(
            "games artifact games_version is `{}`, expected `{GAMES_VERSION}`",
            artifact.games_version
        )));
    }
    if crate::pricebook::parse_utc_rfc3339_seconds(&artifact.generated_at).is_none() {
        return Err(DomainError::Validation(format!(
            "games artifact generated_at must be a UTC RFC 3339 timestamp, got `{}`",
            artifact.generated_at
        )));
    }
    Ok(())
}

fn validate_seasons(seasons: &[SeasonDef]) -> Result<BTreeSet<&str>, DomainError> {
    if seasons.len() != GAME_SEASON_COUNT {
        return Err(DomainError::Validation(format!(
            "games artifact season count is {}, expected {GAME_SEASON_COUNT}",
            seasons.len()
        )));
    }
    let mut ids = BTreeSet::new();
    for (index, season) in seasons.iter().enumerate() {
        validate_safe_id(&season.id, "season id", "games artifact")?;
        if !ids.insert(season.id.as_str()) {
            return Err(DomainError::Validation(format!(
                "games artifact duplicate season id `{}`",
                season.id
            )));
        }
        let context = format!("games artifact season `{}`", season.id);
        if usize::try_from(season.order).ok() != Some(index + 1) {
            return Err(DomainError::Validation(format!(
                "{context} order is {}, expected {}",
                season.order,
                index + 1
            )));
        }
        validate_text_field(&season.name, &context, "name", GAME_MAX_NAME_CHARS)?;
        validate_text_field(
            &season.theme.palette,
            &context,
            "theme.palette",
            GAME_MAX_THEME_FIELD_CHARS,
        )?;
        validate_text_field(
            &season.theme.icon,
            &context,
            "theme.icon",
            GAME_MAX_THEME_FIELD_CHARS,
        )?;
        validate_hex_accent(&season.theme.accent, &context)?;
    }
    Ok(ids)
}

fn validate_case_ids_and_names(cases: &[GameCaseDef]) -> Result<(), DomainError> {
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    for case in cases {
        validate_safe_id(&case.id, "case id", "games artifact")?;
        if !ids.insert(case.id.as_str()) {
            return Err(DomainError::Validation(format!(
                "games artifact duplicate case id `{}`",
                case.id
            )));
        }
        let context = format!("games artifact case `{}`", case.id);
        validate_text_field(&case.name, &context, "name", GAME_MAX_NAME_CHARS)?;
        if !names.insert(case.name.as_str()) {
            return Err(DomainError::Validation(format!(
                "games artifact duplicate case name `{}`",
                case.name
            )));
        }
    }
    Ok(())
}

fn validate_case_tags(case: &GameCaseDef, context: &str) -> Result<(), DomainError> {
    if case.tags.len() > GAME_MAX_CASE_TAGS {
        return Err(DomainError::Validation(format!(
            "{context} tags count is {}, max {GAME_MAX_CASE_TAGS}",
            case.tags.len()
        )));
    }
    let mut seen = BTreeSet::new();
    for tag in &case.tags {
        if tag.is_empty()
            || tag.chars().count() > GAME_MAX_TAG_CHARS
            || tag
                .chars()
                .any(|ch| !(ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | ':' | '.')))
        {
            return Err(DomainError::Validation(format!(
                "{context} tag `{tag}` must be 1..={GAME_MAX_TAG_CHARS} safe characters"
            )));
        }
        if !seen.insert(tag.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} has duplicate tag `{tag}`"
            )));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_lines)]
fn validate_drop_table(case: &GameCaseDef, context: &str) -> Result<(), DomainError> {
    let entry_count = case.drop_table.len();
    if !(2..=GAME_CASE_DROP_MAX_ENTRIES).contains(&entry_count) {
        return Err(DomainError::Validation(format!(
            "{context} drop_table has {entry_count} entries, expected 2..={GAME_CASE_DROP_MAX_ENTRIES}"
        )));
    }
    if case.family == GameCaseFamily::Coinflip50_50 && entry_count != 2 {
        return Err(DomainError::Validation(format!(
            "{context} coinflip_50_50 drop_table must have exactly 2 entries, got {entry_count}"
        )));
    }
    let mut seen = BTreeSet::new();
    let mut probability_sum = 0_i128;
    for entry in &case.drop_table {
        if entry.sku.trim().is_empty()
            || entry.sku.trim() != entry.sku
            || entry.sku.chars().count() > GAME_MAX_SKU_CHARS
        {
            return Err(DomainError::Validation(format!(
                "{context} drop_table sku `{}` must be 1..={GAME_MAX_SKU_CHARS} unpadded characters",
                entry.sku
            )));
        }
        if !seen.insert(entry.sku.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} drop_table has duplicate sku `{}`",
                entry.sku
            )));
        }
        if entry.probability_bps <= 0 {
            return Err(DomainError::Validation(format!(
                "{context} drop_table sku `{}` has non-positive probability_bps {}",
                entry.sku, entry.probability_bps
            )));
        }
        probability_sum = probability_sum
            .checked_add(i128::from(entry.probability_bps))
            .ok_or_else(|| DomainError::arithmetic("games drop probability sum"))?;
    }
    if probability_sum != BPS_DENOMINATOR {
        return Err(DomainError::Validation(format!(
            "{context} drop_table probability_bps sum is {probability_sum}, expected 10000"
        )));
    }
    for pair in case.drop_table.windows(2) {
        let previous = &pair[0];
        let next = &pair[1];
        let out_of_order = previous.probability_bps < next.probability_bps
            || (previous.probability_bps == next.probability_bps && previous.sku > next.sku);
        if out_of_order {
            return Err(DomainError::Validation(format!(
                "{context} drop_table is not canonically sorted (probability_bps descending, sku ascending)"
            )));
        }
    }
    if !case.drop_table.iter().any(|entry| entry.is_top_tier) {
        return Err(DomainError::Validation(format!(
            "{context} drop_table requires at least one is_top_tier entry"
        )));
    }
    let mut top_count = 0_usize;
    let mut top_sum = 0_i128;
    for entry in &case.drop_table {
        if entry.is_top_tier {
            top_count += 1;
            top_sum = top_sum
                .checked_add(i128::from(entry.probability_bps))
                .ok_or_else(|| DomainError::arithmetic("games top-tier probability sum"))?;
        }
    }
    if i128::from(case.top_chance_bps) != top_sum {
        return Err(DomainError::Validation(format!(
            "{context} top_chance_bps is {}, expected top-tier probability sum {top_sum}",
            case.top_chance_bps
        )));
    }
    match case.family {
        GameCaseFamily::Coinflip50_50 => {
            if entry_count != 2
                || case
                    .drop_table
                    .iter()
                    .any(|entry| entry.probability_bps != 5_000)
            {
                return Err(DomainError::Validation(format!(
                    "{context} coinflip_50_50 drop_table must have exactly 2 entries of 5000 bps each"
                )));
            }
            if top_count != 1 {
                return Err(DomainError::Validation(format!(
                    "{context} coinflip_50_50 drop_table must flag exactly 1 is_top_tier entry, got {top_count}"
                )));
            }
            if top_sum != 5_000 {
                return Err(DomainError::Validation(format!(
                    "{context} coinflip_50_50 top-tier probability sum is {top_sum}, expected 5000"
                )));
            }
        }
        GameCaseFamily::Chance1 => {
            require_family_top_sum(context, case.family, top_sum, 100)?;
        }
        GameCaseFamily::Chance5 => {
            require_family_top_sum(context, case.family, top_sum, 500)?;
        }
        GameCaseFamily::Chance10 => {
            require_family_top_sum(context, case.family, top_sum, 1_000)?;
        }
        GameCaseFamily::Ultra0_1 => {
            require_family_top_sum(context, case.family, top_sum, 10)?;
        }
        GameCaseFamily::Standard | GameCaseFamily::Seasonal => {
            let expected = standard_top_chance_bps(case.rarity).ok_or_else(|| {
                DomainError::Validation(format!(
                    "{context} has no standard top-chance mapping for rarity {}",
                    case.rarity.as_str()
                ))
            })?;
            if top_sum != i128::from(expected) {
                return Err(DomainError::Validation(format!(
                    "{context} {} rarity top_chance_bps is {top_sum}, expected {expected} bps for {}",
                    case.family.as_str(),
                    case.rarity.as_str()
                )));
            }
        }
    }
    Ok(())
}

fn require_family_top_sum(
    context: &str,
    family: GameCaseFamily,
    top_sum: i128,
    expected: i128,
) -> Result<(), DomainError> {
    if top_sum != expected {
        return Err(DomainError::Validation(format!(
            "{context} family {} top-tier probability sum is {top_sum} bps, expected {expected}",
            family.as_str()
        )));
    }
    Ok(())
}

fn standard_top_chance_bps(rarity: GameCaseRarity) -> Option<i64> {
    GAME_STANDARD_TOP_CHANCE_BPS
        .iter()
        .find(|(tier, _)| *tier == rarity)
        .map(|(_, bps)| *bps)
}

fn validate_case_theme(case: &GameCaseDef, context: &str) -> Result<(), DomainError> {
    validate_text_field(
        &case.theme.palette,
        context,
        "theme.palette",
        GAME_MAX_THEME_FIELD_CHARS,
    )?;
    validate_text_field(
        &case.theme.icon,
        context,
        "theme.icon",
        GAME_MAX_THEME_FIELD_CHARS,
    )?;
    validate_hex_accent(&case.theme.accent, context)?;
    let hero_count = case.theme.hero_skus.len();
    if !(1..=GAME_MAX_HERO_SKUS).contains(&hero_count) {
        return Err(DomainError::Validation(format!(
            "{context} theme.hero_skus count is {hero_count}, expected 1..={GAME_MAX_HERO_SKUS}"
        )));
    }
    let mut seen = BTreeSet::new();
    for sku in &case.theme.hero_skus {
        if sku.trim().is_empty() || sku.trim() != sku || sku.chars().count() > GAME_MAX_SKU_CHARS {
            return Err(DomainError::Validation(format!(
                "{context} theme.hero_skus sku `{sku}` must be 1..={GAME_MAX_SKU_CHARS} unpadded characters"
            )));
        }
        if !seen.insert(sku.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} theme.hero_skus contains duplicate sku `{sku}`"
            )));
        }
    }
    let drop_skus: BTreeSet<&str> = case
        .drop_table
        .iter()
        .map(|entry| entry.sku.as_str())
        .collect();
    for sku in &case.theme.hero_skus {
        if !drop_skus.contains(sku.as_str()) {
            return Err(DomainError::Validation(format!(
                "{context} theme.hero_skus sku `{sku}` is not present in the case drop_table"
            )));
        }
    }
    Ok(())
}

fn validate_case_price(case: &GameCaseDef, context: &str) -> Result<(), DomainError> {
    if case.price_basis != PRICE_BASIS_LIVE_MEDIAN {
        return Err(DomainError::Validation(format!(
            "{context} price_basis is `{}`, expected `{PRICE_BASIS_LIVE_MEDIAN}`",
            case.price_basis
        )));
    }
    if case.reference_ev_cents <= 0 {
        return Err(DomainError::Validation(format!(
            "{context} reference_ev_cents must be a positive integer, got {}",
            case.reference_ev_cents
        )));
    }
    if case.price_cents <= 0 {
        return Err(DomainError::Validation(format!(
            "{context} price_cents must be a positive integer, got {}",
            case.price_cents
        )));
    }
    if !TARGET_RTP_BPS.contains(&case.target_rtp_bps) {
        return Err(DomainError::Validation(format!(
            "{context} target_rtp_bps {} is not in {TARGET_RTP_BPS:?}",
            case.target_rtp_bps
        )));
    }
    if case.price_cents < case.reference_ev_cents {
        return Err(DomainError::Validation(format!(
            "{context} price_cents {} must be >= reference_ev_cents {}",
            case.price_cents, case.reference_ev_cents
        )));
    }
    let reference_ev = i128::from(case.reference_ev_cents);
    let price = i128::from(case.price_cents);
    let target = i128::from(case.target_rtp_bps);
    let numerator = reference_ev
        .checked_mul(BPS_DENOMINATOR)
        .ok_or_else(|| DomainError::arithmetic("games case RTP numerator"))?;
    let computed_rtp = numerator
        .checked_div(price)
        .ok_or_else(|| DomainError::arithmetic("games case computed RTP"))?;
    if i128::from(case.computed_rtp_bps) != computed_rtp {
        return Err(DomainError::Validation(format!(
            "{context} computed_rtp_bps is {}, expected floor(reference_ev_cents * 10000 / price_cents) = {computed_rtp}",
            case.computed_rtp_bps
        )));
    }
    if !(RTP_MIN_BPS..=RTP_MAX_BPS).contains(&case.computed_rtp_bps) {
        return Err(DomainError::Validation(format!(
            "{context} computed_rtp_bps {} must be in {RTP_MIN_BPS}..={RTP_MAX_BPS}",
            case.computed_rtp_bps
        )));
    }
    let expected_price = numerator
        .checked_add(target - 1)
        .and_then(|value| value.checked_div(target))
        .ok_or_else(|| DomainError::arithmetic("games case price ceil"))?;
    if price != expected_price {
        return Err(DomainError::Validation(format!(
            "{context} price_cents {} does not match ceil(reference_ev_cents * 10000 / target_rtp_bps) = {expected_price}",
            case.price_cents
        )));
    }
    Ok(())
}

/// Validates every case drop/hero SKU against the committed catalog.
///
/// Checks SKU resolution, eligible categories (excluding `cases_capsules` and
/// `keys`), vanilla/no-float unique exclusion, unique usable bounds, pool-type
/// category restrictions and seasonal/event tag structural references.
///
/// # Errors
///
/// Returns [`DomainError::Validation`] naming the failing case/field.
pub fn validate_games_catalog_refs(
    artifact: &GamesArtifact,
    catalog: &Catalog,
) -> Result<(), DomainError> {
    let season_ids: BTreeSet<&str> = artifact
        .seasons
        .iter()
        .map(|season| season.id.as_str())
        .collect();
    let skus: BTreeMap<&str, &Sku> = catalog
        .skus
        .iter()
        .map(|sku| (sku.id.as_str(), sku))
        .collect();
    let bases: BTreeMap<&str, &BaseItem> = catalog
        .base_items
        .iter()
        .map(|base| (base.id.as_str(), base))
        .collect();
    for case in &artifact.cases {
        let context = format!("games artifact case `{}`", case.id);
        if let Some(season_id) = case.season_id.as_deref()
            && !season_ids.contains(season_id)
        {
            return Err(DomainError::Validation(format!(
                "{context} references unknown season_id `{season_id}`"
            )));
        }
        if let Some(event_tag) = case.event_tag.as_deref() {
            if case.family != GameCaseFamily::Seasonal || case.season_id.is_none() {
                return Err(DomainError::Validation(format!(
                    "{context} event_tag `{event_tag}` is only allowed on seasonal cases"
                )));
            }
            validate_event_tag_grammar(event_tag, &context)?;
        }
        let mut drop_skus = BTreeSet::new();
        for entry in &case.drop_table {
            if !drop_skus.insert(entry.sku.as_str()) {
                return Err(DomainError::Validation(format!(
                    "{context} drop_table has duplicate sku `{}`",
                    entry.sku
                )));
            }
            validate_case_reference_sku(case, &entry.sku, &skus, &bases, "drop_table")?;
        }
        for hero_sku in &case.theme.hero_skus {
            if !drop_skus.contains(hero_sku.as_str()) {
                return Err(DomainError::Validation(format!(
                    "{context} theme.hero_skus sku `{hero_sku}` is not present in the case drop_table"
                )));
            }
            validate_case_reference_sku(case, hero_sku, &skus, &bases, "theme.hero_skus")?;
        }
    }
    Ok(())
}

fn validate_case_reference_sku(
    case: &GameCaseDef,
    sku_id: &str,
    skus: &BTreeMap<&str, &Sku>,
    bases: &BTreeMap<&str, &BaseItem>,
    field: &str,
) -> Result<(), DomainError> {
    let context = format!("games artifact case `{}`", case.id);
    let sku = skus.get(sku_id).copied().ok_or_else(|| {
        DomainError::Validation(format!(
            "{context} {field} references unknown sku `{sku_id}`"
        ))
    })?;
    if bases
        .get(sku.base_id.as_str())
        .is_some_and(|base| base.souvenir_only)
    {
        return Err(DomainError::Validation(format!(
            "{context} {field} sku `{sku_id}` is a souvenir-only sticker excluded from game pools"
        )));
    }
    if !ELIGIBLE_GAME_CATEGORIES.contains(&sku.category.as_str()) {
        let reason = if sku.category == "cases_capsules" || sku.category == "keys" {
            "is excluded from game pools"
        } else {
            "is not an eligible game category"
        };
        return Err(DomainError::Validation(format!(
            "{context} {field} sku `{sku_id}` category `{}` {reason}",
            sku.category
        )));
    }
    if !sku.stackable && sku.min_float_micro.is_none() && sku.max_float_micro.is_none() {
        return Err(DomainError::Validation(format!(
            "{context} {field} sku `{sku_id}` is a vanilla/no-float unique SKU"
        )));
    }
    if !sku.stackable {
        match (sku.min_float_micro, sku.max_float_micro) {
            (Some(min), Some(max)) if min <= max => {}
            (Some(min), Some(max)) => {
                return Err(DomainError::Validation(format!(
                    "{context} {field} sku `{sku_id}` unique float bounds are inverted ({min} > {max})"
                )));
            }
            _ => {
                return Err(DomainError::Validation(format!(
                    "{context} {field} sku `{sku_id}` unique SKU must declare usable min_float_micro and max_float_micro bounds"
                )));
            }
        }
    }
    if !pool_type_allows_category(case.pool_type, &sku.category) {
        return Err(DomainError::Validation(format!(
            "{context} {field} sku `{sku_id}` category `{}` violates pool_type `{}`",
            sku.category,
            case.pool_type.as_str()
        )));
    }
    Ok(())
}

fn pool_type_allows_category(pool_type: PoolType, category: &str) -> bool {
    match pool_type {
        PoolType::KnifeOnly => category == "knives",
        PoolType::GloveOnly => category == "gloves",
        PoolType::StickerOnly => category == "stickers",
        PoolType::AgentOnly => category == "agents",
        PoolType::CharmOnly => category == "charms",
        PoolType::WeaponOnly => matches!(
            category,
            "rifles" | "pistols" | "smgs" | "heavy" | "equipment"
        ),
        PoolType::Mixed => ELIGIBLE_GAME_CATEGORIES.contains(&category),
    }
}

pub(super) fn validate_safe_id(value: &str, what: &str, owner: &str) -> Result<(), DomainError> {
    if value.is_empty()
        || value.chars().count() > GAME_MAX_ID_CHARS
        || value
            .chars()
            .any(|ch| !(ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-')))
    {
        return Err(DomainError::Validation(format!(
            "{owner} {what} `{value}` must be 1..={GAME_MAX_ID_CHARS} safe characters (ascii alphanumeric, `_` or `-`)"
        )));
    }
    Ok(())
}

pub(super) fn validate_text_field(
    value: &str,
    context: &str,
    field: &str,
    max_chars: usize,
) -> Result<(), DomainError> {
    if value.trim().is_empty() {
        return Err(DomainError::Validation(format!(
            "{context} {field} must not be empty"
        )));
    }
    if value.chars().count() > max_chars {
        return Err(DomainError::Validation(format!(
            "{context} {field} exceeds {max_chars} chars"
        )));
    }
    Ok(())
}

fn validate_hex_accent(accent: &str, context: &str) -> Result<(), DomainError> {
    let valid = accent
        .strip_prefix('#')
        .is_some_and(|hex| hex.len() == 6 && hex.chars().all(|ch| ch.is_ascii_hexdigit()));
    if !valid {
        return Err(DomainError::Validation(format!(
            "{context} theme.accent must be a #rrggbb hex color, got `{accent}`"
        )));
    }
    Ok(())
}
