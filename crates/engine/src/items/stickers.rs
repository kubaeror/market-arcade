//! Sticker craft: apply 1–4 unapplied stickers from owned stacks into empty
//! slots of an unlocked unique instance (no removal/scraping), update cost
//! basis and expose the deterministic collector uplift helper.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::inventory::{AppliedSticker, ItemInstance};
use crate::mib::MibSignal;
use crate::valuation::mul_div_sat;

/// One requested sticker stack line (`qty` units of `sku`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerLineRequest {
    /// Stackable sticker SKU.
    pub sku: String,
    /// Number of stickers to apply from this stack.
    pub qty: u64,
}

/// Request body for sticker craft preview/apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerCraftRequest {
    /// Sticker stack lines to apply (1–4 total stickers).
    pub stickers: Vec<StickerLineRequest>,
}

/// Display preview of one applied sticker (name/image from the catalog index).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerPreview {
    /// Sticker slot (`0..=3`).
    pub slot: u8,
    /// Sticker SKU id.
    pub sticker_sku: String,
    /// Display name.
    pub name: String,
    /// Catalog image filename.
    pub image: String,
    /// Server-side FVM value of one sticker unit in cents (0 when unknown).
    #[serde(default)]
    pub value_cents: i64,
}

/// Builds a display preview for one applied sticker from the world catalog.
#[must_use]
pub fn sticker_preview_for(
    world: &crate::world::World,
    slot: u8,
    sticker_sku: &str,
) -> StickerPreview {
    let meta = world.catalog.sku(sticker_sku);
    let base = meta.and_then(|meta| world.catalog.base(&meta.base_id));
    let name = meta
        .map(|meta| meta.display_name.clone())
        .filter(|name| !name.is_empty())
        .or_else(|| base.map(|base| base.name.clone()))
        .unwrap_or_else(|| sticker_sku.to_string());
    let image = meta.map(|meta| meta.image.clone()).unwrap_or_default();
    let value_cents = if meta.is_some() {
        world.venue_unit_fvm_cents(sticker_sku, None).max(1)
    } else {
        0
    };
    StickerPreview {
        slot,
        sticker_sku: sticker_sku.to_string(),
        name,
        image,
        value_cents,
    }
}

/// Builds previews for every applied sticker on an instance, ordered by slot.
#[must_use]
pub fn sticker_previews_for_instance(
    world: &crate::world::World,
    stickers: &[AppliedSticker],
) -> Vec<StickerPreview> {
    let mut previews: Vec<StickerPreview> = stickers
        .iter()
        .map(|sticker| sticker_preview_for(world, sticker.slot, &sticker.sticker_sku))
        .collect();
    previews.sort_by_key(|preview| preview.slot);
    previews
}

/// Deterministically applies seed stickers to an instance through the shared
/// slot/cost-basis rules (used by deterministic partner/desk seeding, not by
/// player crafting). Skips invalid sticker SKUs after validation and caps at
/// the configured max slots; adds each sticker's seed price to cost basis.
///
/// # Errors
///
/// Returns [`WorldError::InstanceNotFound`] or invalid sticker errors.
pub fn apply_seed_stickers(
    world: &mut crate::world::World,
    instance_id: &str,
    sticker_skus: &[String],
    applied_at_ms: i64,
) -> Result<usize, WorldError> {
    let max_slots = usize::from(world.rules.crafting.stickers.max_slots.clamp(1, 4));
    let Some(instance) = world.inventory.instances.get(instance_id) else {
        return Err(WorldError::InstanceNotFound {
            instance_id: instance_id.to_string(),
        });
    };
    let mut used_slots: std::collections::BTreeSet<u8> = instance
        .stickers
        .iter()
        .map(|sticker| sticker.slot)
        .collect();
    let mut applied = Vec::new();
    let mut total_cost = 0i64;
    for sticker_sku in sticker_skus {
        let Some(meta) = world.catalog.sku(sticker_sku).cloned() else {
            return Err(WorldError::InvalidSku(sticker_sku.clone()));
        };
        let Some(base) = world.catalog.base(&meta.base_id) else {
            return Err(WorldError::InvalidSku(sticker_sku.clone()));
        };
        if !meta.stackable || base.item_type != "sticker" {
            return Err(WorldError::InvalidStickerCraft(format!(
                "`{sticker_sku}` is not a sticker SKU"
            )));
        }
        let Some(slot) =
            (0..u8::try_from(max_slots).unwrap_or(4)).find(|slot| !used_slots.contains(slot))
        else {
            break;
        };
        used_slots.insert(slot);
        let cost = meta.seed_price_cents.max(1);
        total_cost = total_cost.saturating_add(cost);
        applied.push(AppliedSticker {
            slot,
            sticker_sku: sticker_sku.clone(),
            applied_at_ms,
            cost_basis_cents: cost,
        });
    }
    let count = applied.len();
    if let Some(target) = world.inventory.instances.get_mut(instance_id) {
        target.stickers.extend(applied);
        target.cost_basis_cents = target.cost_basis_cents.saturating_add(total_cost);
    }
    Ok(count)
}

