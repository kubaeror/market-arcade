//! Quest loot specification validation, including generic loot value bounds.

use anyhow::{Result, bail};
use domain::catalog::Catalog;
use domain::content::{
    CraftingConfig, GENERIC_LOOT_MAX_EXPECTED_TOTAL_FVM_CENTS, GENERIC_LOOT_MAX_UNIT_FVM_CENTS,
    GENERIC_LOOT_MAX_WORST_CASE_TOTAL_FVM_CENTS, GENERIC_LOOT_MIN_UNIT_FVM_CENTS,
};
use domain::pricebook::PriceBook;
use engine::catalog_index::CatalogIndex;
use engine::games::usable_pricebook_reference_cents;

use crate::content::quests::{LootSpec, Quests};

use super::super::common::check_text;

pub(super) fn validate_loot_shape(loot: &LootSpec, owner: &str) -> Result<()> {
    if loot.quantity == 0 {
        bail!("quest `{owner}` loot quantity must be positive");
    }
    if loot.sku.is_some() && loot.base_id.is_some() {
        bail!("quest `{owner}` loot must not mix sku and base_id");
    }
    if loot.sku.is_some() && (loot.category.is_some() || loot.rarity.is_some()) {
        bail!("quest `{owner}` explicit loot must not mix generic specs");
    }
    if let Some(note) = &loot.note {
        check_text(note, "loot note", 160)?;
    }
    Ok(())
}

fn generic_loot_pool_values(
    catalog: &Catalog,
    loot: &LootSpec,
    pricebook: Option<&PriceBook>,
    crafting: &CraftingConfig,
) -> Vec<i64> {
    let index = CatalogIndex::from_catalog(catalog);
    let max_premium_bps =
        i64::try_from(crafting.unique_pricing.max_attribute_premium_bps()).unwrap_or(0);
    let mut values = Vec::new();
    for meta in index.skus.values() {
        let matches = if let Some(base_id) = loot.base_id.as_deref() {
            meta.base_id == base_id
        } else {
            loot.category
                .as_deref()
                .is_none_or(|category| meta.category == category)
                && loot
                    .rarity
                    .as_deref()
                    .is_none_or(|rarity| meta.rarity == rarity)
        };
        if !matches || !index.sku_meta_is_tradable(meta) {
            continue;
        }
        let reference = pricebook
            .and_then(|book| usable_pricebook_reference_cents(book, meta))
            .unwrap_or_else(|| meta.seed_price_cents.max(1));
        let unit_bound = if meta.stackable {
            reference
        } else {
            engine::vault::unique::apply_premium(reference, max_premium_bps)
        };
        if (GENERIC_LOOT_MIN_UNIT_FVM_CENTS..=GENERIC_LOOT_MAX_UNIT_FVM_CENTS).contains(&unit_bound)
        {
            values.push(unit_bound);
        }
    }
    values
}

fn validate_generic_loot_bounds(
    catalog: &Catalog,
    loot: &LootSpec,
    owner: &str,
    pricebook: Option<&PriceBook>,
    crafting: &CraftingConfig,
) -> Result<()> {
    let values = generic_loot_pool_values(catalog, loot, pricebook, crafting);
    if values.is_empty() {
        bail!(
            "quest `{owner}` generic loot pool has no reward-eligible items inside value band {GENERIC_LOOT_MIN_UNIT_FVM_CENTS}..={GENERIC_LOOT_MAX_UNIT_FVM_CENTS}c"
        );
    }
    let count = i128::try_from(values.len()).unwrap_or(i128::MAX);
    let sum: i128 = values.iter().map(|value| i128::from(*value)).sum();
    let max_value = values.iter().copied().max().unwrap_or(0);
    let quantity = i128::from(loot.quantity);
    if sum.saturating_mul(quantity)
        > i128::from(GENERIC_LOOT_MAX_EXPECTED_TOTAL_FVM_CENTS).saturating_mul(count)
    {
        let mean = sum / count.max(1);
        bail!(
            "quest `{owner}` generic loot expected total {}c exceeds {}c cap",
            mean.saturating_mul(quantity),
            GENERIC_LOOT_MAX_EXPECTED_TOTAL_FVM_CENTS
        );
    }
    let worst_case = i128::from(max_value).saturating_mul(quantity);
    if worst_case > i128::from(GENERIC_LOOT_MAX_WORST_CASE_TOTAL_FVM_CENTS) {
        bail!(
            "quest `{owner}` generic loot worst-case total {worst_case}c exceeds {GENERIC_LOOT_MAX_WORST_CASE_TOTAL_FVM_CENTS}c cap"
        );
    }
    Ok(())
}

/// Validates generic quest loot pools against bounded expected and worst-case
/// value caps using catalog seed prices and, when supplied, the committed
/// `PriceBook` live/fallback references. Non-stackable candidates include the
/// maximum configurable float/pattern attribute premium in their value bound.
///
/// # Errors
///
/// Returns an error when a generic loot pool is empty inside the bounded value
/// band or exceeds the configured expected/worst-case total FVM caps.
pub fn validate_loot_value_bounds(
    catalog: &Catalog,
    quests: &Quests,
    pricebook: Option<&PriceBook>,
    crafting: &CraftingConfig,
) -> Result<()> {
    for quest in &quests.quests {
        for reward in &quest.rewards {
            if let Some(loot) = reward.loot.as_ref().filter(|_| reward.kind == "loot")
                && loot.sku.is_none()
            {
                validate_generic_loot_bounds(catalog, loot, &quest.id, pricebook, crafting)?;
            }
        }
        for choice in &quest.choices {
            for effect in &choice.effects {
                if let Some(reward) = effect.reward.as_ref()
                    && reward.kind == "loot"
                    && let Some(loot) = reward.loot.as_ref().filter(|loot| loot.sku.is_none())
                {
                    validate_generic_loot_bounds(catalog, loot, &quest.id, pricebook, crafting)?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::validate_loot_shape;
    use crate::content::quests::LootSpec;

    #[test]
    fn loot_shape_rejects_mixed_targets_and_zero_quantity() {
        let valid = LootSpec {
            category: Some("rifles".to_owned()),
            rarity: Some("rarity_rare".to_owned()),
            base_id: None,
            sku: None,
            quantity: 1,
            note: Some("One rifle.".to_owned()),
        };
        assert!(validate_loot_shape(&valid, "q1").is_ok());

        let mut mixed = valid.clone();
        mixed.sku = Some("sku-1".to_owned());
        assert!(
            validate_loot_shape(&mixed, "q1")
                .unwrap_err()
                .to_string()
                .contains("must not mix generic specs")
        );

        let mut zero = valid;
        zero.quantity = 0;
        assert!(
            validate_loot_shape(&zero, "q1")
                .unwrap_err()
                .to_string()
                .contains("quantity must be positive")
        );
    }
}
