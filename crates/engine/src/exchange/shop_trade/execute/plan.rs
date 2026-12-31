use std::collections::BTreeSet;

use domain::enums::TradePlatform;

use crate::error::WorldError;
use crate::inventory::{ItemInstance, SellPlan, StackTake};
use crate::vault::state::HOUSE_RETAIL_ACTOR;

use super::super::types::ShopReceiveLineView;

pub(super) struct ReceiveInstancePlan {
    pub(super) instance_id: String,
    pub(super) sku: String,
    pub(super) house_basis_cents: i64,
    pub(super) unit_price_cents: i64,
    pub(super) line_total_cents: i64,
    pub(super) promo_id: Option<String>,
    pub(super) normal_unit_price_cents: i64,
    pub(super) promo_savings_cents: i64,
}

pub(super) struct ReceiveStackPlan {
    pub(super) sku: String,
    pub(super) qty: u64,
    pub(super) takes: Vec<StackTake>,
    pub(super) house_basis_cents: i64,
    pub(super) origin: String,
    pub(super) unit_price_cents: i64,
    pub(super) line_total_cents: i64,
    pub(super) promo_id: Option<String>,
    pub(super) normal_unit_price_cents: i64,
    pub(super) promo_savings_cents: i64,
}

pub(super) struct ReceiveBulkPlan {
    pub(super) sku: String,
    pub(super) qty: u64,
    pub(super) offers: Vec<ItemInstance>,
    pub(super) house_basis_cents: i64,
    pub(super) unit_price_cents: i64,
    pub(super) line_total_cents: i64,
    pub(super) promo_id: Option<String>,
    pub(super) normal_unit_price_cents: i64,
    pub(super) promo_savings_cents: i64,
}

pub(super) enum ReceiveExecPlan {
    Instance(Box<ReceiveInstancePlan>),
    Stack(ReceiveStackPlan),
    Bulk(ReceiveBulkPlan),
}

pub(super) fn print_unit_price(line_value_cents: i64, qty: u64) -> i64 {
    if qty == 0 {
        return line_value_cents.max(1);
    }
    let qty_i = i64::try_from(qty).unwrap_or(i64::MAX).max(1);
    let value = line_value_cents.max(0);
    // Half-up division for display/tape per-unit valuation.
    value
        .saturating_add(qty_i / 2)
        .checked_div(qty_i)
        .unwrap_or(0)
        .max(1)
}

