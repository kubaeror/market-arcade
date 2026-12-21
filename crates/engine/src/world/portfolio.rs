//! Portfolio history snapshots and notification read state helpers.

use crate::error::WorldError;
use crate::profile::NetWorthPoint;

impl crate::world::World {
    /// Inventory cost basis in cents for `profile_id`.
    #[must_use]
    pub fn profile_inventory_cost_basis(&self, profile_id: &str) -> i64 {
        self.offline_profile_inventory_cost_basis(profile_id)
    }

    /// Lifetime realized P&L in cents for `profile_id`.
    #[must_use]
    pub fn profile_realized_pnl_cents(&self, profile_id: &str) -> i64 {
        self.player_progression(profile_id)
            .map_or(0, |state| state.stats.realized_profit_cents)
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
            if let Some(profile) = self.profile_mut(&profile_id) {
                profile.record_net_worth_point(now_ms, realized);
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
