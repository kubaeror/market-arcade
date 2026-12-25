//! Quiet Desk quote planning: access, cooling-off, limits, FVM valuation,
//! cut, exposure estimate and deterministic counterparty evaluation.

use domain::enums::{TradePlatform, Wallet};

pub(super) use super::plan_helpers::{
    check_limits, counter_config, estimate_exposure_after, leak_chance_bps, line_fvm_totals,
    promo_aware_line_value_cents, trust_slot, validate_items,
};
use super::state::{
    QuietCounterparty, QuietDealRequest, QuietDecision, QuietIndication, QuietIndicationRequest,
    QuietIndicationSide, QuietQuotePreview,
};
use crate::error::WorldError;
use crate::venues::StackLine;

pub(super) struct QuietPlan {
    pub counterparty: QuietCounterparty,
    pub give_instances: Vec<String>,
    pub give_stacks: Vec<StackLine>,
    pub receive_instances: Vec<String>,
    pub receive_stacks: Vec<StackLine>,
    pub give_fvm_cents: i64,
    pub receive_fvm_cents: i64,
    pub give_pct_bps: i64,
    pub receive_pct_bps: i64,
    pub give_value_cents: i64,
    pub receive_value_cents: i64,
    pub cut_bps: i64,
    pub cut_cents: i64,
    pub profile_topup_cents: i64,
    pub counterparty_topup_cents: i64,
    pub decision: QuietDecision,
    pub counter_profile_topup_cents: Option<i64>,
    pub reason: Option<String>,
    pub preview: QuietQuotePreview,
    pub indication_id: Option<String>,
}

