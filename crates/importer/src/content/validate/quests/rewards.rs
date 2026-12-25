//! Quest reward shape and reference validation.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::REWARD_KINDS;
use crate::model::{Catalog, is_base_item_tradable};

use super::super::events::EventsContext;
use super::loot::validate_loot_shape;

pub(super) fn validate_reward_shape(
    reward: &crate::content::quests::Reward,
    owner: &str,
) -> Result<()> {
    if !REWARD_KINDS.contains(&reward.kind.as_str()) {
        bail!("quest `{owner}` has unknown reward kind `{}`", reward.kind);
    }
    if reward.kind == "title" && reward.title_id.is_none() {
        bail!("quest `{owner}` title reward needs a title id");
    }
    if reward.kind == "unlock_contact" && reward.contact.is_none() {
        bail!("quest `{owner}` unlock_contact reward needs a contact");
    }
    match reward.kind.as_str() {
        "cash" => {
            if reward
                .wallet
                .as_deref()
                .is_none_or(|wallet| wallet != "market" && wallet != "vault")
            {
                bail!("quest `{owner}` cash reward has invalid wallet");
            }
            if reward.amount_cents.is_none_or(|amount| amount <= 0) {
                bail!("quest `{owner}` cash reward amount must be positive");
            }
        }
        "xp" => {
            if reward.xp.is_none_or(|amount| amount == 0) {
                bail!("quest `{owner}` xp reward must be positive");
            }
        }
        "trust" => {
            if reward.contact.is_none() || reward.trust_amount.is_none_or(|amount| amount == 0) {
                bail!("quest `{owner}` trust reward needs contact and positive amount");
            }
        }
        "loot" => {
            if reward.loot.is_none() {
                bail!("quest `{owner}` loot reward needs a loot spec");
            }
            validate_loot_shape(reward.loot.as_ref().expect("checked above"), owner)?;
        }
        "armory_credits" if reward.credits.is_none_or(|amount| amount == 0) => {
            bail!("quest `{owner}` armory_credits reward must be positive");
        }
        _ => {}
    }
    Ok(())
}

pub(super) fn validate_reward_refs(
    catalog: &Catalog,
    reward: &crate::content::quests::Reward,
    contact_ids: &BTreeSet<String>,
    events: &EventsContext,
    owner: &str,
) -> Result<()> {
    validate_reward_shape(reward, owner)?;
    match reward.kind.as_str() {
        "trust" | "unlock_contact" => {
            let contact = reward.contact.as_deref().expect("checked shape");
            if !contact_ids.contains(contact) {
                bail!("quest `{owner}` reward references unknown contact `{contact}`");
            }
        }
        "title" => {
            let title = reward.title_id.as_deref().expect("checked shape");
            if !events.title_ids.contains(title) {
                bail!("quest `{owner}` reward references missing title `{title}`");
            }
        }
        "loot" => {
            let loot = reward.loot.as_ref().expect("checked shape");
            if let Some(sku) = &loot.sku {
                let Some(meta) = catalog.skus.iter().find(|s| s.id == *sku) else {
                    bail!("quest `{owner}` loot references missing SKU `{sku}`");
                };
                if !catalog
                    .base_items
                    .iter()
                    .find(|b| b.id == meta.base_id)
                    .is_some_and(is_base_item_tradable)
                {
                    bail!("quest `{owner}` loot SKU `{sku}` is not reward-eligible");
                }
            } else if let Some(base_id) = &loot.base_id {
                let Some(base) = catalog.base_items.iter().find(|b| b.id == *base_id) else {
                    bail!("quest `{owner}` loot references missing base item `{base_id}`");
                };
                if !is_base_item_tradable(base) {
                    bail!("quest `{owner}` loot base item `{base_id}` is not reward-eligible");
                }
            } else {
                if let Some(category) = loot
                    .category
                    .as_deref()
                    .filter(|category| !catalog.categories.iter().any(|c| c.id == *category))
                {
                    bail!("quest `{owner}` loot references missing category `{category}`");
                }
                if let Some(rarity) = loot
                    .rarity
                    .as_deref()
                    .filter(|rarity| !catalog.rarities.iter().any(|r| r.id == *rarity))
                {
                    bail!("quest `{owner}` loot references missing rarity `{rarity}`");
                }
                let eligible = catalog.skus.iter().any(|sku| {
                    loot.category
                        .as_deref()
                        .is_none_or(|category| sku.category == category)
                        && loot
                            .rarity
                            .as_deref()
                            .is_none_or(|rarity| sku.rarity == rarity)
                        && catalog
                            .base_items
                            .iter()
                            .find(|base| base.id == sku.base_id)
                            .is_some_and(is_base_item_tradable)
                });
                if !eligible {
                    bail!("quest `{owner}` loot pool has no reward-eligible items");
                }
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::validate_reward_shape;
    use crate::content::quests::{LootSpec, Reward};

    fn reward(kind: &str) -> Reward {
        Reward {
            kind: kind.to_owned(),
            wallet: None,
            amount_cents: None,
            xp: None,
            trust_amount: None,
            contact: None,
            loot: None,
            title_id: None,
            credits: None,
        }
    }

    #[test]
    fn reward_shape_checks_kind_wallet_amount_and_nested_loot() {
        let mut cash = reward("cash");
        cash.wallet = Some("market".to_owned());
        cash.amount_cents = Some(500);
        assert!(validate_reward_shape(&cash, "q1").is_ok());

        cash.wallet = Some("bank".to_owned());
        assert!(
            validate_reward_shape(&cash, "q1")
                .unwrap_err()
                .to_string()
                .contains("invalid wallet")
        );

        let mut xp = reward("xp");
        xp.xp = Some(0);
        assert!(
            validate_reward_shape(&xp, "q1")
                .unwrap_err()
                .to_string()
                .contains("xp reward must be positive")
        );

        let mut title = reward("title");
        title.title_id = Some("title_market_architect".to_owned());
        assert!(validate_reward_shape(&title, "q1").is_ok());

        let mut loot = reward("loot");
        loot.loot = Some(LootSpec {
            category: None,
            rarity: None,
            base_id: None,
            sku: Some("sku-1".to_owned()),
            quantity: 0,
            note: None,
        });
        assert!(
            validate_reward_shape(&loot, "q1")
                .unwrap_err()
                .to_string()
                .contains("loot quantity must be positive")
        );
    }
}
