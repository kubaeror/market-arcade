//! Wanted Board ad creation, criteria matching, listing filters, cancel and
//! expiry tick.

use domain::enums::{TradePlatform, Wallet};

use super::state::{
    WantedAd, WantedAdRequest, WantedCriteria, WantedFill, WantedInventoryMatch, WantedStatus,
};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::mib::MibSignal;

const DEFAULT_DURATION_MS: i64 = 86_400_000;
const MAX_DURATION_MS: i64 = 30 * 86_400_000;
const MAX_TITLE_CHARS: usize = 120;

/// Whether a unique instance satisfies `criteria`.
#[must_use]
pub fn instance_matches_criteria(
    world: &crate::world::World,
    instance: &crate::inventory::ItemInstance,
    criteria: &WantedCriteria,
) -> bool {
    let Some(meta) = world.catalog.sku(&instance.sku) else {
        return false;
    };
    if !world.is_sku_tradable(&instance.sku) || meta.stackable {
        return false;
    }
    if let Some(sku) = &criteria.sku
        && &instance.sku != sku
    {
        return false;
    }
    if let Some(base) = &criteria.base_id
        && &meta.base_id != base
    {
        return false;
    }
    if let Some(wear) = &criteria.wear
        && instance.wear.as_deref() != Some(wear.as_str())
    {
        return false;
    }
    if let Some(edition) = &criteria.edition
        && instance.edition.as_deref() != Some(edition.as_str())
    {
        return false;
    }
    if let Some(min) = criteria.float_min_micro
        && instance.float_micro < min
    {
        return false;
    }
    if let Some(max) = criteria.float_max_micro
        && instance.float_micro > max
    {
        return false;
    }
    if let Some(tier) = &criteria.pattern_tier
        && instance.pattern_tier.as_deref() != Some(tier.as_str())
    {
        return false;
    }
    if let Some(min_stickers) = criteria.min_stickers
        && crate::items::stickers::legal_stickers(world, instance).len() < usize::from(min_stickers)
    {
        return false;
    }
    if let Some(required) = &criteria.required_sticker_sku
        && !instance
            .stickers
            .iter()
            .any(|sticker| &sticker.sticker_sku == required)
    {
        return false;
    }
    if criteria.certified_only && instance.provenance.certificate.is_none() {
        return false;
    }
    if criteria.featured_only && !instance.provenance.featured {
        return false;
    }
    if criteria.crafted_only
        && !instance
            .provenance
            .entries
            .iter()
            .any(|entry| entry.kind == "crafted")
    {
        return false;
    }
    true
}

/// Whether a stackable SKU satisfies `criteria`.
#[must_use]
pub fn sku_matches_criteria(
    world: &crate::world::World,
    sku: &str,
    criteria: &WantedCriteria,
) -> bool {
    let Some(meta) = world.catalog.sku(sku) else {
        return false;
    };
    if !world.is_sku_tradable(sku) || !meta.stackable || criteria.requires_unique() {
        return false;
    }
    if let Some(wanted_sku) = &criteria.sku
        && wanted_sku != sku
    {
        return false;
    }
    if let Some(base) = &criteria.base_id
        && &meta.base_id != base
    {
        return false;
    }
    true
}

/// Validates an ad request (criteria, price, quantity, duration, title).
pub(super) fn validate_ad_request(
    world: &crate::world::World,
    request: &WantedAdRequest,
) -> Result<(), WorldError> {
    let criteria = &request.criteria;
    if criteria.sku.is_none() && criteria.base_id.is_none() {
        return Err(WorldError::InvalidWantedAd(
            "criteria must specify sku or base_id".to_string(),
        ));
    }
    if let Some(sku) = &criteria.sku {
        if world.catalog.sku(sku).is_none() {
            return Err(WorldError::InvalidSku(sku.clone()));
        }
        world.ensure_sku_tradable(sku)?;
    }
    if let Some(base) = &criteria.base_id {
        if world.catalog.base(base).is_none() {
            return Err(WorldError::InvalidWantedAd(format!(
                "unknown base item `{base}`"
            )));
        }
        world.ensure_base_tradable(base)?;
    }
    if request.quantity == 0 {
        return Err(WorldError::InvalidQty(
            "quantity must be positive".to_string(),
        ));
    }
    if request.price_per_unit_cents <= 0 {
        return Err(WorldError::InvalidPrice(
            "price per unit must be positive".to_string(),
        ));
    }
    if let (Some(min), Some(max)) = (criteria.float_min_micro, criteria.float_max_micro)
        && (min < 0 || max > 1_000_000 || min > max)
    {
        return Err(WorldError::InvalidWantedAd(
            "invalid float range".to_string(),
        ));
    }
    if let Some(min) = criteria.float_min_micro
        && !(0..=1_000_000).contains(&min)
    {
        return Err(WorldError::InvalidWantedAd(
            "float_min_micro out of range".to_string(),
        ));
    }
    if let Some(max) = criteria.float_max_micro
        && !(0..=1_000_000).contains(&max)
    {
        return Err(WorldError::InvalidWantedAd(
            "float_max_micro out of range".to_string(),
        ));
    }
    let duration = request.duration_ms.unwrap_or(DEFAULT_DURATION_MS);
    if !(300_000..=MAX_DURATION_MS).contains(&duration) {
        return Err(WorldError::InvalidWantedAd(
            "duration must be between 1 tick and 30 game days".to_string(),
        ));
    }
    let title = request.title.trim();
    if title.chars().count() > MAX_TITLE_CHARS || title.chars().any(char::is_control) {
        return Err(WorldError::InvalidWantedAd(
            "title is too long or contains control characters".to_string(),
        ));
    }
    Ok(())
}

