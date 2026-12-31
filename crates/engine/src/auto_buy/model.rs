use std::collections::BTreeMap;

use serde::{Deserialize, Deserializer, Serialize};

use crate::error::WorldError;

use super::validate::apply_auto_buy_update;

/// Maximum auto-buy rules stored per profile.
pub const MAX_AUTO_BUY_RULES_PER_PROFILE: usize = 20;
/// Maximum recent trigger records retained per rule (oldest pruned first).
pub const MAX_AUTO_BUY_TRIGGERS_PER_RULE: usize = 20;
/// Maximum trimmed rule label length in characters.
pub const MAX_AUTO_BUY_LABEL_CHARS: usize = 80;
/// Maximum phase predicate length in characters.
pub const MAX_AUTO_BUY_PHASE_CHARS: usize = 40;
/// Maximum units purchased in one auto-buy fill for stackable SKUs.
pub const MAX_AUTO_BUY_QTY_PER_FILL: u64 = 1_000;
/// Maximum lifetime units a single rule may buy.
pub const MAX_AUTO_BUY_TOTAL_QTY: u64 = 1_000_000;
/// Maximum configurable per-unit price in cents.
pub const MAX_AUTO_BUY_PRICE_CENTS: i64 = 100_000_000_000;
/// Maximum configurable rule budget in cents.
pub const MAX_AUTO_BUY_BUDGET_CENTS: i64 = 100_000_000_000;
/// Maximum minimum-discount predicate in bps (100% cannot be reached by a
/// positive ask price).
pub const MAX_AUTO_BUY_DISCOUNT_BPS: i64 = 9_000;
/// Maximum cooldown between fills in game milliseconds (7 game days).
pub const MAX_AUTO_BUY_COOLDOWN_MS: i64 = 7 * 86_400_000;
/// Maximum expiry horizon from the current world time (30 game days).
pub const MAX_AUTO_BUY_EXPIRY_HORIZON_MS: i64 = 30 * 86_400_000;
/// Maximum sticker slots accepted by sticker count predicates.
pub const MAX_AUTO_BUY_STICKERS: u8 = 5;
/// Recognized deterministic pattern tier keys for predicate validation.
pub const PATTERN_TIER_CODES: [&str; 8] = [
    "ruby",
    "sapphire",
    "black_pearl",
    "emerald",
    "blue_gem",
    "fade",
    "crimson_web",
    "gold",
];

const fn default_true() -> bool {
    true
}

const fn default_qty() -> u64 {
    1
}

const fn serialize_one() -> u64 {
    1
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_one(value: &u64) -> bool {
    *value == 1
}

fn deserialize_double_option<'de, D, T>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// Public auto-buy rule view with derived status and progress fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoBuyRuleView {
    /// Persisted rule fields.
    #[serde(flatten)]
    pub rule: AutoBuyRule,
    /// Derived status (`active`, `paused`, `expired`, `filled`,
    /// `budget_exhausted`).
    pub status: String,
    /// Remaining budget in cents.
    pub remaining_budget_cents: i64,
    /// Remaining lifetime quantity.
    pub remaining_qty: u64,
    /// Display name of the SKU or base target.
    pub target_name: String,
}

/// Internal request for one targeted auto-buy fill.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AutoBuyFillRequest {
    /// Buyer profile id.
    pub buyer_id: String,
    /// Resting sell order id.
    pub maker_order_id: String,
    /// Units to buy.
    pub qty: u64,
    /// Maximum acceptable unit price in cents.
    pub max_price_cents: i64,
    /// Tick/realized timestamp for settlement records.
    pub now_ms: i64,
}

/// One completed auto-buy trigger retained in bounded rule history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoBuyTrigger {
    /// Game-time tick timestamp in milliseconds.
    pub at_ms: i64,
    /// Tick index of the execution.
    pub tick_index: u64,
    /// Purchased SKU.
    pub sku: String,
    /// Units purchased.
    pub qty: u64,
    /// Execution unit price in cents.
    pub unit_price_cents: i64,
    /// Gross notional in cents.
    pub gross_cents: i64,
    /// Generated Market IOC taker order id.
    pub order_id: String,
    /// Resting ask order id that filled.
    pub maker_order_id: String,
    /// Global Tape entry id.
    pub tape_id: u64,
    /// Internal market trade id.
    pub trade_id: u64,
}

