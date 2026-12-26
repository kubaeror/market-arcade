//! Sticker craft application: deterministic seed application plus the
//! preview/apply world operations.

use crate::error::WorldError;
use crate::inventory::AppliedSticker;
use crate::mib::MibSignal;
use domain::enums::TradePlatform;

use super::eligibility::{sticker_slots_for_instance, sticker_slots_used};
use super::types::{StickerCraftPreview, StickerCraftRequest, StickerCraftResult};
use super::validation::{collect_requested, plan_slots, validate_craft_instance};
use super::valuation::sticker_uplift_cents;

/// Deterministically applies seed stickers to an instance through the shared
/// slot/cost-basis rules (used by deterministic partner/desk seeding, not by
/// player crafting). Validates sticker SKUs, skips ineligible targets (knives,
/// gloves, agents and unknown SKUs), and caps at the target SKU's eligible
/// slot count using the first free legal slots; adds each sticker's seed price
/// to cost basis.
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
    let Some(instance) = world.inventory.instances.get(instance_id) else {
        return Err(WorldError::InstanceNotFound {
            instance_id: instance_id.to_string(),
        });
    };
    let max_slots = sticker_slots_for_instance(world, instance);
    let mut validated = Vec::with_capacity(sticker_skus.len());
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
        validated.push((sticker_sku.clone(), meta.seed_price_cents.max(1)));
    }
    if max_slots == 0 {
        return Ok(0);
    }
    let mut used_slots: std::collections::BTreeSet<u8> = instance
        .stickers
        .iter()
        .filter(|sticker| sticker.slot < max_slots)
        .map(|sticker| sticker.slot)
        .collect();
    let mut next_slot = 0u8;
    let mut applied = Vec::new();
    let mut total_cost = 0i64;
    for (sticker_sku, cost) in validated {
        while next_slot < max_slots && used_slots.contains(&next_slot) {
            next_slot = next_slot.saturating_add(1);
        }
        if next_slot >= max_slots {
            break;
        }
        let slot = next_slot;
        next_slot = next_slot.saturating_add(1);
        used_slots.insert(slot);
        total_cost = total_cost.saturating_add(cost);
        applied.push(AppliedSticker {
            slot,
            sticker_sku,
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
        let (instance, max_slots) = validate_craft_instance(self, profile_id, instance_id)?;
        let requested = collect_requested(self, request)?;
        let planned = plan_slots(&instance, max_slots, &requested, self, profile_id)?;
        let slots_used = sticker_slots_used(self, &instance);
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
        let sticker_premium_bps = crate::valuation::mul_div_sat(uplift, 10_000, base_ref);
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

    /// Applies 1–5 stickers from owned stacks into empty slots of an unlocked
    /// eligible weapon skin, consuming the stickers and updating cost basis.
    /// Knives, gloves and agents are rejected.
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
        let (instance, max_slots) = validate_craft_instance(self, profile_id, instance_id)?;
        let planned = plan_slots(&instance, max_slots, &requested, self, profile_id)?;
        // Consume sticker stacks using the standard sell plan, then attribute
        // the consumed proportional basis to each planned sticker. Validate
        // every burn on a ledger clone before mutating inventory.
        let mut planned_stacks = Vec::with_capacity(requested.len());
        for (sku, qty) in &requested {
            let plan =
                self.plan_sell_for(TradePlatform::NonMarket, profile_id, sku, true, *qty, None)?;
            let takes = match plan {
                crate::inventory::SellPlan::Stacks(takes) => takes,
                crate::inventory::SellPlan::Instances(_) => Vec::new(),
            };
            planned_stacks.push((sku.clone(), *qty, takes));
        }
        let mut next_ledger = self.supply_ledger.clone();
        for (sku, qty, _) in &planned_stacks {
            next_ledger
                .record_burn(
                    sku,
                    *qty,
                    self.supply_owner_bucket(profile_id),
                    None,
                    "sticker_craft",
                )
                .map_err(WorldError::from)?;
        }
        for (sku, _, takes) in &planned_stacks {
            self.apply_stack_plan(profile_id, sku, takes)?;
        }
        self.supply_ledger = next_ledger;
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
        let slots_used = self
            .inventory
            .instances
            .get(instance_id)
            .map_or(0, |target| sticker_slots_used(self, target));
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
        for (sticker_sku, qty) in &requested {
            self.record_fundamental_flow(sticker_sku, 0, *qty, 0);
        }
        self.record_fundamental_flow(&sku, 0, 0, preview.sticker_cost_basis_cents);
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
            let four_of_kind = self
                .inventory
                .instances
                .get(instance_id)
                .is_some_and(|target| {
                    let legal = super::eligibility::legal_stickers(self, target);
                    legal.iter().any(|first| {
                        legal
                            .iter()
                            .filter(|sticker| sticker.sticker_sku == first.sticker_sku)
                            .count()
                            >= 4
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
