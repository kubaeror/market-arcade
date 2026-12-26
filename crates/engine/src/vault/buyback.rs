//! VAULT730 buyback (Instant Sell): typed availability/quota/reserve checks,
//! preview/execute, Vault Balance credit, item transfer into the Retail Book,
//! ledger, tape print and MIB signals.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::market::OrderSide;
use domain::enums::{LockKind, TradePlatform, Venue, Wallet};
use domain::format_usd_cents;

use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::mib::MibSignal;
use crate::vault::intake::QuotaSummary;
use crate::vault::offers::{VAULT_BUYBACK_SOURCE, VaultBuybackSelection, vault_offer_schedule};
use crate::vault::state::{HOUSE_RETAIL_ACTOR, HOUSE_TREASURY_ACTOR, IntakeState};

/// One buyback line: unique instance id or stackable SKU + qty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuybackLineRequest {
    /// Unique instance id.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// Stackable SKU id.
    #[serde(default)]
    pub sku: Option<String>,
    /// Stackable quantity (defaults to 1 when omitted).
    #[serde(default)]
    pub qty: Option<u64>,
    /// Optional exact owned stack-lot id for internal game result batches.
    #[serde(default, skip_serializing_if = "Option::is_none", skip_deserializing)]
    pub stack_id: Option<String>,
}

/// Buyback preview/execute request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuybackRequest {
    /// Items to sell to VAULT730.
    pub items: Vec<BuybackLineRequest>,
}

/// One quoted buyback line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuybackLineQuote {
    /// Zero-based request line index.
    pub index: usize,
    /// `instance` or `stack`.
    pub kind: String,
    /// Unique instance id when applicable.
    pub instance_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Resolved catalog display name for the SKU when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Units sold.
    pub qty: u64,
    /// Unit buyback quote in cents.
    pub unit_price_cents: i64,
    /// Line buyback payout in cents.
    pub line_total_cents: i64,
    /// Reference retail sale price (for comparison) in cents.
    pub retail_sale_cents: i64,
    /// SKU intake state.
    pub intake_state: IntakeState,
    /// Category intake state.
    pub category_state: IntakeState,
    /// Selected buyback bid level offer id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_offer_id: Option<u32>,
    /// Offer generation used by the preview.
    #[serde(default)]
    pub offer_generation: u64,
    /// Tick when the offer generation expires.
    #[serde(default)]
    pub offer_expires_tick: u64,
    /// Game timestamp of offer expiry in milliseconds.
    #[serde(default)]
    pub offer_expires_at_ms: i64,
    /// Offer lifetime in ticks.
    #[serde(default)]
    pub offer_ttl_ticks: u64,
    /// Offer source tag (`vault_house_buyback`).
    #[serde(default)]
    pub offer_source: String,
}

/// Buyback preview response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuybackPreview {
    /// Quoted lines.
    pub lines: Vec<BuybackLineQuote>,
    /// Total payout in cents.
    pub total_cents: i64,
    /// Total units sold.
    pub item_count: u64,
    /// Current profile quota summary.
    pub quota: QuotaSummary,
    /// House reserve before payout in cents.
    pub reserve_cents: i64,
    /// House reserve after payout in cents.
    pub reserve_after_cents: i64,
    /// User Vault Balance before payout.
    pub balance_cents: i64,
    /// Quota reset timestamp after this sale, if any.
    pub quota_reset_at_ms: Option<i64>,
    /// Offer generation used by the preview.
    #[serde(default)]
    pub offer_generation: u64,
    /// World revision when read.
    #[serde(default)]
    pub offer_revision: u64,
    /// Tick when the offer generation expires.
    #[serde(default)]
    pub offer_expires_tick: u64,
    /// Game timestamp of offer expiry in milliseconds.
    #[serde(default)]
    pub offer_expires_at_ms: i64,
    /// Offer lifetime in ticks.
    #[serde(default)]
    pub offer_ttl_ticks: u64,
    /// Offer source tag (`vault_house_buyback`).
    #[serde(default)]
    pub offer_source: String,
    /// Executable buyback bid depth units at the current quote.
    #[serde(default)]
    pub bid_depth_units: u64,
}

/// One sold stack line result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuybackStackSold {
    /// SKU id.
    pub sku: String,
    /// Units sold.
    pub qty: u64,
    /// Unit buyback price in cents.
    pub unit_price_cents: i64,
    /// Line total in cents.
    pub total_cents: i64,
}

