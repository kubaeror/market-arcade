//! Profile-scoped trade journal annotations (strategy tags, notes, thesis).
//!
//! Purely cosmetic player annotations: no economic, ledger, tape, MIB,
//! league or valuation side effects. Annotations are persisted in the world
//! snapshot and keyed by a client-provided journal entry id (for example a
//! Global Tape print id or a private Quiet Desk history id).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::world::World;

/// Maximum annotated entries retained per profile.
pub const MAX_TRADE_JOURNAL_ENTRIES_PER_PROFILE: usize = 500;
/// Maximum strategy tags per journal entry.
pub const MAX_TRADE_JOURNAL_TAGS: usize = 8;
/// Maximum characters per strategy tag.
pub const MAX_TRADE_JOURNAL_TAG_CHARS: usize = 24;
/// Maximum characters for a journal note or thesis.
pub const MAX_TRADE_JOURNAL_TEXT_CHARS: usize = 2_000;
/// Maximum characters for an entry id.
pub const MAX_TRADE_JOURNAL_ENTRY_ID_CHARS: usize = 120;

/// One persisted annotation for a journal entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TradeJournalAnnotation {
    /// Client-provided journal entry id (`tape-123`, `quiet-qled_000001`, …).
    pub entry_id: String,
    /// Player-chosen strategy tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Free-form note.
    #[serde(default)]
    pub note: String,
    /// Free-form thesis.
    #[serde(default)]
    pub thesis: String,
    /// Real UTC last-update timestamp in milliseconds.
    pub updated_at_ms: i64,
}

/// All trade journal annotations, keyed by profile id then entry id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TradeJournalState {
    /// Per-profile annotations.
    #[serde(default)]
    pub profiles: BTreeMap<String, BTreeMap<String, TradeJournalAnnotation>>,
}

/// Partial update request for one journal entry. Omitted fields keep their
/// stored value.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TradeJournalNoteRequest {
    /// Replacement strategy tags.
    #[serde(default)]
    pub tags: Option<Vec<String>>,
    /// Replacement note.
    #[serde(default)]
    pub note: Option<String>,
    /// Replacement thesis.
    #[serde(default)]
    pub thesis: Option<String>,
}

fn validate_entry_id(raw: &str) -> Result<String, WorldError> {
    let entry_id = raw.trim();
    let count = entry_id.chars().count();
    if count == 0 || count > MAX_TRADE_JOURNAL_ENTRY_ID_CHARS {
        return Err(WorldError::InvalidTradeJournal(format!(
            "entry id must be 1-{MAX_TRADE_JOURNAL_ENTRY_ID_CHARS} characters"
        )));
    }
    let valid = entry_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | ':'));
    if !valid {
        return Err(WorldError::InvalidTradeJournal(
            "entry id may only contain letters, digits, '_', '-', '.' and ':'".to_string(),
        ));
    }
    Ok(entry_id.to_string())
}

fn validate_text(field: &str, raw: &str) -> Result<String, WorldError> {
    let trimmed = raw.trim();
    if trimmed.chars().count() > MAX_TRADE_JOURNAL_TEXT_CHARS {
        return Err(WorldError::InvalidTradeJournal(format!(
            "{field} must be at most {MAX_TRADE_JOURNAL_TEXT_CHARS} characters"
        )));
    }
    if trimmed
        .chars()
        .any(|c| c.is_control() && c != '\n' && c != '\t')
    {
        return Err(WorldError::InvalidTradeJournal(format!(
            "{field} must not contain control characters"
        )));
    }
    Ok(trimmed.to_string())
}

fn validate_tags(raw: &[String]) -> Result<Vec<String>, WorldError> {
    let mut tags: Vec<String> = Vec::new();
    for value in raw {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        if trimmed.chars().count() > MAX_TRADE_JOURNAL_TAG_CHARS {
            return Err(WorldError::InvalidTradeJournal(format!(
                "tags must be at most {MAX_TRADE_JOURNAL_TAG_CHARS} characters"
            )));
        }
        if trimmed.chars().any(char::is_control) {
            return Err(WorldError::InvalidTradeJournal(
                "tags must not contain control characters".to_string(),
            ));
        }
        let normalized = trimmed.to_lowercase();
        if tags.iter().any(|tag| tag.to_lowercase() == normalized) {
            continue;
        }
        tags.push(trimmed.to_string());
    }
    if tags.len() > MAX_TRADE_JOURNAL_TAGS {
        return Err(WorldError::InvalidTradeJournal(format!(
            "at most {MAX_TRADE_JOURNAL_TAGS} tags are allowed"
        )));
    }
    Ok(tags)
}

