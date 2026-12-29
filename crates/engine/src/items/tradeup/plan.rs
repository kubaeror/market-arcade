//! Trade-Up planning: constraints, eligibility lookup, collection shares,
//! normalized float mapping and deterministic output tables.

use std::collections::BTreeMap;

use super::CollectionShare;
use crate::catalog_index::BaseMeta;
use domain::enums::TradePlatform;

use crate::error::WorldError;
use crate::valuation::mul_div_sat;
use crate::vault::pricing::wear_from_float;

pub(super) struct PlannedInput {
    pub(super) instance_id: String,
    pub(super) sku: String,
    pub(super) collection: Option<String>,
    pub(super) normalized_micro: i64,
    pub(super) cost_basis_cents: i64,
}

pub(super) struct TradeUpPlan {
    pub(super) inputs: Vec<PlannedInput>,
    pub(super) rarity: String,
    pub(super) output_rarity: String,
    pub(super) is_covert: bool,
    pub(super) stat_trak: bool,
    pub(super) edition: String,
    pub(super) required_inputs: u64,
    pub(super) normalized_avg_micro: i64,
    pub(super) input_cost_basis_cents: i64,
    pub(super) collections: Vec<CollectionShare>,
    pub(super) outputs: Vec<PlannedOutput>,
}

pub(super) struct PlannedOutput {
    pub(super) base: BaseMeta,
    pub(super) row_index: usize,
    pub(super) probability_bps: i64,
    pub(super) float_micro: i64,
    pub(super) wear: String,
    pub(super) sku: String,
    pub(super) estimated_value_cents: i64,
}

fn output_rarity_for_tier(world: &crate::world::World, tier: i64) -> Option<String> {
    world
        .catalog
        .rarity_tiers
        .iter()
        .filter(|(_, value)| **value == tier)
        .map(|(id, _)| id.clone())
        .find(|id| id.ends_with("_weapon") && id != "rarity_weapon")
        .or_else(|| {
            world
                .catalog
                .rarity_tiers
                .iter()
                .find(|(_, value)| **value == tier)
                .map(|(id, _)| id.clone())
        })
}

fn base_supports_edition(base: &BaseMeta, edition: &str) -> bool {
    base.editions_available.iter().any(|value| value == edition)
}

/// Normalizes an input float against its SKU variant range (0..=1 000 000).
pub(crate) fn normalized_input_micro(
    float_micro: i64,
    min_float_micro: Option<i64>,
    max_float_micro: Option<i64>,
) -> i64 {
    let min = min_float_micro.unwrap_or(0).clamp(0, 1_000_000);
    let max = max_float_micro.unwrap_or(1_000_000).clamp(min, 1_000_000);
    let span = (max - min).max(1);
    mul_div_sat((float_micro - min).clamp(0, span), 1_000_000, span).clamp(0, 1_000_000)
}

pub(crate) fn base_range(base: &BaseMeta) -> Option<(i64, i64)> {
    let min = base.min_float_micro?;
    let max = base.max_float_micro?;
    let min = min.clamp(0, 1_000_000);
    let max = max.clamp(min, 1_000_000);
    Some((min, max))
}

/// Resolves the concrete output variant SKU and its value using `price_of` as
/// the price basis. Shared by trade-up planning (current FVM) and the T42
/// fundamental anchor (non-recursive catalog price basis).
pub(crate) fn resolve_variant_with_price(
    world: &crate::world::World,
    base: &BaseMeta,
    wear: &str,
    edition: &str,
    price_of: &dyn Fn(&str) -> i64,
) -> (String, i64) {
    if let Some(sku) = world.catalog.variant_sku(&base.id, wear, edition) {
        return (sku.to_string(), price_of(sku).max(1));
    }
    let base_skus = world.catalog.skus_for_base(&base.id);
    if let Some(sku) = base_skus.iter().find(|sku_id| {
        world
            .catalog
            .sku(sku_id)
            .is_some_and(|meta| meta.edition.as_deref() == Some(edition))
    }) {
        return (sku.clone(), price_of(sku).max(1));
    }
    if let Some(sku) = base_skus.first() {
        return (sku.clone(), price_of(sku).max(1));
    }
    (format!("{}_unknown", base.id), 1)
}

fn resolve_variant(
    world: &crate::world::World,
    base: &BaseMeta,
    wear: &str,
    edition: &str,
) -> (String, i64) {
    resolve_variant_with_price(world, base, wear, edition, &|sku| world.sku_fvm_cents(sku))
}

