//! Per-profile Auto-Buy (Sniper) rules: persistent configuration, strict
//! validation and deterministic execution against resting Market asks on tick
//! boundaries.
//!
//! Rules only ever buy executable Market sell orders (never Vault, auctions,
//! Exchange or Wanted liquidity), skip the owner's own quotes, and settle
//! through the standard matching/escrow/fees/tape/lock pipeline. All engine
//! state lives in [`crate::world::World::auto_buy`] with serde defaults so
//! snapshots without rules keep the exact legacy shape.

#![allow(clippy::option_option)]

use std::collections::BTreeMap;

use domain::catalog::{EDITION_CODES, WEAR_CODES};
use domain::format_usd_cents;
use serde::{Deserialize, Deserializer, Serialize};

use crate::error::WorldError;
use crate::inventory::ItemInstance;
use crate::market::state::{Order, OrderKind, OrderSide};
use crate::market::views::TradeView;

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

struct AutoBuyChoice {
    order_id: String,
    qty: u64,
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
    /// Returns profile/not-found errors.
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

    fn validate_auto_buy_rule(
        &self,
        rule: &mut AutoBuyRule,
        now_ms: i64,
        is_new: bool,
        expiry_must_be_future: bool,
    ) -> Result<(), WorldError> {
        normalize_auto_buy_rule(rule);
        validate_auto_buy_rule_bounds(rule, now_ms, is_new || expiry_must_be_future)?;
        self.validate_auto_buy_rule_catalog(rule, false)
    }

    /// Catalog validation for one rule. `allow_legacy_non_tradable` is set
    /// only for hydrated snapshot rules: pre-B1 snapshots may contain rules
    /// targeting now-non-tradable SKUs/bases. Those rules validate and remain
    /// persisted but are inert (candidate/ask selection and auto-buy fill
    /// defense reject non-tradables); fresh create/update passes `false` and
    /// rejects them with `ItemNotTradable`.
    fn validate_auto_buy_rule_catalog(
        &self,
        rule: &AutoBuyRule,
        allow_legacy_non_tradable: bool,
    ) -> Result<(), WorldError> {
        match (&rule.sku, &rule.base_id) {
            (Some(sku), None) => {
                if !self.market.seeds.contains_key(sku) && !self.catalog.skus.contains_key(sku) {
                    return Err(WorldError::InvalidSku(sku.clone()));
                }
                if self.catalog.sku(sku).is_some() && !allow_legacy_non_tradable {
                    self.ensure_sku_tradable(sku)?;
                }
                let stackable = self.catalog.sku(sku).map_or_else(
                    || self.market.seed(sku).is_some_and(|seed| seed.stackable),
                    |meta| meta.stackable,
                );
                if !stackable && rule.max_qty_per_fill != 1 {
                    return Err(WorldError::InvalidAutoBuyRule(
                        "max_qty_per_fill must be 1 for unique SKU rules".to_string(),
                    ));
                }
            }
            (None, Some(base)) => {
                let Some(meta) = self.catalog.base(base) else {
                    return Err(WorldError::InvalidAutoBuyRule(format!(
                        "unknown base item `{base}`"
                    )));
                };
                if !allow_legacy_non_tradable && !self.is_base_tradable(base) {
                    return Err(WorldError::ItemNotTradable { sku: base.clone() });
                }
                if !meta.stackable && rule.max_qty_per_fill != 1 {
                    return Err(WorldError::InvalidAutoBuyRule(
                        "max_qty_per_fill must be 1 for unique base-item rules".to_string(),
                    ));
                }
            }
            (Some(_), Some(_)) | (None, None) => {
                return Err(WorldError::InvalidAutoBuyRule(
                    "specify exactly one of sku or base_id".to_string(),
                ));
            }
        }
        if let Some(sticker_sku) = &rule.required_sticker_sku {
            let Some(meta) = self.catalog.sku(sticker_sku) else {
                return Err(WorldError::InvalidAutoBuyRule(format!(
                    "unknown sticker SKU `{sticker_sku}`"
                )));
            };
            let Some(base) = self.catalog.base(&meta.base_id) else {
                return Err(WorldError::InvalidAutoBuyRule(format!(
                    "sticker SKU `{sticker_sku}` has no base item metadata"
                )));
            };
            if base.item_type != "sticker" {
                return Err(WorldError::InvalidAutoBuyRule(format!(
                    "`{sticker_sku}` is not a sticker item"
                )));
            }
        }
        Ok(())
    }