/// Persistent Auto-Buy / Sniper rule configuration and runtime counters.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct AutoBuyRule {
    /// Stable rule id (`abr_000001`).
    pub id: String,
    /// Player-facing label.
    pub label: String,
    /// Whether the rule is active.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Exact SKU selector (mutually exclusive with `base_id`).
    #[serde(default)]
    pub sku: Option<String>,
    /// Base item selector (all variant SKUs; mutually exclusive with `sku`).
    #[serde(default)]
    pub base_id: Option<String>,
    /// Required wear code (`fn`, `mw`, `ft`, `ww`, `bs`).
    #[serde(default)]
    pub wear: Option<String>,
    /// Required edition code (`normal`, `stattrak`, `souvenir`).
    #[serde(default)]
    pub edition: Option<String>,
    /// Inclusive minimum float in micro-units.
    #[serde(default)]
    pub float_min_micro: Option<i64>,
    /// Inclusive maximum float in micro-units.
    #[serde(default)]
    pub float_max_micro: Option<i64>,
    /// Maximum float percentile within the SKU float range in bps (0 is the
    /// lowest/best float; `100` = top 1%).
    #[serde(default)]
    pub float_percentile_max_bps: Option<i64>,
    /// Exact pattern tier key (`ruby`, `blue_gem`, `fade`, …).
    #[serde(default)]
    pub pattern_tier: Option<String>,
    /// Exact pattern label/phase (case-insensitive; e.g. `Ruby`, `Phase 2`).
    #[serde(default)]
    pub phase: Option<String>,
    /// Inclusive minimum applied sticker count.
    #[serde(default)]
    pub min_stickers: Option<u8>,
    /// Inclusive maximum applied sticker count.
    #[serde(default)]
    pub max_stickers: Option<u8>,
    /// Require at least one applied sticker with this sticker SKU.
    #[serde(default)]
    pub required_sticker_sku: Option<String>,
    /// Require an applied sticker in this slot (`0..=4`).
    #[serde(default)]
    pub required_sticker_slot: Option<u8>,
    /// Require a Curator certificate.
    #[serde(default)]
    pub certified_only: bool,
    /// Require a Gazette/Newsroom featured marker.
    #[serde(default)]
    pub featured_only: bool,
    /// Require a crafted provenance entry.
    #[serde(default)]
    pub crafted_only: bool,
    /// Maximum acceptable ask price per unit in cents.
    pub max_unit_price_cents: i64,
    /// Optional minimum discount versus the effective SKU reference in bps.
    #[serde(default)]
    pub min_discount_bps: Option<i64>,
    /// Maximum units purchased per fill (must be 1 for unique SKUs).
    #[serde(default = "default_qty")]
    pub max_qty_per_fill: u64,
    /// Lifetime maximum units the rule may buy.
    #[serde(default = "default_qty")]
    pub total_qty: u64,
    /// Lifetime budget cap in cents.
    pub budget_cents: i64,
    /// Lifetime gross spent in cents.
    #[serde(default)]
    pub spent_cents: i64,
    /// Lifetime units filled.
    #[serde(default)]
    pub filled_qty: u64,
    /// Minimum game-time between fills in milliseconds.
    #[serde(default)]
    pub cooldown_ms: i64,
    /// Optional absolute game-time expiry.
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
    /// Creation game time.
    #[serde(default)]
    pub created_at_ms: i64,
    /// Last configuration/trigger update game time.
    #[serde(default)]
    pub updated_at_ms: i64,
    /// Last successful trigger game time.
    #[serde(default)]
    pub last_trigger_at_ms: Option<i64>,
    /// Total successful triggers.
    #[serde(default)]
    pub trigger_count: u64,
    /// Bounded newest-last trigger history.
    #[serde(default)]
    pub triggers: Vec<AutoBuyTrigger>,
}

