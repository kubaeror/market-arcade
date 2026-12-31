use crate::world::World;

impl World {
    /// Deterministic interbank tick hook: accrues interest and triggers
    /// bounded liquidation on due/liquidation-LTV loans. Idempotent per tick.
    pub fn on_interbank_tick(&mut self, tick_end_ms: i64) {
        if !self.interbank_risk_config().enabled {
            return;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.credit.interbank.last_tick_index == Some(tick_index) {
            return;
        }
        self.credit.interbank.last_tick_index = Some(tick_index);
        let liquidation_ltv =
            i64::try_from(self.rules.credit.interbank.liquidation_ltv_bps).unwrap_or(8_000);
        let mut ids: Vec<String> = self
            .credit
            .interbank
            .loans
            .values()
            .filter(|loan| loan.is_active())
            .map(|loan| loan.id.clone())
            .collect();
        ids.sort();
        for loan_id in ids {
            let at = tick_end_ms.max(self.world_time_ms);
            self.accrue_interbank_loan_to(&loan_id, at);
            let Some(loan) = self.credit.interbank.loans.get(&loan_id).cloned() else {
                continue;
            };
            if !loan.is_active() {
                continue;
            }
            let has_collateral =
                !loan.collateral_instances.is_empty() || !loan.collateral_stacks.is_empty();
            let (collateral_value, _) = self.interbank_loan_collateral_value(&loan);
            let ltv_breached = has_collateral
                && collateral_value > 0
                && loan.debt_cents() > 0
                && Self::credit_ltv_bps(loan.debt_cents(), collateral_value) >= liquidation_ltv;
            let due = loan.due_at_ms <= at;
            if due || ltv_breached {
                // Unsecured credit lines have no LTV trigger and run to
                // maturity; secured loans liquidate on collateral LTV breach.
                self.liquidate_interbank_loan(&loan_id, at);
            }
        }
    }

    /// Settles an actor's interbank obligations before retirement/bankruptcy:
    /// cancels active offers and liquidates active loans where the actor is
    /// borrower or lender, preserving conservation and supply ownership.
    /// Safe to call from T29 lifecycle hooks; no-op while disabled.
    pub fn settle_interbank_for_actor(&mut self, actor_id: &str, now_ms: i64) {
        if !self.interbank_risk_config().enabled {
            return;
        }
        for offer in self.credit.interbank.offers.values_mut() {
            if offer.lender_actor == actor_id {
                offer.active = false;
            }
        }
        let mut loan_ids: Vec<String> = self
            .credit
            .interbank
            .loans
            .values()
            .filter(|loan| {
                loan.is_active()
                    && (loan.borrower_actor == actor_id || loan.lender_actor == actor_id)
            })
            .map(|loan| loan.id.clone())
            .collect();
        loan_ids.sort();
        for loan_id in loan_ids {
            self.liquidate_interbank_loan(&loan_id, now_ms);
        }
    }
}