/// One planned applied sticker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerPlanItem {
    /// Empty slot filled.
    pub slot: u8,
    /// Sticker SKU.
    pub sticker_sku: String,
    /// Cost basis attributed to this sticker in cents.
    pub cost_basis_cents: i64,
}

/// Sticker craft preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerCraftPreview {
    /// Instance id.
    pub instance_id: String,
    /// SKU id.
    pub sku: String,
    /// Total sticker slots.
    pub slots_total: u8,
    /// Slots already occupied.
    pub slots_used: u8,
    /// Free slots before crafting.
    pub slots_free: u8,
    /// Total stickers requested.
    pub requested_qty: u64,
    /// Planned slot assignments.
    pub planned: Vec<StickerPlanItem>,
    /// Cost basis consumed from sticker stacks in cents.
    pub sticker_cost_basis_cents: i64,
    /// Instance cost basis before crafting.
    pub current_basis_cents: i64,
    /// Instance cost basis after crafting.
    pub new_basis_cents: i64,
    /// Current instance market value estimate.
    pub current_value_cents: i64,
    /// Estimated value after crafting.
    pub new_value_cents: i64,
    /// Collector uplift in cents relative to base reference.
    pub sticker_uplift_cents: i64,
    /// New sticker premium in bps of base reference.
    pub sticker_premium_bps: i64,
}

/// Sticker craft result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerCraftResult {
    /// Instance id.
    pub instance_id: String,
    /// SKU id.
    pub sku: String,
    /// Newly applied stickers in slot order.
    pub applied: Vec<AppliedSticker>,
    /// Total stickers applied.
    pub applied_qty: u64,
    /// Cost basis consumed from sticker stacks in cents.
    pub sticker_cost_basis_cents: i64,
    /// Updated instance cost basis in cents.
    pub cost_basis_cents: i64,
    /// Updated slots used.
    pub slots_used: u8,
    /// Updated value estimate in cents.
    pub value_cents: i64,
    /// Collector uplift in cents relative to base reference.
    pub sticker_uplift_cents: i64,
    /// Plain English message.
    pub message: String,
}

/// Deterministic collector uplift in cents for the stickers currently on an
/// instance: `Σ(sticker reference × apply_rate) + combo bonus`, capped by
/// `uplift_cap_bps` of the base skin reference (no free loops).
#[must_use]
pub fn sticker_uplift_cents(
    world: &crate::world::World,
    instance: &ItemInstance,
    base_reference_cents: i64,
) -> i64 {
    if instance.stickers.is_empty() {
        return 0;
    }
    let cfg = &world.rules.crafting.stickers;
    let apply_rate = i64::try_from(cfg.apply_rate_bps)
        .unwrap_or(3_000)
        .clamp(0, 9_999);
    let mut sticker_sum = 0i64;
    for sticker in &instance.stickers {
        sticker_sum = sticker_sum.saturating_add(world.sku_fvm_cents(&sticker.sticker_sku).max(1));
    }
    let mut uplift = mul_div_sat(sticker_sum, apply_rate, 10_000);
    let first = instance.stickers.first().map(|s| s.sticker_sku.as_str());
    let all_same = first.is_some()
        && instance
            .stickers
            .iter()
            .all(|sticker| Some(sticker.sticker_sku.as_str()) == first);
    let slots = cfg.max_slots;
    if all_same
        && instance.stickers.len() >= usize::from(slots.max(1))
        && !instance.stickers.is_empty()
    {
        let combo = i64::try_from(cfg.combo_bonus_bps)
            .unwrap_or(1_000)
            .clamp(0, 5_000);
        uplift = uplift.saturating_add(mul_div_sat(sticker_sum, combo, 10_000));
    }
    let cap_bps = i64::try_from(cfg.uplift_cap_bps)
        .unwrap_or(5_000)
        .clamp(0, 9_999);
    let cap_cents = mul_div_sat(base_reference_cents.max(1), cap_bps, 10_000).max(1);
    uplift.clamp(0, cap_cents)
}

