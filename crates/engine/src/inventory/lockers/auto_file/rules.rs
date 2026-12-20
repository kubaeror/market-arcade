//! Auto-file rule data types, validation, CRUD and ordering.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::WorldError;

/// Conditions for an auto-file rule (all supplied conditions must match).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AutoFileConditions {
    /// Category id equality.
    #[serde(default)]
    pub category: Option<String>,
    /// Container/base kind equality (`case`, `sticker_capsule`, …).
    #[serde(default)]
    pub container_type: Option<String>,
    /// Rarity id equality.
    #[serde(default)]
    pub rarity: Option<String>,
    /// Collection id equality.
    #[serde(default)]
    pub collection: Option<String>,
    /// Minimum unit FVM value in cents.
    #[serde(default)]
    pub min_value_cents: Option<i64>,
    /// Tag contained in the SKU catalog tags.
    #[serde(default)]
    pub tag: Option<String>,
    /// Source label equality (`vault`, `container`, `armory`, …).
    #[serde(default)]
    pub source: Option<String>,
    /// Match Armory-sourced acquisitions (true) or non-Armory (false).
    #[serde(default)]
    pub armory: Option<bool>,
}

/// Ordered auto-file rule stored on a profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoFileRule {
    /// Rule id (`rule_1`, …).
    pub id: String,
    /// Optional display name.
    #[serde(default)]
    pub name: Option<String>,
    /// Whether the rule is active.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Target locker id.
    pub locker_id: String,
    /// Conditions (all must match).
    pub conditions: AutoFileConditions,
}

const fn default_true() -> bool {
    true
}

/// Input used to create or replace an auto-file rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoFileRuleInput {
    /// Optional display name.
    #[serde(default)]
    pub name: Option<String>,
    /// Whether the rule is active (defaults to true).
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Target locker id.
    pub locker_id: String,
    /// Conditions (all must match).
    pub conditions: AutoFileConditions,
}

/// Partial update for an auto-file rule.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AutoFileRuleUpdate {
    /// New display name.
    #[serde(default)]
    pub name: Option<String>,
    /// New enabled flag.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// New target locker id.
    #[serde(default)]
    pub locker_id: Option<String>,
    /// Replacement conditions.
    #[serde(default)]
    pub conditions: Option<AutoFileConditions>,
}

/// Preview row for `apply_rules_now`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoFileMove {
    /// `instance` or `stack`.
    pub kind: String,
    /// Instance or stack id.
    pub item_id: String,
    /// SKU id.
    pub sku: String,
    /// Current locker id (`None` = Main Shelf).
    pub from_locker_id: Option<String>,
    /// Target locker id.
    pub to_locker_id: String,
    /// First matching rule id.
    pub rule_id: String,
}

/// Result of `apply_rules_now`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyAutoFileResult {
    /// Whether this was a dry-run preview.
    pub dry_run: bool,
    /// Planned/applied moves.
    pub moves: Vec<AutoFileMove>,
    /// Instances moved/applied.
    pub moved_instances: usize,
    /// Stacks moved/applied.
    pub moved_stacks: usize,
}

