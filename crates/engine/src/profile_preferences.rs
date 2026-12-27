//! Per-profile bulk action presets and basket templates (T25/T26).
//!
//! Stored on [`crate::profile::Profile::preferences`] with a schema version and
//! strict validation. Default (empty) preferences are omitted from snapshots
//! so legacy snapshot bytes stay unchanged. Presets only fill client-side bulk
//! action fields; templates are sequences of limit sell legs that clients must
//! preview and confirm before execution.

use std::collections::BTreeSet;

use domain::pricebook::MAX_PRICE_CENTS;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::world::World;

/// Current profile preferences schema version.
pub const PROFILE_PREFERENCES_SCHEMA_VERSION: u32 = 1;
/// Maximum saved bulk presets per profile.
pub const BULK_PRESETS_MAX: usize = 20;
/// Maximum saved basket templates per profile.
pub const BASKET_TEMPLATES_MAX: usize = 10;
/// Maximum preset/template name length in characters.
pub const BULK_PRESET_NAME_MAX_CHARS: usize = 48;
/// Maximum preset/template id length in characters.
pub const BULK_PRESET_ID_MAX_CHARS: usize = 48;
/// Maximum number of SKU filters in one preset.
pub const BULK_PRESET_SKU_FILTERS_MAX: usize = 20;
/// Maximum length of one SKU filter or template leg SKU.
pub const BULK_PRESET_SKU_MAX_CHARS: usize = 96;
/// Maximum group quantity cap in one preset.
pub const BULK_PRESET_GROUP_QTY_MAX: u32 = 10_000;
/// Minimum allowed price offset in basis points (-50%).
pub const BULK_PRESET_PRICE_OFFSET_BPS_MIN: i32 = -5_000;
/// Maximum allowed price offset in basis points (+50%).
pub const BULK_PRESET_PRICE_OFFSET_BPS_MAX: i32 = 5_000;
/// Maximum legs in one basket template (matches the basket leg cap).
pub const BASKET_TEMPLATE_LEGS_MAX: usize = 10;
/// Maximum quantity for one template leg.
pub const BASKET_TEMPLATE_QTY_MAX: u32 = 1_000_000;
/// Maximum serialized profile preferences payload in bytes.
pub const PROFILE_PREFERENCES_MAX_BYTES: usize = 32_768;

/// Bulk modal kind a saved preset applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BulkPresetKind {
    /// Inventory → Market bulk listing modal.
    Listing,
    /// Inventory → Vault grouped buyback modal.
    VaultSell,
}

/// Deterministic group sort key for bulk modals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BulkPresetSort {
    /// Total group value in cents.
    Value,
    /// Lowest float micro-units in the group.
    Float,
    /// Rarity tier rank.
    Rarity,
    /// Liquidity tier rank.
    Liquidity,
}

/// Deterministic group sort direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BulkSortDir {
    /// Ascending field order.
    Asc,
    /// Descending field order.
    Desc,
}

/// One saved bulk action configuration (fills fields only; never executes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BulkPreset {
    /// Stable client-generated safe id (`[A-Za-z0-9_-]{1,48}`).
    pub id: String,
    /// Display name (trimmed, 1–48 characters).
    pub name: String,
    /// Which bulk modal consumes this preset.
    pub kind: BulkPresetKind,
    /// Price offset in basis points relative to the prefilled reference price.
    pub price_offset_bps: i32,
    /// Optional SKU substring filters (case-insensitive; max 20 unique values).
    #[serde(default)]
    pub sku_filters: Vec<String>,
    /// Maximum units per SKU group when applied.
    pub group_qty_cap: u32,
    /// Deterministic group sort key.
    pub sort_by: BulkPresetSort,
    /// Sort direction.
    pub sort_dir: BulkSortDir,
}

/// One guarded Market limit-sell leg in a basket template.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BasketTemplateLeg {
    /// Exact catalog SKU.
    pub sku: String,
    /// Units to list (`1..=1_000_000`).
    pub qty: u32,
    /// Limit price in integer cents (`1..=MAX_PRICE_CENTS`).
    pub price_cents: i64,
}

/// Saved sequence of guarded preview-confirm legs. Never auto-executes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BasketTemplate {
    /// Stable client-generated safe id (`[A-Za-z0-9_-]{1,48}`).
    pub id: String,
    /// Display name (trimmed, 1–48 characters).
    pub name: String,
    /// Ordered legs (`1..=10`).
    #[serde(default)]
    pub legs: Vec<BasketTemplateLeg>,
}

const fn default_schema_version() -> u32 {
    PROFILE_PREFERENCES_SCHEMA_VERSION
}

/// Bounded profile-scoped saved bulk presets and basket templates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ProfilePreferences {
    /// Schema version (currently `1`).
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    /// Saved bulk modal presets (max 20).
    #[serde(default)]
    pub bulk_presets: Vec<BulkPreset>,
    /// Saved guarded basket templates (max 10).
    #[serde(default)]
    pub basket_templates: Vec<BasketTemplate>,
}