fn validate_instance(
    world: &crate::world::World,
    profile_id: &str,
    instance_id: &str,
) -> Result<ItemInstance, WorldError> {
    let instance =
        world
            .inventory
            .instances
            .get(instance_id)
            .ok_or_else(|| WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            })?;
    if instance.owner_id != profile_id {
        return Err(WorldError::InstanceNotFound {
            instance_id: instance_id.to_string(),
        });
    }
    let meta = world
        .catalog
        .sku(&instance.sku)
        .ok_or_else(|| WorldError::InvalidSku(instance.sku.clone()))?;
    if meta.stackable {
        return Err(WorldError::InvalidStickerCraft(
            "stickers can only be applied to unique skin instances".to_string(),
        ));
    }
    if instance.is_collateral() {
        return Err(WorldError::CollateralLocked {
            item_id: instance.id.clone(),
        });
    }
    if instance.is_escrowed() {
        return Err(WorldError::InvalidStickerCraft(
            "instance is escrowed in an order".to_string(),
        ));
    }
    if let Some(unlock) = instance.unlock_at_ms
        && unlock > world.world_time_ms
    {
        return Err(WorldError::ItemLocked {
            item_id: instance.id.clone(),
            unlock_at_ms: unlock,
        });
    }
    Ok(instance.clone())
}

fn collect_requested(
    world: &crate::world::World,
    request: &StickerCraftRequest,
) -> Result<Vec<(String, u64)>, WorldError> {
    let slots = world.rules.crafting.stickers.max_slots.max(1);
    let mut total = 0u64;
    let mut aggregated: BTreeMap<String, u64> = BTreeMap::new();
    let mut order = Vec::new();
    for line in &request.stickers {
        if line.qty == 0 {
            return Err(WorldError::InvalidStickerCraft(
                "sticker quantity must be positive".to_string(),
            ));
        }
        let Some(meta) = world.catalog.sku(&line.sku) else {
            return Err(WorldError::InvalidSku(line.sku.clone()));
        };
        let Some(base) = world.catalog.base(&meta.base_id) else {
            return Err(WorldError::InvalidSku(line.sku.clone()));
        };
        if !meta.stackable || base.item_type != "sticker" {
            return Err(WorldError::InvalidStickerCraft(format!(
                "`{}` is not a sticker SKU",
                line.sku
            )));
        }
        if !aggregated.contains_key(&line.sku) {
            order.push(line.sku.clone());
        }
        *aggregated.entry(line.sku.clone()).or_insert(0) += line.qty;
        total = total.saturating_add(line.qty);
    }
    if total == 0 || total > u64::from(slots) {
        return Err(WorldError::InvalidStickerCraft(format!(
            "apply between 1 and {slots} stickers per action"
        )));
    }
    Ok(order
        .into_iter()
        .filter_map(|sku| aggregated.remove(&sku).map(|qty| (sku, qty)))
        .collect())
}

fn plan_slots(
    instance: &ItemInstance,
    max_slots: u8,
    requested: &[(String, u64)],
    world: &crate::world::World,
    profile_id: &str,
) -> Result<Vec<StickerPlanItem>, WorldError> {
    let used: std::collections::BTreeSet<u8> = instance
        .stickers
        .iter()
        .map(|sticker| sticker.slot)
        .collect();
    let free: Vec<u8> = (0..max_slots).filter(|slot| !used.contains(slot)).collect();
    let total: u64 = requested.iter().map(|(_, qty)| *qty).sum();
    if total > free.len() as u64 {
        return Err(WorldError::InvalidStickerCraft(format!(
            "not enough empty sticker slots (free {}, requested {total})",
            free.len()
        )));
    }
    let mut planned = Vec::new();
    let mut slot_iter = free.into_iter();
    for (sku, qty) in requested {
        let plan = world.plan_sell(profile_id, sku, true, *qty, None)?;
        let basis = match plan {
            crate::inventory::SellPlan::Stacks(takes) => takes
                .iter()
                .map(|take| take.cost_basis_cents)
                .fold(0i64, i64::saturating_add),
            crate::inventory::SellPlan::Instances(_) => 0,
        };
        let mut left_basis = basis;
        for idx in 0..*qty {
            let remaining_units = qty - idx;
            let share = if remaining_units == 1 {
                left_basis
            } else {
                left_basis / i64::try_from(remaining_units).unwrap_or(1).max(1)
            };
            left_basis = left_basis.saturating_sub(share);
            let Some(slot) = slot_iter.next() else {
                return Err(WorldError::InvalidStickerCraft(
                    "not enough empty sticker slots".to_string(),
                ));
            };
            planned.push(StickerPlanItem {
                slot,
                sticker_sku: sku.clone(),
                cost_basis_cents: share.max(0),
            });
        }
    }
    Ok(planned)
}