#[allow(clippy::too_many_lines)]
pub(super) fn build_receive_plans(
    world: &crate::world::World,
    lines: &[ShopReceiveLineView],
) -> Result<Vec<ReceiveExecPlan>, WorldError> {
    let mut plans = Vec::with_capacity(lines.len());
    let reserved_instance_ids: BTreeSet<String> = lines
        .iter()
        .filter(|line| line.kind == "instance")
        .filter_map(|line| line.instance_id.clone())
        .collect();
    let mut used_offer_ids: BTreeSet<String> = BTreeSet::new();
    for line in lines {
        if line.kind == "instance" {
            let instance_id = line
                .instance_id
                .clone()
                .ok_or_else(|| WorldError::InvalidQty("missing receive instance id".to_string()))?;
            let lookup = world
                .vault_lookup_offer_instance(&instance_id)
                .filter(|instance| {
                    instance.owner_id == HOUSE_RETAIL_ACTOR
                        && !instance.is_escrowed()
                        && !instance.is_collateral()
                        && !instance.is_locked_for(world.world_time_ms, TradePlatform::NonMarket)
                })
                .ok_or_else(|| WorldError::VaultOutOfStock {
                    sku: line.sku.clone(),
                    requested: 1,
                    available: 0,
                })?;
            let house_basis_cents = lookup.cost_basis_cents.max(0);
            plans.push(ReceiveExecPlan::Instance(Box::new(ReceiveInstancePlan {
                instance_id,
                sku: line.sku.clone(),
                house_basis_cents,
                unit_price_cents: line.unit_price_cents,
                line_total_cents: line.line_total_cents,
                promo_id: line.promo_id.clone(),
                normal_unit_price_cents: line.normal_unit_price_cents,
                promo_savings_cents: line.promo_savings_cents,
            })));
        } else if line.kind == "bulk" {
            let offers: Vec<ItemInstance> = world
                .vault_available_offer_instances_at(&line.sku, world.world_time_ms)
                .into_iter()
                .filter(|offer| {
                    !reserved_instance_ids.contains(&offer.id)
                        && !used_offer_ids.contains(&offer.id)
                })
                .collect();
            let available = u64::try_from(offers.len()).unwrap_or(u64::MAX);
            if available < line.qty {
                return Err(WorldError::VaultOutOfStock {
                    sku: line.sku.clone(),
                    requested: line.qty,
                    available,
                });
            }
            let take = usize::try_from(line.qty).unwrap_or(usize::MAX);
            let selected: Vec<ItemInstance> = offers.into_iter().take(take).collect();
            for offer in &selected {
                used_offer_ids.insert(offer.id.clone());
            }
            let house_basis_cents = selected
                .iter()
                .map(|offer| offer.cost_basis_cents.max(0))
                .fold(0i64, i64::saturating_add);
            plans.push(ReceiveExecPlan::Bulk(ReceiveBulkPlan {
                sku: line.sku.clone(),
                qty: line.qty,
                offers: selected,
                house_basis_cents,
                unit_price_cents: line.unit_price_cents,
                line_total_cents: line.line_total_cents,
                promo_id: line.promo_id.clone(),
                normal_unit_price_cents: line.normal_unit_price_cents,
                promo_savings_cents: line.promo_savings_cents,
            }));
        } else {
            let (takes, virtual_qty) = if world.vault_virtual_stock_enabled() {
                world.vault_stack_supply_plan(&line.sku, line.qty)?
            } else {
                let takes = match world.plan_sell_house(
                    HOUSE_RETAIL_ACTOR,
                    &line.sku,
                    true,
                    line.qty,
                    None,
                )? {
                    SellPlan::Stacks(takes) => takes,
                    SellPlan::Instances(_) => Vec::new(),
                };
                (takes, 0)
            };
            let seed_price = world
                .catalog
                .sku(&line.sku)
                .map_or(1, |meta| meta.seed_price_cents.max(1));
            let house_basis_cents = takes
                .iter()
                .map(|take| take.cost_basis_cents)
                .fold(0i64, i64::saturating_add)
                .saturating_add(
                    i64::try_from(virtual_qty)
                        .unwrap_or(i64::MAX)
                        .saturating_mul(seed_price),
                );
            let take_origin = takes
                .first()
                .and_then(|take| world.inventory.stacks.get(&take.stack_id))
                .map(|stack| stack.effective_origin_source().to_string());
            let origin = match take_origin {
                Some(origin) if !origin.is_empty() => origin,
                _ if virtual_qty > 0 => "vault_initial".to_string(),
                _ => "vault".to_string(),
            };
            plans.push(ReceiveExecPlan::Stack(ReceiveStackPlan {
                sku: line.sku.clone(),
                qty: line.qty,
                takes,
                house_basis_cents,
                origin,
                unit_price_cents: line.unit_price_cents,
                line_total_cents: line.line_total_cents,
                promo_id: line.promo_id.clone(),
                normal_unit_price_cents: line.normal_unit_price_cents,
                promo_savings_cents: line.promo_savings_cents,
            }));
        }
    }
    Ok(plans)
}

pub(super) fn promo_after_state(
    world: &crate::world::World,
    promo_id: Option<&str>,
) -> (Option<u64>, Option<u64>) {
    let Some(id) = promo_id else {
        return (None, None);
    };
    world
        .vault
        .promos
        .iter()
        .find(|promo| promo.id == id)
        .map_or((None, None), |promo| {
            (Some(promo.remaining()), Some(promo.qty_limit))
        })
}