impl crate::world::World {
    fn validate_rule_input(
        &self,
        profile_id: &str,
        input: &AutoFileRuleInput,
    ) -> Result<(), WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if !profile
            .lockers
            .iter()
            .any(|locker| locker.id == input.locker_id)
        {
            return Err(WorldError::LockerNotFound);
        }
        if let Some(name) = &input.name
            && (name.trim().is_empty()
                || name.chars().count() > 48
                || name.chars().any(char::is_control))
        {
            return Err(WorldError::InvalidAutoFileRule(
                "rule name must be 1-48 printable characters".to_string(),
            ));
        }
        let c = &input.conditions;
        let any = c.category.is_some()
            || c.container_type.is_some()
            || c.rarity.is_some()
            || c.collection.is_some()
            || c.min_value_cents.is_some()
            || c.tag.is_some()
            || c.source.is_some()
            || c.armory.is_some();
        if !any {
            return Err(WorldError::InvalidAutoFileRule(
                "at least one condition is required".to_string(),
            ));
        }
        if let Some(category) = &c.category
            && !self
                .catalog
                .skus
                .values()
                .any(|meta| &meta.category == category)
        {
            return Err(WorldError::InvalidAutoFileRule(format!(
                "unknown category `{category}`"
            )));
        }
        if let Some(rarity) = &c.rarity
            && self.catalog.rarity_tier(rarity).is_none()
        {
            return Err(WorldError::InvalidAutoFileRule(format!(
                "unknown rarity `{rarity}`"
            )));
        }
        if let Some(min) = c.min_value_cents
            && min < 0
        {
            return Err(WorldError::InvalidAutoFileRule(
                "min_value_cents must be non-negative".to_string(),
            ));
        }
        for (label, value) in [
            ("container_type", c.container_type.as_deref()),
            ("tag", c.tag.as_deref()),
            ("source", c.source.as_deref()),
        ] {
            if let Some(value) = value
                && (value.trim().is_empty() || value.len() > 48)
            {
                return Err(WorldError::InvalidAutoFileRule(format!(
                    "{label} must be 1-48 characters"
                )));
            }
        }
        Ok(())
    }

    /// Creates an ordered auto-file rule (max `max_auto_file_rules`).
    ///
    /// # Errors
    ///
    /// Returns structured locker/rule validation errors.
    pub fn create_auto_file_rule(
        &mut self,
        profile_id: &str,
        input: &AutoFileRuleInput,
    ) -> Result<AutoFileRule, WorldError> {
        self.validate_rule_input(profile_id, input)?;
        let max_rules = self.rules.lockers.max_auto_file_rules;
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if u32::try_from(profile.auto_file_rules.len()).unwrap_or(u32::MAX) >= max_rules {
            return Err(WorldError::InvalidAutoFileRule(format!(
                "auto-file rule limit reached (maximum {max_rules})"
            )));
        }
        let next_id = profile
            .auto_file_rules
            .iter()
            .filter_map(|rule| rule.id.strip_prefix("rule_")?.parse::<u64>().ok())
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let rule = AutoFileRule {
            id: format!("rule_{next_id}"),
            name: input.name.clone(),
            enabled: input.enabled,
            locker_id: input.locker_id.clone(),
            conditions: input.conditions.clone(),
        };
        let profile = self
            .profile_mut(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        profile.auto_file_rules.push(rule.clone());
        self.revision = self.revision.saturating_add(1);
        Ok(rule)
    }

    /// Updates an existing auto-file rule in place, preserving order.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::RuleNotFound`] or validation errors.
    pub fn update_auto_file_rule(
        &mut self,
        profile_id: &str,
        rule_id: &str,
        update: &AutoFileRuleUpdate,
    ) -> Result<AutoFileRule, WorldError> {
        let existing = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?
            .auto_file_rules
            .iter()
            .find(|rule| rule.id == rule_id)
            .cloned()
            .ok_or(WorldError::RuleNotFound)?;
        let input = AutoFileRuleInput {
            name: update.name.clone().or(existing.name),
            enabled: update.enabled.unwrap_or(existing.enabled),
            locker_id: update.locker_id.clone().unwrap_or(existing.locker_id),
            conditions: update.conditions.clone().unwrap_or(existing.conditions),
        };
        self.validate_rule_input(profile_id, &input)?;
        let updated = AutoFileRule {
            id: existing.id,
            name: input.name,
            enabled: input.enabled,
            locker_id: input.locker_id,
            conditions: input.conditions,
        };
        if let Some(profile) = self.profile_mut(profile_id)
            && let Some(slot) = profile
                .auto_file_rules
                .iter_mut()
                .find(|rule| rule.id == rule_id)
        {
            *slot = updated.clone();
        }
        self.revision = self.revision.saturating_add(1);
        Ok(updated)
    }

    /// Deletes an auto-file rule.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::RuleNotFound`] when unknown.
    pub fn delete_auto_file_rule(
        &mut self,
        profile_id: &str,
        rule_id: &str,
    ) -> Result<AutoFileRule, WorldError> {
        let profile = self
            .profile_mut(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        let index = profile
            .auto_file_rules
            .iter()
            .position(|rule| rule.id == rule_id)
            .ok_or(WorldError::RuleNotFound)?;
        let removed = profile.auto_file_rules.remove(index);
        self.revision = self.revision.saturating_add(1);
        Ok(removed)
    }

    /// Reorders rules to match `rule_ids` (must be a permutation of existing).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidAutoFileRule`] when ids do not match.
    pub fn reorder_auto_file_rules(
        &mut self,
        profile_id: &str,
        rule_ids: &[String],
    ) -> Result<Vec<AutoFileRule>, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.auto_file_rules.len() != rule_ids.len() {
            return Err(WorldError::InvalidAutoFileRule(
                "reorder must list every rule id exactly once".to_string(),
            ));
        }
        let mut map: BTreeMap<String, AutoFileRule> = profile
            .auto_file_rules
            .iter()
            .cloned()
            .map(|rule| (rule.id.clone(), rule))
            .collect();
        let mut ordered = Vec::with_capacity(rule_ids.len());
        for id in rule_ids {
            let Some(rule) = map.remove(id) else {
                return Err(WorldError::InvalidAutoFileRule(format!(
                    "unknown or duplicate rule id `{id}`"
                )));
            };
            ordered.push(rule);
        }
        if !map.is_empty() {
            return Err(WorldError::InvalidAutoFileRule(
                "reorder must list every rule id exactly once".to_string(),
            ));
        }
        let profile = self
            .profile_mut(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        profile.auto_file_rules.clone_from(&ordered);
        self.revision = self.revision.saturating_add(1);
        Ok(ordered)
    }
}
