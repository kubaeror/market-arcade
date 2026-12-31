use std::collections::BTreeSet;

use domain::Wallet;

use super::super::INTERBANK_COLLATERAL_MARKER;
use super::{DefaultAuction, INSURANCE_POOL_ACTOR};
use crate::economy::post_transfer;
use crate::error::WorldError;
use crate::inventory::StackTake;
use crate::ledger::LedgerKind;
use crate::lots::{Lot, LotItem, LotKind, LotStatus};
use crate::valuation::mul_div_sat;
use crate::vault::state::HOUSE_TREASURY_ACTOR;
use crate::world::World;

impl World {
    /// Whether a lot id belongs to a still-live default-auction record.
    #[must_use]
    pub(crate) fn is_default_auction_lot(&self, lot_id: &str) -> bool {
        self.credit
            .insurance
            .default_auctions
            .values()
            .any(|auction| auction.lot_id == lot_id && auction.status == "live")
    }

    /// Creates a liquidation lot from a defaulting interbank loan's eligible
    /// collateral and records the linked default auction. Returns `false` when
    /// disabled, full, or no eligible tradable collateral exists (caller then
    /// falls back to the existing direct-seizure path).
    pub(crate) fn insurance_create_default_auction_for_loan(
        &mut self,
        loan: &super::super::InterbankLoan,
        debt_cents: i64,
        now_ms: i64,
    ) -> bool {
        let cfg = self.rules.credit.insurance.clone();
        if !cfg.enabled || debt_cents <= 0 {
            return false;
        }
        if self.credit.insurance.default_auctions.len()
            >= usize::try_from(cfg.max_default_auctions).unwrap_or(usize::MAX)
        {
            return false;
        }
        if self
            .credit
            .insurance
            .default_auctions
            .values()
            .any(|auction| auction.loan_id == loan.id)
        {
            return false;
        }
        let mut trial = self.clone();
        if trial
            .create_default_auction_inner(loan, debt_cents, now_ms, &cfg)
            .unwrap_or(false)
        {
            *self = trial;
            true
        } else {
            false
        }
    }

