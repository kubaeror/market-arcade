use std::collections::BTreeSet;

use domain::content::AgentIdentityConfig;
use serde::{Deserialize, Serialize};

use super::hash::{fnv1a, mix_attempt, pick, pick_str};
use super::pools::{
    IDENTITY_PALETTE, MAX_COLLISION_ATTEMPTS, build_identity, code_name_match, expand_template,
    initials_for, name_is_safe, pick_name, slugify, tags_and_traits, text_is_safe, unique_id,
};

/// Complete deterministic generated-agent identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeneratedIdentity {
    /// Collision-free firm id (`firm_<archetype>_<serial>` with deterministic
    /// suffix when the base id is already in `used_ids`).
    pub id: String,
    /// Unique lowercase ASCII slug (letters/digits/hyphen/underscore).
    pub slug: String,
    /// Unique case-insensitive display name composed from T03 pools.
    pub name: String,
    /// Archetype id used to generate this identity.
    pub archetype: String,
    /// Two-character uppercase initials.
    pub initials: String,
    /// Hex avatar color (`#rrggbb`).
    pub color: String,
    /// Non-empty ASCII-safe tagline expanded from T03 templates.
    pub tagline: String,
    /// Non-empty ASCII-safe bio expanded from T03 templates.
    pub bio: String,
    /// Deterministic home category focus (1-2 categories).
    pub home_categories: Vec<String>,
    /// Risk profile (`balanced`, `conservative`, `aggressive`).
    pub risk_profile: String,
    /// Bounded unique strategy traits drawn from the T03 trait vocabulary.
    pub strategy_traits: Vec<String>,
    /// Firm personality strategy style metadata (T32; distinct from T43
    /// behavioral model weights).
    #[serde(default)]
    pub strategy_style: String,
    /// Firm risk tolerance metadata in bps (`0..=10_000`, T32).
    #[serde(default)]
    pub risk_tolerance_bps: i64,
    /// Firm planning horizon metadata in game ticks (`4..=2_880`, T32).
    #[serde(default)]
    pub horizon_ticks: u32,
}

/// Bounded T32 personality metadata derived deterministically per firm.
#[must_use]
pub fn personality_metadata(
    seed: u64,
    archetype: &str,
    serial: u64,
    attempt: usize,
) -> (String, i64, u32) {
    let archetype = archetype.trim();
    let base_style = match archetype {
        "market_maker" => "liquidity",
        "flipper" => "momentum",
        "sniper" => "event",
        "collector_fund" => "value",
        "whale" => "accumulation",
        "casual_cohort" => "casual",
        "unboxer_alchemist" => "craft",
        "analyst" => "research",
        _ => "balanced",
    };
    let style_pool: &[&str] = match archetype {
        "market_maker" => &["liquidity", "value", "balanced", "contrarian"],
        "flipper" => &["momentum", "value", "balanced", "event"],
        "sniper" => &["event", "momentum", "contrarian", "balanced"],
        "collector_fund" => &["value", "accumulation", "balanced", "long_horizon"],
        "whale" => &["accumulation", "value", "contrarian", "liquidity"],
        "casual_cohort" => &["casual", "balanced", "event"],
        "unboxer_alchemist" => &["craft", "value", "event"],
        "analyst" => &["research", "value", "momentum"],
        _ => &[base_style, "balanced"],
    };
    let arch_hash = fnv1a(archetype.as_bytes()) & 0xFFFF_FFFF;
    let style = pick_str(
        style_pool,
        mix_attempt(seed, "identity_style_meta", arch_hash, serial, attempt),
    );
    let risk_span = 5_001_u64;
    let risk_tolerance_bps = 2_500
        + i64::try_from(
            mix_attempt(seed, "identity_risk_tolerance", arch_hash, serial, attempt) % risk_span,
        )
        .unwrap_or(0);
    let base_horizon = match archetype {
        "sniper" => 24_u64,
        "flipper" => 72,
        "market_maker" | "casual_cohort" => 144,
        "unboxer_alchemist" => 192,
        "whale" | "collector_fund" => 576,
        "analyst" => 384,
        _ => 120,
    };
    let span = (base_horizon / 2).max(8);
    let jitter = i64::try_from(
        mix_attempt(seed, "identity_horizon", arch_hash, serial, attempt) % (span * 2 + 1),
    )
    .unwrap_or(0)
        - i64::try_from(span).unwrap_or(0);
    let horizon_ticks = u32::try_from(
        i64::try_from(base_horizon)
            .unwrap_or(120)
            .saturating_add(jitter),
    )
    .unwrap_or(120)
    .clamp(4, 2_880);
    (style.to_string(), risk_tolerance_bps, horizon_ticks)
}