/// Deterministically splits `total_bps` evenly across `parts` rows with the
/// remainder assigned to earlier rows (matches the trade-up probability table).
pub(crate) fn split_bps_even(total_bps: i64, parts: usize) -> Vec<i64> {
    if parts == 0 {
        return Vec::new();
    }
    let count = i64::try_from(parts).unwrap_or(i64::MAX).max(1);
    let base = total_bps / count;
    let remainder = total_bps - base * count;
    let mut out = vec![base; parts];
    for value in out
        .iter_mut()
        .take(usize::try_from(remainder.max(0)).unwrap_or(0))
    {
        *value += 1;
    }
    out
}

/// Required trade-up input count and covert flag for `rarity`, using the
/// configured contract sizes. Returns `None` when the rarity cannot enter a
/// contract.
pub(crate) fn required_trade_up_inputs(
    world: &crate::world::World,
    rarity: &str,
) -> Option<(u64, bool)> {
    let tier = world.catalog.rarity_tier(rarity)?;
    if tier == 6 {
        Some((world.rules.crafting.trade_up.covert_inputs, true))
    } else if (1..=5).contains(&tier) {
        Some((world.rules.crafting.trade_up.standard_inputs, false))
    } else {
        None
    }
}

/// Cached catalog-only output plan for one trade-up rarity/collection/edition.
#[derive(Debug)]
pub(crate) struct TradeUpOutputPlan {
    outputs: Vec<(Option<String>, i64)>,
}

fn build_trade_up_output_plan(
    world: &crate::world::World,
    rarity: &str,
    collection: Option<&str>,
    stat_trak: bool,
) -> Option<TradeUpOutputPlan> {
    let (_required_inputs, is_covert) = required_trade_up_inputs(world, rarity)?;
    let tier = world.catalog.rarity_tier(rarity)?;
    let output_tier = if is_covert { 6 } else { tier + 1 };
    let output_rarity = if is_covert {
        "rarity_ancient_weapon".to_string()
    } else {
        output_rarity_for_tier(world, output_tier)?
    };
    let bases = eligible_output_bases(world, collection, &output_rarity, is_covert, stat_trak);
    if bases.is_empty() {
        return None;
    }
    let probabilities = split_bps_even(10_000, bases.len());
    let edition = if stat_trak { "stattrak" } else { "normal" };
    let normalized_micro = 500_000i64;
    let mut outputs = Vec::new();
    for (base, probability_bps) in bases.iter().zip(probabilities) {
        if probability_bps <= 0 {
            continue;
        }
        let (min, max) = base_range(base)?;
        let float_micro = min.saturating_add(mul_div_sat(
            normalized_micro,
            max.saturating_sub(min),
            1_000_000,
        ));
        let wear = crate::vault::pricing::wear_from_float(float_micro).to_string();
        let sku = if let Some(sku) = world.catalog.variant_sku(&base.id, &wear, edition) {
            Some(sku.to_string())
        } else {
            let base_skus = world.catalog.skus_for_base(&base.id);
            if let Some(sku) = base_skus.iter().find(|sku_id| {
                world
                    .catalog
                    .sku(sku_id)
                    .is_some_and(|meta| meta.edition.as_deref() == Some(edition))
            }) {
                Some(sku.clone())
            } else {
                base_skus.first().cloned()
            }
        };
        outputs.push((sku, probability_bps));
    }
    Some(TradeUpOutputPlan { outputs })
}

fn cached_trade_up_output_plan(
    world: &crate::world::World,
    rarity: &str,
    collection: Option<&str>,
    stat_trak: bool,
) -> Option<std::sync::Arc<TradeUpOutputPlan>> {
    let mut cache = world
        .catalog
        .trade_up_output_plans
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(entries) = cache.get(rarity)
        && let Some((_, _, plan)) = entries.iter().find(|(stored_collection, stored_stat, _)| {
            stored_collection.as_deref() == collection && *stored_stat == stat_trak
        })
    {
        return plan.clone();
    }
    let plan =
        build_trade_up_output_plan(world, rarity, collection, stat_trak).map(std::sync::Arc::new);
    cache.entry(rarity.to_string()).or_default().push((
        collection.map(str::to_string),
        stat_trak,
        plan.clone(),
    ));
    plan
}

