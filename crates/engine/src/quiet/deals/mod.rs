//! Quiet Desk preview, offer creation, private indication execution,
//! counteroffer/lifecycle actions and private read views.

use super::plan::{QuietPlan, check_limits};
use super::state::{
    QuietDeal, QuietDealRequest, QuietDealStatus, QuietExposureView, QuietHistoryFilter,
    QuietLedgerEntry,
};
use crate::error::WorldError;

mod create;

impl crate::world::World {
    pub(crate) fn quiet_instance_summaries(
        &self,
        ids: &[String],
    ) -> Vec<super::state::QuietInstanceSummary> {
        ids.iter()
            .map(|instance_id| {
                let sku = self
                    .inventory
                    .instances
                    .get(instance_id)
                    .map_or_else(String::new, |instance| instance.sku.clone());
                let display_name = if sku.is_empty() {
                    None
                } else {
                    self.catalog.display_name_for_sku(&sku)
                };
                super::state::QuietInstanceSummary {
                    instance_id: instance_id.clone(),
                    sku,
                    display_name,
                    qty: 1,
                }
            })
            .collect()
    }

    pub(super) fn next_quiet_deal_id(&mut self) -> (String, u64) {
        let serial = self.quiet.next_deal_serial;
        self.quiet.next_deal_serial = serial.saturating_add(1);
        (format!("qdeal_{serial:06}"), serial)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn deal_from_plan(
        &self,
        id: String,
        serial: u64,
        profile_id: &str,
        plan: &QuietPlan,
        request: &QuietDealRequest,
        status: QuietDealStatus,
        escrow: Option<super::state::QuietDealEscrow>,
        decline_reason: Option<String>,
    ) -> QuietDeal {
        QuietDeal {
            id,
            serial,
            profile_id: profile_id.to_string(),
            counterparty_id: plan.counterparty.id.clone(),
            label: plan.counterparty.label.clone(),
            archetype: plan.counterparty.archetype,
            initiator: "profile".to_string(),
            status,
            indication_id: plan.indication_id.clone(),
            give_instances: plan.give_instances.clone(),
            give_instance_summaries: self.quiet_instance_summaries(&plan.give_instances),
            give_stacks: plan.give_stacks.clone(),
            receive_instances: plan.receive_instances.clone(),
            receive_instance_summaries: self.quiet_instance_summaries(&plan.receive_instances),
            receive_stacks: plan.receive_stacks.clone(),
            give_pct_bps: plan.give_pct_bps,
            receive_pct_bps: plan.receive_pct_bps,
            profile_topup_cents: plan.profile_topup_cents,
            counterparty_topup_cents: plan.counterparty_topup_cents,
            counter_profile_topup_cents: plan.counter_profile_topup_cents,
            give_fvm_cents: plan.give_fvm_cents,
            receive_fvm_cents: plan.receive_fvm_cents,
            give_value_cents: plan.give_value_cents,
            receive_value_cents: plan.receive_value_cents,
            cut_bps: plan.cut_bps,
            cut_cents: plan.cut_cents,
            expires_at_ms: plan.preview.expires_at_ms,
            created_at_ms: self.world_time_ms,
            message: request.message.clone(),
            counter_of: None,
            decline_reason,
            escrow,
            settlement: None,
        }
    }

    /// Previews a general Quiet builder deal without mutation.
    pub(super) fn find_own_deal(
        &self,
        profile_id: &str,
        deal_id: &str,
    ) -> Result<QuietDeal, WorldError> {
        let deal = self
            .quiet
            .deals
            .get(deal_id)
            .cloned()
            .ok_or(WorldError::QuietDealNotFound)?;
        if deal.profile_id != profile_id {
            return Err(WorldError::QuietDealNotFound);
        }
        if deal.status.is_open() && self.quiet_deal_has_non_tradable(&deal) {
            return Err(WorldError::QuietDealNotFound);
        }
        Ok(deal)
    }

    /// Accepts a private counteroffer or an incoming counterparty offer.
    ///
    /// # Errors
    ///
    /// Returns structured deal/funds/items/cooling errors.
    pub fn accept_quiet_deal(
        &mut self,
        profile_id: &str,
        deal_id: &str,
        now_ms: i64,
    ) -> Result<QuietDeal, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        self.require_quiet_access(profile_id)?;
        let mut deal = self.find_own_deal(profile_id, deal_id)?;
        if !deal.status.is_open() {
            return Err(WorldError::QuietDealNotPending);
        }
        if deal.expires_at_ms <= self.world_time_ms {
            self.release_quiet_escrow(&mut deal, now_ms);
            deal.status = QuietDealStatus::Expired;
            deal.decline_reason = Some("deal expired".to_string());
            self.quiet.deals.insert(deal_id.to_string(), deal);
            self.revision = self.revision.saturating_add(1);
            return Err(WorldError::QuietDealNotPending);
        }
        let exposure_state = self.quiet_exposure_state(profile_id);
        let config = &self.rules.quiet_desk.exposure;
        if exposure_state.cooling_off || exposure_state.exposure >= config.cooling_off_threshold {
            return Err(WorldError::QuietCoolingOff {
                exposure: exposure_state.exposure,
                resume_below: config.resume_threshold,
            });
        }
        match deal.status {
            QuietDealStatus::Countered => {
                let trust_level = self.require_quiet_access(profile_id)?;
                let _ = check_limits(
                    self,
                    profile_id,
                    &deal.counterparty_id,
                    trust_level,
                    &deal.give_instances,
                    &deal.give_stacks,
                    &deal.receive_instances,
                    &deal.receive_stacks,
                )?;
                self.settle_quiet_deal_internal(deal_id, now_ms)
            }
            QuietDealStatus::PendingProfile => {
                if deal.initiator != "counterparty" {
                    return Err(WorldError::QuietDealNotPending);
                }
                let trust_level = self.require_quiet_access(profile_id)?;
                let _ = check_limits(
                    self,
                    profile_id,
                    &deal.counterparty_id,
                    trust_level,
                    &deal.give_instances,
                    &deal.give_stacks,
                    &deal.receive_instances,
                    &deal.receive_stacks,
                )?;
                let effective_topup = deal.effective_profile_topup_cents();
                let locked_cash = if deal.initiator == "counterparty" {
                    effective_topup
                } else {
                    effective_topup.saturating_add(deal.cut_cents)
                };
                let escrow = self.escrow_quiet_profile_side(
                    profile_id,
                    &deal.id,
                    &deal.give_instances,
                    &deal.give_stacks,
                    locked_cash,
                    now_ms,
                )?;
                deal.escrow = Some(escrow);
                deal.status = QuietDealStatus::PendingPartner;
                self.quiet.deals.insert(deal.id.clone(), deal.clone());
                match self.settle_quiet_deal_internal(deal_id, now_ms) {
                    Ok(settled) => Ok(settled),
                    Err(err) => {
                        if let Some(mut pending) = self.quiet.deals.get(deal_id).cloned() {
                            self.release_quiet_escrow(&mut pending, now_ms);
                            pending.status = QuietDealStatus::PendingProfile;
                            pending.escrow = None;
                            self.quiet.deals.insert(deal_id.to_string(), pending);
                        }
                        Err(err)
                    }
                }
            }
            _ => Err(WorldError::QuietDealNotPending),
        }
    }