impl crate::world::World {
    /// Plans a general builder Quiet deal (no mutation).
    #[allow(clippy::too_many_lines)]
    pub(super) fn plan_quiet_general(
        &self,
        profile_id: &str,
        request: &QuietDealRequest,
    ) -> Result<QuietPlan, WorldError> {
        let trust_level = self.require_quiet_access(profile_id)?;
        let exposure_state = self.quiet_exposure_state(profile_id);
        let config = &self.rules.quiet_desk.exposure;
        if exposure_state.cooling_off || exposure_state.exposure >= config.cooling_off_threshold {
            return Err(WorldError::QuietCoolingOff {
                exposure: exposure_state.exposure,
                resume_below: config.resume_threshold,
            });
        }
        let Some(counterparty_id) = request.counterparty_id.as_deref() else {
            return Err(WorldError::InvalidQuietDeal(
                "counterparty_id is required".to_string(),
            ));
        };
        let counterparty = self
            .quiet
            .counterparties
            .get(counterparty_id)
            .cloned()
            .ok_or_else(|| {
                WorldError::InvalidQuietDeal(format!("unknown counterparty `{counterparty_id}`"))
            })?;
        if request.profile_topup_cents < 0 || request.counterparty_topup_cents < 0 {
            return Err(WorldError::InvalidAmount(
                "top-ups must not be negative".to_string(),
            ));
        }
        let has_give = !request.give_instances.is_empty()
            || !request.give_stacks.is_empty()
            || request.profile_topup_cents > 0;
        let has_receive = !request.receive_instances.is_empty()
            || !request.receive_stacks.is_empty()
            || request.counterparty_topup_cents > 0;
        if !has_give && !has_receive {
            return Err(WorldError::InvalidQuietDeal(
                "deal must include items or a top-up on at least one side".to_string(),
            ));
        }
        validate_items(
            self,
            profile_id,
            &counterparty,
            &request.give_instances,
            &request.give_stacks,
            &request.receive_instances,
            &request.receive_stacks,
        )?;
        let give_pct = request
            .give_pct_bps
            .unwrap_or_else(|| counterparty.archetype.default_give_pct_bps());
        let receive_pct = request
            .receive_pct_bps
            .unwrap_or_else(|| counterparty.archetype.default_receive_pct_bps());
        if !(1..=30_000).contains(&give_pct) || !(1..=30_000).contains(&receive_pct) {
            return Err(WorldError::InvalidQuietDeal(
                "percentages must be between 1 and 30000 bps".to_string(),
            ));
        }
        let (give_fvm, receive_fvm) = line_fvm_totals(
            self,
            &request.give_instances,
            &request.give_stacks,
            &request.receive_instances,
            &request.receive_stacks,
        );
        let mut give_value = if give_fvm > 0 {
            crate::valuation::mul_div_sat(give_fvm, give_pct, 10_000).max(1)
        } else {
            0
        };
        let capped_give = promo_aware_line_value_cents(
            self,
            profile_id,
            &request.give_instances,
            &request.give_stacks,
            give_pct,
        );
        if capped_give > 0 {
            give_value = give_value.min(capped_give);
        }
        let receive_value = if receive_fvm > 0 {
            crate::valuation::mul_div_sat(receive_fvm, receive_pct, 10_000).max(1)
        } else {
            0
        };
        let (depth_limit, ticket_limit) = check_limits(
            self,
            profile_id,
            &counterparty.id,
            trust_level,
            &request.give_instances,
            &request.give_stacks,
            &request.receive_instances,
            &request.receive_stacks,
        )?;
        let fallback_cut = trust_slot(&self.rules.quiet_desk.cut_tiers_bps, trust_level, 400);
        let cut_bps = crate::progression::perks::quiet_cut_bps(self, profile_id, fallback_cut);
        let cut_cents =
            crate::valuation::mul_div_sat(give_fvm.saturating_add(receive_fvm), cut_bps, 10_000)
                .max(0);
        let (decision, counter_topup, reason) = counter_config(
            self,
            profile_id,
            &counterparty,
            give_value,
            receive_value,
            request.profile_topup_cents,
            request.counterparty_topup_cents,
        );
        let counterparty_balance = self.venue_balance(&counterparty.actor_id, Wallet::Vault);
        if request.counterparty_topup_cents > counterparty_balance {
            return Err(WorldError::QuietLimit(
                "counterparty liquidity is insufficient for this top-up".to_string(),
            ));
        }
        let profile_balance = self.venue_balance(profile_id, Wallet::Vault);
        let (exposure_before, exposure_after) = estimate_exposure_after(
            self,
            profile_id,
            trust_level,
            counterparty.archetype.risk_points(),
            give_fvm.saturating_add(receive_fvm),
        );
        let leak_chance = leak_chance_bps(self, exposure_after, trust_level);
        let cost_pool = give_value
            .saturating_add(request.profile_topup_cents)
            .saturating_add(cut_cents)
            .saturating_sub(request.counterparty_topup_cents)
            .max(0);
        let expires_at_ms = self
            .world_time_ms
            .saturating_add(i64::try_from(self.rules.offer_expiry_ms).unwrap_or(43_200_000));
        let preview = QuietQuotePreview {
            counterparty_id: counterparty.id.clone(),
            label: counterparty.label.clone(),
            archetype: counterparty.archetype.as_str().to_string(),
            give_fvm_cents: give_fvm,
            receive_fvm_cents: receive_fvm,
            give_pct_bps: give_pct,
            receive_pct_bps: receive_pct,
            give_value_cents: give_value,
            receive_value_cents: receive_value,
            cut_bps,
            cut_cents,
            profile_topup_cents: request.profile_topup_cents,
            counterparty_topup_cents: request.counterparty_topup_cents,
            profile_required_vault_cents: request.profile_topup_cents.saturating_add(cut_cents),
            profile_vault_balance_cents: profile_balance,
            counterparty_vault_balance_cents: counterparty_balance,
            cost_basis_pool_cents: cost_pool,
            decision,
            counter_profile_topup_cents: counter_topup,
            exposure_before,
            exposure_after,
            leak_chance_bps: leak_chance,
            cooling_off: exposure_state.cooling_off,
            penalty_bps: exposure_state.penalty_bps,
            depth_limit_units: depth_limit,
            ticket_limit_units: ticket_limit,
            expires_at_ms,
            reason: reason.clone(),
        };
        Ok(QuietPlan {
            counterparty,
            give_instances: request.give_instances.clone(),
            give_stacks: request.give_stacks.clone(),
            receive_instances: request.receive_instances.clone(),
            receive_stacks: request.receive_stacks.clone(),
            give_fvm_cents: give_fvm,
            receive_fvm_cents: receive_fvm,
            give_pct_bps: give_pct,
            receive_pct_bps: receive_pct,
            give_value_cents: give_value,
            receive_value_cents: receive_value,
            cut_bps,
            cut_cents,
            profile_topup_cents: request.profile_topup_cents,
            counterparty_topup_cents: request.counterparty_topup_cents,
            decision,
            counter_profile_topup_cents: counter_topup,
            reason,
            preview,
            indication_id: None,
        })
    }

