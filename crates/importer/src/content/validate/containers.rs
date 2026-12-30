//! Container opening EV ceiling validation against catalog seed fallback and
//! optional committed `PriceBook` references.

use std::collections::BTreeMap;

use anyhow::{Result, bail};
use domain::catalog::Catalog;
use domain::content::{
    ContainerCraftConfig, CraftingConfig, StickerCraftConfig, TradeUpConfig, UniquePricingConfig,
};
use domain::pricebook::PriceBook;
use engine::catalog_index::CatalogIndex;
use engine::games::usable_pricebook_reference_cents;
use engine::items::containers::{container_ev_per_open_for_catalog, container_ev_within_ceiling};

use crate::content::config::{Config, CraftingRules};

pub(super) fn domain_crafting(rules: &CraftingRules) -> CraftingConfig {
    CraftingConfig {
        containers: ContainerCraftConfig {
            max_bulk_open: rules.containers.max_bulk_open,
            big_pull_threshold_cents: rules.containers.big_pull_threshold_cents,
            ev_house_edge_bps: rules.containers.ev_house_edge_bps,
        },
        trade_up: TradeUpConfig {
            standard_inputs: rules.trade_up.standard_inputs,
            covert_inputs: rules.trade_up.covert_inputs,
        },
        stickers: StickerCraftConfig {
            max_slots: rules.stickers.max_slots,
            apply_rate_bps: rules.stickers.apply_rate_bps,
            combo_bonus_bps: rules.stickers.combo_bonus_bps,
            uplift_cap_bps: rules.stickers.uplift_cap_bps,
        },
        unique_pricing: UniquePricingConfig {
            float_premium_max_bps: rules.unique_pricing.float_premium_max_bps,
            pattern_premium_max_bps: rules.unique_pricing.pattern_premium_max_bps,
            total_premium_cap_bps: rules.unique_pricing.total_premium_cap_bps,
        },
    }
}

fn validate_basis(
    index: &CatalogIndex,
    crafting: &CraftingConfig,
    house_edge_bps: u64,
    price_of: impl Fn(&str) -> i64,
    basis: &str,
) -> Result<()> {
    for container in index.containers_by_sku.values() {
        let ev = container_ev_per_open_for_catalog(index, crafting, container, |sku| {
            price_of(sku).max(1)
        });
        let container_price = price_of(&container.sku).max(1);
        let key_price = if container.requires_key {
            container
                .key_sku
                .as_deref()
                .map_or(0, |key| price_of(key).max(1))
        } else {
            0
        };
        let acquisition = container_price.saturating_add(key_price);
        if !container_ev_within_ceiling(ev, acquisition, house_edge_bps) {
            let cap_bps = 10_000i64.saturating_sub(i64::try_from(house_edge_bps).unwrap_or(0));
            bail!(
                "container `{}` opening EV {ev}c exceeds {basis} acquisition {acquisition}c × {cap_bps} bps (house edge {house_edge_bps} bps)",
                container.sku
            );
        }
    }
    Ok(())
}

/// Validates every container's expected open EV against the configured
/// house-edge ceiling using catalog seed fallback prices and, when supplied,
/// the committed `PriceBook` live/fallback references.
///
/// # Errors
///
/// Returns the first container whose EV exceeds the configured ceiling.
pub fn validate_container_ev_ceilings(
    catalog: &Catalog,
    config: &Config,
    pricebook: Option<&PriceBook>,
) -> Result<()> {
    let index = CatalogIndex::from_catalog(catalog);
    let crafting = domain_crafting(&config.crafting);
    let house_edge_bps = config.crafting.containers.ev_house_edge_bps;
    let seed_price = |sku: &str| {
        index
            .sku(sku)
            .map_or(1, |meta| meta.seed_price_cents.max(1))
    };
    validate_basis(
        &index,
        &crafting,
        house_edge_bps,
        seed_price,
        "seed fallback",
    )?;

    if let Some(pricebook) = pricebook {
        let mut references: BTreeMap<String, i64> = BTreeMap::new();
        for (sku, meta) in &index.skus {
            if let Some(price) = usable_pricebook_reference_cents(pricebook, meta) {
                references.insert(sku.clone(), price);
            }
        }
        let committed_price = |sku: &str| {
            references
                .get(sku)
                .copied()
                .unwrap_or_else(|| seed_price(sku))
        };
        validate_basis(
            &index,
            &crafting,
            house_edge_bps,
            committed_price,
            "committed PriceBook",
        )?;
    }
    Ok(())
}