fn poster_kind(world: &crate::world::World, poster_id: &str) -> String {
    if world.profile(poster_id).is_some() {
        "profile".to_string()
    } else if poster_id.starts_with(crate::venues::CONTACT_PREFIX) {
        "contact".to_string()
    } else {
        "bot".to_string()
    }
}

impl crate::world::World {
    /// Creates a Wanted ad for `profile_id`, escrowing `qty × price` from
    /// Vault Balance (no extra fee).
    ///
    /// # Errors
    ///
    /// Returns structured validation or insufficient-funds errors.
    pub fn create_wanted_ad(
        &mut self,
        profile_id: &str,
        request: &WantedAdRequest,
        now_ms: i64,
    ) -> Result<WantedAd, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        validate_ad_request(self, request)?;
        let serial = self.wanted.next_ad_serial;
        self.wanted.next_ad_serial = serial.saturating_add(1);
        let id = format!("wanted_{serial:06}");
        let total = request
            .price_per_unit_cents
            .checked_mul(i64::try_from(request.quantity).unwrap_or(i64::MAX))
            .ok_or_else(|| WorldError::InvalidAmount("wanted escrow overflow".to_string()))?;
        self.lock_profile_vault_escrow(
            profile_id,
            total,
            LedgerKind::WantedSettlement,
            Some(id.clone()),
            "Wanted ad escrow",
            now_ms,
        )?;
        let duration = request.duration_ms.unwrap_or(DEFAULT_DURATION_MS);
        let ad = WantedAd {
            id: id.clone(),
            poster_id: profile_id.to_string(),
            poster_kind: "profile".to_string(),
            poster_profile_id: Some(profile_id.to_string()),
            title: request.title.trim().to_string(),
            criteria: request.criteria.clone(),
            quantity: request.quantity,
            remaining: request.quantity,
            filled_units: 0,
            price_per_unit_cents: request.price_per_unit_cents,
            partial_fill: request.partial_fill,
            escrow_remaining_cents: total,
            status: WantedStatus::Open,
            created_at_ms: self.world_time_ms,
            expires_at_ms: self.world_time_ms.saturating_add(duration),
            fills: Vec::new(),
        };
        self.wanted.ads.insert(id, ad.clone());
        self.emit_mib(MibSignal::DemandSignal {
            sku: ad.criteria.sku.clone(),
            qty: ad.quantity,
            gross_cents: total,
            side: Some(crate::market::OrderSide::Buy),
            source: "wanted_ad".to_string(),
            strength_bps: 0,
        });
        {
            use crate::progression::events::ProgressEvent;
            use domain::enums::ObjectiveKind;
            let mut event = ProgressEvent::new(ObjectiveKind::WantedPost, 1);
            event.sku.clone_from(&ad.criteria.sku);
            event.source = Some("wanted".to_string());
            event.venue = Some("wanted".to_string());
            event.value_cents = total;
            event.at_ms = Some(now_ms);
            self.record_progress_event(profile_id, event);
        }
        self.revision = self.revision.saturating_add(1);
        Ok(ad)
    }

    /// Creates a Wanted ad posted by a contact/bot actor, escrowing Vault
    /// funds from its finite venue account (Task 11 hook).
    ///
    /// # Errors
    ///
    /// Returns structured validation or insufficient-funds errors.
    pub fn create_actor_wanted_ad(
        &mut self,
        poster_id: &str,
        request: &WantedAdRequest,
        now_ms: i64,
    ) -> Result<WantedAd, WorldError> {
        self.ensure_actor_can_act(poster_id)?;
        validate_ad_request(self, request)?;
        if self.profile(poster_id).is_some() {
            return self.create_wanted_ad(poster_id, request, now_ms);
        }
        let price_per_unit_cents =
            request
                .criteria
                .sku
                .as_deref()
                .map_or(request.price_per_unit_cents, |sku| {
                    self.automated_max_buy_price(sku, request.price_per_unit_cents)
                        .max(1)
                });
        let serial = self.wanted.next_ad_serial;
        self.wanted.next_ad_serial = serial.saturating_add(1);
        let id = format!("wanted_{serial:06}");
        let total = price_per_unit_cents
            .checked_mul(i64::try_from(request.quantity).unwrap_or(i64::MAX))
            .ok_or_else(|| WorldError::InvalidAmount("wanted escrow overflow".to_string()))?;
        self.debit_venue_wallet(
            poster_id,
            Wallet::Vault,
            total,
            LedgerKind::WantedSettlement,
            Some(id.clone()),
            "Wanted ad escrow",
            now_ms,
        )?;
        let duration = request.duration_ms.unwrap_or(DEFAULT_DURATION_MS);
        let ad = WantedAd {
            id: id.clone(),
            poster_id: poster_id.to_string(),
            poster_kind: poster_kind(self, poster_id),
            poster_profile_id: None,
            title: request.title.trim().to_string(),
            criteria: request.criteria.clone(),
            quantity: request.quantity,
            remaining: request.quantity,
            filled_units: 0,
            price_per_unit_cents,
            partial_fill: request.partial_fill,
            escrow_remaining_cents: total,
            status: WantedStatus::Open,
            created_at_ms: self.world_time_ms,
            expires_at_ms: self.world_time_ms.saturating_add(duration),
            fills: Vec::new(),
        };
        self.wanted.ads.insert(id, ad.clone());
        self.bump_wanted_cache_epoch();
        self.emit_mib(MibSignal::DemandSignal {
            sku: ad.criteria.sku.clone(),
            qty: ad.quantity,
            gross_cents: total,
            side: Some(crate::market::OrderSide::Buy),
            source: "wanted_ad".to_string(),
            strength_bps: 0,
        });
        self.revision = self.revision.saturating_add(1);
        Ok(ad)
    }

    /// Returns inventory units in `profile_id`'s inventory matching `ad`.
    #[must_use]
    pub fn wanted_matches_for_profile(
        &self,
        profile_id: &str,
        ad: &WantedAd,
    ) -> Vec<WantedInventoryMatch> {
        let now = self.world_time_ms;
        let mut matches = Vec::new();
        let mut instance_ids: Vec<&crate::inventory::ItemInstance> = self
            .inventory
            .instances
            .values()
            .filter(|instance| {
                instance.owner_id == profile_id
                    && !instance.is_escrowed()
                    && !instance.is_locked_for(now, TradePlatform::NonMarket)
                    && instance_matches_criteria(self, instance, &ad.criteria)
            })
            .collect();
        instance_ids.sort_by(|a, b| a.id.cmp(&b.id));
        for instance in instance_ids {
            matches.push(WantedInventoryMatch {
                kind: "instance".to_string(),
                instance_id: Some(instance.id.clone()),
                sku: instance.sku.clone(),
                qty: 1,
            });
        }
        let mut stack_totals = std::collections::BTreeMap::<String, u64>::new();
        for stack in self.inventory.stacks.values() {
            if stack.owner_id == profile_id
                && stack.qty > 0
                && !stack.is_locked_for(now, TradePlatform::NonMarket)
                && !stack.is_collateral()
                && sku_matches_criteria(self, &stack.sku, &ad.criteria)
            {
                *stack_totals.entry(stack.sku.clone()).or_insert(0) += stack.qty;
            }
        }
        for (sku, qty) in stack_totals {
            matches.push(WantedInventoryMatch {
                kind: "stack".to_string(),
                instance_id: None,
                sku,
                qty,
            });
        }
        matches
    }

    /// Lists matching inventory for an ad (active profile only).
    ///
    /// # Errors
    ///
    /// Returns `wanted_ad_not_found` for unknown ids.
    pub fn wanted_matches(
        &self,
        profile_id: &str,
        ad_id: &str,
    ) -> Result<Vec<WantedInventoryMatch>, WorldError> {
        let ad = self
            .wanted
            .ads
            .get(ad_id)
            .ok_or(WorldError::WantedAdNotFound)?;
        if ad.status == WantedStatus::Open && self.wanted_ad_targets_non_tradable(ad) {
            return Err(WorldError::WantedAdNotFound);
        }
        Ok(self.wanted_matches_for_profile(profile_id, ad))
    }
}

impl WantedAd {
    /// Convenience helper for tests: record fill helper not exposed publicly.
    pub(crate) fn push_fill(&mut self, fill: WantedFill) {
        self.fills.push(fill);
    }
}
