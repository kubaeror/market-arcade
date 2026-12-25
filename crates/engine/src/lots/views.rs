//! Lot House queries, gated views, watchers and my-lots/bids helpers.

use super::state::{Lot, LotFilter, LotKind};
use crate::WorldError;

impl crate::world::World {
    /// Lists lots with filters and liquidation preview gating.
    ///
    /// # Errors
    ///
    /// Returns structured filter errors.
    pub fn list_lots(
        &self,
        viewer: Option<&str>,
        filter: &LotFilter,
    ) -> Result<Vec<super::state::LotView>, WorldError> {
        let mut lots: Vec<Lot> = self
            .lots
            .lots
            .values()
            .filter(|lot| {
                filter.kind.as_deref().is_none_or(|kind| match kind {
                    "bundle" | "bundle_buy_now" => lot.kind == LotKind::BundleBuyNow,
                    "auction" | "collector_auction" => lot.kind == LotKind::CollectorAuction,
                    "liquidation" => lot.kind == LotKind::Liquidation,
                    _ => false,
                })
            })
            .filter(|lot| {
                filter
                    .status
                    .as_deref()
                    .is_none_or(|status| status == "all" || lot.status.as_str() == status)
            })
            .filter(|lot| {
                filter
                    .owner
                    .as_deref()
                    .is_none_or(|owner| lot.owner_profile_id.as_deref() == Some(owner))
            })
            .filter(|lot| {
                !filter.watching || viewer.is_some_and(|viewer| lot.watchers.contains(viewer))
            })
            .filter(|lot| !(lot.is_live() && self.lot_has_non_tradable(lot)))
            .filter(|lot| {
                filter.search.as_deref().is_none_or(|query| {
                    lot.title.to_lowercase().contains(query)
                        || lot.description.to_lowercase().contains(query)
                        || (self.can_preview_liquidation(viewer, lot)
                            && lot
                                .items
                                .iter()
                                .any(|item| item.sku.to_lowercase().contains(query)))
                })
            })
            .cloned()
            .collect();
        lots.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        Ok(lots
            .iter()
            .map(|lot| self.lot_view(lot, viewer, false))
            .collect())
    }

    /// Lot detail view (includes bid history).
    ///
    /// # Errors
    ///
    /// Returns `lot_not_found` for unknown ids.
    pub fn lot_detail(
        &self,
        viewer: Option<&str>,
        lot_id: &str,
    ) -> Result<super::state::LotView, WorldError> {
        let lot = self.lots.lots.get(lot_id).ok_or(WorldError::LotNotFound)?;
        if lot.is_live() && self.lot_has_non_tradable(lot) {
            return Err(WorldError::LotNotFound);
        }
        Ok(self.lot_view(lot, viewer, true))
    }

