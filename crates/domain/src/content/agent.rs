//! Generated-agent identity pools (`data/content/agent_identities.json`).
//!
//! The engine's procedural identity generator composes unique firm names,
//! archetype labels, bios, taglines and strategy traits from these bounded,
//! ASCII-safe pools. Validation rejects empty or undersized pools, duplicate
//! tokens (case-insensitive), offensive/banned substrings and unsafe display
//! text. All fields carry serde defaults so partial/legacy documents still
//! deserialize (and then fail validation with a precise reason).

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::DomainError;

use super::config::invalid_config;

/// Minimum entries in [`AgentIdentityConfig::first_name_parts`].
pub const MIN_FIRST_NAME_PARTS: usize = 16;
/// Minimum entries in [`AgentIdentityConfig::second_name_parts`].
pub const MIN_SECOND_NAME_PARTS: usize = 16;
/// Minimum entries in [`AgentIdentityConfig::name_prefixes`].
pub const MIN_NAME_PREFIXES: usize = 4;
/// Minimum entries in [`AgentIdentityConfig::name_suffixes`].
pub const MIN_NAME_SUFFIXES: usize = 4;
/// Minimum labels per archetype in [`AgentIdentityConfig::archetype_labels`].
pub const MIN_ARCHETYPE_LABELS: usize = 3;
/// Minimum entries in [`AgentIdentityConfig::bio_templates`].
pub const MIN_BIO_TEMPLATES: usize = 4;
/// Minimum entries in [`AgentIdentityConfig::tagline_templates`].
pub const MIN_TAGLINE_TEMPLATES: usize = 4;
/// Minimum entries in [`AgentIdentityConfig::trait_vocabulary`].
pub const MIN_TRAIT_VOCABULARY: usize = 8;

/// Firm archetypes that must each declare a label pool (the seven firm
/// archetypes plus the analyst/research desk pool).
pub const AGENT_ARCHETYPES: [&str; 8] = [
    "market_maker",
    "flipper",
    "sniper",
    "collector_fund",
    "whale",
    "casual_cohort",
    "unboxer_alchemist",
    "analyst",
];

/// Banned substrings (case-insensitive) rejected in every identity token,
/// label and template to keep generated public personas non-offensive.
pub const BANNED_IDENTITY_TOKENS: [&str; 10] = [
    "idiot", "moron", "scam", "fraud", "nazi", "slur", "hate", "bastard", "asshole", "fuck",
];

/// Placeholder names allowed in bio/tagline templates.
pub const AGENT_TEMPLATE_PLACEHOLDERS: [&str; 7] = [
    "name",
    "archetype",
    "label",
    "category",
    "trait",
    "prefix",
    "suffix",
];

const MAX_TOKEN_LEN: usize = 40;
const MAX_TEMPLATE_LEN: usize = 240;
const MAX_NOTE_LEN: usize = 400;

/// Generated-agent identity pools loaded from `agent_identities.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct AgentIdentityConfig {
    /// Human-readable description of the identity pool contract.
    #[serde(default)]
    pub note: String,
    /// Given-name / first name parts composed into founder names.
    #[serde(default)]
    pub first_name_parts: Vec<String>,
    /// Surname / second name parts composed into founder names.
    #[serde(default)]
    pub second_name_parts: Vec<String>,
    /// Brand prefixes composed into firm names.
    #[serde(default)]
    pub name_prefixes: Vec<String>,
    /// Brand suffixes composed into firm names.
    #[serde(default)]
    pub name_suffixes: Vec<String>,
    /// Human-readable desk labels keyed by archetype id.
    #[serde(default)]
    pub archetype_labels: BTreeMap<String, Vec<String>>,
    /// Bio templates using the canonical placeholder vocabulary: `{name}`,
    /// `{archetype}`, `{label}`, `{category}`, `{trait}`, `{prefix}` and
    /// `{suffix}` (see [`AGENT_TEMPLATE_PLACEHOLDERS`]).
    #[serde(default)]
    pub bio_templates: Vec<String>,
    /// Tagline templates using the same placeholder vocabulary.
    #[serde(default)]
    pub tagline_templates: Vec<String>,
    /// Machine-safe strategy trait identifiers (`snake_case`).
    #[serde(default)]
    pub trait_vocabulary: Vec<String>,
}