    /// Plans an indication execution (no mutation).
    #[allow(clippy::too_many_lines)]
    pub(super) fn plan_quiet_indication(
        &self,
        profile_id: &str,
        request: &QuietIndicationRequest,
    ) -> Result<(QuietPlan, QuietIndication), WorldError> {
        let trust_level = self.require_quiet_access(profile_id)?;
        let exposure_state = self.quiet_exposure_state(profile_id);
        let config = &self.rules.quiet_desk.exposure;
        if exposure_state.cooling_off || exposure_state.exposure >= config.cooling_off_threshold {
            return Err(WorldError::QuietCoolingOff {
                exposure: exposure_state.exposure,
                resume_below: config.resume_threshold,
            });
        }
        let indication = self
            .quiet
            .indications
            .get(request.indication_id.trim())
            .cloned()
            .ok_or_else(|| WorldError::InvalidQuietDeal("unknown indication".to_string()))?;
        if indication.qty_remaining == 0 || indication.expires_at_ms <= self.world_time_ms {
            return Err(WorldError::QuietLimit(
                "indication has expired or is fully filled".to_string(),
            ));
        }
        if request.qty == 0 {
            return Err(WorldError::InvalidQty(
                "quantity must be positive".to_string(),
            ));
        }
        if request.qty > indication.qty_remaining {
            return Err(WorldError::QuietLimit(format!(
                "requested quantity {} exceeds indication depth {}",
                request.qty, indication.qty_remaining
            )));
        }
        let counterparty = self
            .quiet
            .counterparties
            .get(&indication.counterparty_id)
            .cloned()
            .ok_or_else(|| WorldError::InvalidQuietDeal("counterparty missing".to_string()))?;
        let mut give_instances = Vec::new();
        let mut give_stacks = Vec::new();
        let mut receive_instances = Vec::new();
        let mut receive_stacks = Vec::new();
        let (give_pct, receive_pct) = match indication.side {
            QuietIndicationSide::Ask => {
                if !request.give_instances.is_empty() || !request.give_stacks.is_empty() {
                    return Err(WorldError::InvalidQuietDeal(
                        "ask indications are settled with Vault Balance".to_string(),
                    ));
                }
                if indication.stackable {
                    receive_stacks.push(StackLine {
                        sku: indication.sku.clone(),
                        qty: request.qty,
                    });
                } else {
                    let mut ids: Vec<String> = self
                        .inventory
                        .instances
                        .values()
                        .filter(|instance| {
                            instance.owner_id == counterparty.actor_id
                                && instance.sku == indication.sku
                                && !instance.is_escrowed()
                                && !instance
                                    .is_locked_for(self.world_time_ms, TradePlatform::NonMarket)
                        })
                        .map(|instance| instance.id.clone())
                        .collect();
                    ids.sort();
                    let take = usize::try_from(request.qty).unwrap_or(usize::MAX);
                    if ids.len() < take {
                        return Err(WorldError::QuietLimit(
                            "indication inventory is no longer available".to_string(),
                        ));
                    }
                    receive_instances = ids.into_iter().take(take).collect();
                }
                (
                    counterparty.archetype.default_give_pct_bps(),
                    indication.pct_bps,
                )
            }
            QuietIndicationSide::Bid => {
                let mut given_qty = u64::try_from(request.give_instances.len()).unwrap_or(0);
                for id in &request.give_instances {
                    let Some(instance) = self.inventory.instances.get(id) else {
                        return Err(WorldError::InstanceNotFound {
                            instance_id: id.clone(),
                        });
                    };
                    if instance.sku != indication.sku {
                        return Err(WorldError::InvalidQuietDeal(format!(
                            "instance `{id}` does not match indication SKU"
                        )));
                    }
                }
                for line in &request.give_stacks {
                    if line.sku != indication.sku || !indication.stackable {
                        return Err(WorldError::InvalidQuietDeal(
                            "stack does not match indication SKU".to_string(),
                        ));
                    }
                    given_qty = given_qty.saturating_add(line.qty);
                }
                if given_qty != request.qty {
                    return Err(WorldError::InvalidQty(format!(
                        "indication requires {} units, got {given_qty}",
                        request.qty
                    )));
                }
                give_instances.clone_from(&request.give_instances);
                give_stacks.clone_from(&request.give_stacks);
                (
                    indication.pct_bps,
                    counterparty.archetype.default_receive_pct_bps(),
                )
            }
        };
        validate_items(
            self,
            profile_id,
            &counterparty,
            &give_instances,
            &give_stacks,
            &receive_instances,
            &receive_stacks,
        )?;
        let (give_fvm, receive_fvm) = line_fvm_totals(
            self,
            &give_instances,
            &give_stacks,
            &receive_instances,
            &receive_stacks,
        );
        let mut give_value = if give_fvm > 0 {
            crate::valuation::mul_div_sat(give_fvm, give_pct, 10_000).max(1)
        } else {
            0
        };
        if indication.side == QuietIndicationSide::Bid {
            let capped_give = promo_aware_line_value_cents(
                self,
                profile_id,
                &give_instances,
                &give_stacks,
                give_pct,
            );
            if capped_give > 0 {
                give_value = give_value.min(capped_give);
            }
        }
        let receive_value = if receive_fvm > 0 {
            crate::valuation::mul_div_sat(receive_fvm, receive_pct, 10_000).max(1)
        } else {
            0
        };
        let (profile_topup, counterparty_topup) = match indication.side {
            QuietIndicationSide::Ask => (receive_value, 0),
            QuietIndicationSide::Bid => (0, give_value),
        };
        let (depth_limit, ticket_limit) = check_limits(
            self,
            profile_id,
            &counterparty.id,
            trust_level,
            &give_instances,
            &give_stacks,
            &receive_instances,
            &receive_stacks,
        )?;
        let fallback_cut = trust_slot(&self.rules.quiet_desk.cut_tiers_bps, trust_level, 400);
        let cut_bps = crate::progression::perks::quiet_cut_bps(self, profile_id, fallback_cut);
        let cut_cents =
            crate::valuation::mul_div_sat(give_fvm.saturating_add(receive_fvm), cut_bps, 10_000)
                .max(0);
        let counterparty_balance = self.venue_balance(&counterparty.actor_id, Wallet::Vault);
        if counterparty_topup > counterparty_balance {
            return Err(WorldError::QuietLimit(
                "counterparty liquidity is insufficient for this indication".to_string(),
            ));
        }
        let profile_balance = self.venue_balance(profile_id, Wallet::Vault);
        let (exposure_before, exposure_after) = estimate_exposure_after(
            self,
            profile_id,
            trust_level,
            counterparty.archetype.risk_points(),
            give_fvm.saturating_add(receive_fvm),
        );
        let leak_chance = leak_chance_bps(self, exposure_after, trust_level);
        let cost_pool = give_value
            .saturating_add(profile_topup)
            .saturating_add(cut_cents)
            .saturating_sub(counterparty_topup)
            .max(0);
        let expires_at_ms = self
            .world_time_ms
            .saturating_add(i64::try_from(self.rules.offer_expiry_ms).unwrap_or(43_200_000));
        let preview = QuietQuotePreview {
            counterparty_id: counterparty.id.clone(),
            label: counterparty.label.clone(),
            archetype: counterparty.archetype.as_str().to_string(),
            give_fvm_cents: give_fvm,
            receive_fvm_cents: receive_fvm,
            give_pct_bps: give_pct,
            receive_pct_bps: receive_pct,
            give_value_cents: give_value,
            receive_value_cents: receive_value,
            cut_bps,
            cut_cents,
            profile_topup_cents: profile_topup,
            counterparty_topup_cents: counterparty_topup,
            profile_required_vault_cents: profile_topup.saturating_add(cut_cents),
            profile_vault_balance_cents: profile_balance,
            counterparty_vault_balance_cents: counterparty_balance,
            cost_basis_pool_cents: cost_pool,
            decision: QuietDecision::Accept,
            counter_profile_topup_cents: None,
            exposure_before,
            exposure_after,
            leak_chance_bps: leak_chance,
            cooling_off: false,
            penalty_bps: exposure_state.penalty_bps,
            depth_limit_units: depth_limit,
            ticket_limit_units: ticket_limit,
            expires_at_ms,
            reason: None,
        };
        let plan = QuietPlan {
            counterparty,
            give_instances,
            give_stacks,
            receive_instances,
            receive_stacks,
            give_fvm_cents: give_fvm,
            receive_fvm_cents: receive_fvm,
            give_pct_bps: give_pct,
            receive_pct_bps: receive_pct,
            give_value_cents: give_value,
            receive_value_cents: receive_value,
            cut_bps,
            cut_cents,
            profile_topup_cents: profile_topup,
            counterparty_topup_cents: counterparty_topup,
            decision: QuietDecision::Accept,
            counter_profile_topup_cents: None,
            reason: None,
            preview,
            indication_id: Some(indication.id.clone()),
        };
        Ok((plan, indication))
    }
}
