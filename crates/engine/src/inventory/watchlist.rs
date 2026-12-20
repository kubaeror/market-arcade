#![allow(clippy::wildcard_imports)]

//! Per-profile SKU watchlist state (Task 6 R8; price alerts arrive in Task 11).

use serde::{Deserialize, Serialize};

use crate::error::WorldError;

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