impl AgentIdentityConfig {
    /// Validates pool sizes, ASCII-safe display text, uniqueness and banned
    /// substring rules.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] naming the offending pool/token.
    #[allow(clippy::too_many_lines)]
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.note.trim().is_empty() {
            return Err(invalid_config(
                "invalid agent identities: note must not be empty",
            ));
        }
        validate_display_text(&self.note, "note", MAX_NOTE_LEN, true)?;

        validate_display_pool(
            &self.first_name_parts,
            "first_name_parts",
            MIN_FIRST_NAME_PARTS,
        )?;
        validate_display_pool(
            &self.second_name_parts,
            "second_name_parts",
            MIN_SECOND_NAME_PARTS,
        )?;
        validate_display_pool(&self.name_prefixes, "name_prefixes", MIN_NAME_PREFIXES)?;
        validate_display_pool(&self.name_suffixes, "name_suffixes", MIN_NAME_SUFFIXES)?;
        validate_template_pool(&self.bio_templates, "bio_templates", MIN_BIO_TEMPLATES)?;
        validate_template_pool(
            &self.tagline_templates,
            "tagline_templates",
            MIN_TAGLINE_TEMPLATES,
        )?;
        validate_trait_pool(&self.trait_vocabulary)?;

        for (archetype, labels) in &self.archetype_labels {
            if !is_safe_id(archetype) {
                return Err(invalid_config(format!(
                    "invalid agent identities: archetype_labels key `{archetype}` is not a safe id"
                )));
            }
            validate_display_pool(
                labels,
                &format!("archetype_labels.{archetype}"),
                MIN_ARCHETYPE_LABELS,
            )?;
        }
        for archetype in AGENT_ARCHETYPES {
            if !self.archetype_labels.contains_key(archetype) {
                return Err(invalid_config(format!(
                    "invalid agent identities: archetype_labels missing `{archetype}`"
                )));
            }
        }
        Ok(())
    }

    /// Whether a token contains a banned substring (case-insensitive).
    #[must_use]
    pub fn contains_banned_token(value: &str) -> bool {
        let lower = value.to_ascii_lowercase();
        BANNED_IDENTITY_TOKENS
            .iter()
            .any(|banned| lower.contains(banned))
    }
}

/// Parses `agent_identities.json` (minus envelope fields) into a validated
/// [`AgentIdentityConfig`] without performing any I/O.
pub(super) fn parse_agent_identities(value: &Value) -> Result<AgentIdentityConfig, DomainError> {
    let mut payload = value.as_object().cloned().ok_or_else(|| {
        invalid_config("invalid `agent_identities.json`: document must be a JSON object")
    })?;
    for key in ["schema_version", "content_version", "generated_at"] {
        payload.remove(key);
    }
    let config: AgentIdentityConfig = serde_json::from_value(Value::Object(payload))
        .map_err(|source| invalid_config(format!("invalid `agent_identities.json`: {source}")))?;
    config.validate()?;
    Ok(config)
}

fn is_safe_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 64
        && value
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-')
}

fn validate_display_pool(pool: &[String], label: &str, min: usize) -> Result<(), DomainError> {
    if pool.len() < min {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} must contain at least {min} tokens, found {}",
            pool.len()
        )));
    }
    let mut seen = BTreeSet::new();
    for token in pool {
        validate_display_text(token, label, MAX_TOKEN_LEN, false)?;
        let key = token.to_ascii_lowercase();
        if !seen.insert(key) {
            return Err(invalid_config(format!(
                "invalid agent identities: {label} contains duplicate token `{token}`"
            )));
        }
    }
    Ok(())
}

fn validate_trait_pool(pool: &[String]) -> Result<(), DomainError> {
    if pool.len() < MIN_TRAIT_VOCABULARY {
        return Err(invalid_config(format!(
            "invalid agent identities: trait_vocabulary must contain at least {MIN_TRAIT_VOCABULARY} tokens, found {}",
            pool.len()
        )));
    }
    let mut seen = BTreeSet::new();
    for token in pool {
        if token.is_empty()
            || token.len() > MAX_TOKEN_LEN
            || !token
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
        {
            return Err(invalid_config(format!(
                "invalid agent identities: trait_vocabulary token `{token}` must be ASCII snake_case"
            )));
        }
        if AgentIdentityConfig::contains_banned_token(token) {
            return Err(invalid_config(format!(
                "invalid agent identities: trait_vocabulary token `{token}` contains a banned token"
            )));
        }
        if !seen.insert(token.clone()) {
            return Err(invalid_config(format!(
                "invalid agent identities: trait_vocabulary contains duplicate token `{token}`"
            )));
        }
    }
    Ok(())
}