impl Default for ProfilePreferences {
    fn default() -> Self {
        Self {
            schema_version: PROFILE_PREFERENCES_SCHEMA_VERSION,
            bulk_presets: Vec::new(),
            basket_templates: Vec::new(),
        }
    }
}

impl ProfilePreferences {
    /// Whether this document is the empty default (omitted from snapshots).
    #[must_use]
    pub fn is_default(&self) -> bool {
        self.schema_version == PROFILE_PREFERENCES_SCHEMA_VERSION
            && self.bulk_presets.is_empty()
            && self.basket_templates.is_empty()
    }
}

/// Partial preferences patch: absent fields leave stored arrays unchanged;
/// arrays replace the corresponding stored list (empty clears it).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfilePreferencesPatch {
    /// Optional schema version assertion/replacement (must be `1`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub schema_version: Option<u32>,
    /// Replacement bulk presets; absent leaves unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bulk_presets: Option<Vec<BulkPreset>>,
    /// Replacement basket templates; absent leaves unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub basket_templates: Option<Vec<BasketTemplate>>,
}

fn invalid(message: impl Into<String>) -> WorldError {
    WorldError::InvalidProfilePreferences(message.into())
}

fn validate_safe_id(label: &str, value: &str) -> Result<(), WorldError> {
    let count = value.chars().count();
    if count == 0 || count > BULK_PRESET_ID_MAX_CHARS {
        return Err(invalid(format!(
            "{label} id must be 1..={BULK_PRESET_ID_MAX_CHARS} characters"
        )));
    }
    if !value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return Err(invalid(format!(
            "{label} id `{value}` must contain only letters, digits, `_` or `-`"
        )));
    }
    Ok(())
}

fn validate_name(label: &str, value: &str) -> Result<(), WorldError> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed.chars().count() > BULK_PRESET_NAME_MAX_CHARS {
        return Err(invalid(format!(
            "{label} name must be non-empty and at most {BULK_PRESET_NAME_MAX_CHARS} characters"
        )));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(invalid(format!(
            "{label} name must not contain control characters"
        )));
    }
    Ok(())
}

fn validate_sku(label: &str, value: &str) -> Result<(), WorldError> {
    let count = value.chars().count();
    if count == 0 || count > BULK_PRESET_SKU_MAX_CHARS {
        return Err(invalid(format!(
            "{label} SKU must be non-empty and at most {BULK_PRESET_SKU_MAX_CHARS} characters"
        )));
    }
    if !value
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return Err(invalid(format!("{label} SKU `{value}` is malformed")));
    }
    Ok(())
}