impl crate::world::World {
    /// Previews applying stickers to an unlocked unique instance.
    ///
    /// # Errors
    ///
    /// Returns structured ownership, lock, slot, sticker and item errors.
    pub fn preview_sticker_craft(
        &self,
        profile_id: &str,
        instance_id: &str,
        request: &StickerCraftRequest,
    ) -> Result<StickerCraftPreview, WorldError> {
        let instance = validate_instance(self, profile_id, instance_id)?;
        let max_slots = self.rules.crafting.stickers.max_slots.max(1);
        let requested = collect_requested(self, request)?;
        let planned = plan_slots(&instance, max_slots, &requested, self, profile_id)?;
        let slots_used = u8::try_from(instance.stickers.len()).unwrap_or(max_slots);
        let slots_free = max_slots.saturating_sub(slots_used);
        let sticker_cost_basis: i64 = planned
            .iter()
            .map(|item| item.cost_basis_cents)
            .fold(0i64, i64::saturating_add);
        let current_basis = instance.cost_basis_cents;
        let mut temp = instance.clone();
        for item in &planned {
            temp.stickers.push(AppliedSticker {
                slot: item.slot,
                sticker_sku: item.sticker_sku.clone(),
                applied_at_ms: self.world_time_ms,
                cost_basis_cents: item.cost_basis_cents,
            });
        }
        temp.cost_basis_cents = current_basis.saturating_add(sticker_cost_basis);
        let base_ref = self
            .quote(&instance.sku, Some(profile_id))?
            .reference_price_cents
            .max(1);
        let uplift = sticker_uplift_cents(self, &temp, base_ref);
        let sticker_premium_bps = mul_div_sat(uplift, 10_000, base_ref);
        let current_value = crate::vault::pricing::instance_value_cents(self, &instance);
        let new_value = crate::vault::pricing::instance_value_cents(self, &temp);
        Ok(StickerCraftPreview {
            instance_id: instance.id.clone(),
            sku: instance.sku.clone(),
            slots_total: max_slots,
            slots_used,
            slots_free,
            requested_qty: planned.len() as u64,
            planned: planned.clone(),
            sticker_cost_basis_cents: sticker_cost_basis,
            current_basis_cents: current_basis,
            new_basis_cents: current_basis.saturating_add(sticker_cost_basis),
            current_value_cents: current_value,
            new_value_cents: new_value,
            sticker_uplift_cents: uplift,
            sticker_premium_bps,
        })
    }

