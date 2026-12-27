//! Deterministic procedural agent identity generator (Task T28).
//!
//! Generated identities are composed only from the validated T03 pools in
//! `data/content/agent_identities.json` plus the caller's deterministic
//! `(seed, archetype, serial)` tuple and collision sets. No OS RNG, wall clock
//! or network input is used. Collision resolution is bounded and deterministic:
//! repeated calls with the same inputs and collision sets produce identical
//! [`GeneratedIdentity`] values.

use std::collections::BTreeSet;

use domain::content::AgentIdentityConfig;
use serde::{Deserialize, Serialize};

/// Maximum deterministic name/slug collision retries before the guaranteed
/// id-derived fallback variant.
const MAX_COLLISION_ATTEMPTS: usize = 128;
/// Maximum deterministic id suffix retries.
const MAX_ID_ATTEMPTS: usize = 16_384;

/// Bounded color palette matching existing firm/analyst avatar conventions.
const IDENTITY_PALETTE: [&str; 22] = [
    "#2e5d8f", "#4a6fa5", "#3f5c74", "#2e6e8f", "#c2703d", "#8f7ac2", "#3aa17e", "#d18a2a",
    "#c9a227", "#6b3f7a", "#9c5a2e", "#a3415c", "#2f6e63", "#b9b9c4", "#7d6a3a", "#22303a",
    "#5c7a4f", "#7fb2e5", "#8fc8e8", "#c39bd1", "#a8c98f", "#f5cf7e",
];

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

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn mix(seed: u64, label: &str, a: u64, b: u64) -> u64 {
    domain::rng::splitmix64(
        seed ^ fnv1a(label.as_bytes())
            ^ domain::rng::splitmix64(a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b),
    )
}

fn mix_attempt(seed: u64, label: &str, a: u64, b: u64, attempt: usize) -> u64 {
    mix(
        seed,
        label,
        a,
        (b << 8) ^ u64::try_from(attempt).unwrap_or(u64::MAX),
    )
}

fn pick(pool: &[String], hash: u64) -> &str {
    if pool.is_empty() {
        return "";
    }
    let index = usize::try_from(hash % u64::try_from(pool.len()).unwrap_or(1)).unwrap_or(0);
    &pool[index.min(pool.len() - 1)]
}

fn pick_str<'a>(pool: &'a [&'a str], hash: u64) -> &'a str {
    if pool.is_empty() {
        return "";
    }
    let index = usize::try_from(hash % u64::try_from(pool.len()).unwrap_or(1)).unwrap_or(0);
    pool[index.min(pool.len() - 1)]
}

fn slugify(value: &str) -> String {
    let mut slug = String::new();
    let mut pending_sep = false;
    for ch in value.chars() {
        if ch.is_ascii_alphanumeric() {
            if pending_sep && !slug.is_empty() {
                slug.push('-');
            }
            pending_sep = false;
            slug.push(ch.to_ascii_lowercase());
        } else {
            pending_sep = true;
        }
    }
    if slug.is_empty() {
        return "agent".to_string();
    }
    slug.truncate(64);
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "agent".to_string()
    } else {
        slug
    }
}

fn code_name_match(candidate: &str, used_names: &BTreeSet<String>) -> bool {
    used_names
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(candidate))
}

fn name_is_safe(name: &str) -> bool {
    !name.trim().is_empty()
        && name == name.trim()
        && name.len() <= 80
        && name.is_ascii()
        && !name.contains('<')
        && !name.contains('>')
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '\'' | '&' | '.' | '-'))
        && !AgentIdentityConfig::contains_banned_token(name)
}

fn text_is_safe(value: &str, max_len: usize) -> bool {
    !value.trim().is_empty()
        && value.len() <= max_len
        && value.is_ascii()
        && !value.contains('<')
        && !value.contains('>')
        && !value.contains('{')
        && !value.contains('}')
        && !AgentIdentityConfig::contains_banned_token(value)
}

fn unique_id(archetype: &str, serial: u64, used_ids: &BTreeSet<String>) -> String {
    let base = format!("firm_{archetype}_{serial}");
    if !used_ids.contains(&base) {
        return base;
    }
    for attempt in 1..=MAX_ID_ATTEMPTS {
        let candidate = format!("{base}_{attempt}");
        if !used_ids.contains(&candidate) {
            return candidate;
        }
    }
    format!("{base}_overflow_{}", mix(serial, "id_fallback", serial, 0))
}

