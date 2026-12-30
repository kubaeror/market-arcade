use domain::catalog::{EDITION_CODES, WEAR_CODES};

use crate::error::WorldError;

use super::model::{
    AutoBuyRule, AutoBuyRuleUpdate, MAX_AUTO_BUY_BUDGET_CENTS, MAX_AUTO_BUY_COOLDOWN_MS,
    MAX_AUTO_BUY_DISCOUNT_BPS, MAX_AUTO_BUY_EXPIRY_HORIZON_MS, MAX_AUTO_BUY_LABEL_CHARS,
    MAX_AUTO_BUY_PHASE_CHARS, MAX_AUTO_BUY_PRICE_CENTS, MAX_AUTO_BUY_QTY_PER_FILL,
    MAX_AUTO_BUY_RULES_PER_PROFILE, MAX_AUTO_BUY_STICKERS, MAX_AUTO_BUY_TOTAL_QTY,
    MAX_AUTO_BUY_TRIGGERS_PER_RULE, PATTERN_TIER_CODES,
};

impl crate::world::World {
    pub(super) fn validate_auto_buy_rule(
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

pub(super) fn apply_auto_buy_update(rule: &mut AutoBuyRule, update: &AutoBuyRuleUpdate) {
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
