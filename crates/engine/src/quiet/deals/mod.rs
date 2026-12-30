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
        // Preserve the snapshot-excluded read caches across the trial commit:
        // every transient cache entry validates its complete input epoch. A
        // rebuilt owner index speeds read/accounting paths while remaining
        // hidden from bot decision helpers and order-sensitive legacy fallbacks
        // until the next explicit ensure_owner_index() call (normally the next
        // tick boundary), so the legacy clone-reset behavior is unchanged.
        let preserved_transient = std::mem::take(&mut self.transient_caches);
        let had_owner_index = self.inventory.owner_index.is_some();
        let result = (|| -> Result<QuietDeal, WorldError> {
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
        })();
        self.transient_caches = preserved_transient;
        if result.is_ok() && had_owner_index && self.inventory.owner_index.is_none() {
            self.inventory.ensure_owner_index();
            self.inventory.owner_index_hidden = true;
        }
        result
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use domain::enums::{ContactId, Difficulty};

    use super::QuietDealStatus;
    use crate::quiet::{QuietDealRequest, QuietDecision};
    use crate::venues::StackLine;
    use crate::world::initialize_new_world;

    const T0: i64 = 1_700_006_400_000;

    #[test]
    #[allow(clippy::too_many_lines)]
    fn counter_quiet_deal_preserves_transient_caches_and_owner_index() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
        let alice = world
            .create_profile("Alice", Difficulty::Casual, None, T0)
            .expect("profile")
            .id;
        {
            let profile = world.profile_mut(&alice).expect("profile");
            let state = profile
                .contacts
                .get_mut(&ContactId::CipherNowak)
                .expect("contact");
            state.unlocked = true;
            state.level = 1;
        }
        let _ = world.quiet_indications(&alice).expect("seed quiet books");
        world.inventory.ensure_owner_index();
        let warm_pool = world.bot_focus_pool();
        let cp = world.quiet.counterparties.get("qc_1").expect("cp").clone();
        let holdings = world.quiet_counterparty_holdings(&cp.id);
        let (sku, _) = holdings
            .iter()
            .find(|(sku, qty)| sku.ends_with("_stack") && **qty >= 2)
            .map(|(sku, qty)| (sku.clone(), *qty))
            .expect("counterparty stack");
        let receive_fvm = world.venue_unit_fvm_cents(&sku, None);
        world
            .mint_stack(&alice, &sku, 1, 1_000, "test", None, None)
            .expect("mint give stack");
        let receive_value = crate::valuation::mul_div_sat(
            receive_fvm,
            cp.archetype.default_receive_pct_bps(),
            10_000,
        );
        let required = crate::valuation::mul_div_sat(
            receive_value,
            10_000 + cp.archetype.margin_bps(),
            10_000,
        );
        let mut request = QuietDealRequest {
            counterparty_id: Some(cp.id.clone()),
            give_stacks: vec![StackLine {
                sku: sku.clone(),
                qty: 1,
            }],
            receive_stacks: vec![StackLine {
                sku: sku.clone(),
                qty: 1,
            }],
            profile_topup_cents: required * 80 / 100,
            ..QuietDealRequest::default()
        };
        let mut countered_request = None;
        for topup in [
            0,
            required / 10,
            required / 4,
            required / 2,
            required * 80 / 100,
        ] {
            request.profile_topup_cents = topup;
            if let Ok(preview) = world.preview_quiet_deal(&alice, &request)
                && preview.decision == QuietDecision::Counter
            {
                countered_request = Some(request.clone());
                break;
            }
        }
        let request = countered_request.expect("countered quiet request");
        let old = world
            .create_quiet_deal(&alice, &request, T0)
            .expect("countered");
        assert_eq!(old.status, QuietDealStatus::Countered);
        let warm_derived_before = world.derived_market_state(&sku).expect("derived");
        let warm_fvm_before = world.sku_fvm_cents(&sku);

        let mut bad = request.clone();
        bad.counterparty_id = Some("missing_counterparty".to_string());
        assert!(world.counter_quiet_deal(&alice, &old.id, &bad, T0).is_err());
        assert!(world.inventory.visible_owner_index().is_some());
        assert!(Arc::ptr_eq(&warm_pool, &world.bot_focus_pool()));

        let replacement = world
            .counter_quiet_deal(&alice, &old.id, &request, T0)
            .expect("valid counter");
        assert_eq!(replacement.status, QuietDealStatus::Countered);
        assert!(world.inventory.owner_index.is_some());
        assert!(
            world.inventory.visible_owner_index().is_none(),
            "rebuilt index must stay hidden until the next explicit ensure"
        );
        assert!(Arc::ptr_eq(&warm_pool, &world.bot_focus_pool()));

        // Preserved derived/sku-FVM caches must still match cold recomputation
        // after the deal mutation, and invalidate when a valuation input changes.
        let cold_after = world.clone();
        assert_eq!(world.sku_fvm_cents(&sku), cold_after.sku_fvm_cents(&sku));
        assert_eq!(
            world.derived_market_state(&sku).expect("warm derived"),
            cold_after.derived_market_state(&sku).expect("cold derived")
        );
        assert_eq!(world.sku_fvm_cents(&sku), warm_fvm_before);
        assert_eq!(
            world.derived_market_state(&sku).expect("warm derived"),
            warm_derived_before
        );
        let next_units = world
            .supply_ledger
            .sku_supply(&sku)
            .map_or(0, |supply| supply.lazy_house_issued_units)
            .saturating_add(37);
        world
            .supply_ledger
            .make_mut()
            .skus
            .entry(sku.clone())
            .or_default()
            .lazy_house_issued_units = next_units;
        let cold_after_mutation = world.clone();
        assert_eq!(
            world.sku_fvm_cents(&sku),
            cold_after_mutation.sku_fvm_cents(&sku)
        );
        assert_eq!(
            world.derived_market_state(&sku).expect("warm derived"),
            cold_after_mutation
                .derived_market_state(&sku)
                .expect("cold derived")
        );

        // The hidden index must preserve legacy venues/mod truncation order:
        // legacy full scans take the first 64 stacks in global id order, while
        // the visible index iterates SKU-grouped order.
        let bob = world
            .create_profile("Bob", Difficulty::Casual, None, T0)
            .expect("profile")
            .id;
        let mut stackable: Vec<String> = world
            .catalog
            .skus
            .iter()
            .filter(|(candidate, meta)| meta.stackable && world.is_sku_tradable(candidate))
            .map(|(candidate, _)| candidate.clone())
            .collect();
        stackable.sort();
        let sku_a = stackable.swap_remove(0);
        let sku_b = stackable.pop().expect("second stackable sku");
        assert!(sku_a < sku_b);
        for index in 0..64 {
            world
                .mint_stack(&bob, &sku_b, 1, 1, &format!("b_{index}"), None, None)
                .expect("mint b stack");
        }
        world
            .mint_stack(&bob, &sku_a, 1, 1, "a_last", None, None)
            .expect("mint a stack");
        assert!(
            world.bot_owned_skus_bounded(&bob, 4).is_empty(),
            "bot owned-SKU helper must observe the hidden index as absent"
        );
        let hidden_pick = world.bot_unlocked_stack(&bob, None).expect("fallback pick");
        assert_eq!(
            hidden_pick.0, sku_b,
            "hidden index must use the legacy global-id fallback truncation"
        );

        world.inventory.ensure_owner_index();
        assert!(world.inventory.visible_owner_index().is_some());
        let visible_pick = world.bot_unlocked_stack(&bob, None).expect("indexed pick");
        assert_eq!(
            visible_pick.0, sku_a,
            "cleared index must use SKU-grouped truncation order"
        );
        assert!(!world.bot_owned_skus_bounded(&bob, 4).is_empty());
    }
}