fn pick_name(
    seed: u64,
    archetype: &str,
    serial: u64,
    pools: &AgentIdentityConfig,
    attempt: usize,
) -> (String, String, String, String, String) {
    let arch_hash = fnv1a(archetype.as_bytes()) & 0xFFFF_FFFF;
    let first = pick(
        &pools.first_name_parts,
        mix_attempt(seed, "identity_first", arch_hash, serial, attempt),
    )
    .to_string();
    let second = pick(
        &pools.second_name_parts,
        mix_attempt(seed, "identity_second", arch_hash, serial, attempt),
    )
    .to_string();
    let prefix = pick(
        &pools.name_prefixes,
        mix_attempt(seed, "identity_prefix", arch_hash, serial, attempt),
    )
    .to_string();
    let suffix = pick(
        &pools.name_suffixes,
        mix_attempt(seed, "identity_suffix", arch_hash, serial, attempt),
    )
    .to_string();
    let style = mix_attempt(seed, "identity_style", arch_hash, serial, attempt) % 3;
    let name = match style {
        0 => format!("{prefix} {first} {suffix}"),
        1 => format!("{first} {second} {suffix}"),
        _ => format!("{prefix} {second} {suffix}"),
    };
    (name, first, second, prefix, suffix)
}

fn initials_for(name: &str, archetype: &str) -> String {
    let mut initials = String::new();
    for word in name.split_whitespace() {
        if let Some(ch) = word.chars().find(char::is_ascii_alphanumeric) {
            initials.push(ch.to_ascii_uppercase());
            if initials.len() == 2 {
                break;
            }
        }
    }
    if initials.len() < 2 {
        for ch in archetype.chars().filter(char::is_ascii_alphanumeric) {
            initials.push(ch.to_ascii_uppercase());
            if initials.len() == 2 {
                break;
            }
        }
    }
    while initials.len() < 2 {
        initials.push('X');
    }
    initials
}

fn tags_for(archetype: &str) -> (&'static [&'static str], &'static [&'static str]) {
    // (risk profiles, category pairs as flat slices of even length)
    match archetype {
        "market_maker" => (
            &["balanced", "conservative"],
            &[
                "rifles",
                "pistols",
                "smgs",
                "heavy",
                "rifles",
                "cases_capsules",
            ],
        ),
        "flipper" => (
            &["balanced", "aggressive"],
            &[
                "pistols",
                "smgs",
                "rifles",
                "stickers",
                "cases_capsules",
                "keys",
            ],
        ),
        "sniper" => (
            &["aggressive", "balanced"],
            &[
                "rifles",
                "pistols",
                "cases_capsules",
                "keys",
                "stickers",
                "pistols",
            ],
        ),
        "collector_fund" => (
            &["conservative", "balanced"],
            &[
                "rifles",
                "collectibles",
                "stickers",
                "collectibles",
                "knives",
                "gloves",
            ],
        ),
        "whale" => (
            &["aggressive", "balanced"],
            &["rifles", "pistols", "smgs", "heavy", "gloves", "knives"],
        ),
        "casual_cohort" => (
            &["balanced"],
            &[
                "rifles",
                "pistols",
                "cases_capsules",
                "stickers",
                "cases_capsules",
                "keys",
            ],
        ),
        "unboxer_alchemist" => (
            &["balanced", "aggressive"],
            &[
                "cases_capsules",
                "keys",
                "knives",
                "gloves",
                "cases_capsules",
                "stickers",
            ],
        ),
        "analyst" => (
            &["balanced", "conservative"],
            &[
                "rifles",
                "knives",
                "cases_capsules",
                "stickers",
                "pistols",
                "smgs",
            ],
        ),
        _ => (&["balanced"], &["rifles", "pistols"]),
    }
}

fn tags_and_traits(
    seed: u64,
    archetype: &str,
    serial: u64,
    pools: &AgentIdentityConfig,
    attempt: usize,
) -> (Vec<String>, String, Vec<String>) {
    let arch_hash = fnv1a(archetype.as_bytes()) & 0xFFFF_FFFF;
    let (risks, pairs) = tags_for(archetype);
    let risk = pick_str(
        risks,
        mix_attempt(seed, "identity_risk", arch_hash, serial, attempt),
    )
    .to_string();
    let pair_count = pairs.len() / 2;
    let pair_index = if pair_count == 0 {
        0
    } else {
        usize::try_from(
            mix_attempt(seed, "identity_home", arch_hash, serial, attempt)
                % u64::try_from(pair_count).unwrap_or(1),
        )
        .unwrap_or(0)
        .min(pair_count - 1)
    };
    let home_categories = vec![
        pairs[pair_index * 2].to_string(),
        pairs[pair_index * 2 + 1].to_string(),
    ];

    let vocab = &pools.trait_vocabulary;
    let max_traits = vocab.len().min(4);
    let trait_count = if max_traits < 2 {
        max_traits
    } else {
        2 + usize::try_from(
            mix_attempt(seed, "identity_trait_count", arch_hash, serial, attempt) % 3,
        )
        .unwrap_or(0)
    }
    .min(6);
    let mut traits = Vec::with_capacity(trait_count);
    if !vocab.is_empty() {
        let len_u64 = u64::try_from(vocab.len()).unwrap_or(1);
        let start = mix_attempt(seed, "identity_trait_start", arch_hash, serial, attempt) % len_u64;
        let step =
            1 + (mix_attempt(seed, "identity_trait_step", arch_hash, serial, attempt) % len_u64);
        let mut index = start;
        let mut guard = 0_usize;
        while traits.len() < trait_count && guard < vocab.len().saturating_mul(2) {
            let trait_id = &vocab[usize::try_from(index).unwrap_or(0) % vocab.len()];
            if !traits.iter().any(|existing| existing == trait_id) {
                traits.push(trait_id.clone());
            }
            index = (index.saturating_add(step)) % len_u64;
            guard += 1;
        }
        // Deterministic bounded fallback if the stride visited too few entries.
        for trait_id in vocab {
            if traits.len() >= trait_count {
                break;
            }
            if !traits.iter().any(|existing| existing == trait_id) {
                traits.push(trait_id.clone());
            }
        }
    }
    (home_categories, risk, traits)
}