    fn build_auto_buy_ask_index(&self) -> BTreeMap<String, Vec<String>> {
        let mut grouped: BTreeMap<String, Vec<(i64, u64, String)>> = BTreeMap::new();
        for order in self.market.orders.values() {
            if order.side != OrderSide::Sell
                || order.kind != OrderKind::Limit
                || !order.status.is_open()
                || order.remaining_qty == 0
            {
                continue;
            }
            let Some(price) = order.price_cents else {
                continue;
            };
            if price <= 0 || !self.is_sku_tradable(&order.sku) {
                continue;
            }
            grouped.entry(order.sku.clone()).or_default().push((
                price,
                order.seq,
                order.id.clone(),
            ));
        }
        grouped
            .into_iter()
            .map(|(sku, mut rows)| {
                rows.sort();
                rows.dedup_by(|left, right| left.2 == right.2);
                (sku, rows.into_iter().map(|row| row.2).collect())
            })
            .collect()
    }

    #[allow(clippy::too_many_lines)]
    fn select_auto_buy_candidate(
        &self,
        profile_id: &str,
        rule: &AutoBuyRule,
        ask_index: &BTreeMap<String, Vec<String>>,
    ) -> Option<AutoBuyChoice> {
        let candidate_skus: Vec<String> = if let Some(sku) = &rule.sku {
            vec![sku.clone()]
        } else if let Some(base) = &rule.base_id {
            self.catalog.skus_for_base(base).to_vec()
        } else {
            return None;
        };
        let remaining_budget = rule.remaining_budget_cents();
        let remaining_rule_qty = rule.remaining_qty();
        if remaining_budget <= 0 || remaining_rule_qty == 0 {
            return None;
        }
        let available_cash = self.owner_available_cash(profile_id).max(0);
        // Merge candidate asks across every target SKU (base selector) and
        // evaluate in global price-time priority, not per-SKU order.
        let mut candidates: Vec<(i64, u64, String, String)> = Vec::new();
        for sku in &candidate_skus {
            if !self.is_sku_tradable(sku) {
                continue;
            }
            let Some(order_ids) = ask_index.get(sku) else {
                continue;
            };
            for order_id in order_ids {
                let Some(order) = self.market.orders.get(order_id) else {
                    continue;
                };
                if order.sku != *sku
                    || order.side != OrderSide::Sell
                    || order.kind != OrderKind::Limit
                    || !order.status.is_open()
                    || order.remaining_qty == 0
                    || order.owner_id == profile_id
                    || order.owner_id.trim().is_empty()
                {
                    continue;
                }
                let Some(price) = order.price_cents else {
                    continue;
                };
                if price > 0 {
                    candidates.push((price, order.seq, order.id.clone(), sku.clone()));
                }
            }
        }
        candidates.sort();
        for (price, _, order_id, sku) in candidates {
            let Some(order) = self.market.orders.get(&order_id) else {
                continue;
            };
            if order.sku != sku
                || order.side != OrderSide::Sell
                || order.kind != OrderKind::Limit
                || !order.status.is_open()
                || order.remaining_qty == 0
                || order.owner_id == profile_id
                || order.owner_id.trim().is_empty()
            {
                continue;
            }
            let Some(current_price) = order.price_cents else {
                continue;
            };
            if current_price != price
                || current_price <= 0
                || current_price > rule.max_unit_price_cents
            {
                continue;
            }
            let Some(meta) = self.catalog.sku(&sku) else {
                continue;
            };
            if !self.is_sku_tradable(&sku) {
                continue;
            }
            if let Some(min_discount_bps) = rule.min_discount_bps {
                let Ok(reference) = self.market_reference_price(&sku) else {
                    continue;
                };
                if reference <= 0 {
                    continue;
                }
                let discount_bps = crate::valuation::mul_div_sat(
                    reference.saturating_sub(price),
                    10_000,
                    reference,
                );
                if discount_bps < min_discount_bps {
                    continue;
                }
            }
            if !self.auto_buy_order_matches(&sku, meta, order, rule) {
                continue;
            }
            if remaining_budget < price || available_cash < price {
                continue;
            }
            let stackable =
                meta.stackable || self.market.seed(&sku).is_some_and(|seed| seed.stackable);
            let qty = if stackable {
                let escrow_units = order.escrow.units();
                let budget_qty = u64::try_from(remaining_budget / price).unwrap_or(u64::MAX);
                let cash_qty = u64::try_from(available_cash / price).unwrap_or(u64::MAX);
                rule.max_qty_per_fill
                    .min(remaining_rule_qty)
                    .min(order.remaining_qty)
                    .min(escrow_units)
                    .min(budget_qty)
                    .min(cash_qty)
            } else {
                if order.escrow.instance_ids.is_empty() {
                    continue;
                }
                1
            };
            if qty == 0 {
                continue;
            }
            return Some(AutoBuyChoice {
                order_id: order.id.clone(),
                qty,
            });
        }
        None
    }