/// Validates the bounded profile preferences shape and schema version.
///
/// # Errors
///
/// Returns [`WorldError::InvalidProfilePreferences`] for schema, cap, shape or
/// serialized-size violations.
#[allow(clippy::too_many_lines)]
pub fn validate_profile_preferences(preferences: &ProfilePreferences) -> Result<(), WorldError> {
    if preferences.schema_version != PROFILE_PREFERENCES_SCHEMA_VERSION {
        return Err(invalid(format!(
            "unsupported profile preferences schema_version {}, expected {PROFILE_PREFERENCES_SCHEMA_VERSION}",
            preferences.schema_version
        )));
    }
    if preferences.bulk_presets.len() > BULK_PRESETS_MAX {
        return Err(invalid(format!(
            "bulk_presets contains {} entries, max {BULK_PRESETS_MAX}",
            preferences.bulk_presets.len()
        )));
    }
    if preferences.basket_templates.len() > BASKET_TEMPLATES_MAX {
        return Err(invalid(format!(
            "basket_templates contains {} entries, max {BASKET_TEMPLATES_MAX}",
            preferences.basket_templates.len()
        )));
    }
    let mut seen_ids = BTreeSet::new();
    let mut seen_preset_names = BTreeSet::new();
    for preset in &preferences.bulk_presets {
        validate_safe_id("bulk preset", &preset.id)?;
        if !seen_ids.insert(preset.id.as_str()) {
            return Err(invalid(format!(
                "duplicate profile preference id `{}`",
                preset.id
            )));
        }
        validate_name("bulk preset", &preset.name)?;
        let name_key = format!("{:?}:{}", preset.kind, preset.name.trim().to_lowercase());
        if !seen_preset_names.insert(name_key) {
            return Err(invalid(format!(
                "duplicate bulk preset name `{}` for kind",
                preset.name.trim()
            )));
        }
        if !(BULK_PRESET_PRICE_OFFSET_BPS_MIN..=BULK_PRESET_PRICE_OFFSET_BPS_MAX)
            .contains(&preset.price_offset_bps)
        {
            return Err(invalid(format!(
                "price_offset_bps must be in {BULK_PRESET_PRICE_OFFSET_BPS_MIN}..={BULK_PRESET_PRICE_OFFSET_BPS_MAX}, got {}",
                preset.price_offset_bps
            )));
        }
        if preset.sku_filters.len() > BULK_PRESET_SKU_FILTERS_MAX {
            return Err(invalid(format!(
                "sku_filters contains {} entries, max {BULK_PRESET_SKU_FILTERS_MAX}",
                preset.sku_filters.len()
            )));
        }
        let mut filters = BTreeSet::new();
        for filter in &preset.sku_filters {
            validate_sku("preset filter", filter)?;
            if !filters.insert(filter.as_str()) {
                return Err(invalid(format!(
                    "duplicate SKU filter `{filter}` in preset `{}`",
                    preset.id
                )));
            }
        }
        if preset.group_qty_cap == 0 || preset.group_qty_cap > BULK_PRESET_GROUP_QTY_MAX {
            return Err(invalid(format!(
                "group_qty_cap must be in 1..={BULK_PRESET_GROUP_QTY_MAX}, got {}",
                preset.group_qty_cap
            )));
        }
    }
    for template in &preferences.basket_templates {
        validate_safe_id("basket template", &template.id)?;
        if !seen_ids.insert(template.id.as_str()) {
            return Err(invalid(format!(
                "duplicate profile preference id `{}`",
                template.id
            )));
        }
        validate_name("basket template", &template.name)?;
        if template.legs.is_empty() || template.legs.len() > BASKET_TEMPLATE_LEGS_MAX {
            return Err(invalid(format!(
                "basket template `{}` must contain 1..={BASKET_TEMPLATE_LEGS_MAX} legs",
                template.id
            )));
        }
        let mut seen_skus = BTreeSet::new();
        for leg in &template.legs {
            validate_sku("template leg", &leg.sku)?;
            if !seen_skus.insert(leg.sku.as_str()) {
                return Err(invalid(format!(
                    "duplicate SKU `{}` in basket template `{}`",
                    leg.sku, template.id
                )));
            }
            if leg.qty == 0 || leg.qty > BASKET_TEMPLATE_QTY_MAX {
                return Err(invalid(format!(
                    "template leg qty must be in 1..={BASKET_TEMPLATE_QTY_MAX}, got {}",
                    leg.qty
                )));
            }
            if leg.price_cents <= 0 || leg.price_cents > MAX_PRICE_CENTS {
                return Err(invalid(format!(
                    "template leg price_cents must be in 1..={MAX_PRICE_CENTS}, got {}",
                    leg.price_cents
                )));
            }
        }
    }
    let bytes = serde_json::to_vec(preferences).map_err(|err| {
        invalid(format!(
            "profile preferences could not be serialized: {err}"
        ))
    })?;
    if bytes.len() > PROFILE_PREFERENCES_MAX_BYTES {
        return Err(invalid(format!(
            "profile preferences payload is {} bytes, max {PROFILE_PREFERENCES_MAX_BYTES}",
            bytes.len()
        )));
    }
    Ok(())
}

fn validate_catalog_references(
    world: &World,
    preferences: &ProfilePreferences,
) -> Result<(), WorldError> {
    let catalog = world.catalog.as_ref();
    if catalog.skus.is_empty() {
        return Ok(());
    }
    for preset in &preferences.bulk_presets {
        for sku in &preset.sku_filters {
            if catalog.sku(sku).is_none() {
                return Err(invalid(format!(
                    "unknown SKU `{sku}` in bulk preset `{}`",
                    preset.id
                )));
            }
        }
    }
    for template in &preferences.basket_templates {
        for leg in &template.legs {
            if catalog.sku(&leg.sku).is_none() {
                return Err(invalid(format!(
                    "unknown SKU `{}` in basket template `{}`",
                    leg.sku, template.id
                )));
            }
        }
    }
    Ok(())
}

impl World {
    /// Reads profile-scoped bulk presets and basket templates.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] for unknown profiles and
    /// [`WorldError::ProfileRetired`] for retired profiles.
    pub fn profile_preferences(&self, profile_id: &str) -> Result<ProfilePreferences, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        Ok(profile.preferences.clone())
    }

    /// Applies a bounded profile preferences patch, validating schema, caps,
    /// shape, serialized size and catalog SKU references. Bumps the revision
    /// but not any serial or economic state.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`]/[`WorldError::ProfileRetired`]
    /// or [`WorldError::InvalidProfilePreferences`].
    pub fn update_profile_preferences(
        &mut self,
        profile_id: &str,
        patch: &ProfilePreferencesPatch,
    ) -> Result<ProfilePreferences, WorldError> {
        let current = self.profile_preferences(profile_id)?;
        let mut updated = current;
        if let Some(version) = patch.schema_version {
            updated.schema_version = version;
        }
        if let Some(presets) = &patch.bulk_presets {
            updated.bulk_presets.clone_from(presets);
        }
        if let Some(templates) = &patch.basket_templates {
            updated.basket_templates.clone_from(templates);
        }
        validate_profile_preferences(&updated)?;
        validate_catalog_references(self, &updated)?;
        if let Some(profile) = self.profile_mut(profile_id) {
            profile.preferences = updated.clone();
        }
        self.revision = self.revision.saturating_add(1);
        Ok(updated)
    }
}