/// Executed buyback result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuybackResult {
    /// Unique instances sold into the Retail Book.
    pub sold_instances: Vec<String>,
    /// Stack quantities sold.
    pub sold_stacks: Vec<BuybackStackSold>,
    /// Total credited to Vault Balance in cents.
    pub total_cents: i64,
    /// Vault Balance before payout.
    #[serde(default)]
    pub balance_before_cents: i64,
    /// Vault Balance after payout.
    pub balance_after_cents: i64,
    /// House reserve after payout.
    pub reserve_after_cents: i64,
    /// Ledger entry id.
    pub ledger_entry_id: u64,
    /// Quota summary after this sale.
    pub quota: QuotaSummary,
    /// Human-readable English message.
    pub message: String,
    /// Resolved public label of the counterparty (VAULT730 house).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_label: Option<String>,
    /// Signed Vault Balance change for the profile (positive payout).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_balance_delta_cents: Option<i64>,
    /// Signed Vault Balance change for the house counterparty (negative
    /// payout).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_balance_delta_cents: Option<i64>,
    /// Selected/executed buyback bid offer ids.
    #[serde(default)]
    pub sold_offer_ids: Vec<u32>,
    /// Cash/bid counterparty account actor id (`vault_treasury`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_actor_id: Option<String>,
    /// Buyback bid/settlement counterparty source tag (`vault_house_buyback`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counterparty_source: Option<String>,
    /// Bid-level offer owner actor id (`vault_treasury`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer_owner_actor_id: Option<String>,
    /// Bid-level offer owner public label (`VAULT730 Treasury`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer_owner_label: Option<String>,
    /// Bid-level offer source tag (`vault_house_buyback`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offer_source: Option<String>,
}

mod plan;
use plan::plan_buyback;

impl crate::world::World {
    /// Adds decaying buyback sell-pressure for one executed Vault buyback line.
    pub(crate) fn add_vault_buyback_pressure(&mut self, sku: &str, qty: u64) {
        let pricing = &self.rules.vault.pricing;
        let per_unit = i64::try_from(pricing.buyback_pressure_per_unit_bps).unwrap_or(300);
        let max = i64::try_from(pricing.buyback_pressure_max_bps).unwrap_or(3_000);
        if qty == 0 || per_unit <= 0 || max <= 0 {
            return;
        }
        let added = i64::try_from(qty)
            .unwrap_or(i64::MAX)
            .saturating_mul(per_unit)
            .min(max);
        let state = self.vault_ensure_sku_state(sku);
        state.buyback_pressure_bps = state
            .buyback_pressure_bps
            .max(0)
            .saturating_add(added)
            .min(max);
    }

    /// Previews a buyback with current quotes and typed availability checks.
    ///
    /// # Errors
    ///
    /// Returns `vault_intake_full`, `vault_quota_exceeded`,
    /// `vault_reserve_low`, `vault_buyback_suspended`, lock/ownership errors.
    pub fn preview_buyback(
        &self,
        profile_id: &str,
        request: &BuybackRequest,
    ) -> Result<BuybackPreview, WorldError> {
        self.preview_buyback_with_selection(profile_id, request, &VaultBuybackSelection::default())
    }