    #[allow(clippy::too_many_lines)]
    fn create_default_auction_inner(
        &mut self,
        loan: &super::super::InterbankLoan,
        debt_cents: i64,
        now_ms: i64,
        cfg: &domain::content::config::InsuranceConfig,
    ) -> Result<bool, WorldError> {
        let borrower = loan.borrower_actor.as_str();
        let lender = loan.lender_actor.as_str();
        let instance_ids: Vec<String> = loan
            .collateral_instances
            .iter()
            .filter(|id| {
                self.inventory.instances.get(*id).is_some_and(|instance| {
                    instance.owner_id == borrower
                        && instance.collateral_id.as_deref() == Some(INTERBANK_COLLATERAL_MARKER)
                        && self.is_sku_tradable(&instance.sku)
                })
            })
            .cloned()
            .collect();
        let stack_ids: Vec<String> = loan
            .collateral_stacks
            .iter()
            .filter(|id| {
                self.inventory.stacks.get(*id).is_some_and(|stack| {
                    stack.owner_id == borrower
                        && stack.collateral_id.as_deref() == Some(INTERBANK_COLLATERAL_MARKER)
                        && stack.qty > 0
                        && self.is_sku_tradable(&stack.sku)
                })
            })
            .cloned()
            .collect();
        if instance_ids.is_empty() && stack_ids.is_empty() {
            return Ok(false);
        }
        let mut market_total = 0i64;
        for id in &instance_ids {
            if let Some(instance) = self.inventory.instances.get(id) {
                market_total = market_total
                    .saturating_add(self.credit_guarded_instance_market_value(instance));
            }
        }
        for id in &stack_ids {
            if let Some(stack) = self.inventory.stacks.get(id) {
                market_total = market_total
                    .saturating_add(self.credit_guarded_stack_units_market_value(stack, stack.qty));
            }
        }
        let discount = i64::try_from(cfg.default_auction_discount_bps)
            .unwrap_or(1_500)
            .clamp(0, 9_999);
        let start_price = mul_div_sat(market_total.max(1), 10_000 - discount, 10_000).max(1);
        let increment = self.lot_min_increment(start_price).max(1);
        let buy_now = start_price
            .saturating_add(increment)
            .max(start_price.saturating_add(1));

        let serial = self.lots.next_lot_serial;
        self.lots.next_lot_serial = serial.saturating_add(1);
        let lot_id = format!("lot_{serial:06}");
        let escrow_marker = format!("lot:{lot_id}");
        let mut items = Vec::new();
        for id in &instance_ids {
            let Some(instance) = self.inventory.instances.get(id).cloned() else {
                continue;
            };
            self.record_supply_transfer(&instance.sku, 1, borrower, lender, Some(id))?;
            let origin = instance.effective_origin_source().to_string();
            let item = LotItem {
                kind: "instance".to_string(),
                instance_id: Some(id.clone()),
                sku: instance.sku.clone(),
                qty: 1,
                cost_basis_cents: instance.cost_basis_cents,
                origin_source: origin,
                promo_purchase: instance.promo_purchase,
                unlock_at_ms: instance.unlock_at_ms,
                lock_kind: instance.lock_kind,
                lock_scope: instance.lock_scope,
                source: instance.source.clone(),
                locker_id: instance.locker_id.clone(),
                collateral_id: None,
                acquired_at_ms: Some(instance.acquired_at_ms),
            };
            if let Some(stored) = self.inventory.instances.get_mut(id) {
                stored.preserve_origin_before_transfer();
                stored.owner_id = lender.to_string();
                stored.collateral_id = None;
                stored.escrow_order_id = Some(escrow_marker.clone());
                stored.acquired_at_ms = self.world_time_ms;
                stored.source = "liquidation".to_string();
            }
            self.inventory.on_instance_owner_changed(id, borrower);
            items.push(item);
        }
        for id in &stack_ids {
            let Some(stack) = self.inventory.stacks.get(id).cloned() else {
                continue;
            };
            let take = StackTake {
                stack_id: id.clone(),
                qty: stack.qty,
                cost_basis_cents: stack.cost_basis_total_cents,
            };
            let Ok(lots) = self.apply_stack_plan(borrower, &stack.sku, &[take]) else {
                continue;
            };
            for lot in lots {
                if lot.qty == 0 {
                    continue;
                }
                self.record_supply_transfer(&lot.sku, lot.qty, borrower, lender, None)?;
                items.push(LotItem {
                    kind: "stack".to_string(),
                    instance_id: None,
                    sku: lot.sku,
                    qty: lot.qty,
                    cost_basis_cents: lot.cost_basis_cents,
                    origin_source: lot.origin_source,
                    promo_purchase: lot.promo_purchase,
                    unlock_at_ms: lot.unlock_at_ms,
                    lock_kind: lot.lock_kind,
                    lock_scope: lot.lock_scope,
                    source: lot.source,
                    locker_id: lot.locker_id,
                    collateral_id: None,
                    acquired_at_ms: lot.acquired_at_ms,
                });
            }
        }
        if items.is_empty() {
            return Ok(false);
        }
        let duration_ms = i64::try_from(cfg.default_auction_duration_ms.max(1))
            .unwrap_or(21_600_000)
            .max(1);
        let lot = Lot {
            id: lot_id.clone(),
            kind: LotKind::Liquidation,
            status: LotStatus::Live,
            owner_id: lender.to_string(),
            owner_profile_id: self.profile(lender).map(|profile| profile.id.clone()),
            title: "Defaulted collateral auction".to_string(),
            description: format!(
                "Defaulted interbank loan {} collateral liquidation",
                loan.id
            ),
            items,
            price_cents: None,
            start_price_cents: start_price,
            reserve_price_cents: None,
            buy_now_cents: Some(buy_now),
            current_price_cents: start_price,
            min_increment_cents: increment,
            highest_bid_id: None,
            highest_bidder_id: None,
            highest_bid_cents: None,
            created_at_ms: self.world_time_ms,
            end_at_ms: self.world_time_ms.saturating_add(duration_ms),
            extensions: 0,
            bids: Vec::new(),
            watchers: BTreeSet::new(),
            listing_fee_cents: 0,
            source: format!("default_auction:{}", loan.id),
            reason: None,
            settlement: None,
            closed_at_ms: None,
        };
        self.lots.lots.insert(lot_id.clone(), lot);
        let auction_serial = self.credit.insurance.next_auction_serial.max(1);
        self.credit.insurance.next_auction_serial = auction_serial.saturating_add(1);
        let auction = DefaultAuction {
            id: format!("defauction_{auction_serial:06}"),
            lot_id,
            loan_id: loan.id.clone(),
            borrower_actor: borrower.to_string(),
            lender_actor: lender.to_string(),
            debt_cents,
            collateral_value_cents: market_total.max(0),
            returned_collateral_value_cents: 0,
            surplus_fallback_cents: 0,
            status: "live".to_string(),
            created_at_ms: now_ms.max(self.world_time_ms),
            closed_at_ms: None,
            recovered_cents: 0,
            borrower_refund_cents: 0,
            guarantee_paid_cents: 0,
        };
        self.credit
            .insurance
            .default_auctions
            .insert(auction.id.clone(), auction);
        self.credit.insurance.total_default_auctions = self
            .credit
            .insurance
            .total_default_auctions
            .saturating_add(1);
        if self.profile(borrower).is_some() {
            let _ = self.refresh_profile_inventory_fvm(borrower);
        }
        if self.profile(lender).is_some() {
            let _ = self.refresh_profile_inventory_fvm(lender);
        }
        Ok(true)
    }