/// Fast trade-up output value for the fundamental anchor: resolves output
/// variants once per `(rarity, collection, edition)` and only re-prices the
/// cached SKU list on each call. Returns `(value_cents, required_inputs)`.
pub(crate) fn expected_trade_up_output_value_with_price(
    world: &crate::world::World,
    rarity: &str,
    collection: Option<&str>,
    stat_trak: bool,
    price_of: &dyn Fn(&str) -> i64,
) -> Option<(i64, u64)> {
    let (required_inputs, _is_covert) = required_trade_up_inputs(world, rarity)?;
    let plan = cached_trade_up_output_plan(world, rarity, collection, stat_trak)?;
    let mut expected = 0i64;
    for (sku, probability_bps) in &plan.outputs {
        let value = sku.as_deref().map_or(1, |sku| price_of(sku).max(1));
        expected = expected.saturating_add(mul_div_sat(value, *probability_bps, 10_000));
    }
    Some((expected, required_inputs))
}

pub(crate) fn eligible_output_bases(
    world: &crate::world::World,
    collection: Option<&str>,
    output_rarity: &str,
    is_covert: bool,
    stat_trak: bool,
) -> Vec<BaseMeta> {
    let indexed = !world.catalog.trade_up_output_bases.is_empty();
    if indexed {
        let tier = if is_covert {
            0
        } else {
            world.catalog.rarity_tier(output_rarity).unwrap_or(i64::MIN)
        };
        let ids = world
            .catalog
            .trade_up_output_base_ids(is_covert, collection, tier, stat_trak);
        return ids
            .iter()
            .filter_map(|id| world.catalog.base(id).cloned())
            .collect();
    }
    crate::catalog_index::record_catalog_fallback_scan();
    let mut bases: Vec<BaseMeta> = Vec::new();
    if is_covert {
        let blade_collections_missing = world
            .catalog
            .bases
            .values()
            .filter(|base| base.category == "knives" || base.category == "gloves")
            .all(|base| base.collection.is_none());
        for base in world.catalog.bases.values() {
            if base.item_type != "skin" {
                continue;
            }
            let is_blade = base.category == "knives" || base.category == "gloves";
            if !is_blade {
                continue;
            }
            if stat_trak && base.category == "gloves" {
                continue;
            }
            let edition = if stat_trak { "stattrak" } else { "normal" };
            if !base_supports_edition(base, edition) {
                continue;
            }
            let collection_ok = if blade_collections_missing {
                true
            } else {
                base.collection.as_deref() == collection
            };
            if collection_ok {
                bases.push(base.clone());
            }
        }
    } else {
        for base in world.catalog.bases.values() {
            if base.item_type != "skin" || base.category == "knives" || base.category == "gloves" {
                continue;
            }
            if base.rarity != output_rarity
                && world.catalog.rarity_tier(&base.rarity)
                    != world.catalog.rarity_tier(output_rarity)
            {
                continue;
            }
            if world.catalog.rarity_tier(&base.rarity) != world.catalog.rarity_tier(output_rarity) {
                continue;
            }
            let edition = if stat_trak { "stattrak" } else { "normal" };
            if !base_supports_edition(base, edition) {
                continue;
            }
            if base.collection.as_deref() == collection {
                bases.push(base.clone());
            }
        }
    }
    // Float-mapped trade-up outputs require both authored float bounds. Exclude
    // floatless/absent-bound bases (for example vanilla knives) consistently
    // across the shared Covert pool and standard collection pools.
    bases.retain(|base| base_range(base).is_some());
    bases.sort_by(|a, b| a.id.cmp(&b.id));
    bases
}