    /// Builds the public gated lot view.
    #[must_use]
    pub fn lot_view(
        &self,
        lot: &Lot,
        viewer: Option<&str>,
        include_bids: bool,
    ) -> super::state::LotView {
        let can_preview = self.can_preview_liquidation(viewer, lot);
        let preview_requires_trust = if lot.kind == LotKind::Liquidation {
            Some(self.liquidation_preview_requirement())
        } else {
            None
        };
        let bid_requires_trust = if lot.kind == LotKind::Liquidation {
            Some(self.liquidation_bid_requirement(lot))
        } else {
            None
        };
        let items = if can_preview {
            lot.items
                .iter()
                .map(|item| {
                    let fvm = if item.kind == "instance" {
                        self.venue_unit_fvm_cents(&item.sku, item.instance_id.as_deref())
                    } else {
                        self.venue_unit_fvm_cents(&item.sku, None)
                            .saturating_mul(i64::try_from(item.qty).unwrap_or(i64::MAX))
                    };
                    super::state::LotItemView {
                        kind: item.kind.clone(),
                        instance_id: item.instance_id.clone(),
                        sku: item.sku.clone(),
                        qty: item.qty,
                        fvm_cents: fvm,
                    }
                })
                .collect()
        } else {
            Vec::new()
        };
        let unit_count: u64 = lot.items.iter().map(|item| item.qty).sum();
        let min_next = if lot.kind == LotKind::BundleBuyNow {
            None
        } else {
            Some(self.lot_min_next_bid(lot))
        };
        super::state::LotView {
            id: lot.id.clone(),
            kind: lot.kind,
            status: lot.status,
            owner_id: lot.owner_id.clone(),
            owner_profile_id: lot.owner_profile_id.clone(),
            title: lot.title.clone(),
            description: lot.description.clone(),
            item_count: lot.items.len(),
            unit_count,
            items,
            preview_locked: !can_preview,
            preview_requires_trust,
            bid_requires_trust,
            can_preview,
            price_cents: lot.price_cents,
            start_price_cents: lot.start_price_cents,
            reserve_price_cents: if can_preview {
                lot.reserve_price_cents
            } else {
                None
            },
            buy_now_cents: lot.buy_now_cents,
            current_price_cents: lot.current_price_cents,
            min_increment_cents: lot.min_increment_cents,
            min_next_bid_cents: min_next,
            highest_bidder_id: lot.highest_bidder_id.clone(),
            highest_bid_cents: lot.highest_bid_cents,
            created_at_ms: lot.created_at_ms,
            end_at_ms: lot.end_at_ms,
            extensions: lot.extensions,
            bid_count: lot.bids.len(),
            bids: if include_bids {
                lot.bids.clone()
            } else {
                Vec::new()
            },
            watcher_count: lot.watchers.len(),
            watching: viewer.is_some_and(|viewer| lot.watchers.contains(viewer)),
            listing_fee_cents: lot.listing_fee_cents,
            source: lot.source.clone(),
            reason: lot.reason.clone(),
            settlement: if can_preview {
                lot.settlement.clone()
            } else {
                None
            },
            closed_at_ms: lot.closed_at_ms,
        }
    }

    /// Lots owned by a profile.
    #[must_use]
    pub fn lots_owned_by(&self, profile_id: &str) -> Vec<super::state::LotView> {
        let mut lots: Vec<&Lot> = self
            .lots
            .lots
            .values()
            .filter(|lot| lot.owner_profile_id.as_deref() == Some(profile_id))
            .filter(|lot| !(lot.is_live() && self.lot_has_non_tradable(lot)))
            .collect();
        lots.sort_by(|a, b| {
            b.created_at_ms
                .cmp(&a.created_at_ms)
                .then_with(|| b.id.cmp(&a.id))
        });
        lots.into_iter()
            .map(|lot| self.lot_view(lot, Some(profile_id), false))
            .collect()
    }

    /// Bids placed by a profile, newest first.
    #[must_use]
    pub fn bids_by_profile(&self, profile_id: &str) -> Vec<super::state::MyBidView> {
        let mut rows = Vec::new();
        for lot in self.lots.lots.values() {
            if lot.is_live() && self.lot_has_non_tradable(lot) {
                continue;
            }
            for bid in &lot.bids {
                if bid.bidder_id == profile_id {
                    rows.push(super::state::MyBidView {
                        lot_id: lot.id.clone(),
                        bid_id: bid.id.clone(),
                        amount_cents: bid.amount_cents,
                        status: bid.status,
                        at_ms: bid.at_ms,
                        kind: lot.kind,
                        title: lot.title.clone(),
                        lot_status: lot.status,
                        current_price_cents: lot.current_price_cents,
                        end_at_ms: lot.end_at_ms,
                    });
                }
            }
        }
        rows.sort_by(|a, b| b.at_ms.cmp(&a.at_ms).then_with(|| b.bid_id.cmp(&a.bid_id)));
        rows
    }

    /// Lots watched by a profile.
    #[must_use]
    pub fn lots_watched_by(&self, profile_id: &str) -> Vec<super::state::LotView> {
        let mut lots: Vec<&Lot> = self
            .lots
            .lots
            .values()
            .filter(|lot| lot.watchers.contains(profile_id))
            .filter(|lot| !(lot.is_live() && self.lot_has_non_tradable(lot)))
            .collect();
        lots.sort_by_key(|lot| std::cmp::Reverse(lot.created_at_ms));
        lots.into_iter()
            .map(|lot| self.lot_view(lot, Some(profile_id), false))
            .collect()
    }
}