struct PreparedTradeJournalUpsert {
    entry_id: String,
    annotation: TradeJournalAnnotation,
    changed: bool,
}

impl World {
    /// Returns all journal annotations for `profile_id`, sorted by entry id.
    #[must_use]
    pub fn trade_journal_notes(&self, profile_id: &str) -> Vec<TradeJournalAnnotation> {
        self.trade_journal
            .profiles
            .get(profile_id)
            .map(|notes| notes.values().cloned().collect())
            .unwrap_or_default()
    }

    fn plan_trade_journal_upsert(
        &self,
        profile_id: &str,
        entry_id: &str,
        request: &TradeJournalNoteRequest,
        now_ms: i64,
    ) -> Result<PreparedTradeJournalUpsert, WorldError> {
        let Some(profile) = self.profile(profile_id) else {
            return Err(WorldError::ProfileNotFound);
        };
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        let entry_id = validate_entry_id(entry_id)?;
        let existing = self
            .trade_journal
            .profiles
            .get(profile_id)
            .and_then(|notes| notes.get(&entry_id))
            .cloned();
        if existing.is_none() {
            let count = self
                .trade_journal
                .profiles
                .get(profile_id)
                .map_or(0, BTreeMap::len);
            if count >= MAX_TRADE_JOURNAL_ENTRIES_PER_PROFILE {
                return Err(WorldError::InvalidTradeJournal(format!(
                    "at most {MAX_TRADE_JOURNAL_ENTRIES_PER_PROFILE} annotated entries are allowed per profile"
                )));
            }
        }
        let tags = match &request.tags {
            Some(tags) => validate_tags(tags)?,
            None => existing
                .as_ref()
                .map(|n| n.tags.clone())
                .unwrap_or_default(),
        };
        let note = match &request.note {
            Some(note) => validate_text("note", note)?,
            None => existing
                .as_ref()
                .map(|n| n.note.clone())
                .unwrap_or_default(),
        };
        let thesis = match &request.thesis {
            Some(thesis) => validate_text("thesis", thesis)?,
            None => existing
                .as_ref()
                .map(|n| n.thesis.clone())
                .unwrap_or_default(),
        };
        if let Some(existing) = &existing
            && existing.tags == tags
            && existing.note == note
            && existing.thesis == thesis
        {
            return Ok(PreparedTradeJournalUpsert {
                entry_id,
                annotation: existing.clone(),
                changed: false,
            });
        }
        let annotation = TradeJournalAnnotation {
            entry_id: entry_id.clone(),
            tags,
            note,
            thesis,
            updated_at_ms: now_ms,
        };
        Ok(PreparedTradeJournalUpsert {
            entry_id,
            annotation,
            changed: true,
        })
    }

    /// Returns `Some(existing)` when an upsert would be a no-op (identical
    /// validated values), or `None` when it would change world state. Runs the
    /// same validation/errors as [`World::upsert_trade_journal_note`] without
    /// mutating the world.
    ///
    /// # Errors
    ///
    /// Returns the same validation errors as
    /// [`World::upsert_trade_journal_note`].
    pub fn preview_trade_journal_upsert(
        &self,
        profile_id: &str,
        entry_id: &str,
        request: &TradeJournalNoteRequest,
        now_ms: i64,
    ) -> Result<Option<TradeJournalAnnotation>, WorldError> {
        let plan = self.plan_trade_journal_upsert(profile_id, entry_id, request, now_ms)?;
        Ok((!plan.changed).then_some(plan.annotation))
    }

    /// Returns whether a journal annotation exists for `entry_id` (used as a
    /// read-only no-op precheck before removing).
    ///
    /// # Errors
    ///
    /// Returns `profile_not_found`, `profile_retired` or `invalid_trade_journal`
    /// for a malformed entry id.
    pub fn preview_trade_journal_remove(
        &self,
        profile_id: &str,
        entry_id: &str,
    ) -> Result<bool, WorldError> {
        let Some(profile) = self.profile(profile_id) else {
            return Err(WorldError::ProfileNotFound);
        };
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        let entry_id = validate_entry_id(entry_id)?;
        Ok(self
            .trade_journal
            .profiles
            .get(profile_id)
            .is_some_and(|notes| notes.contains_key(&entry_id)))
    }

