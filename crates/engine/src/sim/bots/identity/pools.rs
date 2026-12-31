use std::collections::BTreeSet;

use domain::content::AgentIdentityConfig;

use super::hash::{fnv1a, mix, mix_attempt, pick, pick_str};
use super::rebrand::GeneratedIdentity;

/// Maximum deterministic name/slug collision retries before the guaranteed
/// id-derived fallback variant.
pub(super) const MAX_COLLISION_ATTEMPTS: usize = 128;
/// Maximum deterministic id suffix retries.
const MAX_ID_ATTEMPTS: usize = 16_384;

/// Bounded color palette matching existing firm/analyst avatar conventions.
pub(super) const IDENTITY_PALETTE: [&str; 22] = [
    "#2e5d8f", "#4a6fa5", "#3f5c74", "#2e6e8f", "#c2703d", "#8f7ac2", "#3aa17e", "#d18a2a",
    "#c9a227", "#6b3f7a", "#9c5a2e", "#a3415c", "#2f6e63", "#b9b9c4", "#7d6a3a", "#22303a",
    "#5c7a4f", "#7fb2e5", "#8fc8e8", "#c39bd1", "#a8c98f", "#f5cf7e",
];

pub(super) fn slugify(value: &str) -> String {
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

pub(super) fn code_name_match(candidate: &str, used_names: &BTreeSet<String>) -> bool {
    used_names
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(candidate))
}

pub(super) fn name_is_safe(name: &str) -> bool {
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

pub(super) fn text_is_safe(value: &str, max_len: usize) -> bool {
    !value.trim().is_empty()
        && value.len() <= max_len
        && value.is_ascii()
        && !value.contains('<')
        && !value.contains('>')
        && !value.contains('{')
        && !value.contains('}')
        && !AgentIdentityConfig::contains_banned_token(value)
}

pub(super) fn unique_id(archetype: &str, serial: u64, used_ids: &BTreeSet<String>) -> String {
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

pub(super) fn pick_name(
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

pub(super) fn initials_for(name: &str, archetype: &str) -> String {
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

pub(super) fn tags_and_traits(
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
pub(super) fn expand_template(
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
pub(super) fn build_identity(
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
