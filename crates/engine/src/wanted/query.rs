//! Wanted Board queries: public detail with viewer match metadata and filters.

use super::state::WantedAdView;
use super::state::WantedStatus;
use crate::error::WorldError;
use crate::venues::StackLine;

impl crate::world::World {
    fn wanted_ad_view(
        &self,
        ad: &super::state::WantedAd,
        match_units: u64,
        for_you: bool,
    ) -> WantedAdView {
        WantedAdView {
            ad: ad.clone(),
            sku_display_name: ad
                .criteria
                .sku
                .as_deref()
                .and_then(|sku| self.catalog.display_name_for_sku(sku)),
            base_display_name: ad
                .criteria
                .base_id
                .as_deref()
                .and_then(|base| self.catalog.display_name_for_sku(base)),
            required_sticker_display_name: ad
                .criteria
                .required_sticker_sku
                .as_deref()
                .and_then(|sku| self.catalog.display_name_for_sku(sku)),
            match_units,
            for_you,
        }
    }

    ///
    /// # Errors
    ///
    /// Returns `wanted_ad_not_found` for unknown ids.
    pub fn wanted_ad(&self, viewer: Option<&str>, ad_id: &str) -> Result<WantedAdView, WorldError> {
        let ad = self
            .wanted
            .ads
            .get(ad_id)
            .ok_or(WorldError::WantedAdNotFound)?;
        if ad.status == WantedStatus::Open && self.wanted_ad_targets_non_tradable(ad) {
            return Err(WorldError::WantedAdNotFound);
        }
        let match_units = viewer.map_or(0, |profile_id| {
            self.wanted_matches_for_profile(profile_id, ad)
                .into_iter()
                .map(|item| item.qty)
                .sum()
        });
        let for_you = match_units > 0
            && ad.status == WantedStatus::Open
            && ad.poster_profile_id.as_deref() != viewer;
        Ok(self.wanted_ad_view(ad, match_units, for_you))
    }

    /// Lists Wanted ads with filters and viewer match counts.
    ///
    /// # Errors
    ///
    /// Returns structured errors for invalid status filters.
    pub fn wanted_ads(
        &self,
        viewer: Option<&str>,
        filter: &WantedFilter,
    ) -> Result<Vec<WantedAdView>, WorldError> {
        if let Some(status) = &filter.status
            && !matches!(
                status.as_str(),
                "open" | "filled" | "cancelled" | "expired" | "all"
            )
        {
            return Err(WorldError::InvalidWantedAd(format!(
                "unknown status filter `{status}`"
            )));
        }
        let mut views = Vec::new();
        for ad in self.wanted.ads.values() {
            // Hide only open legacy ads that target non-tradables; terminal
            // fills/cancelled/expired history stays visible.
            if ad.status == WantedStatus::Open && self.wanted_ad_targets_non_tradable(ad) {
                continue;
            }
            if let Some(status) = &filter.status
                && status != "all"
                && ad.status.as_str() != status
            {
                continue;
            }
            if let Some(sku) = &filter.sku
                && ad.criteria.sku.as_deref() != Some(sku.as_str())
            {
                continue;
            }
            if let Some(base) = &filter.base_id
                && ad.criteria.base_id.as_deref() != Some(base.as_str())
            {
                continue;
            }
            if let Some(poster) = &filter.poster
                && ad.poster_kind != *poster
                && ad.poster_id != *poster
            {
                continue;
            }
            if filter.mine {
                let Some(viewer) = viewer else {
                    return Ok(Vec::new());
                };
                if ad.poster_profile_id.as_deref() != Some(viewer) {
                    continue;
                }
            }
            let match_units = viewer.map_or(0, |profile_id| {
                self.wanted_matches_for_profile(profile_id, ad)
                    .into_iter()
                    .map(|item| item.qty)
                    .sum()
            });
            let for_you = match_units > 0
                && ad.status == WantedStatus::Open
                && ad.poster_profile_id.as_deref() != viewer;
            if filter.for_you && !for_you {
                continue;
            }
            views.push(self.wanted_ad_view(ad, match_units, for_you));
        }
        views.sort_by(|a, b| {
            b.ad.created_at_ms
                .cmp(&a.ad.created_at_ms)
                .then_with(|| b.ad.id.cmp(&a.ad.id))
        });
        Ok(views)
    }
}

/// Filters for Wanted Board queries.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WantedFilter {
    /// Status key (`open`, `filled`, `cancelled`, `expired`, `all`).
    pub status: Option<String>,
    /// Exact wanted SKU.
    pub sku: Option<String>,
    /// Wanted base item id.
    pub base_id: Option<String>,
    /// Poster kind or exact poster id.
    pub poster: Option<String>,
    /// Only ads the viewer can fulfill.
    pub for_you: bool,
    /// Only the viewer's own ads.
    pub mine: bool,
}

/// Helper used by bots and tests to build a stack line.
#[must_use]
pub fn stack_line(sku: &str, qty: u64) -> StackLine {
    StackLine {
        sku: sku.to_string(),
        qty,
    }
}