    /// Preflights a default-auction settlement's surplus routing before any
    /// lot settlement mutation: the lender owner and (when a refund is due) the
    /// borrower recipient must have valid Vault accounts.
    pub(crate) fn preflight_default_auction_settlement(
        &self,
        lot: &Lot,
        hammer_cents: i64,
    ) -> Result<(), WorldError> {
        let Some(auction) = self
            .credit
            .insurance
            .default_auctions
            .values()
            .find(|auction| auction.lot_id == lot.id && auction.status == "live")
        else {
            return Ok(());
        };
        if !self.venue_account_exists(&auction.lender_actor, Wallet::Vault) {
            return Err(WorldError::InvalidLot(
                "default auction lender account is unavailable".to_string(),
            ));
        }
        let config = &self.rules.lot_house;
        let commission_bps = match lot.kind {
            LotKind::BundleBuyNow => i64::try_from(config.bundle_commission_bps).unwrap_or(300),
            LotKind::CollectorAuction | LotKind::Liquidation => {
                i64::try_from(config.auction_seller_commission_bps).unwrap_or(500)
            }
        };
        let commission = mul_div_sat(hammer_cents.max(0), commission_bps, 10_000).max(0);
        let seller_proceeds = hammer_cents.max(0).saturating_sub(commission);
        if seller_proceeds > auction.debt_cents.max(0)
            && !self.venue_account_exists(&auction.borrower_actor, Wallet::Vault)
        {
            return Err(WorldError::InvalidLot(
                "default auction surplus recipient account is unavailable".to_string(),
            ));
        }
        Ok(())
    }

