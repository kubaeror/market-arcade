//! Quest loot specification validation.

use anyhow::{Result, bail};

use crate::content::quests::LootSpec;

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