/// Create/replace configuration request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct AutoBuyRuleRequest {
    /// Player-facing label.
    #[serde(default)]
    pub label: String,
    /// Initial enabled state (defaults to true).
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Exact SKU selector.
    #[serde(default)]
    pub sku: Option<String>,
    /// Base item selector.
    #[serde(default)]
    pub base_id: Option<String>,
    /// Required wear code.
    #[serde(default)]
    pub wear: Option<String>,
    /// Required edition code.
    #[serde(default)]
    pub edition: Option<String>,
    /// Inclusive minimum float in micro-units.
    #[serde(default)]
    pub float_min_micro: Option<i64>,
    /// Inclusive maximum float in micro-units.
    #[serde(default)]
    pub float_max_micro: Option<i64>,
    /// Maximum float percentile in bps.
    #[serde(default)]
    pub float_percentile_max_bps: Option<i64>,
    /// Exact pattern tier key.
    #[serde(default)]
    pub pattern_tier: Option<String>,
    /// Exact pattern label/phase.
    #[serde(default)]
    pub phase: Option<String>,
    /// Inclusive minimum sticker count.
    #[serde(default)]
    pub min_stickers: Option<u8>,
    /// Inclusive maximum sticker count.
    #[serde(default)]
    pub max_stickers: Option<u8>,
    /// Required sticker SKU.
    #[serde(default)]
    pub required_sticker_sku: Option<String>,
    /// Required sticker slot (`0..=4`).
    #[serde(default)]
    pub required_sticker_slot: Option<u8>,
    /// Require Curator certificate.
    #[serde(default)]
    pub certified_only: bool,
    /// Require featured marker.
    #[serde(default)]
    pub featured_only: bool,
    /// Require crafted provenance.
    #[serde(default)]
    pub crafted_only: bool,
    /// Maximum ask price per unit in cents.
    #[serde(default)]
    pub max_unit_price_cents: i64,
    /// Minimum discount versus effective reference in bps.
    #[serde(default)]
    pub min_discount_bps: Option<i64>,
    /// Maximum units per fill.
    #[serde(default = "default_qty")]
    pub max_qty_per_fill: u64,
    /// Lifetime maximum units.
    #[serde(default = "default_qty")]
    pub total_qty: u64,
    /// Lifetime budget cap in cents.
    #[serde(default)]
    pub budget_cents: i64,
    /// Cooldown between fills in game milliseconds.
    #[serde(default)]
    pub cooldown_ms: i64,
    /// Optional absolute game-time expiry.
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
}

/// Partial update request. Scalar fields keep their current value when
/// omitted; nullable fields use `null` to clear a predicate/selector/expiry.
///
/// Serialization (used for idempotency request hashing) skips omitted fields
/// while serializing explicit `null` on nullable fields, so the two remain
/// distinguishable.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct AutoBuyRuleUpdate {
    /// New label.
    #[serde(default)]
    pub label: Option<String>,
    /// New enabled flag.
    #[serde(default)]
    pub enabled: Option<bool>,
    /// New exact SKU selector (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub sku: Option<Option<String>>,
    /// New base selector (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub base_id: Option<Option<String>>,
    /// New wear predicate (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub wear: Option<Option<String>>,
    /// New edition predicate (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub edition: Option<Option<String>>,
    /// New float minimum (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub float_min_micro: Option<Option<i64>>,
    /// New float maximum (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub float_max_micro: Option<Option<i64>>,
    /// New float percentile maximum (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub float_percentile_max_bps: Option<Option<i64>>,
    /// New pattern tier predicate (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub pattern_tier: Option<Option<String>>,
    /// New phase predicate (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub phase: Option<Option<String>>,
    /// New minimum sticker count (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub min_stickers: Option<Option<u8>>,
    /// New maximum sticker count (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub max_stickers: Option<Option<u8>>,
    /// New required sticker SKU (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub required_sticker_sku: Option<Option<String>>,
    /// New required sticker slot (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub required_sticker_slot: Option<Option<u8>>,
    /// New certified flag.
    #[serde(default)]
    pub certified_only: Option<bool>,
    /// New featured flag.
    #[serde(default)]
    pub featured_only: Option<bool>,
    /// New crafted flag.
    #[serde(default)]
    pub crafted_only: Option<bool>,
    /// New maximum ask price.
    #[serde(default)]
    pub max_unit_price_cents: Option<i64>,
    /// New minimum discount (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub min_discount_bps: Option<Option<i64>>,
    /// New maximum units per fill.
    #[serde(default)]
    pub max_qty_per_fill: Option<u64>,
    /// New lifetime maximum units.
    #[serde(default)]
    pub total_qty: Option<u64>,
    /// New lifetime budget.
    #[serde(default)]
    pub budget_cents: Option<i64>,
    /// New cooldown.
    #[serde(default)]
    pub cooldown_ms: Option<i64>,
    /// New expiry (null clears).
    #[serde(
        default,
        deserialize_with = "deserialize_double_option",
        skip_serializing_if = "Option::is_none"
    )]
    pub expires_at_ms: Option<Option<i64>>,
}