    /// Reduces defaulted interbank bad debt by verified recovery (cash sale
    /// proceeds or retained/seized collateral value), bounded by outstanding
    /// `written_off_cents`. Returns the amount actually applied.
    pub(crate) fn reduce_interbank_default_loss(
        &mut self,
        loan_id: &str,
        recovery_cents: i64,
    ) -> i64 {
        if recovery_cents <= 0 {
            return 0;
        }
        let reduction = if let Some(loan) = self.credit.interbank.loans.get_mut(loan_id) {
            let reduction = recovery_cents.min(loan.written_off_cents.max(0));
            loan.written_off_cents = loan.written_off_cents.saturating_sub(reduction).max(0);
            reduction
        } else {
            0
        };
        if reduction > 0 {
            self.credit.interbank.total_bad_debt_cents = self
                .credit
                .interbank
                .total_bad_debt_cents
                .saturating_sub(reduction)
                .max(0);
        }
        reduction
    }

    /// Guarded value of interbank-pledged collateral still owned by the
    /// borrower (used when a defaulted loan falls back to direct seizure).
    #[must_use]
    pub(crate) fn interbank_pledged_collateral_value(
        &self,
        borrower_actor: &str,
        instance_ids: &[String],
        stack_ids: &[String],
    ) -> i64 {
        let mut value = 0i64;
        for id in instance_ids {
            if let Some(instance) = self.inventory.instances.get(id)
                && instance.owner_id == borrower_actor
                && instance.collateral_id.as_deref() == Some(INTERBANK_COLLATERAL_MARKER)
            {
                value = value.saturating_add(self.credit_guarded_instance_market_value(instance));
            }
        }
        for id in stack_ids {
            if let Some(stack) = self.inventory.stacks.get(id)
                && stack.owner_id == borrower_actor
                && stack.collateral_id.as_deref() == Some(INTERBANK_COLLATERAL_MARKER)
            {
                value = value
                    .saturating_add(self.credit_guarded_stack_units_market_value(stack, stack.qty));
            }
        }
        value
    }