    /// Creates or updates one journal annotation.
    ///
    /// # Errors
    ///
    /// Returns `profile_not_found`, `profile_retired` or
    /// `invalid_trade_journal` for invalid ids/tags/text or when the
    /// per-profile annotation cap is reached.
    pub fn upsert_trade_journal_note(
        &mut self,
        profile_id: &str,
        entry_id: &str,
        request: &TradeJournalNoteRequest,
        now_ms: i64,
    ) -> Result<TradeJournalAnnotation, WorldError> {
        let plan = self.plan_trade_journal_upsert(profile_id, entry_id, request, now_ms)?;
        if plan.changed {
            self.trade_journal
                .profiles
                .entry(profile_id.to_string())
                .or_default()
                .insert(plan.entry_id, plan.annotation.clone());
            self.revision = self.revision.saturating_add(1);
        }
        Ok(plan.annotation)
    }

    /// Removes one journal annotation. Returns `true` when a row existed.
    ///
    /// # Errors
    ///
    /// Returns `profile_not_found`, `profile_retired` or `invalid_trade_journal`
    /// for a malformed entry id.
    pub fn remove_trade_journal_note(
        &mut self,
        profile_id: &str,
        entry_id: &str,
    ) -> Result<bool, WorldError> {
        let Some(profile) = self.profile(profile_id) else {
            return Err(WorldError::ProfileNotFound);
        };
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        let entry_id = validate_entry_id(entry_id)?;
        let removed = self
            .trade_journal
            .profiles
            .get_mut(profile_id)
            .and_then(|notes| notes.remove(&entry_id))
            .is_some();
        if removed {
            if self
                .trade_journal
                .profiles
                .get(profile_id)
                .is_some_and(BTreeMap::is_empty)
            {
                self.trade_journal.profiles.remove(profile_id);
            }
            self.revision = self.revision.saturating_add(1);
        }
        Ok(removed)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        MAX_TRADE_JOURNAL_TAG_CHARS, MAX_TRADE_JOURNAL_TAGS, TradeJournalNoteRequest,
        validate_entry_id, validate_tags, validate_text,
    };

    #[test]
    fn entry_id_validation() {
        assert_eq!(validate_entry_id(" tape-123 ").unwrap(), "tape-123");
        assert_eq!(
            validate_entry_id("quiet:qled_000001").unwrap(),
            "quiet:qled_000001"
        );
        assert!(validate_entry_id("").is_err());
        assert!(validate_entry_id("bad id").is_err());
        assert!(validate_entry_id("bad/id").is_err());
        assert!(validate_entry_id(&"a".repeat(121)).is_err());
    }

    #[test]
    fn tags_are_trimmed_deduped_and_bounded() {
        let tags = validate_tags(&[
            "  Flip ".to_string(),
            "flIP".to_string(),
            String::new(),
            "Event play".to_string(),
        ])
        .unwrap();
        assert_eq!(tags, vec!["Flip".to_string(), "Event play".to_string()]);
        assert!(validate_tags(&["x".repeat(MAX_TRADE_JOURNAL_TAG_CHARS + 1)]).is_err());
        let too_many: Vec<String> = (0..=MAX_TRADE_JOURNAL_TAGS)
            .map(|index| format!("tag{index}"))
            .collect();
        assert!(validate_tags(&too_many).is_err());
        assert!(validate_tags(&["line\nbreak".to_string()]).is_err());
    }

    #[test]
    fn note_text_validation_allows_newlines_but_not_controls() {
        assert_eq!(
            validate_text("note", "  thesis\nline two ").unwrap(),
            "thesis\nline two"
        );
        assert!(validate_text("note", &"a".repeat(2_001)).is_err());
        assert!(validate_text("note", "bad\u{0007}bell").is_err());
        let request = TradeJournalNoteRequest {
            tags: Some(vec!["Flip".to_string()]),
            note: Some("note".to_string()),
            thesis: None,
        };
        assert_eq!(request.tags.unwrap(), vec!["Flip".to_string()]);
    }
}