#[allow(clippy::too_many_arguments)]
fn expand_template(
    template: &str,
    name: &str,
    archetype: &str,
    label: &str,
    category: &str,
    trait_id: &str,
    prefix: &str,
    suffix: &str,
) -> String {
    template
        .replace("{name}", name)
        .replace("{archetype}", &archetype.replace('_', " "))
        .replace("{label}", label)
        .replace("{category}", category)
        .replace("{trait}", trait_id)
        .replace("{prefix}", prefix)
        .replace("{suffix}", suffix)
}

#[allow(clippy::too_many_arguments)]
fn build_identity(
    id: String,
    name: &str,
    slug: String,
    archetype: &str,
    traits: &[String],
    risk_profile: String,
    home_categories: Vec<String>,
    color: String,
    tagline: String,
    bio: String,
    strategy_style: String,
    risk_tolerance_bps: i64,
    horizon_ticks: u32,
) -> GeneratedIdentity {
    GeneratedIdentity {
        id,
        slug,
        name: name.to_string(),
        archetype: archetype.to_string(),
        initials: initials_for(name, archetype),
        color,
        tagline,
        bio,
        home_categories,
        risk_profile,
        strategy_traits: traits.to_vec(),
        strategy_style,
        risk_tolerance_bps,
        horizon_ticks,
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    fn test_pools() -> AgentIdentityConfig {
        AgentIdentityConfig {
            note: "test".to_string(),
            first_name_parts: vec!["Alder".into(), "Bram".into(), "Celia".into()],
            second_name_parts: vec!["Ashby".into(), "Calder".into(), "Dunmore".into()],
            name_prefixes: vec!["North".into(), "Iron".into()],
            name_suffixes: vec!["Capital".into(), "Group".into()],
            archetype_labels: std::collections::BTreeMap::from([
                (
                    "flipper".to_string(),
                    vec!["Flip Desk".into(), "Turn Crew".into()],
                ),
                (
                    "analyst".to_string(),
                    vec!["Research Desk".into(), "Signal Office".into()],
                ),
            ]),
            bio_templates: vec![
                "{name} runs {label} across {category} using {trait}.".to_string(),
                "Founded as {label}, {name} reads {category} depth.".to_string(),
            ],
            tagline_templates: vec![
                "Measured {trait} flow in every {category} book.".to_string(),
                "{label} built on {category} patience.".to_string(),
            ],
            trait_vocabulary: vec![
                "patient_entry".into(),
                "fast_reaction".into(),
                "deep_liquidity".into(),
                "tight_spread".into(),
                "risk_averse".into(),
                "risk_seeking".into(),
                "momentum_reader".into(),
                "value_hunter".into(),
            ],
        }
    }

    #[test]
    fn slugify_and_initials_are_ascii_safe() {
        assert_eq!(slugify("North Alder Capital"), "north-alder-capital");
        assert_eq!(slugify("  --  "), "agent");
        assert_eq!(initials_for("North Alder Capital", "flipper"), "NA");
        assert_eq!(initials_for("", "analyst"), "AN");
        assert!(name_is_safe("North Alder Capital"));
        assert!(!name_is_safe("North <Alder> Capital"));
        assert!(!name_is_safe("North Scam Capital"));
    }

    #[test]
    fn generator_is_deterministic_and_bounded_under_collisions() {
        let pools = test_pools();
        let empty_ids = BTreeSet::new();
        let empty_names = BTreeSet::new();
        let empty_slugs = BTreeSet::new();
        let first = generate_agent_identity(
            7,
            "flipper",
            3,
            &pools,
            &empty_ids,
            &empty_names,
            &empty_slugs,
        );
        assert_eq!(first.id, "firm_flipper_3");
        assert!(name_is_safe(&first.name));
        assert!(!first.strategy_traits.is_empty());
        assert!(!first.home_categories.is_empty());
        assert!(first.slug.chars().all(|ch| {
            ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_'
        }));

        let mut ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut slugs = BTreeSet::new();
        for serial in 1..=32_u64 {
            let identity =
                generate_agent_identity(11, "flipper", serial, &pools, &ids, &names, &slugs);
            assert!(ids.insert(identity.id.clone()));
            assert!(names.insert(identity.name.to_ascii_lowercase()));
            assert!(slugs.insert(identity.slug.clone()));
        }
        assert_eq!(ids.len(), 32);
    }
}
