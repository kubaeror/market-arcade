//! Lot House creation: bundle lots, consignment auctions, liquidation hook,
//! listing fees, item escrow, cancellation and helper calculations.

use domain::enums::TradePlatform;
use std::collections::BTreeSet;

use domain::enums::ContactId;

use super::state::{BundlePreview, CreateBundleRequest, Lot, LotItem, LotKind, LotStatus};
use crate::error::WorldError;
use crate::venues::StackLine;

/// Iris contact for Collector Auctions consignment.
pub const CONSIGNMENT_CONTACT_IRIS: ContactId = ContactId::IrisChen;
/// Iris perk name.
pub const CONSIGNMENT_PERK_IRIS: &str = "Collector Circle";
/// Mira contact for Collector Auctions consignment.
pub const CONSIGNMENT_CONTACT_MIRA: ContactId = ContactId::MiraOkafor;
/// Mira perk name.
pub const CONSIGNMENT_PERK_MIRA: &str = "Showcase Brokerage";
/// Elias contact for liquidation lots.
pub const LIQUIDATION_CONTACT: ContactId = ContactId::EliasWard;
/// Elias preview perk.
pub const LIQUIDATION_PREVIEW_PERK: &str = "Lot Previews";
/// Elias large-lot perk.
pub const LIQUIDATION_BID_PERK: &str = "Liquidation Auctions";
/// Max small liquidation lot positions accessible with Lot Previews only.
pub const SMALL_LIQUIDATION_POSITIONS: usize = 3;

pub(super) fn validate_text(field: &str, value: &str, max_chars: usize) -> Result<(), WorldError> {
    if value.chars().count() > max_chars {
        return Err(WorldError::InvalidLot(format!(
            "{field} is too long (max {max_chars} characters)"
        )));
    }
    if value.chars().any(char::is_control) {
        return Err(WorldError::InvalidLot(format!(
            "{field} must not contain control characters"
        )));
    }
    if value.contains('<') || value.contains('>') {
        return Err(WorldError::InvalidLot(format!(
            "{field} must be plain text without HTML"
        )));
    }
    Ok(())
}

impl crate::world::World {
    /// Checks Iris L3 OR Mira L4 consignment access from `contacts.json`.
    ///
    /// # Errors
    ///
    /// Returns structured `contact_locked` or `trust_too_low` errors.
    pub fn require_consignment_access(&self, profile_id: &str) -> Result<(), WorldError> {
        let iris = self.require_contact_service(
            profile_id,
            CONSIGNMENT_CONTACT_IRIS,
            CONSIGNMENT_PERK_IRIS,
        );
        if iris.is_ok() {
            return Ok(());
        }
        let mira = self.require_contact_service(
            profile_id,
            CONSIGNMENT_CONTACT_MIRA,
            CONSIGNMENT_PERK_MIRA,
        );
        if mira.is_ok() {
            return Ok(());
        }
        let iris_err = iris.err();
        let mira_err = mira.err();
        let is_unlocked_err = |err: &WorldError| matches!(err, WorldError::TrustTooLow { .. });
        if let Some(err) = iris_err.as_ref()
            && is_unlocked_err(err)
        {
            return Err(err.clone());
        }
        if let Some(err) = mira_err.as_ref()
            && is_unlocked_err(err)
        {
            return Err(err.clone());
        }
        Err(iris_err.unwrap_or(WorldError::ContactLocked {
            contact: CONSIGNMENT_CONTACT_IRIS.as_str().to_string(),
        }))
    }

    /// Required Elias trust level to preview a liquidation lot's contents.
    #[must_use]
    pub fn liquidation_preview_requirement(&self) -> u8 {
        self.contact_service_requirement(LIQUIDATION_CONTACT, LIQUIDATION_PREVIEW_PERK)
    }

    /// Required Elias trust level to bid/buy a liquidation lot (small lots use
    /// preview access; larger lots require Liquidation Auctions).
    #[must_use]
    pub fn liquidation_bid_requirement(&self, lot: &Lot) -> u8 {
        if lot.position_count() <= SMALL_LIQUIDATION_POSITIONS {
            self.contact_service_requirement(LIQUIDATION_CONTACT, LIQUIDATION_PREVIEW_PERK)
        } else {
            self.contact_service_requirement(LIQUIDATION_CONTACT, LIQUIDATION_BID_PERK)
        }
    }

