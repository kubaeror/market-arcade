//! Quiet Desk preview/offer creation and indication execution.

use super::super::state::{
    QuietDeal, QuietDealRequest, QuietDealStatus, QuietDecision, QuietIndicationRequest,
    QuietQuotePreview,
};
use crate::error::WorldError;

impl crate::world::World {
    ///
    /// # Errors
    ///
    /// Returns structured contact, cooling-off, limits or item errors.
    pub fn preview_quiet_deal(
        &self,
        profile_id: &str,
        request: &QuietDealRequest,
    ) -> Result<QuietQuotePreview, WorldError> {
        Ok(self.plan_quiet_general(profile_id, request)?.preview)
    }

    /// Previews execution of a private indication.
    ///
    /// # Errors
    ///
    /// Returns structured gate/cooling/limit errors.
    pub fn preview_quiet_indication(
        &self,
        profile_id: &str,
        request: &QuietIndicationRequest,
    ) -> Result<QuietQuotePreview, WorldError> {
        self.require_quiet_access(profile_id)?;
        let (plan, _) = self.plan_quiet_indication(profile_id, request)?;
        Ok(plan.preview)
    }

    /// Creates a general Quiet deal. Escrows profile items/cash before the
    /// deterministic counterparty evaluation: acceptable terms settle
    /// immediately, close terms become a private counteroffer, and poor terms
    /// are declined.
    ///
    /// # Errors
    ///
    /// Returns structured gate/cooling/limits/funds errors.
    pub fn create_quiet_deal(
        &mut self,
        profile_id: &str,
        request: &QuietDealRequest,
        now_ms: i64,
    ) -> Result<QuietDeal, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        self.require_quiet_access(profile_id)?;
        self.ensure_quiet_books();
        let plan = self.plan_quiet_general(profile_id, request)?;
        let (id, serial) = self.next_quiet_deal_id();
        match plan.decision {
            QuietDecision::Decline => {
                let mut deal = self.deal_from_plan(
                    id.clone(),
                    serial,
                    profile_id,
                    &plan,
                    request,
                    QuietDealStatus::Declined,
                    None,
                    plan.reason.clone(),
                );
                deal.counter_profile_topup_cents = None;
                self.quiet.deals.insert(id, deal.clone());
                self.revision = self.revision.saturating_add(1);
                Ok(deal)
            }
            QuietDecision::Counter => {
                let locked_cash = plan.profile_topup_cents.saturating_add(plan.cut_cents);
                let escrow = self.escrow_quiet_profile_side(
                    profile_id,
                    &id,
                    &plan.give_instances,
                    &plan.give_stacks,
                    locked_cash,
                    now_ms,
                )?;
                let deal = self.deal_from_plan(
                    id.clone(),
                    serial,
                    profile_id,
                    &plan,
                    request,
                    QuietDealStatus::Countered,
                    Some(escrow),
                    plan.reason.clone(),
                );
                self.quiet.deals.insert(id, deal.clone());
                self.revision = self.revision.saturating_add(1);
                Ok(deal)
            }
            QuietDecision::Accept => {
                let locked_cash = plan.profile_topup_cents.saturating_add(plan.cut_cents);
                let escrow = self.escrow_quiet_profile_side(
                    profile_id,
                    &id,
                    &plan.give_instances,
                    &plan.give_stacks,
                    locked_cash,
                    now_ms,
                )?;
                let mut deal = self.deal_from_plan(
                    id.clone(),
                    serial,
                    profile_id,
                    &plan,
                    request,
                    QuietDealStatus::PendingPartner,
                    Some(escrow),
                    None,
                );
                deal.counter_profile_topup_cents = None;
                self.quiet.deals.insert(id.clone(), deal);
                match self.settle_quiet_deal_internal(&id, now_ms) {
                    Ok(settled) => Ok(settled),
                    Err(err) => {
                        if let Some(mut pending) = self.quiet.deals.remove(&id) {
                            self.release_quiet_escrow(&mut pending, now_ms);
                        }
                        Err(err)
                    }
                }
            }
        }
    }

    /// Executes a firm private indication quote and settles it immediately.
    ///
    /// # Errors
    ///
    /// Returns structured gate/cooling/limit/funds errors.
    pub fn execute_quiet_indication(
        &mut self,
        profile_id: &str,
        request: &QuietIndicationRequest,
        now_ms: i64,
    ) -> Result<QuietDeal, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        self.require_quiet_access(profile_id)?;
        self.ensure_quiet_indications();
        let (plan, _indication) = self.plan_quiet_indication(profile_id, request)?;
        let (id, serial) = self.next_quiet_deal_id();
        let locked_cash = plan.profile_topup_cents.saturating_add(plan.cut_cents);
        let escrow = self.escrow_quiet_profile_side(
            profile_id,
            &id,
            &plan.give_instances,
            &plan.give_stacks,
            locked_cash,
            now_ms,
        )?;
        let request_for_deal = QuietDealRequest {
            counterparty_id: Some(plan.counterparty.id.clone()),
            give_instances: plan.give_instances.clone(),
            give_stacks: plan.give_stacks.clone(),
            receive_instances: plan.receive_instances.clone(),
            receive_stacks: plan.receive_stacks.clone(),
            give_pct_bps: Some(plan.give_pct_bps),
            receive_pct_bps: Some(plan.receive_pct_bps),
            profile_topup_cents: plan.profile_topup_cents,
            counterparty_topup_cents: plan.counterparty_topup_cents,
            message: None,
        };
        let mut deal = self.deal_from_plan(
            id.clone(),
            serial,
            profile_id,
            &plan,
            &request_for_deal,
            QuietDealStatus::PendingPartner,
            Some(escrow),
            None,
        );
        deal.counter_profile_topup_cents = None;
        self.quiet.deals.insert(id.clone(), deal);
        match self.settle_quiet_deal_internal(&id, now_ms) {
            Ok(settled) => Ok(settled),
            Err(err) => {
                if let Some(mut pending) = self.quiet.deals.remove(&id) {
                    self.release_quiet_escrow(&mut pending, now_ms);
                }
                Err(err)
            }
        }
    }

    /// Creates a counterparty-initiated Quiet offer for Task 11 hooks. The
    /// profile can accept, decline or counter it.
    ///
    /// # Errors
    ///
    /// Returns structured gate/validation errors.
    pub fn create_incoming_quiet_offer(
        &mut self,
        profile_id: &str,
        request: &QuietDealRequest,
        _now_ms: i64,
    ) -> Result<QuietDeal, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        self.require_quiet_access(profile_id)?;
        self.ensure_quiet_books();
        let plan = self.plan_quiet_general(profile_id, request)?;
        let (id, serial) = self.next_quiet_deal_id();
        let mut deal = self.deal_from_plan(
            id.clone(),
            serial,
            profile_id,
            &plan,
            request,
            QuietDealStatus::PendingProfile,
            None,
            None,
        );
        deal.initiator = "counterparty".to_string();
        deal.counter_profile_topup_cents = None;
        deal.profile_topup_cents = request.profile_topup_cents;
        deal.counterparty_topup_cents = request.counterparty_topup_cents;
        self.quiet.deals.insert(id, deal.clone());
        self.revision = self.revision.saturating_add(1);
        Ok(deal)
    }
}