    /// Routes a settled default-auction lot's seller proceeds: the lender
    /// already received `seller_proceeds` via lot settlement, so proceeds above
    /// the defaulted debt are refunded to the borrower, booked bad debt is
    /// reduced, and any matching active guarantee policy pays the remaining
    /// shortfall from the pool (bounded by coverage and pool balance).
    #[allow(clippy::too_many_lines)]
    pub(crate) fn route_default_auction_settlement(
        &mut self,
        lot_id: &str,
        seller_proceeds: i64,
        now_ms: i64,
    ) {
        let Some(auction) = self
            .credit
            .insurance
            .default_auctions
            .values()
            .find(|auction| auction.lot_id == lot_id && auction.status == "live")
            .cloned()
        else {
            return;
        };
        let proceeds = seller_proceeds.max(0);
        let debt = auction.debt_cents.max(0);
        let lender_repaid = proceeds.min(debt);
        let refund = proceeds.saturating_sub(lender_repaid).max(0);
        let mut borrower_refund = 0i64;
        let mut fallback_refund = 0i64;
        if refund > 0 {
            match post_transfer(
                self,
                &auction.lender_actor,
                &auction.borrower_actor,
                Wallet::Vault,
                refund,
                LedgerKind::DefaultAuctionProceeds,
                Some(auction.id.clone()),
                "Default auction collateral surplus",
                now_ms,
            ) {
                Ok(()) => borrower_refund = refund,
                Err(_) => {
                    if post_transfer(
                        self,
                        &auction.lender_actor,
                        HOUSE_TREASURY_ACTOR,
                        Wallet::Vault,
                        refund,
                        LedgerKind::DefaultAuctionProceeds,
                        Some(auction.id.clone()),
                        "Default auction collateral surplus fallback",
                        now_ms,
                    )
                    .is_ok()
                    {
                        fallback_refund = refund;
                    } else {
                        return;
                    }
                }
            }
        }
        if lender_repaid > 0 {
            let _ = self.reduce_interbank_default_loss(&auction.loan_id, lender_repaid);
        }
        let mut guarantee_paid = 0i64;
        if let Some(policy) = self
            .credit
            .insurance
            .policies
            .values()
            .filter(|policy| {
                policy.reference_kind == "interbank"
                    && policy.reference_id == auction.loan_id
                    && policy.status == "active"
                    && policy.beneficiary_actor == auction.lender_actor
            })
            .min_by(|a, b| a.id.cmp(&b.id))
            .cloned()
        {
            let effective_now = self.credit_effective_now(now_ms);
            if effective_now < policy.expires_at_ms {
                let written_off = self
                    .credit
                    .interbank
                    .loans
                    .get(&auction.loan_id)
                    .map_or(0, |loan| loan.written_off_cents.max(0));
                let eligible = policy.covered_cents.min(written_off).max(0);
                let pool_balance = self.insurance_pool_balance_cents();
                let paid = eligible.min(pool_balance);
                if paid > 0
                    && post_transfer(
                        self,
                        INSURANCE_POOL_ACTOR,
                        &policy.beneficiary_actor,
                        Wallet::Vault,
                        paid,
                        LedgerKind::InsuranceClaim,
                        Some(policy.id.clone()),
                        "Credit insurance claim payout",
                        now_ms,
                    )
                    .is_ok()
                {
                    guarantee_paid = paid;
                    let uncovered = eligible.saturating_sub(paid).max(0);
                    if let Some(stored) = self.credit.insurance.policies.get_mut(&policy.id) {
                        stored.status = "claimed".to_string();
                        stored.claimed_at_ms = Some(effective_now);
                        stored.closed_at_ms = Some(effective_now);
                        stored.paid_cents = paid;
                        stored.uncovered_cents = uncovered;
                    }
                    self.credit.insurance.total_claims_paid_cents = self
                        .credit
                        .insurance
                        .total_claims_paid_cents
                        .saturating_add(paid);
                    self.credit.insurance.total_claims_uncovered_cents = self
                        .credit
                        .insurance
                        .total_claims_uncovered_cents
                        .saturating_add(uncovered);
                }
            }
        }
        if let Some(stored) = self.credit.insurance.default_auctions.get_mut(&auction.id) {
            stored.status = "settled".to_string();
            stored.closed_at_ms = Some(now_ms);
            stored.recovered_cents = lender_repaid;
            stored.borrower_refund_cents = borrower_refund;
            stored.surplus_fallback_cents = fallback_refund;
            stored.guarantee_paid_cents = guarantee_paid;
        }
        self.credit.insurance.total_default_auction_recovered_cents = self
            .credit
            .insurance
            .total_default_auction_recovered_cents
            .saturating_add(lender_repaid);
        self.credit.insurance.total_default_auction_refunded_cents = self
            .credit
            .insurance
            .total_default_auction_refunded_cents
            .saturating_add(borrower_refund.saturating_add(fallback_refund));
        self.refresh_agent_accounting_if_bot(&auction.borrower_actor);
        self.refresh_agent_accounting_if_bot(&auction.lender_actor);
    }

    /// Marks a live default-auction record closed when its lot expires unsold
    /// or is cancelled/returned by the operator, and credits the retained
    /// collateral value against the defaulted debt so guarantee claims only
    /// cover the unsecured shortfall (no double recovery).
    pub(crate) fn route_default_auction_lot_closed(
        &mut self,
        lot_id: &str,
        status: &str,
        now_ms: i64,
    ) {
        let Some(auction) = self
            .credit
            .insurance
            .default_auctions
            .values()
            .find(|auction| auction.lot_id == lot_id && auction.status == "live")
            .cloned()
        else {
            return;
        };
        let reduction = self
            .reduce_interbank_default_loss(&auction.loan_id, auction.collateral_value_cents.max(0));
        if let Some(stored) = self.credit.insurance.default_auctions.get_mut(&auction.id) {
            stored.status = status.to_string();
            stored.closed_at_ms = Some(now_ms);
            stored.returned_collateral_value_cents = reduction;
        }
        self.refresh_agent_accounting_if_bot(&auction.borrower_actor);
        self.refresh_agent_accounting_if_bot(&auction.lender_actor);
    }
}
