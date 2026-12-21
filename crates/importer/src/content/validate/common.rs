//! Shared helpers for content validation: text hygiene, id safety, envelope
//! and uniqueness checks.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::{CONTENT_SCHEMA_VERSION, ContentEnvelope};

pub(crate) const MAX_TITLE_LEN: usize = 120;
pub(crate) const MAX_DESCRIPTION_LEN: usize = 400;
pub(crate) const MAX_BIO_LEN: usize = 400;
pub(crate) const MAX_JOURNAL_LEN: usize = 400;
pub(crate) const MAX_TAGLINE_LEN: usize = 80;
pub(crate) const MAX_HEADLINE_LEN: usize = 200;
pub(crate) const MAX_TEMPLATE_LEN: usize = 300;

/// Content ids: lowercase alphanumerics, dashes and underscores only.
pub(crate) fn is_safe_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 80
        && id
            .chars()
            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_')
}

pub(crate) fn is_hex_color(color: &str) -> bool {
    color
        .strip_prefix('#')
        .is_some_and(|hex| hex.len() == 6 && hex.chars().all(|ch| ch.is_ascii_hexdigit()))
}

/// Checks a user-facing text field: non-empty, bounded, plain (no HTML) and
/// free of placeholder markers.
pub(crate) fn check_text(value: &str, label: &str, max: usize) -> Result<()> {
    if value.trim().is_empty() {
        bail!("{label} must not be empty");
    }
    if value.chars().count() > max {
        bail!(
            "{label} is {} chars long, maximum is {max}",
            value.chars().count()
        );
    }
    if value.contains('<') || value.contains('>') {
        bail!("{label} must not contain HTML (found angle brackets)");
    }
    let lower = value.to_lowercase();
    for forbidden in ["todo", "lorem", "fixme"] {
        if lower.contains(forbidden) {
            bail!("{label} contains a forbidden placeholder marker `{forbidden}`");
        }
    }
    Ok(())
}

/// Checks the shared envelope fields of a content file.
pub(crate) fn check_envelope<T>(envelope: &ContentEnvelope<T>, file: &str) -> Result<()> {
    if envelope.schema_version != CONTENT_SCHEMA_VERSION {
        bail!(
            "content file `{file}` has schema_version {}, expected {CONTENT_SCHEMA_VERSION}",
            envelope.schema_version
        );
    }
    check_text(&envelope.content_version, "content_version", 32)?;
    check_text(&envelope.generated_at, "generated_at", 32)?;
    let parsed = time::OffsetDateTime::parse(
        envelope.generated_at.trim(),
        &time::format_description::well_known::Rfc3339,
    )
    .map_err(|err| anyhow::anyhow!("generated_at must be a UTC RFC 3339 timestamp: {err}"))?;
    if parsed.offset() != time::UtcOffset::UTC {
        bail!("generated_at must be a UTC RFC 3339 timestamp");
    }
    Ok(())
}

/// Extracts every `{placeholder}` token from a template string.
pub(crate) fn placeholders_in(text: &str) -> BTreeSet<String> {
    text.split('{')
        .skip(1)
        .filter_map(|part| part.split_once('}').map(|(name, _)| format!("{{{name}}}")))
        .filter(|token| {
            token
                .strip_prefix('{')
                .and_then(|name| name.strip_suffix('}'))
                .is_some_and(|name| {
                    !name.is_empty()
                        && name
                            .chars()
                            .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
                })
        })
        .collect()
}

/// Asserts every id is unique within an iterable and stores them in a set.
pub(crate) fn unique_ids<'a>(
    ids: impl IntoIterator<Item = &'a str>,
    what: &str,
) -> Result<BTreeSet<String>> {
    let mut seen = BTreeSet::new();
    for id in ids {
        if !seen.insert(id.to_owned()) {
            bail!("duplicate {what} id `{id}`");
        }
    }
    Ok(seen)
}