    /// Previews a buyback with additive T36 bid-level selection/guards.
    ///
    /// # Errors
    ///
    /// Returns the same buyback errors as [`World::preview_buyback`] plus
    /// `vault_offer_stale` selection conflicts.
    pub fn preview_buyback_with_selection(
        &self,
        profile_id: &str,
        request: &BuybackRequest,
        selection: &VaultBuybackSelection,
    ) -> Result<BuybackPreview, WorldError> {
        let plan = plan_buyback(self, profile_id, request, selection)?;
        let reserve = self.vault_reserve_cents();
        let quota_reset_at_ms = plan.quota_before.reset_at_ms;
        let balance_cents = self.venue_balance(profile_id, domain::Wallet::Vault);
        let (generation, issued, expires_tick, ttl_ticks, _cur, expires_at_ms) =
            vault_offer_schedule(self);
        let _ = issued;
        let first_sku = plan.lines.first().map(|line| line.sku.clone());
        let bid_depth_units = first_sku
            .as_deref()
            .and_then(|sku| self.vault_offer_book(sku, Some(profile_id)).ok())
            .map_or(0, |book| book.buyback_depth_units);
        let lines = plan
            .lines
            .iter()
            .enumerate()
            .map(|(index, line)| BuybackLineQuote {
                index,
                kind: line.kind.clone(),
                instance_id: line.instance_id.clone(),
                sku: line.sku.clone(),
                display_name: self.catalog.display_name_for_sku(&line.sku),
                qty: line.qty,
                unit_price_cents: line.unit_price_cents,
                line_total_cents: line.line_total_cents,
                retail_sale_cents: line.retail_sale_cents,
                intake_state: line.intake_state,
                category_state: line.category_state,
                selected_offer_id: line.selected_offer_id,
                offer_generation: generation,
                offer_expires_tick: expires_tick,
                offer_expires_at_ms: expires_at_ms,
                offer_ttl_ticks: ttl_ticks,
                offer_source: VAULT_BUYBACK_SOURCE.to_string(),
            })
            .collect();
        Ok(BuybackPreview {
            lines,
            total_cents: plan.total_cents,
            item_count: plan.item_count,
            quota: plan.quota_before.clone(),
            reserve_cents: reserve,
            reserve_after_cents: reserve.saturating_sub(plan.total_cents),
            balance_cents,
            quota_reset_at_ms,
            offer_generation: generation,
            offer_revision: self.revision,
            offer_expires_tick: expires_tick,
            offer_expires_at_ms: expires_at_ms,
            offer_ttl_ticks: ttl_ticks,
            offer_source: VAULT_BUYBACK_SOURCE.to_string(),
            bid_depth_units,
        })
    }

    /// Executes a buyback atomically: credits Vault Balance, transfers items
    /// into the Retail Book, updates stock/quota/reserve, records ledger,
    /// public tape print, pedigree and MIB signals.
    ///
    /// # Errors
    ///
    /// Returns structured availability/quota/reserve/lock/ownership errors;
    /// state is unchanged on failure.
    #[allow(clippy::too_many_lines)]
    pub fn execute_buyback(
        &mut self,
        profile_id: &str,
        request: &BuybackRequest,
        now_ms: i64,
    ) -> Result<BuybackResult, WorldError> {
        self.execute_buyback_with_selection(
            profile_id,
            request,
            &VaultBuybackSelection::default(),
            now_ms,
        )
    }

