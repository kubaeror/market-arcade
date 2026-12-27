//! Portfolio history snapshots and notification read state helpers.

use crate::error::WorldError;
use crate::profile::NetWorthPoint;

impl crate::world::World {
    /// Inventory cost basis in cents for `profile_id`.
    #[must_use]
    pub fn profile_inventory_cost_basis(&self, profile_id: &str) -> i64 {
        self.offline_profile_inventory_cost_basis(profile_id)
    }

    /// Live [`crate::economy::AgentFinancials`] projection for `profile_id`.
    #[must_use]
    pub fn profile_financials(&self, profile_id: &str) -> Option<crate::economy::AgentFinancials> {
        self.profile(profile_id)?;
        self.agent_financials(profile_id)
    }

    /// Lifetime realized P&L in cents for `profile_id`.
    #[must_use]
    pub fn profile_realized_pnl_cents(&self, profile_id: &str) -> i64 {
        self.player_progression(profile_id)
            .map_or(0, |state| state.stats.realized_profit_cents)
    }

    /// Live integer FVM value of `profile_id`'s owned inventory (pure read,
    /// uses current market/FVM marks rather than the cached profile field).
    #[must_use]
    pub fn live_inventory_fvm_cents(&self, profile_id: &str) -> i64 {
        let mut total = 0i64;
        for instance in self
            .inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == profile_id)
        {
            total = total.saturating_add(crate::vault::instance_value_cents(self, instance));
        }
        for stack in self
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == profile_id && stack.qty > 0)
        {
            let unit = crate::vault::stack_unit_value_cents(self, &stack.sku);
            let qty = i64::try_from(stack.qty).unwrap_or(i64::MAX);
            total = total.saturating_add(unit.saturating_mul(qty));
        }
        total
    }

    /// Live mark-to-market value of `profile_id`'s open prediction positions.
    #[must_use]
    pub fn live_prediction_value_cents(&self, profile_id: &str) -> i64 {
        self.prediction_position_value_cents(profile_id)
    }

    /// Live net worth in cents using fresh inventory and prediction marks.
    #[must_use]
    pub fn live_profile_net_worth_cents(&self, profile_id: &str) -> Option<i64> {
        let profile = self.profile(profile_id)?;
        let inventory = self.live_inventory_fvm_cents(profile_id);
        let prediction = self.live_prediction_value_cents(profile_id);
        Some(
            [
                profile.balances.market_cents,
                profile.balances.vault_cents,
                profile.escrow.market_cents,
                profile.escrow.vault_cents,
                inventory,
                prediction,
                profile.debt_cents.saturating_neg(),
            ]
            .into_iter()
            .fold(0i64, i64::saturating_add),
        )
    }

    /// Live unrealized inventory P&L in cents (fresh inventory FVM − cost basis).
    #[must_use]
    pub fn live_unrealized_pnl_cents(&self, profile_id: &str) -> Option<i64> {
        self.profile(profile_id)?;
        let inventory = self.live_inventory_fvm_cents(profile_id);
        Some(inventory.saturating_sub(self.profile_inventory_cost_basis(profile_id)))
    }

    /// Records a bounded net-worth history sample for every non-retired
    /// profile at a game day boundary.
    pub fn record_portfolio_day_history(&mut self, now_ms: i64) {
        let ids: Vec<String> = self
            .profiles
            .iter()
            .filter(|profile| !profile.retired)
            .map(|profile| profile.id.clone())
            .collect();
        for profile_id in ids {
            let realized = self.profile_realized_pnl_cents(&profile_id);
            let inventory = self.live_inventory_fvm_cents(&profile_id);
            let prediction = self.live_prediction_value_cents(&profile_id);
            if let Some(profile) = self.profile_mut(&profile_id) {
                profile.record_net_worth_point(now_ms, realized, inventory, prediction);
            }
        }
    }

    /// Bounded portfolio history for `profile_id`, oldest-first (last `limit`).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] for an unknown profile.
    pub fn portfolio_history(
        &self,
        profile_id: &str,
        limit: usize,
    ) -> Result<Vec<NetWorthPoint>, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        let limit = limit.clamp(1, crate::profile::MAX_NET_WORTH_HISTORY);
        let start = profile.net_worth_history.len().saturating_sub(limit);
        Ok(profile.net_worth_history[start..].to_vec())
    }

    /// Marks notifications read for `profile_id` and returns
    /// `(marked_read, unread_count)`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] for an unknown profile.
    pub fn mark_notifications_read(
        &mut self,
        profile_id: &str,
        all: bool,
        ids: &[u64],
        now_ms: i64,
    ) -> Result<(u64, usize), WorldError> {
        let profile = self
            .profile_mut(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        let marked = profile.mark_notifications_read(all, ids, now_ms);
        let unread = profile.unread_notification_count();
        if marked > 0 {
            self.revision = self.revision.saturating_add(1);
        }
        Ok((marked, unread))
    }
}