/// Sparse additive Auto-Buy subsystem state persisted in the world snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutoBuyState {
    /// Rules keyed by profile id then rule id (deterministic id ordering).
    #[serde(default)]
    pub profiles: BTreeMap<String, BTreeMap<String, AutoBuyRule>>,
    /// Monotonic rule serial.
    #[serde(default = "serialize_one", skip_serializing_if = "is_one")]
    pub next_rule_serial: u64,
    /// Last processed tick index (replay/restart guard).
    #[serde(default)]
    pub last_tick_index: Option<u64>,
}

impl Default for AutoBuyState {
    fn default() -> Self {
        Self {
            profiles: BTreeMap::new(),
            next_rule_serial: 1,
            last_tick_index: None,
        }
    }
}

impl AutoBuyState {
    /// Whether the subsystem carries no persisted rules; when true the world
    /// skips serializing this field so snapshots without rules keep the legacy
    /// shape.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.profiles.values().all(BTreeMap::is_empty)
    }

    /// Whether at least one rule exists.
    #[must_use]
    pub fn has_rules(&self) -> bool {
        !self.is_empty()
    }

    /// Returns a profile's rules map if present.
    #[must_use]
    pub fn profile_rules(&self, profile_id: &str) -> Option<&BTreeMap<String, AutoBuyRule>> {
        self.profiles.get(profile_id)
    }
}

impl AutoBuyRule {
    /// Derived rule status at `now_ms` (deterministic precedence).
    #[must_use]
    pub fn status(&self, now_ms: i64) -> &'static str {
        if self.expires_at_ms.is_some_and(|expiry| now_ms >= expiry) {
            "expired"
        } else if self.filled_qty >= self.total_qty {
            "filled"
        } else if self.spent_cents >= self.budget_cents {
            "budget_exhausted"
        } else if !self.enabled {
            "paused"
        } else {
            "active"
        }
    }

    /// Remaining budget in cents (never negative).
    #[must_use]
    pub fn remaining_budget_cents(&self) -> i64 {
        self.budget_cents.saturating_sub(self.spent_cents).max(0)
    }

    /// Remaining units under the lifetime cap.
    #[must_use]
    pub fn remaining_qty(&self) -> u64 {
        self.total_qty.saturating_sub(self.filled_qty)
    }

    /// Whether the rule can no longer execute without raising a limit.
    #[must_use]
    pub fn is_exhausted_or_expired(&self, now_ms: i64) -> bool {
        self.expires_at_ms.is_some_and(|expiry| now_ms >= expiry)
            || self.filled_qty >= self.total_qty
            || self.spent_cents >= self.budget_cents
    }
}

impl crate::world::World {
    /// Lists a profile's auto-buy rules ordered by id with derived status.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] for unknown profiles.
    pub fn auto_buy_rules(&self, profile_id: &str) -> Result<Vec<AutoBuyRuleView>, WorldError> {
        self.profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        let mut views = Vec::new();
        if let Some(rules) = self.auto_buy.profile_rules(profile_id) {
            for rule in rules.values() {
                views.push(self.auto_buy_rule_view(rule));
            }
        }
        Ok(views)
    }

    /// Returns one profile's auto-buy rule view.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] or [`WorldError::AutoBuyRuleNotFound`].
    pub fn auto_buy_rule(
        &self,
        profile_id: &str,
        rule_id: &str,
    ) -> Result<AutoBuyRuleView, WorldError> {
        self.profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        let rule = self
            .auto_buy
            .profile_rules(profile_id)
            .and_then(|rules| rules.get(rule_id))
            .ok_or(WorldError::AutoBuyRuleNotFound)?;
        Ok(self.auto_buy_rule_view(rule))
    }

