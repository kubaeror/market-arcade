//! Sticker scraping: destroys one applied sticker from its instance slot
//! without returning a stack unit or refunding value. The instance cost basis
//! is intentionally left unchanged, so scraping can never increase value or
//! recover sticker spend; the removed entry also drops out of cash-out uplift.

use crate::error::WorldError;
use crate::inventory::ItemInstance;
use crate::items::provenance::actor_handle;
use crate::vault::pricing::instance_value_cents;

use super::eligibility::{sticker_slots_for_instance, sticker_slots_used};
use super::types::{StickerScrapePreview, StickerScrapeRequest, StickerScrapeResult};
use super::validation::validate_instance;
use super::valuation::sticker_uplift_cents;

fn ensure_profile_active(world: &crate::world::World, profile_id: &str) -> Result<(), WorldError> {
    if world
        .profile(profile_id)
        .is_some_and(|profile| profile.retired)
    {
        return Err(WorldError::ProfileRetired);
    }
    Ok(())
}

fn sticker_position(
    world: &crate::world::World,
    instance: &ItemInstance,
    slot: u8,
) -> Result<usize, WorldError> {
    // Search applied stickers first so legacy illegal entries (on knives/gloves/
    // agents or in out-of-range slots) remain scrapeable for cleanup.
    if let Some(index) = instance
        .stickers
        .iter()
        .position(|sticker| sticker.slot == slot)
    {
        return Ok(index);
    }
    let max_slots = sticker_slots_for_instance(world, instance);
    if slot >= max_slots {
        return Err(WorldError::InvalidStickerScrape(format!(
            "slot {slot} is out of range (0..{max_slots})"
        )));
    }
    Err(WorldError::InvalidStickerScrape(format!(
        "no applied sticker in slot {slot}"
    )))
}

impl crate::world::World {
    /// Previews scraping one applied sticker from its slot.
    ///
    /// # Errors
    ///
    /// Returns structured ownership, retired-profile, lock, escrow,
    /// collateral and slot errors.
    pub fn preview_sticker_scrape(
        &self,
        profile_id: &str,
        instance_id: &str,
        request: &StickerScrapeRequest,
    ) -> Result<StickerScrapePreview, WorldError> {
        ensure_profile_active(self, profile_id)?;
        let instance = validate_instance(self, profile_id, instance_id)?;
        let index = sticker_position(self, &instance, request.slot)?;
        let removed = instance.stickers[index].clone();
        let mut remaining = instance.clone();
        remaining.stickers.remove(index);
        let max_slots = sticker_slots_for_instance(self, &instance);
        let slots_used = sticker_slots_used(self, &remaining);
        let base_ref = self
            .quote(&instance.sku, Some(profile_id))?
            .reference_price_cents
            .max(1);
        let current_uplift = sticker_uplift_cents(self, &instance, base_ref);
        let new_uplift = sticker_uplift_cents(self, &remaining, base_ref);
        let current_value = instance_value_cents(self, &instance);
        let new_value = instance_value_cents(self, &remaining);
        Ok(StickerScrapePreview {
            instance_id: instance.id.clone(),
            sku: instance.sku.clone(),
            slot: removed.slot,
            sticker_sku: removed.sticker_sku.clone(),
            slots_total: max_slots,
            slots_used,
            current_basis_cents: instance.cost_basis_cents,
            new_basis_cents: instance.cost_basis_cents,
            current_value_cents: current_value,
            new_value_cents: new_value,
            current_sticker_uplift_cents: current_uplift,
            new_sticker_uplift_cents: new_uplift,
        })
    }

    /// Scrapes one applied sticker from an unlocked unique instance slot,
    /// permanently destroying it. No stack item is returned, no cash is
    /// refunded and the instance cost basis is kept unchanged; the slot frees
    /// up for a later craft and sticker value uplift is recomputed.
    ///
    /// # Errors
    ///
    /// Returns structured ownership, retired-profile, lock, escrow,
    /// collateral and slot errors; state is unchanged on failure.
    pub fn scrape_sticker(
        &mut self,
        profile_id: &str,
        instance_id: &str,
        request: &StickerScrapeRequest,
        now_ms: i64,
    ) -> Result<StickerScrapeResult, WorldError> {
        let preview = self.preview_sticker_scrape(profile_id, instance_id, request)?;
        let (removed, sku, cost_basis_cents) = {
            let target = self
                .inventory
                .instances
                .get_mut(instance_id)
                .ok_or_else(|| WorldError::InstanceNotFound {
                    instance_id: instance_id.to_string(),
                })?;
            let index = target
                .stickers
                .iter()
                .position(|sticker| sticker.slot == request.slot)
                .ok_or_else(|| {
                    WorldError::InvalidStickerScrape(format!(
                        "no applied sticker in slot {}",
                        request.slot
                    ))
                })?;
            let removed = target.stickers.remove(index);
            (removed, target.sku.clone(), target.cost_basis_cents)
        };
        let slots_used = self
            .inventory
            .instances
            .get(instance_id)
            .map_or(0, |target| sticker_slots_used(self, target));
        let owner_handle = actor_handle(self, profile_id);
        let note = format!(
            "Scraped {} from slot {} by {}",
            removed.sticker_sku, removed.slot, owner_handle
        );
        let _ =
            self.record_creation_provenance(instance_id, "scraped", None, false, &note, profile_id);
        {
            let world_time_ms = self.world_time_ms;
            if let Some(profile) = self.profile_mut(profile_id) {
                profile.push_journal(
                    now_ms,
                    world_time_ms,
                    "sticker_scrape",
                    &format!(
                        "Scraped sticker {} from slot {} of {}",
                        removed.sticker_sku, removed.slot, sku
                    ),
                );
            }
        }
        // Record a non-ledger demand/notional flow for the scrape: the applied
        // sticker was already burned at craft time (no double burn), while the
        // sparse fundamental read model still observes destroyed uplift value.
        let removed_value = self.sku_fvm_cents(&removed.sticker_sku).max(1);
        self.record_fundamental_flow(&sku, 0, 0, removed_value);
        self.revision = self.revision.saturating_add(1);
        Ok(StickerScrapeResult {
            instance_id: instance_id.to_string(),
            sku,
            removed,
            slots_used,
            cost_basis_cents,
            value_cents: preview.new_value_cents,
            sticker_uplift_cents: preview.new_sticker_uplift_cents,
            message: format!("Scraped sticker from slot {} (no refund)", request.slot),
        })
    }
}