    /// Applies 1–4 stickers from owned stacks into empty slots of an unlocked
    /// unique instance, consuming the stickers and updating cost basis.
    ///
    /// # Errors
    ///
    /// Returns structured validation, lock, slot, sticker and item errors;
    /// state is unchanged on failure.
    #[allow(clippy::too_many_lines)]
    pub fn apply_sticker_craft(
        &mut self,
        profile_id: &str,
        instance_id: &str,
        request: &StickerCraftRequest,
        now_ms: i64,
    ) -> Result<StickerCraftResult, WorldError> {
        let preview = self.preview_sticker_craft(profile_id, instance_id, request)?;
        let requested = collect_requested(self, request)?;
        let max_slots = self.rules.crafting.stickers.max_slots.max(1);
        let instance = self
            .inventory
            .instances
            .get(instance_id)
            .cloned()
            .ok_or_else(|| WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            })?;
        let planned = plan_slots(&instance, max_slots, &requested, self, profile_id)?;
        // Consume sticker stacks using the standard sell plan, then attribute
        // the consumed proportional basis to each planned sticker.
        for (sku, qty) in &requested {
            let plan = self.plan_sell(profile_id, sku, true, *qty, None)?;
            if let crate::inventory::SellPlan::Stacks(takes) = &plan {
                self.apply_stack_plan(profile_id, sku, takes)?;
            }
        }
        let mut applied = Vec::with_capacity(planned.len());
        for item in &planned {
            applied.push(AppliedSticker {
                slot: item.slot,
                sticker_sku: item.sticker_sku.clone(),
                applied_at_ms: self.world_time_ms,
                cost_basis_cents: item.cost_basis_cents.max(0),
            });
        }
        let sku = instance.sku.clone();
        let sticker_names: Vec<String> = applied
            .iter()
            .map(|sticker| sticker.sticker_sku.clone())
            .collect();
        let owner_handle = crate::items::provenance::actor_handle(self, profile_id);
        let note = format!(
            "Crafted by {} with {}",
            owner_handle,
            sticker_names.join(", ")
        );
        let new_basis = {
            let target = self
                .inventory
                .instances
                .get_mut(instance_id)
                .ok_or_else(|| WorldError::InstanceNotFound {
                    instance_id: instance_id.to_string(),
                })?;
            target.stickers.extend(applied.iter().cloned());
            target.cost_basis_cents = target
                .cost_basis_cents
                .saturating_add(preview.sticker_cost_basis_cents);
            target.cost_basis_cents
        };
        let slots_used = u8::try_from(
            self.inventory
                .instances
                .get(instance_id)
                .map_or(0, |target| target.stickers.len()),
        )
        .unwrap_or(max_slots);
        let value_cents = self
            .inventory
            .instances
            .get(instance_id)
            .map_or(0, |target| {
                crate::vault::pricing::instance_value_cents(self, target)
            });
        let base_ref = self
            .quote(&sku, Some(profile_id))
            .map_or(1, |quote| quote.reference_price_cents.max(1));
        let uplift = self
            .inventory
            .instances
            .get(instance_id)
            .map_or(0, |target| sticker_uplift_cents(self, target, base_ref));
        let _ =
            self.record_creation_provenance(instance_id, "crafted", None, false, &note, profile_id);
        let serial = self.vault.next_craft_serial;
        self.vault.next_craft_serial = serial.saturating_add(1);
        self.emit_mib(MibSignal::DemandSignal {
            sku: Some(sku.clone()),
            qty: preview.requested_qty,
            gross_cents: preview.sticker_cost_basis_cents,
            side: None,
            source: "sticker_craft".to_string(),
            strength_bps: preview.sticker_premium_bps.clamp(0, 5_000),
        });
        {
            let world_time_ms = self.world_time_ms;
            if let Some(profile) = self.profile_mut(profile_id) {
                profile.push_journal(
                    now_ms,
                    world_time_ms,
                    "sticker_craft",
                    &format!("Applied {} sticker(s) to {}", applied.len(), sku),
                );
            }
        }
        {
            use crate::progression::events::ProgressEvent;
            use domain::enums::ObjectiveKind;
            let four_of_kind =
                self.inventory
                    .instances
                    .get(instance_id)
                    .is_some_and(|target| {
                        target.stickers.len() >= 4
                            && target.stickers.iter().all(|sticker| {
                                sticker.sticker_sku == target.stickers[0].sticker_sku
                            })
                    });
            let mut event = ProgressEvent::new(ObjectiveKind::ApplySticker, applied.len() as u64);
            event.sku = Some(sku.clone());
            event.source = Some("craft".to_string());
            event.sticker_count = slots_used;
            event.four_of_kind = four_of_kind;
            event.at_ms = Some(now_ms);
            self.record_progress_event(profile_id, event);
            let _ = crate::progression::armory::earn_profile_xp(
                self,
                profile_id,
                "craft",
                crate::progression::armory::XP_STICKER_CRAFT,
                now_ms,
            );
        }
        self.revision = self.revision.saturating_add(1);
        Ok(StickerCraftResult {
            instance_id: instance_id.to_string(),
            sku,
            applied_qty: applied.len() as u64,
            applied,
            sticker_cost_basis_cents: preview.sticker_cost_basis_cents,
            cost_basis_cents: new_basis,
            slots_used,
            value_cents,
            sticker_uplift_cents: uplift,
            message: format!("Applied {} sticker(s)", preview.requested_qty),
        })
    }
}