    /// Declines a countered or incoming Quiet offer.
    ///
    /// # Errors
    ///
    /// Returns structured deal errors.
    pub fn decline_quiet_deal(
        &mut self,
        profile_id: &str,
        deal_id: &str,
        reason: Option<&str>,
        now_ms: i64,
    ) -> Result<QuietDeal, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        self.require_quiet_access(profile_id)?;
        let mut deal = self.find_own_deal(profile_id, deal_id)?;
        if !deal.status.is_open() {
            return Err(WorldError::QuietDealNotPending);
        }
        if deal.status == QuietDealStatus::PendingPartner {
            return Err(WorldError::InvalidQuietDeal(
                "use cancel to withdraw your own outgoing Quiet offer".to_string(),
            ));
        }
        self.release_quiet_escrow(&mut deal, now_ms);
        deal.status = QuietDealStatus::Declined;
        deal.decline_reason =
            Some(reason.map_or_else(|| "declined by profile".to_string(), str::to_string));
        self.quiet.deals.insert(deal_id.to_string(), deal.clone());
        self.revision = self.revision.saturating_add(1);
        Ok(deal)
    }

    /// Cancels the profile's own outgoing/countered Quiet offer and releases
    /// escrow.
    ///
    /// # Errors
    ///
    /// Returns structured deal errors.
    pub fn cancel_quiet_deal(
        &mut self,
        profile_id: &str,
        deal_id: &str,
        now_ms: i64,
    ) -> Result<QuietDeal, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        self.require_quiet_access(profile_id)?;
        let mut deal = self.find_own_deal(profile_id, deal_id)?;
        if deal.initiator != "profile" || !deal.status.is_open() {
            return Err(WorldError::QuietDealNotPending);
        }
        self.release_quiet_escrow(&mut deal, now_ms);
        deal.status = QuietDealStatus::Cancelled;
        deal.decline_reason = Some("cancelled by profile".to_string());
        self.quiet.deals.insert(deal_id.to_string(), deal.clone());
        self.revision = self.revision.saturating_add(1);
        Ok(deal)
    }

    /// Counters a countered/incoming Quiet offer by rejecting it and sending
    /// new terms built from `request`.
    ///
    /// # Errors
    ///
    /// Returns structured deal validation errors.
    pub fn counter_quiet_deal(
        &mut self,
        profile_id: &str,
        deal_id: &str,
        request: &QuietDealRequest,
        now_ms: i64,
    ) -> Result<QuietDeal, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        self.require_quiet_access(profile_id)?;
        let old = self.find_own_deal(profile_id, deal_id)?;
        if !old.status.is_open() {
            return Err(WorldError::QuietDealNotPending);
        }
        if old.status == QuietDealStatus::PendingPartner {
            return Err(WorldError::InvalidQuietDeal(
                "cannot counter your own outgoing Quiet offer".to_string(),
            ));
        }
        // Run the whole counter on a transactional clone so an invalid
        // replacement leaves the old deal and its escrow untouched.
        let mut trial = self.clone();
        let mut old_trial = trial.find_own_deal(profile_id, deal_id)?;
        let fallback_counterparty = old_trial.counterparty_id.clone();
        trial.release_quiet_escrow(&mut old_trial, now_ms);
        old_trial.status = QuietDealStatus::Declined;
        old_trial.decline_reason = Some("countered by profile".to_string());
        trial.quiet.deals.insert(deal_id.to_string(), old_trial);
        trial.note_quiet_negotiation(deal_id, profile_id, &fallback_counterparty, now_ms)?;
        let mut new_request = request.clone();
        if new_request.counterparty_id.is_none() {
            new_request.counterparty_id = Some(fallback_counterparty);
        }
        let mut new_deal = trial.create_quiet_deal(profile_id, &new_request, now_ms)?;
        if trial.realism_enabled() && trial.rules.simulation.realism.negotiation_depth_enabled {
            new_deal.counter_of = Some(deal_id.to_string());
            if let Some(stored) = trial.quiet.deals.get_mut(&new_deal.id) {
                stored.counter_of = Some(deal_id.to_string());
            }
        }
        *self = trial;
        Ok(new_deal)
    }

    /// Private exposure view for the owning profile only.
    ///
    /// # Errors
    ///
    /// Returns structured contact gate errors.
    pub fn quiet_exposure(&self, profile_id: &str) -> Result<QuietExposureView, WorldError> {
        self.require_quiet_access(profile_id)?;
        let state = self.quiet_exposure_state(profile_id);
        let last_leak_tier = self
            .quiet
            .ledger
            .iter()
            .rev()
            .find(|entry| entry.profile_id == profile_id && entry.leaked)
            .and_then(|entry| entry.leak_tier.clone());
        let exposure_cfg = &self.rules.quiet_desk.exposure;
        Ok(QuietExposureView {
            profile_id: profile_id.to_string(),
            exposure: state.exposure,
            cooling_off: state.cooling_off,
            cooling_off_threshold: exposure_cfg.cooling_off_threshold,
            resume_threshold: exposure_cfg.resume_threshold,
            penalty_bps: state.penalty_bps,
            leak_count: state.leak_count,
            last_leak_tier,
        })
    }

    /// Private Quiet Ledger history for the owning profile only, newest first.
    ///
    /// # Errors
    ///
    /// Returns structured contact gate errors.
    pub fn quiet_history(&self, profile_id: &str) -> Result<Vec<QuietLedgerEntry>, WorldError> {
        self.require_quiet_access(profile_id)?;
        let mut entries: Vec<QuietLedgerEntry> = self
            .quiet
            .ledger
            .iter()
            .filter(|entry| entry.profile_id == profile_id)
            .cloned()
            .collect();
        entries.reverse();
        Ok(entries)
    }

    /// Returns one private deal owned by `profile_id` (other profiles get
    /// `quiet_deal_not_found`).
    ///
    /// # Errors
    ///
    /// Returns structured contact/deal visibility errors.
    pub fn quiet_deal(&self, profile_id: &str, deal_id: &str) -> Result<QuietDeal, WorldError> {
        self.require_quiet_access(profile_id)?;
        self.find_own_deal(profile_id, deal_id)
    }

    /// Private deals list for the owning profile only.
    ///
    /// # Errors
    ///
    /// Returns structured contact gate errors.
    pub fn quiet_deals(
        &self,
        profile_id: &str,
        filter: &QuietHistoryFilter,
    ) -> Result<Vec<QuietDeal>, WorldError> {
        self.require_quiet_access(profile_id)?;
        let mut deals: Vec<QuietDeal> = self
            .quiet
            .deals
            .values()
            .filter(|deal| deal.profile_id == profile_id)
            .filter(|deal| !(deal.status.is_open() && self.quiet_deal_has_non_tradable(deal)))
            .filter(|deal| {
                filter
                    .status
                    .as_deref()
                    .is_none_or(|status| status == "all" || deal.status_key() == status)
            })
            .cloned()
            .collect();
        deals.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(deals)
    }
}

impl QuietDeal {
    /// Snake-case status key.
    #[must_use]
    pub fn status_key(&self) -> &'static str {
        match self.status {
            QuietDealStatus::PendingPartner => "pending_partner",
            QuietDealStatus::Countered => "countered",
            QuietDealStatus::PendingProfile => "pending_profile",
            QuietDealStatus::Settled => "settled",
            QuietDealStatus::Declined => "declined",
            QuietDealStatus::Cancelled => "cancelled",
            QuietDealStatus::Expired => "expired",
        }
    }
}