    /// Executes a buyback with additive T36 bid-level selection/guards.
    ///
    /// # Errors
    ///
    /// Returns the same errors as [`World::execute_buyback`] plus
    /// `vault_offer_stale` selection conflicts.
    #[allow(clippy::too_many_lines)]
    pub fn execute_buyback_with_selection(
        &mut self,
        profile_id: &str,
        request: &BuybackRequest,
        selection: &VaultBuybackSelection,
        now_ms: i64,
    ) -> Result<BuybackResult, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        let plan = plan_buyback(self, profile_id, request, selection)?;
        let total = plan.total_cents;
        let balance_before = self.venue_balance(profile_id, Wallet::Vault);
        let reserve_before = self.vault_reserve_cents();
        if total > reserve_before {
            return Err(WorldError::VaultReserveLow);
        }
        // Prevalidate every ledger transfer for all buyback lines on a ledger
        // clone before materialization/cash payout/inventory mutation.
        {
            let mut next_ledger = self.supply_ledger.clone();
            let house_bucket = self.supply_owner_bucket(HOUSE_RETAIL_ACTOR);
            for line in &plan.lines {
                if line.kind == "instance" {
                    let instance_id = line
                        .instance_id
                        .clone()
                        .ok_or_else(|| WorldError::InvalidQty("missing instance id".to_string()))?;
                    let owner = self
                        .inventory
                        .instances
                        .get(&instance_id)
                        .map(|instance| instance.owner_id.clone())
                        .ok_or_else(|| WorldError::InstanceNotFound {
                            instance_id: instance_id.clone(),
                        })?;
                    let from_bucket = self.supply_owner_bucket(&owner);
                    next_ledger
                        .record_transfer(
                            &line.sku,
                            1,
                            from_bucket,
                            house_bucket,
                            Some(&instance_id),
                        )
                        .map_err(WorldError::from)?;
                } else {
                    let from_bucket = self.supply_owner_bucket(profile_id);
                    next_ledger
                        .record_transfer(&line.sku, line.qty, from_bucket, house_bucket, None)
                        .map_err(WorldError::from)?;
                }
            }
        }
        {
            let mut skus = std::collections::BTreeSet::new();
            for line in &request.items {
                if let Some(sku) = &line.sku {
                    skus.insert(sku.clone());
                } else if let Some(instance_id) = &line.instance_id
                    && let Some(instance) = self.inventory.instances.get(instance_id)
                {
                    skus.insert(instance.sku.clone());
                }
            }
            for sku in skus {
                self.ensure_vault_house_supply(&sku)?;
            }
        }
        crate::economy::post_transfer(
            self,
            crate::vault::state::HOUSE_TREASURY_ACTOR,
            profile_id,
            Wallet::Vault,
            total,
            LedgerKind::VaultBuyback,
            Some("vault_buyback".to_string()),
            "VAULT730 buyback",
            now_ms,
        )?;
        let balance_after = self.venue_balance(profile_id, Wallet::Vault);
        let ledger_entry_id = if self.profile(profile_id).is_some() && total > 0 {
            self.next_ledger_id.saturating_sub(1)
        } else {
            0
        };
        self.house_record_buyback(total, plan.item_count);
        self.emit_mib(MibSignal::CapitalFlow {
            profile_id: Some(profile_id.to_string()),
            wallet: Wallet::Vault,
            amount_cents: total,
            direction: "inflow".to_string(),
            source: "vault_buyback".to_string(),
        });
        let lock_until_ms = self.purchase_unlock_at_ms();
        let mut sold_instances = Vec::new();
        let mut sold_stacks = Vec::new();
        let mut mutated_skus = BTreeSet::new();
        let mut progress_lines: Vec<(String, u64, i64, i64, Vec<String>)> = Vec::new();
        for line in &plan.lines {
            let sku = line.sku.clone();
            mutated_skus.insert(sku.clone());
            if line.kind == "instance" {
                let instance_id = line
                    .instance_id
                    .clone()
                    .ok_or_else(|| WorldError::InvalidQty("missing instance id".to_string()))?;
                let (sold_basis_cents, sold_sources) = self
                    .inventory
                    .instances
                    .get(&instance_id)
                    .map_or((0, vec!["vault".to_string()]), |instance| {
                        (
                            instance.cost_basis_cents,
                            vec![instance.effective_origin_source().to_string()],
                        )
                    });
                {
                    let old_owner = self
                        .inventory
                        .instances
                        .get(&instance_id)
                        .map(|instance| instance.owner_id.clone());
                    if let Some(old_owner_id) = old_owner.as_deref() {
                        self.record_supply_transfer(
                            &sku,
                            1,
                            old_owner_id,
                            HOUSE_RETAIL_ACTOR,
                            Some(&instance_id),
                        )?;
                    }
                    let instance =
                        self.inventory
                            .instances
                            .get_mut(&instance_id)
                            .ok_or_else(|| WorldError::InstanceNotFound {
                                instance_id: instance_id.clone(),
                            })?;
                    instance.owner_id = HOUSE_RETAIL_ACTOR.to_string();
                    instance.escrow_order_id = None;
                    instance.acquired_at_ms = self.world_time_ms;
                    instance.apply_trade_lock(
                        Some(lock_until_ms),
                        Some(LockKind::Purchase),
                        TradePlatform::NonMarket.acquisition_lock_scope(),
                    );
                    instance.cost_basis_cents = line.unit_price_cents;
                    instance.preserve_origin_before_transfer();
                    instance.source = "vault_buyback".to_string();
                    instance.promo_purchase = false;
                    instance.locker_id = None;
                    if let Some(old_owner) = old_owner {
                        self.inventory
                            .on_instance_owner_changed(&instance_id, &old_owner);
                    }
                }
                let _ = self.record_public_trade_pedigree(
                    &instance_id,
                    Venue::VaultBuyback,
                    line.unit_price_cents,
                    HOUSE_RETAIL_ACTOR,
                    profile_id,
                );
                self.vault_adjust_stock(&sku, 1);
                let _ = self.record_venue_print(
                    &sku,
                    1,
                    line.unit_price_cents,
                    line.line_total_cents,
                    Venue::VaultBuyback,
                    HOUSE_RETAIL_ACTOR,
                    profile_id,
                    OrderSide::Sell,
                    Vec::new(),
                    0,
                    now_ms,
                )?;
                self.add_vault_buyback_pressure(&sku, 1);
                self.emit_mib(MibSignal::SupplyChange {
                    sku: sku.clone(),
                    delta_qty: 1,
                    source: "vault_buyback".to_string(),
                    related_id: Some(instance_id.clone()),
                });
                self.record_vault_price_history(
                    &sku,
                    line.retail_sale_cents,
                    Some(line.unit_price_cents),
                    None,
                );
                progress_lines.push((
                    sku.clone(),
                    line.qty,
                    line.line_total_cents,
                    sold_basis_cents,
                    sold_sources,
                ));
                sold_instances.push(instance_id);
            } else {
                let takes = if let Some(stack_id) = line.stack_id.as_deref() {
                    vec![self.plan_stack_take_exact_for(
                        TradePlatform::NonMarket,
                        profile_id,
                        &sku,
                        stack_id,
                        line.qty,
                    )?]
                } else {
                    match self.plan_sell_for(
                        TradePlatform::NonMarket,
                        profile_id,
                        &sku,
                        true,
                        line.qty,
                        None,
                    )? {
                        crate::inventory::SellPlan::Stacks(takes) => takes,
                        crate::inventory::SellPlan::Instances(_) => Vec::new(),
                    }
                };
                let sold_basis_cents = takes
                    .iter()
                    .map(|take| take.cost_basis_cents)
                    .fold(0i64, i64::saturating_add);
                let sold_sources: Vec<String> = {
                    let mut sources = Vec::new();
                    for take in &takes {
                        if let Some(stack) = self.inventory.stacks.get(&take.stack_id) {
                            let source = stack.effective_origin_source().to_string();
                            if !source.is_empty() && !sources.contains(&source) {
                                sources.push(source);
                            }
                        }
                    }
                    if sources.is_empty() {
                        sources.push("vault".to_string());
                    }
                    sources
                };
                self.transfer_stack_plan_with_metadata(
                    profile_id,
                    &sku,
                    &takes,
                    crate::inventory::StackMintSpec {
                        owner_id: HOUSE_RETAIL_ACTOR.to_string(),
                        sku: sku.clone(),
                        qty: line.qty,
                        cost_basis_total_cents: line.line_total_cents,
                        source: "vault_buyback".to_string(),
                        origin_source: sold_sources
                            .first()
                            .map_or("vault", String::as_str)
                            .to_string(),
                        unlock_at_ms: Some(lock_until_ms),
                        lock_kind: Some(LockKind::Purchase),
                        lock_scope: TradePlatform::NonMarket.acquisition_lock_scope(),
                        ..crate::inventory::StackMintSpec::default()
                    },
                )?;
                self.vault_adjust_stock(&sku, i64::try_from(line.qty).unwrap_or(i64::MAX));
                let _ = self.record_venue_print(
                    &sku,
                    line.qty,
                    line.unit_price_cents,
                    line.line_total_cents,
                    Venue::VaultBuyback,
                    HOUSE_RETAIL_ACTOR,
                    profile_id,
                    OrderSide::Sell,
                    Vec::new(),
                    0,
                    now_ms,
                )?;
                self.add_vault_buyback_pressure(&sku, line.qty);
                self.emit_mib(MibSignal::SupplyChange {
                    sku: sku.clone(),
                    delta_qty: i64::try_from(line.qty).unwrap_or(i64::MAX),
                    source: "vault_buyback".to_string(),
                    related_id: None,
                });
                self.record_vault_price_history(
                    &sku,
                    line.retail_sale_cents,
                    Some(line.unit_price_cents),
                    None,
                );
                progress_lines.push((
                    sku.clone(),
                    line.qty,
                    line.line_total_cents,
                    sold_basis_cents,
                    sold_sources,
                ));
                sold_stacks.push(BuybackStackSold {
                    sku: sku.clone(),
                    qty: line.qty,
                    unit_price_cents: line.unit_price_cents,
                    total_cents: line.line_total_cents,
                });
            }
            self.record_vault_quota(profile_id, &sku, line.qty, line.line_total_cents);
        }
        {
            use crate::progression::events::ProgressEvent;
            use domain::enums::ObjectiveKind;
            for (sku, qty, total_cents, basis_cents, sold_sources) in &progress_lines {
                let mut buyback = ProgressEvent::new(ObjectiveKind::VaultBuyback, *qty);
                buyback.sku = Some(sku.clone());
                buyback.venue = Some("vault_buyback".to_string());
                buyback.source = Some("vault".to_string());
                buyback.value_cents = *total_cents;
                buyback.realized_cents = total_cents.saturating_sub(*basis_cents);
                buyback.at_ms = Some(now_ms);
                self.record_progress_event(profile_id, buyback);
                let mut trade = ProgressEvent::new(ObjectiveKind::TradeCount, 1);
                trade.sku = Some(sku.clone());
                trade.venue = Some("vault_buyback".to_string());
                trade.source = Some("vault".to_string());
                trade.value_cents = *total_cents;
                trade.at_ms = Some(now_ms);
                self.record_progress_event(profile_id, trade);
                let mut volume = ProgressEvent::new(ObjectiveKind::TradeVolume, 1);
                volume.sku = Some(sku.clone());
                volume.venue = Some("vault_buyback".to_string());
                volume.source = Some("vault".to_string());
                volume.value_cents = *total_cents;
                volume.at_ms = Some(now_ms);
                self.record_progress_event(profile_id, volume);
                let mut realized = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
                realized.sku = Some(sku.clone());
                realized.venue = Some("vault_buyback".to_string());
                realized.source = sold_sources.first().cloned();
                realized.sources.clone_from(sold_sources);
                realized.realized_cents = total_cents.saturating_sub(*basis_cents);
                realized.at_ms = Some(now_ms);
                self.record_progress_event(profile_id, realized);
            }
            let _ = crate::progression::armory::earn_profile_xp(
                self,
                profile_id,
                "trade",
                crate::progression::armory::XP_VAULT_TRADE,
                now_ms,
            );
            crate::progression::contacts::grant_service_trust(
                self,
                profile_id,
                domain::enums::ContactId::MinaPark,
                crate::progression::contacts::TRUST_XP_VAULT_TRADE,
                "vault_buyback",
                now_ms,
            );
        }
        let mut mutated_categories = std::collections::BTreeSet::new();
        for sku in mutated_skus {
            self.refresh_vault_intake_sku(&sku, self.world_time_ms);
            if let Some(meta) = self.catalog.sku(&sku) {
                mutated_categories.insert(meta.category.clone());
            }
        }
        for category in mutated_categories {
            let _ = self.refresh_vault_category_state(&category);
        }
        let _ = self.refresh_profile_inventory_fvm(profile_id);
        {
            let world_time_ms = self.world_time_ms;
            if let Some(profile) = self.profile_mut(profile_id) {
                profile.push_notification(
                    now_ms,
                    world_time_ms,
                    "vault_buyback",
                    "VAULT730 buyback complete",
                    &format!(
                        "Sold {} item(s) for {}; Vault Balance {}.",
                        plan.item_count,
                        format_usd_cents(total),
                        format_usd_cents(balance_after)
                    ),
                );
                profile.push_journal(
                    now_ms,
                    world_time_ms,
                    "vault_buyback",
                    &format!("VAULT730 buyback: +{}", format_usd_cents(total)),
                );
            }
        }
        let quota = self.vault_quota_limits(profile_id);
        let sold_offer_ids = plan
            .lines
            .iter()
            .filter_map(|line| line.selected_offer_id)
            .collect::<Vec<_>>();
        let counterparty_label = crate::economy::public_actor_label(self, HOUSE_TREASURY_ACTOR);
        self.revision = self.revision.saturating_add(1);
        Ok(BuybackResult {
            sold_instances,
            sold_stacks,
            total_cents: total,
            balance_before_cents: balance_before,
            balance_after_cents: balance_after,
            reserve_after_cents: self.vault_reserve_cents(),
            ledger_entry_id,
            quota,
            message: format!("Sold {} item(s)", plan.item_count),
            counterparty_label: Some(counterparty_label.clone()),
            profile_balance_delta_cents: Some(total),
            counterparty_balance_delta_cents: Some(total.saturating_neg()),
            sold_offer_ids,
            counterparty_actor_id: Some(HOUSE_TREASURY_ACTOR.to_string()),
            counterparty_source: Some(VAULT_BUYBACK_SOURCE.to_string()),
            offer_owner_actor_id: Some(HOUSE_TREASURY_ACTOR.to_string()),
            offer_owner_label: Some(counterparty_label),
            offer_source: Some(VAULT_BUYBACK_SOURCE.to_string()),
        })
    }
}