#[allow(clippy::too_many_lines)]
pub(super) fn plan_trade_up(
    world: &crate::world::World,
    profile_id: &str,
    instance_ids: &[String],
) -> Result<TradeUpPlan, WorldError> {
    if instance_ids.is_empty() {
        return Err(WorldError::InvalidTradeUp(
            "no input instances supplied".to_string(),
        ));
    }
    let mut seen = std::collections::BTreeSet::new();
    for id in instance_ids {
        if !seen.insert(id.as_str()) {
            return Err(WorldError::InvalidTradeUp(format!(
                "duplicate input instance `{id}`"
            )));
        }
    }
    let now = world.world_time_ms;
    let mut rarity: Option<String> = None;
    let mut edition: Option<String> = None;
    let mut raw_inputs: Vec<(String, String, Option<String>, i64, i64)> = Vec::new();
    for id in instance_ids {
        let instance =
            world
                .inventory
                .instances
                .get(id)
                .ok_or_else(|| WorldError::InstanceNotFound {
                    instance_id: id.clone(),
                })?;
        if instance.owner_id != profile_id {
            return Err(WorldError::InstanceNotFound {
                instance_id: id.clone(),
            });
        }
        if instance.is_collateral() {
            return Err(WorldError::CollateralLocked {
                item_id: id.clone(),
            });
        }
        if instance.is_escrowed() {
            return Err(WorldError::InvalidTradeUp(format!(
                "instance `{id}` is escrowed in an order"
            )));
        }
        if instance.is_locked_for(now, TradePlatform::NonMarket) {
            return Err(WorldError::ItemLocked {
                item_id: id.clone(),
                unlock_at_ms: instance.unlock_at_ms.unwrap_or(now),
                lock_scope: instance.lock_scope,
            });
        }
        let meta = world
            .catalog
            .sku(&instance.sku)
            .ok_or_else(|| WorldError::InvalidSku(instance.sku.clone()))?;
        let base = world
            .catalog
            .base(&meta.base_id)
            .ok_or_else(|| WorldError::InvalidSku(instance.sku.clone()))?;
        if meta.stackable || base.item_type != "skin" {
            return Err(WorldError::InvalidTradeUp(format!(
                "instance `{id}` is not a unique skin"
            )));
        }
        if base.category == "knives" || base.category == "gloves" {
            return Err(WorldError::InvalidTradeUp(
                "knives and gloves cannot be trade-up inputs".to_string(),
            ));
        }
        let inst_edition = instance
            .edition
            .clone()
            .or_else(|| meta.edition.clone())
            .unwrap_or_else(|| "normal".to_string());
        if inst_edition != "normal" && inst_edition != "stattrak" && inst_edition != "souvenir" {
            return Err(WorldError::InvalidTradeUp(format!(
                "unsupported edition `{inst_edition}`"
            )));
        }
        // Since the 2026-05-22 update, Souvenir items can enter contracts
        // alongside normal items; all Souvenir attributes are stripped and the
        // contract returns a normal item one rarity higher. StatTrak contracts
        // remain all-StatTrak and never mix with normal/Souvenir inputs.
        let edition_group = if inst_edition == "stattrak" {
            "stattrak"
        } else {
            "normal"
        };
        if base.rarity.contains("contraband") {
            return Err(WorldError::InvalidTradeUp(
                "Contraband items cannot be used in trade-ups".to_string(),
            ));
        }
        if let Some(existing) = &rarity {
            if existing != &meta.rarity {
                return Err(WorldError::InvalidTradeUp(
                    "all inputs must share the same rarity".to_string(),
                ));
            }
        } else {
            rarity = Some(meta.rarity.clone());
        }
        if let Some(existing) = &edition {
            if existing != edition_group {
                return Err(WorldError::InvalidTradeUp(
                    "all inputs must be StatTrak or all non-StatTrak".to_string(),
                ));
            }
        } else {
            edition = Some(edition_group.to_string());
        }
        let normalized = normalized_input_micro(
            instance.float_micro,
            meta.min_float_micro,
            meta.max_float_micro,
        );
        raw_inputs.push((
            id.clone(),
            instance.sku.clone(),
            meta.collection.clone(),
            normalized,
            instance.cost_basis_cents,
        ));
    }
    let rarity = rarity.unwrap_or_default();
    let edition = edition.unwrap_or_else(|| "normal".to_string());
    let stat_trak = edition == "stattrak";
    let tier = world
        .catalog
        .rarity_tier(&rarity)
        .ok_or_else(|| WorldError::InvalidTradeUp(format!("unknown rarity `{rarity}`")))?;
    let Some((required_inputs, is_covert)) = required_trade_up_inputs(world, &rarity) else {
        return Err(WorldError::InvalidTradeUp(format!(
            "rarity `{rarity}` cannot be used in a trade-up"
        )));
    };
    if u64::try_from(raw_inputs.len()).unwrap_or(0) != required_inputs {
        return Err(WorldError::InvalidTradeUp(format!(
            "contract requires exactly {required_inputs} inputs, got {}",
            raw_inputs.len()
        )));
    }
    let output_tier = if is_covert { 6 } else { tier + 1 };
    let output_rarity = if is_covert {
        "rarity_ancient_weapon".to_string()
    } else {
        output_rarity_for_tier(world, output_tier)
            .ok_or_else(|| WorldError::InvalidTradeUp("no output rarity found".to_string()))?
    };
    let inputs: Vec<PlannedInput> = raw_inputs
        .into_iter()
        .map(
            |(instance_id, sku, collection, normalized_micro, cost_basis_cents)| PlannedInput {
                instance_id,
                sku,
                collection,
                normalized_micro,
                cost_basis_cents,
            },
        )
        .collect();
    let normalized_sum: i64 = inputs
        .iter()
        .map(|input| input.normalized_micro)
        .fold(0i64, i64::saturating_add);
    let normalized_avg_micro = normalized_sum / i64::try_from(inputs.len()).unwrap_or(1).max(1);
    let input_cost_basis_cents = inputs
        .iter()
        .map(|input| input.cost_basis_cents)
        .fold(0i64, i64::saturating_add);
    let mut counts: BTreeMap<Option<String>, u64> = BTreeMap::new();
    for input in &inputs {
        *counts.entry(input.collection.clone()).or_insert(0) += 1;
    }
    let total_inputs = u64::try_from(inputs.len()).unwrap_or(1).max(1);
    let mut collection_rows: Vec<(Option<String>, u64, Vec<BaseMeta>)> = Vec::new();
    for (collection, count) in &counts {
        let bases = eligible_output_bases(
            world,
            collection.as_deref(),
            &output_rarity,
            is_covert,
            stat_trak,
        );
        if bases.is_empty() {
            return Err(WorldError::InvalidTradeUp(format!(
                "collection `{collection:?}` has no eligible {output_rarity} output"
            )));
        }
        collection_rows.push((collection.clone(), *count, bases));
    }
    // Integer shares with deterministic remainder assigned to earlier rows.
    let mut shares: Vec<i64> = collection_rows
        .iter()
        .map(|(_, count, _)| i64::try_from((*count * 10_000) / total_inputs).unwrap_or(0))
        .collect();
    let assigned: i64 = shares.iter().sum();
    let remainder = 10_000 - assigned;
    for share in shares
        .iter_mut()
        .take(usize::try_from(remainder.max(0)).unwrap_or(0))
    {
        *share += 1;
    }
    let mut collections = Vec::new();
    let mut outputs: Vec<PlannedOutput> = Vec::new();
    for (row_index, ((collection, count, bases), share_bps)) in collection_rows
        .into_iter()
        .zip(shares.iter().copied())
        .enumerate()
    {
        collections.push(CollectionShare {
            collection: collection.clone(),
            inputs: count,
            probability_bps: share_bps,
            eligible_outputs: bases.len(),
        });
        let per_base = split_bps_even(share_bps, bases.len());
        for (base, probability_bps) in bases.into_iter().zip(per_base) {
            if probability_bps <= 0 {
                continue;
            }
            let Some((min, max)) = base_range(&base) else {
                continue;
            };
            let float_micro = min.saturating_add(mul_div_sat(
                normalized_avg_micro,
                max.saturating_sub(min),
                1_000_000,
            ));
            let wear = wear_from_float(float_micro).to_string();
            let (sku, estimated_value_cents) = resolve_variant(world, &base, &wear, &edition);
            outputs.push(PlannedOutput {
                base,
                row_index,
                probability_bps,
                float_micro,
                wear,
                sku,
                estimated_value_cents,
            });
        }
    }
    outputs.sort_by(|a, b| {
        a.row_index
            .cmp(&b.row_index)
            .then_with(|| a.base.id.cmp(&b.base.id))
    });
    Ok(TradeUpPlan {
        inputs,
        rarity,
        output_rarity,
        is_covert,
        stat_trak,
        edition,
        required_inputs,
        normalized_avg_micro,
        input_cost_basis_cents,
        collections,
        outputs,
    })
}

#[cfg(test)]
mod tests {
    use super::normalized_input_micro;

    #[test]
    fn input_normalization_uses_sku_variant_bounds() {
        // SKU variant range narrower than base range: max comes from the SKU.
        assert_eq!(
            normalized_input_micro(70_000, Some(0), Some(70_000)),
            1_000_000
        );
        assert_eq!(
            normalized_input_micro(35_000, Some(0), Some(70_000)),
            500_000
        );
        assert_eq!(normalized_input_micro(0, Some(0), Some(70_000)), 0);
        assert_eq!(normalized_input_micro(1_000, None, None), 1_000);
        assert_eq!(normalized_input_micro(10, Some(5), Some(4)), 1_000_000);
    }
}