    fn auto_buy_rule_view(&self, rule: &AutoBuyRule) -> AutoBuyRuleView {
        let target_name = if let Some(sku) = &rule.sku {
            self.item_display_name(sku)
        } else if let Some(base) = &rule.base_id {
            self.catalog
                .base(base)
                .map_or_else(|| base.clone(), |meta| meta.name.clone())
        } else {
            String::new()
        };
        AutoBuyRuleView {
            rule: rule.clone(),
            status: rule.status(self.world_time_ms).to_string(),
            remaining_budget_cents: rule.remaining_budget_cents(),
            remaining_qty: rule.remaining_qty(),
            target_name,
        }
    }

    /// Creates a validated auto-buy rule for `profile_id`.
    ///
    /// # Errors
    ///
    /// Returns profile/validation/limit errors.
    pub fn create_auto_buy_rule(
        &mut self,
        profile_id: &str,
        request: &AutoBuyRuleRequest,
    ) -> Result<AutoBuyRuleView, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        let count = self
            .auto_buy
            .profile_rules(profile_id)
            .map_or(0, BTreeMap::len);
        if count >= MAX_AUTO_BUY_RULES_PER_PROFILE {
            return Err(WorldError::InvalidAutoBuyRule(format!(
                "at most {MAX_AUTO_BUY_RULES_PER_PROFILE} auto-buy rules per profile"
            )));
        }
        let now_ms = self.world_time_ms;
        let id = self.allocate_auto_buy_rule_id();
        let mut rule = AutoBuyRule {
            id,
            label: request.label.clone(),
            enabled: request.enabled,
            sku: request.sku.clone(),
            base_id: request.base_id.clone(),
            wear: request.wear.clone(),
            edition: request.edition.clone(),
            float_min_micro: request.float_min_micro,
            float_max_micro: request.float_max_micro,
            float_percentile_max_bps: request.float_percentile_max_bps,
            pattern_tier: request.pattern_tier.clone(),
            phase: request.phase.clone(),
            min_stickers: request.min_stickers,
            max_stickers: request.max_stickers,
            required_sticker_sku: request.required_sticker_sku.clone(),
            required_sticker_slot: request.required_sticker_slot,
            certified_only: request.certified_only,
            featured_only: request.featured_only,
            crafted_only: request.crafted_only,
            max_unit_price_cents: request.max_unit_price_cents,
            min_discount_bps: request.min_discount_bps,
            max_qty_per_fill: request.max_qty_per_fill,
            total_qty: request.total_qty,
            budget_cents: request.budget_cents,
            spent_cents: 0,
            filled_qty: 0,
            cooldown_ms: request.cooldown_ms,
            expires_at_ms: request.expires_at_ms,
            created_at_ms: now_ms,
            updated_at_ms: now_ms,
            last_trigger_at_ms: None,
            trigger_count: 0,
            triggers: Vec::new(),
        };
        self.validate_auto_buy_rule(&mut rule, now_ms, true, true)?;
        self.auto_buy
            .profiles
            .entry(profile_id.to_string())
            .or_default()
            .insert(rule.id.clone(), rule.clone());
        self.record_profile_action(profile_id, "auto_buy_rule");
        self.revision = self.revision.saturating_add(1);
        Ok(self.auto_buy_rule_view(&rule))
    }

    /// Partially updates an existing auto-buy rule, preserving id, counters,
    /// creation time and bounded trigger history.
    ///
    /// # Errors
    ///
    /// Returns profile/not-found/validation/limit errors.
    pub fn update_auto_buy_rule(
        &mut self,
        profile_id: &str,
        rule_id: &str,
        update: &AutoBuyRuleUpdate,
    ) -> Result<AutoBuyRuleView, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        let existing = self
            .auto_buy
            .profile_rules(profile_id)
            .and_then(|rules| rules.get(rule_id))
            .cloned()
            .ok_or(WorldError::AutoBuyRuleNotFound)?;
        let old_enabled = existing.enabled;
        let old_expires = existing.expires_at_ms;
        let mut updated = existing;
        apply_auto_buy_update(&mut updated, update);
        let now_ms = self.world_time_ms;
        let expires_changed = updated.expires_at_ms != old_expires;
        let enabling = updated.enabled && (!old_enabled || update.enabled == Some(true));
        self.validate_auto_buy_rule(&mut updated, now_ms, false, expires_changed)?;
        if updated.enabled
            && updated.is_exhausted_or_expired(now_ms)
            && (enabling || update.expires_at_ms.is_some())
        {
            return Err(WorldError::InvalidAutoBuyRule(
                "cannot enable an exhausted or expired rule; raise budget, quantity or expiry first"
                    .to_string(),
            ));
        }
        updated.updated_at_ms = now_ms;
        self.auto_buy
            .profiles
            .entry(profile_id.to_string())
            .or_default()
            .insert(rule_id.to_string(), updated.clone());
        self.record_profile_action(profile_id, "auto_buy_rule");
        self.revision = self.revision.saturating_add(1);
        Ok(self.auto_buy_rule_view(&updated))
    }

    /// Toggles or explicitly sets a rule's enabled flag. Enabling an
    /// exhausted/expired rule is rejected until its limits are raised.
    ///
    /// # Errors
    ///
    /// Returns profile/not-found/validation errors.
    pub fn toggle_auto_buy_rule(
        &mut self,
        profile_id: &str,
        rule_id: &str,
        enabled: Option<bool>,
    ) -> Result<AutoBuyRuleView, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        let now_ms = self.world_time_ms;
        let rule = self
            .auto_buy
            .profiles
            .get_mut(profile_id)
            .and_then(|rules| rules.get_mut(rule_id))
            .ok_or(WorldError::AutoBuyRuleNotFound)?;
        let desired = enabled.unwrap_or(!rule.enabled);
        if desired && rule.is_exhausted_or_expired(now_ms) {
            return Err(WorldError::InvalidAutoBuyRule(
                "cannot enable an exhausted or expired rule; raise budget, quantity or expiry first"
                    .to_string(),
            ));
        }
        rule.enabled = desired;
        rule.updated_at_ms = now_ms;
        let updated = rule.clone();
        self.record_profile_action(profile_id, "auto_buy_rule");
        self.revision = self.revision.saturating_add(1);
        Ok(self.auto_buy_rule_view(&updated))
    }

    /// Deletes an auto-buy rule and returns its final view.
    ///
    /// # Errors
    ///
    /// Returns profile/not-found/validation errors.
    pub fn delete_auto_buy_rule(
        &mut self,
        profile_id: &str,
        rule_id: &str,
    ) -> Result<AutoBuyRuleView, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        let removed = {
            let rules = self
                .auto_buy
                .profiles
                .get_mut(profile_id)
                .ok_or(WorldError::AutoBuyRuleNotFound)?;
            rules
                .remove(rule_id)
                .ok_or(WorldError::AutoBuyRuleNotFound)?
        };
        if self
            .auto_buy
            .profiles
            .get(profile_id)
            .is_some_and(BTreeMap::is_empty)
        {
            self.auto_buy.profiles.remove(profile_id);
        }
        if self.auto_buy.profiles.is_empty() {
            self.auto_buy.last_tick_index = None;
        }
        let view = self.auto_buy_rule_view(&removed);
        self.record_profile_action(profile_id, "auto_buy_rule");
        self.revision = self.revision.saturating_add(1);
        Ok(view)
    }

    /// Removes all auto-buy rules for a profile (retirement / purge hook).
    pub(crate) fn remove_auto_buy_rules_for_profile(&mut self, profile_id: &str) -> bool {
        let removed = self.auto_buy.profiles.remove(profile_id).is_some();
        if removed && self.auto_buy.profiles.is_empty() {
            self.auto_buy.last_tick_index = None;
        }
        removed
    }

    fn allocate_auto_buy_rule_id(&mut self) -> String {
        loop {
            let serial = self.auto_buy.next_rule_serial.max(1);
            self.auto_buy.next_rule_serial = serial.saturating_add(1);
            let candidate = format!("abr_{serial:06}");
            let exists = self
                .auto_buy
                .profiles
                .values()
                .any(|rules| rules.contains_key(&candidate));
            if !exists {
                return candidate;
            }
        }
    }
}