    /// Whether a viewer can preview liquidation contents.
    #[must_use]
    pub fn can_preview_liquidation(&self, viewer: Option<&str>, lot: &Lot) -> bool {
        if lot.kind != LotKind::Liquidation {
            return true;
        }
        let Some(viewer) = viewer else {
            return false;
        };
        let (level, unlocked) = self.contact_level(viewer, LIQUIDATION_CONTACT);
        unlocked && level >= self.liquidation_preview_requirement()
    }

    /// Validates bidding/buying access to a lot (public for bundles/auctions,
    /// Elias-gated for liquidations).
    ///
    /// # Errors
    ///
    /// Returns structured `contact_locked`/`trust_too_low` errors.
    pub fn require_lot_access(&self, profile_id: &str, lot: &Lot) -> Result<(), WorldError> {
        if lot.kind != LotKind::Liquidation {
            return Ok(());
        }
        if self.profile(profile_id).is_none()
            && self.venue_accounts.accounts.contains_key(profile_id)
        {
            return Ok(());
        }
        if lot.position_count() <= SMALL_LIQUIDATION_POSITIONS {
            self.require_contact_service(profile_id, LIQUIDATION_CONTACT, LIQUIDATION_PREVIEW_PERK)
                .map(|_| ())
        } else {
            self.require_contact_service(profile_id, LIQUIDATION_CONTACT, LIQUIDATION_BID_PERK)
                .map(|_| ())
        }
    }

    pub(super) fn active_lot_count(&self, profile_id: &str) -> usize {
        self.lots
            .lots
            .values()
            .filter(|lot| lot.status == LotStatus::Live && lot.owner_id == profile_id)
            .count()
    }

    pub(super) fn validate_lot_item_inputs(
        &self,
        owner_id: &str,
        instances: &[String],
        stacks: &[StackLine],
    ) -> Result<(), WorldError> {
        if instances.is_empty() && stacks.is_empty() {
            return Err(WorldError::InvalidLot(
                "lot must contain at least one item".to_string(),
            ));
        }
        let now = self.world_time_ms;
        let mut seen = BTreeSet::new();
        for id in instances {
            if !seen.insert(id.as_str()) {
                return Err(WorldError::InvalidLot(format!(
                    "duplicate instance id `{id}`"
                )));
            }
            let Some(instance) = self.inventory.instances.get(id) else {
                return Err(WorldError::InstanceNotFound {
                    instance_id: id.clone(),
                });
            };
            if instance.owner_id != owner_id || instance.is_escrowed() {
                if instance.owner_id == owner_id && instance.is_collateral() {
                    return Err(WorldError::CollateralLocked {
                        item_id: id.clone(),
                    });
                }
                return Err(WorldError::InsufficientItems {
                    sku: instance.sku.clone(),
                    requested: 1,
                    available: 0,
                });
            }
            self.ensure_sku_tradable(&instance.sku)?;
            if instance.is_locked_for(now, TradePlatform::NonMarket) {
                return Err(WorldError::ItemLocked {
                    item_id: id.clone(),
                    unlock_at_ms: instance.unlock_at_ms.unwrap_or(now),
                    lock_scope: instance.lock_scope,
                });
            }
        }
        let mut stack_totals = std::collections::BTreeMap::<String, u64>::new();
        for line in stacks {
            if line.qty == 0 {
                return Err(WorldError::InvalidQty(
                    "stack line quantity must be positive".to_string(),
                ));
            }
            let Some(meta) = self.catalog.sku(&line.sku) else {
                return Err(WorldError::InvalidSku(line.sku.clone()));
            };
            self.ensure_sku_tradable(&line.sku)?;
            if !meta.stackable {
                return Err(WorldError::InvalidLot(format!(
                    "`{}` is not stackable",
                    line.sku
                )));
            }
            *stack_totals.entry(line.sku.clone()).or_insert(0) += line.qty;
        }
        for (sku, qty) in stack_totals {
            let plan =
                self.plan_sell_for(TradePlatform::NonMarket, owner_id, &sku, true, qty, None)?;
            if plan.qty() != qty {
                return Err(WorldError::InsufficientItems {
                    sku,
                    requested: qty,
                    available: 0,
                });
            }
        }
        Ok(())
    }

