#![allow(clippy::wildcard_imports)]

//! Per-profile SKU watchlist state (Task 6 R8; price alerts arrive in Task 11).

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::profile::PriceAlert;

/// Maximum user-set price alert targets per profile (matches tick scan cap).
pub const MAX_PRICE_ALERTS_PER_PROFILE: usize = 60;

/// Watchlist toggle result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchlistToggleResult {
    /// SKU toggled.
    pub sku: String,
    /// Whether the SKU is now watched.
    pub watched: bool,
    /// Sorted watched SKUs.
    pub items: Vec<String>,
}

impl crate::world::World {
    /// Returns a sorted list of watched SKUs for a profile.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] for unknown profiles.
    pub fn profile_watchlist(&self, profile_id: &str) -> Result<Vec<String>, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        Ok(profile.watchlist.iter().cloned().collect())
    }

    /// Toggles or explicitly sets a SKU on the profile watchlist.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs or
    /// [`WorldError::ProfileNotFound`] for unknown profiles.
    pub fn set_profile_watchlist(
        &mut self,
        profile_id: &str,
        sku: &str,
        watched: Option<bool>,
    ) -> Result<WatchlistToggleResult, WorldError> {
        if !self.market.seeds.contains_key(sku) {
            return Err(WorldError::InvalidSku(sku.to_string()));
        }
        let profile = self
            .profile_mut(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        let desired = watched.unwrap_or_else(|| !profile.watchlist.contains(sku));
        if desired {
            profile.watchlist.insert(sku.to_string());
        } else {
            profile.watchlist.remove(sku);
        }
        let items: Vec<String> = profile.watchlist.iter().cloned().collect();
        self.record_profile_action(profile_id, "watchlist");
        self.revision = self.revision.saturating_add(1);
        Ok(WatchlistToggleResult {
            sku: sku.to_string(),
            watched: desired,
            items,
        })
    }

    /// Lists user-set price alert rules sorted by SKU.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] for unknown profiles.
    pub fn profile_price_alerts(&self, profile_id: &str) -> Result<Vec<PriceAlert>, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        Ok(profile.price_alerts.values().cloned().collect())
    }

    /// Creates or replaces a user-set price alert for `sku`. At least one of
    /// `above_cents` / `below_cents` must be positive; when both are provided
    /// `above_cents` must be strictly greater than `below_cents`. Setting an
    /// alert also adds the SKU to the profile watchlist.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`], [`WorldError::InvalidPrice`] or
    /// [`WorldError::ProfileNotFound`].
    pub fn set_price_alert(
        &mut self,
        profile_id: &str,
        sku: &str,
        above_cents: Option<i64>,
        below_cents: Option<i64>,
    ) -> Result<PriceAlert, WorldError> {
        if !self.market.seeds.contains_key(sku) {
            return Err(WorldError::InvalidSku(sku.to_string()));
        }
        if above_cents.is_none() && below_cents.is_none() {
            return Err(WorldError::InvalidPrice(
                "set at least one of above_cents or below_cents".to_string(),
            ));
        }
        for value in [above_cents, below_cents].into_iter().flatten() {
            if value <= 0 || value > 100_000_000_000 {
                return Err(WorldError::InvalidPrice(
                    "price alert thresholds must be positive bounded cents".to_string(),
                ));
            }
        }
        if let (Some(above), Some(below)) = (above_cents, below_cents)
            && above <= below
        {
            return Err(WorldError::InvalidPrice(
                "above_cents must be greater than below_cents".to_string(),
            ));
        }
        let already_present = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?
            .price_alerts
            .contains_key(sku);
        if !already_present
            && self
                .profile(profile_id)
                .ok_or(WorldError::ProfileNotFound)?
                .price_alerts
                .len()
                >= MAX_PRICE_ALERTS_PER_PROFILE
        {
            return Err(WorldError::InvalidPrice(format!(
                "at most {MAX_PRICE_ALERTS_PER_PROFILE} price alerts per profile"
            )));
        }
        let alert = PriceAlert {
            sku: sku.to_string(),
            above_cents,
            below_cents,
            above_triggered: false,
            below_triggered: false,
        };
        let profile = self
            .profile_mut(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        profile.price_alerts.insert(sku.to_string(), alert.clone());
        profile.watchlist.insert(sku.to_string());
        self.record_profile_action(profile_id, "price_alert");
        self.revision = self.revision.saturating_add(1);
        Ok(alert)
    }

    /// Removes a user-set price alert for `sku` (the watchlist entry stays).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] for unknown profiles.
    pub fn remove_price_alert(
        &mut self,
        profile_id: &str,
        sku: &str,
    ) -> Result<Vec<PriceAlert>, WorldError> {
        let profile = self
            .profile_mut(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        let removed = profile.price_alerts.remove(sku).is_some();
        let items: Vec<PriceAlert> = profile.price_alerts.values().cloned().collect();
        if removed {
            self.revision = self.revision.saturating_add(1);
        }
        Ok(items)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watchlist_toggle_serializes() {
        let result = WatchlistToggleResult {
            sku: "sku".to_string(),
            watched: true,
            items: vec!["sku".to_string()],
        };
        let json = serde_json::to_string(&result).unwrap();
        assert!(json.contains("watched"));
    }
}