    fn auto_buy_order_matches(
        &self,
        sku: &str,
        meta: &crate::catalog_index::SkuMeta,
        order: &Order,
        rule: &AutoBuyRule,
    ) -> bool {
        let unique_only = rule.wear.is_some()
            || rule.edition.is_some()
            || rule.float_min_micro.is_some()
            || rule.float_max_micro.is_some()
            || rule.float_percentile_max_bps.is_some()
            || rule.pattern_tier.is_some()
            || rule.phase.is_some()
            || rule.min_stickers.is_some()
            || rule.max_stickers.is_some()
            || rule.required_sticker_sku.is_some()
            || rule.required_sticker_slot.is_some()
            || rule.certified_only
            || rule.featured_only
            || rule.crafted_only;
        if meta.stackable {
            return !unique_only;
        }
        if unique_only && order.escrow.instance_ids.is_empty() {
            return false;
        }
        let Some(instance_id) = order.escrow.instance_ids.first() else {
            return false;
        };
        let Some(instance) = self.inventory.instances.get(instance_id) else {
            return false;
        };
        if instance.sku != sku {
            return false;
        }
        auto_buy_instance_matches(self, meta, instance, rule)
    }

    /// Deterministic auto-buy hook run once per tick boundary (called after
    /// the Market Maker requote inside `on_market_tick`). Idempotent per tick
    /// index and safe across catch-up/restart/hydration.
    #[allow(clippy::too_many_lines)]
    pub fn on_auto_buy_tick(&mut self, tick_end_ms: i64) {
        if !self.auto_buy.has_rules() {
            return;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self
            .auto_buy
            .last_tick_index
            .is_some_and(|last| tick_index <= last)
        {
            return;
        }
        self.auto_buy.last_tick_index = Some(tick_index);
        let ask_index = self.build_auto_buy_ask_index();
        let profile_ids: Vec<String> = self.auto_buy.profiles.keys().cloned().collect();
        let mut changed = false;
        for profile_id in profile_ids {
            if self
                .profile(&profile_id)
                .is_none_or(|profile| profile.retired)
            {
                continue;
            }
            let rule_ids: Vec<String> = self
                .auto_buy
                .profiles
                .get(&profile_id)
                .map(|rules| rules.keys().cloned().collect())
                .unwrap_or_default();
            for rule_id in rule_ids {
                let Some(rule) = self
                    .auto_buy
                    .profiles
                    .get(&profile_id)
                    .and_then(|rules| rules.get(&rule_id))
                    .cloned()
                else {
                    continue;
                };
                if !rule.enabled {
                    continue;
                }
                if rule.is_exhausted_or_expired(tick_end_ms) {
                    if let Some(stored) = self
                        .auto_buy
                        .profiles
                        .get_mut(&profile_id)
                        .and_then(|rules| rules.get_mut(&rule_id))
                    {
                        stored.enabled = false;
                        stored.updated_at_ms = tick_end_ms;
                        changed = true;
                    }
                    continue;
                }
                if let Some(last) = rule.last_trigger_at_ms
                    && (last == tick_end_ms
                        || last.saturating_add(rule.cooldown_ms.max(0)) > tick_end_ms)
                {
                    continue;
                }
                let Some(choice) = self.select_auto_buy_candidate(&profile_id, &rule, &ask_index)
                else {
                    continue;
                };
                let request = AutoBuyFillRequest {
                    buyer_id: profile_id.clone(),
                    maker_order_id: choice.order_id.clone(),
                    qty: choice.qty,
                    max_price_cents: rule.max_unit_price_cents,
                    now_ms: tick_end_ms,
                };
                let Ok(trade) = self.execute_auto_buy_fill(&request) else {
                    continue;
                };
                let display_name = self.player_item_name(&trade.sku);
                let world_time_ms = self.world_time_ms;
                let notice = {
                    let Some(stored) = self
                        .auto_buy
                        .profiles
                        .get_mut(&profile_id)
                        .and_then(|rules| rules.get_mut(&rule_id))
                    else {
                        continue;
                    };
                    stored.spent_cents = stored.spent_cents.saturating_add(trade.gross_cents);
                    stored.filled_qty = stored.filled_qty.saturating_add(trade.qty);
                    stored.last_trigger_at_ms = Some(tick_end_ms);
                    stored.trigger_count = stored.trigger_count.saturating_add(1);
                    stored.updated_at_ms = tick_end_ms;
                    stored.triggers.push(auto_buy_trigger_from_trade(
                        &trade,
                        tick_end_ms,
                        tick_index,
                    ));
                    if stored.triggers.len() > MAX_AUTO_BUY_TRIGGERS_PER_RULE {
                        let excess = stored.triggers.len() - MAX_AUTO_BUY_TRIGGERS_PER_RULE;
                        stored.triggers.drain(0..excess);
                    }
                    let auto_disabled = stored.is_exhausted_or_expired(tick_end_ms);
                    if auto_disabled {
                        stored.enabled = false;
                    }
                    let remaining_budget = stored.remaining_budget_cents();
                    let remaining_qty = stored.remaining_qty();
                    let label = stored.label.clone();
                    let disabled_note = if auto_disabled {
                        if stored
                            .expires_at_ms
                            .is_some_and(|expiry| tick_end_ms >= expiry)
                        {
                            " Rule paused: expiry reached."
                        } else if stored.filled_qty >= stored.total_qty {
                            " Rule paused: quantity limit reached."
                        } else {
                            " Rule paused: budget exhausted."
                        }
                    } else {
                        ""
                    };
                    let message = format!(
                        "Auto-buy \"{label}\" bought {} x {} at {} ({} gross). Remaining budget {}, remaining quantity {}.{}",
                        trade.qty,
                        display_name,
                        format_usd_cents(trade.unit_price_cents),
                        format_usd_cents(trade.gross_cents),
                        format_usd_cents(remaining_budget),
                        remaining_qty,
                        disabled_note
                    );
                    let journal = format!(
                        "Sniper rule \"{label}\" bought {} x {} at {} (order {}).",
                        trade.qty,
                        display_name,
                        format_usd_cents(trade.unit_price_cents),
                        trade.order_id.as_deref().unwrap_or("-")
                    );
                    (format!("Auto-buy filled: {display_name}"), message, journal)
                };
                if let Some(profile) = self.profile_mut(&profile_id) {
                    let (title, message, journal) = notice;
                    profile.push_notification(
                        tick_end_ms,
                        world_time_ms,
                        "auto_buy_fill",
                        &title,
                        &message,
                    );
                    profile.push_journal(tick_end_ms, world_time_ms, "auto_buy_fill", &journal);
                }
                changed = true;
            }
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
    }

    /// Structural snapshot invariants for persisted auto-buy rules (no
    /// catalog dependency; catalog checks run in `validate_against_catalog`).
    pub(crate) fn validate_auto_buy_invariants(&self) -> Result<(), WorldError> {
        if self.auto_buy.next_rule_serial == 0 {
            return Err(WorldError::Snapshot(
                "snapshot auto_buy next_rule_serial must be positive".to_string(),
            ));
        }
        for (profile_id, rules) in &self.auto_buy.profiles {
            if self.profile(profile_id).is_none() {
                return Err(WorldError::Snapshot(format!(
                    "snapshot auto_buy rules reference unknown profile `{profile_id}`"
                )));
            }
            if rules.len() > MAX_AUTO_BUY_RULES_PER_PROFILE {
                return Err(WorldError::Snapshot(format!(
                    "snapshot auto_buy profile `{profile_id}` has {} rules above max {MAX_AUTO_BUY_RULES_PER_PROFILE}",
                    rules.len()
                )));
            }
            for (rule_id, rule) in rules {
                if rule.id != *rule_id || rule_id.trim().is_empty() {
                    return Err(WorldError::Snapshot(format!(
                        "snapshot auto_buy rule map key `{rule_id}` does not match rule id `{}`",
                        rule.id
                    )));
                }
                validate_auto_buy_rule_bounds(rule, rule.updated_at_ms, false).map_err(|err| {
                    WorldError::Snapshot(format!(
                        "snapshot auto_buy rule `{rule_id}` is invalid: {err}"
                    ))
                })?;
                if rule.triggers.len() > MAX_AUTO_BUY_TRIGGERS_PER_RULE {
                    return Err(WorldError::Snapshot(format!(
                        "snapshot auto_buy rule `{rule_id}` trigger history exceeds bound"
                    )));
                }
                if u64::try_from(rule.triggers.len()).unwrap_or(u64::MAX) > rule.trigger_count {
                    return Err(WorldError::Snapshot(format!(
                        "snapshot auto_buy rule `{rule_id}` trigger_count is below retained history"
                    )));
                }
            }
        }
        Ok(())
    }

    /// Catalog-dependent validation for hydrated auto-buy rules.
    pub(crate) fn validate_auto_buy_against_catalog(&self) -> Result<(), WorldError> {
        for rules in self.auto_buy.profiles.values() {
            for rule in rules.values() {
                self.validate_auto_buy_rule_catalog(rule, true)
                    .map_err(|err| {
                        WorldError::Snapshot(format!(
                            "snapshot auto_buy rule `{}` references invalid catalog data: {err}",
                            rule.id
                        ))
                    })?;
            }
        }
        Ok(())
    }

    /// Executes one auto-buy fill against a specific resting sell order via
    /// the standard Market matching/settlement pipeline.
    fn execute_auto_buy_fill(
        &mut self,
        request: &AutoBuyFillRequest,
    ) -> Result<TradeView, WorldError> {
        self.execute_auto_buy_fill_internal(request)
    }
}

#[allow(clippy::too_many_lines)]
fn validate_auto_buy_rule_bounds(
    rule: &AutoBuyRule,
    now_ms: i64,
    require_future_expiry: bool,
) -> Result<(), WorldError> {
    let label = rule.label.trim();
    if label.is_empty()
        || label.chars().count() > MAX_AUTO_BUY_LABEL_CHARS
        || label.chars().any(char::is_control)
    {
        return Err(WorldError::InvalidAutoBuyRule(format!(
            "label must be 1-{MAX_AUTO_BUY_LABEL_CHARS} printable characters"
        )));
    }
    match (&rule.sku, &rule.base_id) {
        (Some(_), None) | (None, Some(_)) => {}
        _ => {
            return Err(WorldError::InvalidAutoBuyRule(
                "specify exactly one of sku or base_id".to_string(),
            ));
        }
    }
    if let Some(wear) = &rule.wear
        && !WEAR_CODES.contains(&wear.as_str())
    {
        return Err(WorldError::InvalidAutoBuyRule(format!(
            "unknown wear code `{wear}`"
        )));
    }
    if let Some(edition) = &rule.edition
        && !EDITION_CODES.contains(&edition.as_str())
    {
        return Err(WorldError::InvalidAutoBuyRule(format!(
            "unknown edition code `{edition}`"
        )));
    }
    if let Some(min) = rule.float_min_micro
        && !(0..=1_000_000).contains(&min)
    {
        return Err(WorldError::InvalidAutoBuyRule(
            "float_min_micro must be within 0..=1000000".to_string(),
        ));
    }
    if let Some(max) = rule.float_max_micro
        && !(0..=1_000_000).contains(&max)
    {
        return Err(WorldError::InvalidAutoBuyRule(
            "float_max_micro must be within 0..=1000000".to_string(),
        ));
    }
    if let (Some(min), Some(max)) = (rule.float_min_micro, rule.float_max_micro)
        && min > max
    {
        return Err(WorldError::InvalidAutoBuyRule(
            "float_min_micro must not exceed float_max_micro".to_string(),
        ));
    }
    if let Some(pct) = rule.float_percentile_max_bps
        && !(1..=10_000).contains(&pct)
    {
        return Err(WorldError::InvalidAutoBuyRule(
            "float_percentile_max_bps must be within 1..=10000".to_string(),
        ));
    }
    if let Some(tier) = &rule.pattern_tier
        && !PATTERN_TIER_CODES.contains(&tier.as_str())
    {
        return Err(WorldError::InvalidAutoBuyRule(format!(
            "unknown pattern_tier `{tier}`"
        )));
    }
    if let Some(phase) = &rule.phase
        && (phase.is_empty()
            || phase.chars().count() > MAX_AUTO_BUY_PHASE_CHARS
            || phase.chars().any(char::is_control))
    {
        return Err(WorldError::InvalidAutoBuyRule(format!(
            "phase must be 1-{MAX_AUTO_BUY_PHASE_CHARS} printable characters"
        )));
    }
    for (label, value) in [
        ("min_stickers", rule.min_stickers),
        ("max_stickers", rule.max_stickers),
    ] {
        if let Some(count) = value
            && count > MAX_AUTO_BUY_STICKERS
        {
            return Err(WorldError::InvalidAutoBuyRule(format!(
                "{label} must be at most {MAX_AUTO_BUY_STICKERS}"
            )));
        }
    }
    if let (Some(min), Some(max)) = (rule.min_stickers, rule.max_stickers)
        && min > max
    {
        return Err(WorldError::InvalidAutoBuyRule(
            "min_stickers must not exceed max_stickers".to_string(),
        ));
    }
    if let Some(sticker) = &rule.required_sticker_sku
        && sticker.trim().is_empty()
    {
        return Err(WorldError::InvalidAutoBuyRule(
            "required_sticker_sku must not be empty".to_string(),
        ));
    }
    if let Some(slot) = rule.required_sticker_slot
        && slot >= MAX_AUTO_BUY_STICKERS
    {
        return Err(WorldError::InvalidAutoBuyRule(format!(
            "required_sticker_slot must be within 0..{MAX_AUTO_BUY_STICKERS}"
        )));
    }
    if rule.max_unit_price_cents <= 0 || rule.max_unit_price_cents > MAX_AUTO_BUY_PRICE_CENTS {
        return Err(WorldError::InvalidAutoBuyRule(format!(
            "max_unit_price_cents must be within 1..={MAX_AUTO_BUY_PRICE_CENTS}"
        )));
    }
    if let Some(discount) = rule.min_discount_bps
        && !(1..=MAX_AUTO_BUY_DISCOUNT_BPS).contains(&discount)
    {
        return Err(WorldError::InvalidAutoBuyRule(format!(
            "min_discount_bps must be within 1..={MAX_AUTO_BUY_DISCOUNT_BPS}"
        )));
    }
    if rule.max_qty_per_fill == 0 || rule.max_qty_per_fill > MAX_AUTO_BUY_QTY_PER_FILL {
        return Err(WorldError::InvalidAutoBuyRule(format!(
            "max_qty_per_fill must be within 1..={MAX_AUTO_BUY_QTY_PER_FILL}"
        )));
    }
    if rule.total_qty == 0 || rule.total_qty > MAX_AUTO_BUY_TOTAL_QTY {
        return Err(WorldError::InvalidAutoBuyRule(format!(
            "total_qty must be within 1..={MAX_AUTO_BUY_TOTAL_QTY}"
        )));
    }
    if rule.max_qty_per_fill > rule.total_qty {
        return Err(WorldError::InvalidAutoBuyRule(
            "max_qty_per_fill must not exceed total_qty".to_string(),
        ));
    }
    if rule.budget_cents <= 0 || rule.budget_cents > MAX_AUTO_BUY_BUDGET_CENTS {
        return Err(WorldError::InvalidAutoBuyRule(format!(
            "budget_cents must be within 1..={MAX_AUTO_BUY_BUDGET_CENTS}"
        )));
    }
    if rule.spent_cents < 0 || rule.spent_cents > rule.budget_cents {
        return Err(WorldError::InvalidAutoBuyRule(
            "spent_cents must be within 0..=budget_cents".to_string(),
        ));
    }
    if rule.filled_qty > rule.total_qty {
        return Err(WorldError::InvalidAutoBuyRule(
            "filled_qty must not exceed total_qty".to_string(),
        ));
    }
    if rule.cooldown_ms < 0 || rule.cooldown_ms > MAX_AUTO_BUY_COOLDOWN_MS {
        return Err(WorldError::InvalidAutoBuyRule(format!(
            "cooldown_ms must be within 0..={MAX_AUTO_BUY_COOLDOWN_MS}"
        )));
    }
    if let Some(expiry) = rule.expires_at_ms {
        if require_future_expiry && expiry <= now_ms {
            return Err(WorldError::InvalidAutoBuyRule(
                "expires_at_ms must be in the future".to_string(),
            ));
        }
        if expiry > now_ms.saturating_add(MAX_AUTO_BUY_EXPIRY_HORIZON_MS) {
            return Err(WorldError::InvalidAutoBuyRule(format!(
                "expires_at_ms may be at most {MAX_AUTO_BUY_EXPIRY_HORIZON_MS} ms ahead"
            )));
        }
    }
    if rule.trigger_count < u64::try_from(rule.triggers.len()).unwrap_or(u64::MAX) {
        return Err(WorldError::InvalidAutoBuyRule(
            "trigger_count must be at least the retained trigger history length".to_string(),
        ));
    }
    Ok(())
}

fn normalize_optional_string(value: &mut Option<String>) {
    if let Some(text) = value {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            // Keep an invalid empty marker for validation only when explicitly
            // supplied; normalization only trims whitespace.
            text.clear();
        } else {
            *text = trimmed.to_string();
        }
    }
}

fn normalize_auto_buy_rule(rule: &mut AutoBuyRule) {
    rule.label = rule.label.trim().to_string();
    for value in [
        &mut rule.sku,
        &mut rule.base_id,
        &mut rule.wear,
        &mut rule.edition,
        &mut rule.pattern_tier,
        &mut rule.phase,
        &mut rule.required_sticker_sku,
    ] {
        normalize_optional_string(value);
    }
}

fn normalize_optional_update_field(value: Option<&Option<String>>) -> Option<Option<String>> {
    value.map(|inner| {
        inner.as_ref().map(|text| {
            let trimmed = text.trim();
            trimmed.to_string()
        })
    })
}

fn apply_auto_buy_update(rule: &mut AutoBuyRule, update: &AutoBuyRuleUpdate) {
    if let Some(label) = &update.label {
        rule.label.clone_from(label);
    }
    if let Some(enabled) = update.enabled {
        rule.enabled = enabled;
    }
    if let Some(value) = normalize_optional_update_field(update.sku.as_ref()) {
        rule.sku = value;
    }
    if let Some(value) = normalize_optional_update_field(update.base_id.as_ref()) {
        rule.base_id = value;
    }
    if let Some(value) = normalize_optional_update_field(update.wear.as_ref()) {
        rule.wear = value;
    }
    if let Some(value) = normalize_optional_update_field(update.edition.as_ref()) {
        rule.edition = value;
    }
    if let Some(value) = update.float_min_micro {
        rule.float_min_micro = value;
    }
    if let Some(value) = update.float_max_micro {
        rule.float_max_micro = value;
    }
    if let Some(value) = update.float_percentile_max_bps {
        rule.float_percentile_max_bps = value;
    }
    if let Some(value) = normalize_optional_update_field(update.pattern_tier.as_ref()) {
        rule.pattern_tier = value;
    }
    if let Some(value) = normalize_optional_update_field(update.phase.as_ref()) {
        rule.phase = value;
    }
    if let Some(value) = update.min_stickers {
        rule.min_stickers = value;
    }
    if let Some(value) = update.max_stickers {
        rule.max_stickers = value;
    }
    if let Some(value) = normalize_optional_update_field(update.required_sticker_sku.as_ref()) {
        rule.required_sticker_sku = value;
    }
    if let Some(value) = update.required_sticker_slot {
        rule.required_sticker_slot = value;
    }
    if let Some(value) = update.certified_only {
        rule.certified_only = value;
    }
    if let Some(value) = update.featured_only {
        rule.featured_only = value;
    }
    if let Some(value) = update.crafted_only {
        rule.crafted_only = value;
    }
    if let Some(value) = update.max_unit_price_cents {
        rule.max_unit_price_cents = value;
    }
    if let Some(value) = update.min_discount_bps {
        rule.min_discount_bps = value;
    }
    if let Some(value) = update.max_qty_per_fill {
        rule.max_qty_per_fill = value;
    }
    if let Some(value) = update.total_qty {
        rule.total_qty = value;
    }
    if let Some(value) = update.budget_cents {
        rule.budget_cents = value;
    }
    if let Some(value) = update.cooldown_ms {
        rule.cooldown_ms = value;
    }
    if let Some(value) = update.expires_at_ms {
        rule.expires_at_ms = value;
    }
}

#[allow(clippy::too_many_lines)]
fn auto_buy_instance_matches(
    world: &crate::world::World,
    meta: &crate::catalog_index::SkuMeta,
    instance: &ItemInstance,
    rule: &AutoBuyRule,
) -> bool {
    if let Some(wear) = &rule.wear {
        let actual = instance.wear.as_deref().or(meta.wear.as_deref());
        if actual != Some(wear.as_str()) {
            return false;
        }
    }
    if let Some(edition) = &rule.edition {
        let actual = instance.edition.as_deref().or(meta.edition.as_deref());
        if actual != Some(edition.as_str()) {
            return false;
        }
    }
    let float = instance.float_micro;
    if let Some(min) = rule.float_min_micro
        && float < min
    {
        return false;
    }
    if let Some(max) = rule.float_max_micro
        && float > max
    {
        return false;
    }
    if let Some(max_pct) = rule.float_percentile_max_bps {
        let (min_float, max_float) = meta
            .min_float_micro
            .zip(meta.max_float_micro)
            .or_else(|| {
                world
                    .catalog
                    .base(&meta.base_id)
                    .and_then(|base| base.min_float_micro.zip(base.max_float_micro))
            })
            .unwrap_or((0, 1_000_000));
        let span = max_float.saturating_sub(min_float);
        let percentile = if span > 0 {
            let offset = float.saturating_sub(min_float).max(0);
            crate::valuation::mul_div_sat(offset, 10_000, span)
        } else if float <= min_float {
            0
        } else {
            10_001
        };
        if percentile > max_pct {
            return false;
        }
    }
    if let Some(tier) = &rule.pattern_tier
        && instance.pattern_tier.as_deref() != Some(tier.as_str())
    {
        return false;
    }
    if let Some(phase) = &rule.phase
        && !instance
            .pattern_label
            .as_deref()
            .is_some_and(|label| label.eq_ignore_ascii_case(phase))
    {
        return false;
    }
    let legal_stickers = crate::items::stickers::legal_stickers(world, instance);
    let sticker_count = legal_stickers.len();
    if let Some(min) = rule.min_stickers
        && sticker_count < usize::from(min)
    {
        return false;
    }
    if let Some(max) = rule.max_stickers
        && sticker_count > usize::from(max)
    {
        return false;
    }
    if rule.required_sticker_sku.is_some() || rule.required_sticker_slot.is_some() {
        let matches = legal_stickers.iter().any(|sticker| {
            rule.required_sticker_sku
                .as_deref()
                .is_none_or(|required| sticker.sticker_sku == required)
                && rule
                    .required_sticker_slot
                    .is_none_or(|slot| sticker.slot == slot)
        });
        if !matches {
            return false;
        }
    }
    if rule.certified_only && instance.provenance.certificate.is_none() {
        return false;
    }
    if rule.featured_only && !instance.provenance.featured {
        return false;
    }
    if rule.crafted_only
        && !instance
            .provenance
            .entries
            .iter()
            .any(|entry| entry.kind == "crafted")
    {
        return false;
    }
    true
}

fn auto_buy_trigger_from_trade(
    trade: &TradeView,
    tick_end_ms: i64,
    tick_index: u64,
) -> AutoBuyTrigger {
    AutoBuyTrigger {
        at_ms: tick_end_ms,
        tick_index,
        sku: trade.sku.clone(),
        qty: trade.qty,
        unit_price_cents: trade.unit_price_cents,
        gross_cents: trade.gross_cents,
        order_id: trade.order_id.clone().unwrap_or_default(),
        maker_order_id: trade.maker_order_id.clone().unwrap_or_default(),
        tape_id: trade.tape_id,
        trade_id: trade.trade_id,
    }
}
