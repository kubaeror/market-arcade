//! Credit tick: deterministic interest accrual, margin call grace workflow,
//! cure notifications and automatic liquidation.

use crate::world::World;

impl World {
    fn credit_notify_margin(
        &mut self,
        actor_id: &str,
        kind: &str,
        title: &str,
        message: &str,
        now_ms: i64,
    ) {
        let world_time_ms = self.world_time_ms;
        if let Some(profile) = self.profile_mut(actor_id) {
            profile.push_notification(now_ms, world_time_ms, kind, title, message);
        }
    }

    /// Credit tick hook. Idempotent per tick index.
    #[allow(clippy::too_many_lines)]
    pub fn on_credit_tick(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.credit.last_tick_index == Some(tick_index) {
            return;
        }
        self.credit.last_tick_index = Some(tick_index);
        let mut affected_profiles: std::collections::BTreeSet<String> =
            std::collections::BTreeSet::new();
        self.credit_ensure_house_budget();
        let actors: Vec<String> = self
            .credit
            .accounts
            .iter()
            .filter(|(_, account)| account.loan.is_some())
            .map(|(actor, _)| actor.clone())
            .collect();
        let config = self.rules.credit.clone();
        let margin_ltv = i64::try_from(config.margin_call_ltv_bps).unwrap_or(6_500);
        let liquidation_ltv = i64::try_from(config.liquidation_ltv_bps).unwrap_or(8_000);
        let grace_ms = i64::try_from(config.grace_period_ms).unwrap_or(21_600_000);
        for actor_id in actors {
            self.credit_accrue_actor(&actor_id, tick_end_ms);
            let Some(account) = self.credit.accounts.get(&actor_id).cloned() else {
                continue;
            };
            let Some(loan) = account.loan.clone() else {
                continue;
            };
            let debt = loan.debt_cents();
            if debt <= 0 {
                continue;
            }
            let (collateral, _) = self.credit_account_collateral_values(&actor_id);
            let ltv = Self::credit_ltv_bps(debt, collateral);
            if ltv >= liquidation_ltv {
                if loan.margin_called_at_ms.is_none() {
                    let deadline = tick_end_ms.saturating_add(grace_ms);
                    if let Some(stored) = self
                        .credit
                        .accounts
                        .get_mut(&actor_id)
                        .and_then(|a| a.loan.as_mut())
                    {
                        stored.margin_called_at_ms = Some(tick_end_ms);
                        stored.margin_deadline_ms = Some(deadline);
                    }
                    let acc = self.credit_account_mut(&actor_id);
                    let id = acc.next_history_id;
                    acc.next_history_id = id.saturating_add(1);
                    acc.history.push(super::state::CreditHistoryEntry {
                        id,
                        at_ms: tick_end_ms,
                        kind: "margin_call".to_string(),
                        amount_cents: debt,
                        ltv_bps: ltv,
                        loan_id: Some(loan.id.clone()),
                        note: format!(
                            "Immediate margin call at LTV {ltv} bps (liquidation threshold {liquidation_ltv} bps); liquidation desk engaged."
                        ),
                    });
                    self.credit_notify_margin(
                        &actor_id,
                        "margin_call",
                        "Margin call",
                        &format!(
                            "LTV {ltv} bps breached liquidation threshold {liquidation_ltv} bps; collateral will be liquidated."
                        ),
                        tick_end_ms,
                    );
                }
                affected_profiles.insert(actor_id.clone());
                self.credit_liquidate_actor(&actor_id, tick_end_ms);
                continue;
            }
            if ltv >= margin_ltv {
                let existing_deadline = loan.margin_deadline_ms;
                match existing_deadline {
                    None => {
                        let deadline = tick_end_ms.saturating_add(grace_ms);
                        if let Some(stored) = self
                            .credit
                            .accounts
                            .get_mut(&actor_id)
                            .and_then(|a| a.loan.as_mut())
                        {
                            stored.margin_called_at_ms = Some(tick_end_ms);
                            stored.margin_deadline_ms = Some(deadline);
                        }
                        let acc = self.credit_account_mut(&actor_id);
                        let id = acc.next_history_id;
                        acc.next_history_id = id.saturating_add(1);
                        acc.history.push(super::state::CreditHistoryEntry {
                            id,
                            at_ms: tick_end_ms,
                            kind: "margin_call".to_string(),
                            amount_cents: debt,
                            ltv_bps: ltv,
                            loan_id: Some(loan.id.clone()),
                            note: format!("Margin call at LTV {ltv} bps; grace until {deadline}"),
                        });
                        self.credit_notify_margin(
                            &actor_id,
                            "margin_call",
                            "Margin call",
                            &format!(
                                "LTV {ltv} bps reached margin-call threshold {margin_ltv} bps. Add collateral or repay before game time {deadline}."
                            ),
                            tick_end_ms,
                        );
                        affected_profiles.insert(actor_id.clone());
                    }
                    Some(deadline) if tick_end_ms >= deadline => {
                        affected_profiles.insert(actor_id.clone());
                        self.credit_liquidate_actor(&actor_id, tick_end_ms);
                    }
                    Some(_) => {}
                }
            } else if loan.margin_called_at_ms.is_some() {
                // Cured: LTV fell back below the margin-call threshold.
                if let Some(stored) = self
                    .credit
                    .accounts
                    .get_mut(&actor_id)
                    .and_then(|a| a.loan.as_mut())
                {
                    stored.margin_called_at_ms = None;
                    stored.margin_deadline_ms = None;
                }
                let acc = self.credit_account_mut(&actor_id);
                let id = acc.next_history_id;
                acc.next_history_id = id.saturating_add(1);
                acc.history.push(super::state::CreditHistoryEntry {
                    id,
                    at_ms: tick_end_ms,
                    kind: "margin_cure".to_string(),
                    amount_cents: debt,
                    ltv_bps: ltv,
                    loan_id: Some(loan.id.clone()),
                    note: format!("Margin call cured at LTV {ltv} bps"),
                });
                self.credit_notify_margin(
                    &actor_id,
                    "margin_cured",
                    "Margin call cured",
                    &format!("LTV recovered to {ltv} bps; grace period cleared."),
                    tick_end_ms,
                );
                affected_profiles.insert(actor_id.clone());
            }
        }
        if let Some(profile_id) = self
            .active_session
            .as_ref()
            .map(|session| session.profile_id.clone())
        {
            affected_profiles.insert(profile_id);
        }
        for profile_id in affected_profiles {
            if self.profile(&profile_id).is_some() {
                self.refresh_prediction_marks_for(&profile_id);
            }
        }
        self.on_interbank_tick(tick_end_ms);
        self.on_insurance_tick(tick_end_ms);
    }
}