fn validate_display_text(
    token: &str,
    label: &str,
    max_len: usize,
    allow_punctuation: bool,
) -> Result<(), DomainError> {
    if token.trim().is_empty() || token != token.trim() {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} token `{token}` must be non-empty and trimmed"
        )));
    }
    if token.chars().count() > max_len {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} token `{token}` exceeds {max_len} chars"
        )));
    }
    if !token.is_ascii() {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} token `{token}` must be ASCII"
        )));
    }
    if token.contains('<') || token.contains('>') {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} token `{token}` must not contain HTML"
        )));
    }
    let chars_ok = token.chars().all(|ch| {
        ch.is_ascii_alphanumeric()
            || ch == ' '
            || (allow_punctuation
                && matches!(
                    ch,
                    ':' | ',' | '.' | ';' | '\'' | '"' | '-' | '(' | ')' | '/'
                ))
            || matches!(ch, '\'' | '&' | '.' | '-')
    });
    if !chars_ok {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} token `{token}` contains unsupported characters"
        )));
    }
    if AgentIdentityConfig::contains_banned_token(token) {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} token `{token}` contains a banned token"
        )));
    }
    Ok(())
}

fn validate_template_pool(pool: &[String], label: &str, min: usize) -> Result<(), DomainError> {
    if pool.len() < min {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} must contain at least {min} templates, found {}",
            pool.len()
        )));
    }
    let mut seen = BTreeSet::new();
    for template in pool {
        validate_template(template, label)?;
        let key = template.to_ascii_lowercase();
        if !seen.insert(key) {
            return Err(invalid_config(format!(
                "invalid agent identities: {label} contains duplicate template `{template}`"
            )));
        }
    }
    Ok(())
}

fn validate_template(template: &str, label: &str) -> Result<(), DomainError> {
    if template.trim().is_empty() || template != template.trim() {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} template must be non-empty and trimmed"
        )));
    }
    if template.chars().count() > MAX_TEMPLATE_LEN {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} template exceeds {MAX_TEMPLATE_LEN} chars"
        )));
    }
    if !template.is_ascii() {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} template must be ASCII"
        )));
    }
    if template.contains('<') || template.contains('>') {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} template must not contain HTML"
        )));
    }
    if AgentIdentityConfig::contains_banned_token(template) {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} template contains a banned token"
        )));
    }
    let lower = template.to_ascii_lowercase();
    if ["todo", "lorem", "fixme"]
        .iter()
        .any(|marker| lower.contains(marker))
    {
        return Err(invalid_config(format!(
            "invalid agent identities: {label} template contains a placeholder marker"
        )));
    }
    validate_placeholders(template, label)
}

fn validate_placeholders(template: &str, label: &str) -> Result<(), DomainError> {
    let mut chars = template.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '{' => {
                let mut name = String::new();
                let mut closed = false;
                for next in chars.by_ref() {
                    if next == '}' {
                        closed = true;
                        break;
                    }
                    name.push(next);
                }
                if !closed
                    || name.is_empty()
                    || !name
                        .chars()
                        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
                {
                    return Err(invalid_config(format!(
                        "invalid agent identities: {label} template has an invalid placeholder"
                    )));
                }
                if !AGENT_TEMPLATE_PLACEHOLDERS.contains(&name.as_str()) {
                    return Err(invalid_config(format!(
                        "invalid agent identities: {label} template has unknown placeholder `{{{name}}}`"
                    )));
                }
            }
            '}' => {
                return Err(invalid_config(format!(
                    "invalid agent identities: {label} template has an unbalanced brace"
                )));
            }
            _ => {}
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn banned_matching_is_case_insensitive() {
        assert!(AgentIdentityConfig::contains_banned_token(
            "Total Scam Desk"
        ));
        assert!(!AgentIdentityConfig::contains_banned_token("Quiet Capital"));
    }
}