/// Deterministic fallback metadata for founder/legacy firms without a
/// generated identity serial.
#[must_use]
pub fn personality_metadata_for_id(id: &str, archetype: &str) -> (String, i64, u32) {
    personality_metadata(
        0xA6E7_3200_0000_0001,
        archetype,
        fnv1a(id.as_bytes()) & 0xFFFF_FFFF,
        0,
    )
}

/// Generates one deterministic, collision-safe agent identity.
///
/// Determinism depends only on `(seed, archetype, serial)` plus the supplied
/// collision sets and validated T03 `pools`. Retries are bounded; after the
/// bounded name/slug attempts the generator falls back to a unique id-derived
/// display name so it never loops indefinitely.
///
/// `used_names` is compared case-insensitively; `used_slugs` lowercase ASCII;
/// `used_ids` holds firm ids (founders, active and archived agents, legacy).
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
#[must_use]
pub fn generate_agent_identity(
    seed: u64,
    archetype: &str,
    serial: u64,
    pools: &AgentIdentityConfig,
    used_ids: &BTreeSet<String>,
    used_names: &BTreeSet<String>,
    used_slugs: &BTreeSet<String>,
) -> GeneratedIdentity {
    let archetype = archetype.trim();
    let archetype = if archetype.is_empty() {
        "casual_cohort"
    } else {
        archetype
    };
    let label_pool = pools.archetype_labels.get(archetype);
    let labels: Vec<&str> = label_pool.map_or_else(
        || vec!["Desk"],
        |labels| labels.iter().map(String::as_str).collect(),
    );
    let label_fallback = ["Desk"];

    let id = unique_id(&archetype.to_ascii_lowercase(), serial, used_ids);
    let id_dash = id.replace('_', "-");
    let arch_hash = fnv1a(archetype.as_bytes()) & 0xFFFF_FFFF;

    for attempt in 0..MAX_COLLISION_ATTEMPTS {
        let (name, _first, _second, prefix, suffix) =
            pick_name(seed, archetype, serial, pools, attempt);
        if !name_is_safe(&name) || code_name_match(&name, used_names) {
            continue;
        }
        let label = if label_pool.is_some() {
            pick_str(
                &labels,
                mix_attempt(seed, "identity_label", arch_hash, serial, attempt),
            )
        } else {
            label_fallback[0]
        };
        let (home_categories, risk_profile, traits) =
            tags_and_traits(seed, archetype, serial, pools, attempt);
        if traits.is_empty() {
            continue;
        }
        let category = home_categories.first().map_or("rifles", String::as_str);
        let primary_trait = traits.first().map_or("patient_entry", String::as_str);

        let tagline_template = pick(
            &pools.tagline_templates,
            mix_attempt(seed, "identity_tagline", arch_hash, serial, attempt),
        );
        let bio_template = pick(
            &pools.bio_templates,
            mix_attempt(seed, "identity_bio", arch_hash, serial, attempt),
        );
        let tagline = expand_template(
            tagline_template,
            &name,
            archetype,
            label,
            category,
            primary_trait,
            &prefix,
            &suffix,
        );
        let bio = expand_template(
            bio_template,
            &name,
            archetype,
            label,
            category,
            primary_trait,
            &prefix,
            &suffix,
        );
        if !text_is_safe(&tagline, 400) || !text_is_safe(&bio, 512) {
            continue;
        }
        let color = pick_str(
            &IDENTITY_PALETTE,
            mix_attempt(seed, "identity_color", arch_hash, serial, attempt),
        )
        .to_string();

        let base_slug = slugify(&name);
        let slug = if used_slugs.contains(&base_slug) {
            let with_id = format!("{base_slug}-{id_dash}");
            if used_slugs.contains(&with_id) {
                let with_attempt = format!("{with_id}-{}", attempt + 1);
                if used_slugs.contains(&with_attempt) {
                    continue;
                }
                with_attempt
            } else {
                with_id
            }
        } else {
            base_slug
        };
        let (strategy_style, risk_tolerance_bps, horizon_ticks) =
            personality_metadata(seed, archetype, serial, attempt);
        return build_identity(
            id.clone(),
            &name,
            slug,
            archetype,
            &traits,
            risk_profile,
            home_categories,
            color,
            tagline,
            bio,
            strategy_style,
            risk_tolerance_bps,
            horizon_ticks,
        );
    }

    // Guaranteed bounded fallback using the already-unique id: never loops.
    let label = if label_pool.is_some() {
        pick_str(
            &labels,
            mix_attempt(seed, "identity_label_fallback", arch_hash, serial, 0),
        )
    } else {
        label_fallback[0]
    };
    let (home_categories, risk_profile, traits) =
        tags_and_traits(seed, archetype, serial, pools, MAX_COLLISION_ATTEMPTS);
    let category = home_categories.first().map_or("rifles", String::as_str);
    let primary_trait = traits.first().map_or("patient_entry", String::as_str);
    let color = pick_str(
        &IDENTITY_PALETTE,
        mix_attempt(seed, "identity_color_fallback", arch_hash, serial, 0),
    )
    .to_string();
    let tagline_template = pick(&pools.tagline_templates, 0);
    let bio_template = pick(&pools.bio_templates, 0);
    for attempt in 0..MAX_COLLISION_ATTEMPTS {
        let suffix = if attempt == 0 {
            String::new()
        } else {
            format!(" {}", attempt + 1)
        };
        let name = format!("{} Desk{}", id_dash.replace('-', " "), suffix);
        let name = name
            .split_whitespace()
            .map(|word| {
                let mut chars = word.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ");
        if !name_is_safe(&name) || code_name_match(&name, used_names) {
            continue;
        }
        let base_slug = slugify(&name);
        let slug = if used_slugs.contains(&base_slug) {
            let with_attempt = format!("{base_slug}-{}", attempt + 1);
            if used_slugs.contains(&with_attempt) {
                continue;
            }
            with_attempt
        } else {
            base_slug
        };
        let tagline = expand_template(
            tagline_template,
            &name,
            archetype,
            label,
            category,
            primary_trait,
            "",
            "",
        );
        let bio = expand_template(
            bio_template,
            &name,
            archetype,
            label,
            category,
            primary_trait,
            "",
            "",
        );
        if !text_is_safe(&tagline, 400) || !text_is_safe(&bio, 512) {
            continue;
        }
        let (strategy_style, risk_tolerance_bps, horizon_ticks) =
            personality_metadata(seed, archetype, serial, MAX_COLLISION_ATTEMPTS);
        return build_identity(
            id.clone(),
            &name,
            slug,
            archetype,
            &traits,
            risk_profile,
            home_categories,
            color,
            tagline,
            bio,
            strategy_style,
            risk_tolerance_bps,
            horizon_ticks,
        );
    }

    // Practically unreachable with bounded collision sets; return a safe final
    // id-derived identity without looping.
    let name = format!("Firm {}", id_dash.replace('-', " "));
    let slug = slugify(&format!("{id_dash}-final"));
    let tagline = format!(
        "Disciplined {} execution in every book.",
        archetype.replace('_', " ")
    );
    let bio = format!(
        "{} runs a focused {} desk with measured risk limits.",
        name,
        archetype.replace('_', " ")
    );
    let (strategy_style, risk_tolerance_bps, horizon_ticks) =
        personality_metadata(seed, archetype, serial, MAX_COLLISION_ATTEMPTS + 1);
    build_identity(
        id,
        &name,
        slug,
        archetype,
        &traits,
        risk_profile,
        home_categories,
        color,
        tagline,
        bio,
        strategy_style,
        risk_tolerance_bps,
        horizon_ticks,
    )
}

/// Deterministic collision-safe rebrand identity parts preserving the stable
/// firm id. Returns `(name, slug, initials, tagline, bio)`.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub(crate) fn generate_rebrand_parts(
    seed: u64,
    firm_id: &str,
    old_slug: &str,
    archetype: &str,
    pools: &AgentIdentityConfig,
    used_names: &BTreeSet<String>,
    used_slugs: &BTreeSet<String>,
) -> (String, String, String, String, String) {
    let archetype = archetype.trim();
    let archetype = if archetype.is_empty() {
        "casual_cohort"
    } else {
        archetype
    };
    let id_dash = firm_id.replace('_', "-");
    let label_pool = pools.archetype_labels.get(archetype);
    let labels: Vec<&str> = label_pool.map_or_else(
        || vec!["Desk"],
        |labels| labels.iter().map(String::as_str).collect(),
    );
    let label_fallback = ["Desk"];
    let seed = seed ^ fnv1a(firm_id.as_bytes()) ^ fnv1a(old_slug.as_bytes());
    let arch_hash = fnv1a(archetype.as_bytes()) & 0xFFFF_FFFF;
    let serial = fnv1a(old_slug.as_bytes()) & 0xFFFF_FFFF;
    let used_names_lower: BTreeSet<String> = used_names
        .iter()
        .map(|name| name.to_ascii_lowercase())
        .collect();
    let used_slugs_lower: BTreeSet<String> = used_slugs
        .iter()
        .map(|slug| slug.to_ascii_lowercase())
        .collect();
    for attempt in 0..MAX_COLLISION_ATTEMPTS {
        let (name, _first, _second, prefix, suffix) =
            pick_name(seed, archetype, serial, pools, attempt);
        if !name_is_safe(&name) || used_names_lower.contains(&name.to_ascii_lowercase()) {
            continue;
        }
        let base_slug = slugify(&name);
        let slug = if used_slugs_lower.contains(&base_slug) {
            let with_attempt = format!("{base_slug}-{}", attempt + 1);
            if used_slugs_lower.contains(&with_attempt) {
                continue;
            }
            with_attempt
        } else {
            base_slug
        };
        if slug == old_slug.to_ascii_lowercase() {
            continue;
        }
        let label = if label_pool.is_some() {
            pick_str(
                &labels,
                mix_attempt(seed, "rebrand_label", arch_hash, serial, attempt),
            )
        } else {
            label_fallback[0]
        };
        let (home_categories, _, traits) = tags_and_traits(seed, archetype, serial, pools, attempt);
        let category = home_categories.first().map_or("rifles", String::as_str);
        let primary_trait = traits.first().map_or("patient_entry", String::as_str);
        let tagline_template = pick(
            &pools.tagline_templates,
            mix_attempt(seed, "rebrand_tagline", arch_hash, serial, attempt),
        );
        let bio_template = pick(
            &pools.bio_templates,
            mix_attempt(seed, "rebrand_bio", arch_hash, serial, attempt),
        );
        let tagline = expand_template(
            tagline_template,
            &name,
            archetype,
            label,
            category,
            primary_trait,
            &prefix,
            &suffix,
        );
        let bio = expand_template(
            bio_template,
            &name,
            archetype,
            label,
            category,
            primary_trait,
            &prefix,
            &suffix,
        );
        if !text_is_safe(&tagline, 400) || !text_is_safe(&bio, 512) {
            continue;
        }
        return (
            name.clone(),
            slug,
            initials_for(&name, archetype),
            tagline,
            bio,
        );
    }
    // Guaranteed unique id-derived fallback: suffix space exceeds the finite
    // used name/slug sets, so the bounded loop always finds a free value.
    let max_tries = used_names_lower
        .len()
        .max(used_slugs_lower.len())
        .saturating_add(MAX_COLLISION_ATTEMPTS)
        .max(MAX_COLLISION_ATTEMPTS);
    let mut name = format!("Firm {} Rebrand", id_dash.replace('-', " "));
    let mut slug = slugify(&format!("{id_dash}-rebrand"));
    for suffix in 1..=max_tries {
        let name_ok = !used_names_lower.contains(&name.to_ascii_lowercase());
        let slug_ok = !used_slugs_lower.contains(&slug) && slug != old_slug.to_ascii_lowercase();
        if name_ok && slug_ok {
            break;
        }
        if !name_ok {
            name = format!("Firm {} Rebrand {suffix}", id_dash.replace('-', " "));
        }
        if !slug_ok {
            slug = slugify(&format!("{id_dash}-rebrand-{suffix}"));
        }
    }
    let tagline = format!(
        "Rebranded {} desk with a fresh public book.",
        archetype.replace('_', " ")
    );
    let bio = format!(
        "{name} continues trading under a new banner with the same stable firm id and ledgers."
    );
    (
        name.clone(),
        slug,
        initials_for(&name, archetype),
        tagline,
        bio,
    )
}
