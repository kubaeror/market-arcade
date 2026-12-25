//! Server-persisted per-profile Trade favorites (SKU stars).

use serde::{Deserialize, Serialize};

use crate::error::WorldError;

/// Favorite toggle result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeFavoriteToggleResult {
    /// SKU toggled.
    pub sku: String,
    /// Whether the SKU is now favorited.
    pub favorite: bool,
    /// Sorted favorite SKUs.
    pub items: Vec<String>,
}

impl crate::world::World {
    /// Returns sorted Trade favorite SKUs for a profile.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] for unknown profiles.
    pub fn profile_trade_favorites(&self, profile_id: &str) -> Result<Vec<String>, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        Ok(profile
            .trade_favorites
            .iter()
            .filter(|sku| self.is_sku_tradable(sku))
            .cloned()
            .collect())
    }

    /// Toggles or explicitly sets a SKU in a profile's Trade favorites.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown catalog SKUs or
    /// [`WorldError::ProfileNotFound`] for unknown profiles.
    pub fn set_trade_favorite(
        &mut self,
        profile_id: &str,
        sku: &str,
        favorite: Option<bool>,
    ) -> Result<TradeFavoriteToggleResult, WorldError> {
        if self.catalog.sku(sku).is_none() {
            return Err(WorldError::InvalidSku(sku.to_string()));
        }
        let currently = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?
            .trade_favorites
            .contains(sku);
        let desired = favorite.unwrap_or(!currently);
        if desired {
            self.ensure_sku_tradable(sku)?;
        }
        let profile = self
            .profile_mut(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if desired {
            profile.trade_favorites.insert(sku.to_string());
        } else {
            profile.trade_favorites.remove(sku);
        }
        let items: Vec<String> = profile.trade_favorites.iter().cloned().collect();
        self.record_profile_action(profile_id, "trade_favorite");
        self.revision = self.revision.saturating_add(1);
        Ok(TradeFavoriteToggleResult {
            sku: sku.to_string(),
            favorite: desired,
            items,
        })
    }
}