    /// Effective basis used for the permanent automated promo guard on a lot
    /// position, or `None` when the item is a normal tradable item with known
    /// non-promo basis.
    ///
    /// Pre-B1 lots stored zero cost basis and `promo_purchase = false` for
    /// every position. For instances we can recover the live inventory
    /// instance's promo flag/basis; for stack positions without metadata we
    /// conservatively guard the position at its current FVM component so
    /// automated bids/buy-now can never exceed a safe guard cap.
    pub(crate) fn lot_item_promo_guard_basis(&self, item: &LotItem) -> Option<i64> {
        let instance = if item.kind == "instance" {
            item.instance_id
                .as_deref()
                .and_then(|id| self.inventory.instances.get(id))
        } else {
            None
        };
        let promo = item.promo_purchase || instance.is_some_and(|instance| instance.promo_purchase);
        let basis = instance
            .map(|instance| instance.cost_basis_cents)
            .filter(|basis| *basis > 0)
            .unwrap_or(item.cost_basis_cents);
        if promo || basis <= 0 {
            let fallback = if basis > 0 {
                basis
            } else {
                let qty = if item.kind == "instance" {
                    1
                } else {
                    item.qty.max(1)
                };
                let unit = self
                    .venue_unit_fvm_cents(&item.sku, item.instance_id.as_deref())
                    .max(1);
                unit.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX))
            };
            return Some(fallback.max(1));
        }
        None
    }

    /// Whether any lot position needs the permanent promo cost-basis guard
    /// (promo-purchased or legacy missing metadata).
    #[must_use]
    pub fn lot_has_promo_guard(&self, lot: &Lot) -> bool {
        lot.items
            .iter()
            .any(|item| self.lot_item_promo_guard_basis(item).is_some())
    }

    /// Escrows item inputs into lot positions.
    pub(super) fn escrow_lot_items(
        &mut self,
        owner_id: &str,
        lot_id: &str,
        instances: &[String],
        stacks: &[StackLine],
    ) -> Result<Vec<LotItem>, WorldError> {
        let marker = format!("lot:{lot_id}");
        let mut items = Vec::new();
        for id in instances {
            let (
                sku,
                origin_source,
                cost_basis_cents,
                promo_purchase,
                unlock_at_ms,
                lock_kind,
                lock_scope,
            ) = {
                let instance = self.inventory.instances.get_mut(id).ok_or_else(|| {
                    WorldError::InstanceNotFound {
                        instance_id: id.clone(),
                    }
                })?;
                instance.escrow_order_id = Some(marker.clone());
                (
                    instance.sku.clone(),
                    instance.effective_origin_source().to_string(),
                    instance.cost_basis_cents,
                    instance.promo_purchase,
                    instance.unlock_at_ms,
                    instance.lock_kind,
                    instance.lock_scope,
                )
            };
            items.push(LotItem {
                kind: "instance".to_string(),
                instance_id: Some(id.clone()),
                sku,
                qty: 1,
                cost_basis_cents,
                origin_source,
                promo_purchase,
                unlock_at_ms,
                lock_kind,
                lock_scope,
                source: String::new(),
                locker_id: None,
                collateral_id: None,
                acquired_at_ms: None,
            });
        }
        for line in stacks {
            let plan = self.plan_sell_for(
                TradePlatform::NonMarket,
                owner_id,
                &line.sku,
                true,
                line.qty,
                None,
            )?;
            let takes = match plan {
                crate::inventory::SellPlan::Stacks(takes) => takes,
                crate::inventory::SellPlan::Instances(_) => Vec::new(),
            };
            let lots = self.apply_stack_plan(owner_id, &line.sku, &takes)?;
            // Persist one lot position per detached source stack so exact
            // per-stack lock metadata is restored on cancel/expiry/unsold.
            for lot in lots {
                if lot.qty == 0 {
                    continue;
                }
                items.push(LotItem {
                    kind: "stack".to_string(),
                    instance_id: None,
                    sku: lot.sku.clone(),
                    qty: lot.qty,
                    cost_basis_cents: lot.cost_basis_cents,
                    origin_source: lot.origin_source,
                    promo_purchase: lot.promo_purchase,
                    unlock_at_ms: lot.unlock_at_ms,
                    lock_kind: lot.lock_kind,
                    lock_scope: lot.lock_scope,
                    source: lot.source,
                    locker_id: lot.locker_id,
                    collateral_id: lot.collateral_id,
                    acquired_at_ms: lot.acquired_at_ms,
                });
            }
        }
        Ok(items)
    }

    /// Returns escrowed items to the lot owner (cancel/unsold).
    pub(crate) fn return_lot_items(&mut self, lot: &Lot, now_ms: i64) {
        let marker = format!("lot:{}", lot.id);
        let mut stack_lots = Vec::new();
        for item in &lot.items {
            if item.kind == "instance" {
                if let Some(id) = &item.instance_id
                    && let Some(instance) = self.inventory.instances.get_mut(id)
                {
                    if instance.escrow_order_id.as_deref() == Some(marker.as_str()) {
                        instance.escrow_order_id = None;
                    }
                    if instance.owner_id == lot.owner_id {
                        instance.acquired_at_ms = now_ms.max(self.world_time_ms);
                    }
                }
            } else {
                stack_lots.push(crate::inventory::StackLot {
                    sku: item.sku.clone(),
                    qty: item.qty,
                    cost_basis_cents: item.cost_basis_cents,
                    source: item.source.clone(),
                    origin_source: item.origin_source.clone(),
                    promo_purchase: item.promo_purchase,
                    unlock_at_ms: item.unlock_at_ms,
                    lock_kind: item.lock_kind,
                    lock_scope: item.lock_scope,
                    locker_id: item.locker_id.clone(),
                    collateral_id: item.collateral_id.clone(),
                    acquired_at_ms: item.acquired_at_ms,
                });
            }
        }
        if !stack_lots.is_empty() {
            self.return_stack_lots(&lot.owner_id, &stack_lots, "lot_return");
        }
        if self.profile(&lot.owner_id).is_some() {
            let _ = self.refresh_profile_inventory_fvm(&lot.owner_id);
        }
    }

    /// Computes FVM total for bundle input lines.
    #[must_use]
    pub fn bundle_fvm_total(&self, instances: &[String], stacks: &[StackLine]) -> i64 {
        self.venue_fvm_for_lines(instances, stacks)
    }

    /// Previews suggested bundle price, FVM sum and duration.
    ///
    /// # Errors
    ///
    /// Returns structured validation errors for malformed input.
    pub fn preview_bundle_lot(
        &self,
        request: &CreateBundleRequest,
    ) -> Result<BundlePreview, WorldError> {
        let config = &self.rules.lot_house;
        let min_days = config
            .bundle_duration_days
            .first()
            .copied()
            .unwrap_or(1)
            .max(1);
        let max_days = config
            .bundle_duration_days
            .last()
            .copied()
            .unwrap_or(14)
            .max(min_days);
        if request.duration_days < min_days || request.duration_days > max_days {
            return Err(WorldError::InvalidLot(format!(
                "bundle duration must be {min_days}..={max_days} game days"
            )));
        }
        if request.instances.is_empty() && request.stacks.is_empty() {
            return Err(WorldError::InvalidLot(
                "bundle must contain at least one item".to_string(),
            ));
        }
        for id in &request.instances {
            if let Some(instance) = self.inventory.instances.get(id) {
                self.ensure_sku_tradable(&instance.sku)?;
            }
        }
        for line in &request.stacks {
            self.ensure_sku_tradable(&line.sku)?;
        }
        let fvm = self.bundle_fvm_total(&request.instances, &request.stacks);
        let discount_bps = {
            let range = &config.bundle_suggested_discount_range_bps;
            let lo = range.first().copied().unwrap_or(8_500);
            let hi = range.last().copied().unwrap_or(9_500);
            u64::midpoint(lo, hi)
        };
        let suggested = crate::valuation::mul_div_sat(
            fvm,
            i64::try_from(discount_bps).unwrap_or(9_000),
            10_000,
        );
        let unit_count = u64::try_from(request.instances.len())
            .unwrap_or(0)
            .saturating_add(request.stacks.iter().map(|line| line.qty).sum::<u64>());
        let warning = if request.price_cents > 0 && fvm > 0 {
            let ratio = crate::valuation::mul_div_sat(request.price_cents, 10_000, fvm);
            if ratio > 14_000 {
                Some("price is far above the FVM sum".to_string())
            } else if ratio < 5_000 {
                Some("price is far below the FVM sum".to_string())
            } else {
                None
            }
        } else {
            None
        };
        Ok(BundlePreview {
            fvm_total_cents: fvm,
            suggested_price_cents: suggested.max(1),
            suggested_discount_bps: i64::try_from(discount_bps).unwrap_or(9_000),
            item_count: request.instances.len() + request.stacks.len(),
            unit_count,
            duration_ms: i64::try_from(request.duration_days)
                .unwrap_or(1)
                .saturating_mul(86_400_000),
            price_warning: warning,
        })
    }

    /// Creates a Bundle Buy-Now lot (escrows items, no listing fee).
    ///
    /// # Errors
    ///
    /// Returns structured validation/ownership/lock/limit errors.
    pub fn create_bundle_lot(
        &mut self,
        profile_id: &str,
        request: &CreateBundleRequest,
        _now_ms: i64,
    ) -> Result<Lot, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        self.preview_bundle_lot(request)?;
        if request.price_cents <= 0 {
            return Err(WorldError::InvalidPrice(
                "bundle price must be positive".to_string(),
            ));
        }
        validate_text("title", &request.title, 80)?;
        validate_text("description", &request.description, 400)?;
        if let Some(profile) = self.profile(profile_id) {
            if profile.retired {
                return Err(WorldError::ProfileRetired);
            }
        } else if profile_id.trim().is_empty()
            || !self.venue_accounts.accounts.contains_key(profile_id)
        {
            return Err(WorldError::ProfileNotFound);
        }
        let max_active = usize::from(self.rules.lot_house.max_active_lots_per_profile);
        if self.active_lot_count(profile_id) >= max_active {
            return Err(WorldError::LotLimit {
                max: self.rules.lot_house.max_active_lots_per_profile,
            });
        }
        self.validate_lot_item_inputs(profile_id, &request.instances, &request.stacks)?;
        let serial = self.lots.next_lot_serial;
        self.lots.next_lot_serial = serial.saturating_add(1);
        let id = format!("lot_{serial:06}");
        let items = self.escrow_lot_items(profile_id, &id, &request.instances, &request.stacks)?;
        let duration_ms = i64::try_from(request.duration_days)
            .unwrap_or(1)
            .saturating_mul(86_400_000);
        let lot = Lot {
            id: id.clone(),
            kind: LotKind::BundleBuyNow,
            status: LotStatus::Live,
            owner_id: profile_id.to_string(),
            owner_profile_id: self.profile(profile_id).map(|profile| profile.id.clone()),
            title: request.title.trim().to_string(),
            description: request.description.trim().to_string(),
            items,
            price_cents: Some(request.price_cents),
            start_price_cents: request.price_cents,
            reserve_price_cents: None,
            buy_now_cents: Some(request.price_cents),
            current_price_cents: request.price_cents,
            min_increment_cents: 0,
            highest_bid_id: None,
            highest_bidder_id: None,
            highest_bid_cents: None,
            created_at_ms: self.world_time_ms,
            end_at_ms: self.world_time_ms.saturating_add(duration_ms),
            extensions: 0,
            bids: Vec::new(),
            watchers: BTreeSet::new(),
            listing_fee_cents: 0,
            source: "bundle".to_string(),
            reason: None,
            settlement: None,
            closed_at_ms: None,
        };
        self.lots.lots.insert(id, lot.clone());
        if self.profile(profile_id).is_some() {
            self.record_profile_action(profile_id, "lot_create");
        }
        self.revision = self.revision.saturating_add(1);
        Ok(lot)
    }

    #[allow(clippy::too_many_arguments)]
    #[must_use]
    pub fn lot_min_increment(&self, price_cents: i64) -> i64 {
        let config = &self.rules.lot_house;
        let pct = crate::valuation::mul_div_sat(
            price_cents.max(0),
            i64::try_from(config.min_bid_increment_percent_bps).unwrap_or(200),
            10_000,
        );
        config.min_bid_increment_base_cents.max(1).max(pct)
    }

    /// Minimum next bid for auction/liquidation lots.
    #[must_use]
    pub fn lot_min_next_bid(&self, lot: &Lot) -> i64 {
        match lot.highest_bid_cents {
            Some(highest) => highest.saturating_add(self.lot_min_increment(highest)),
            None => lot.start_price_cents,
        }
    }
}
