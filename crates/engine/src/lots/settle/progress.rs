//! Lot settlement progress and XP hooks.

use super::super::state::{Lot, LotKind};

impl crate::world::World {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_lot_settlement_progress(
        &mut self,
        lot: &Lot,
        buyer_id: &str,
        hammer_cents: i64,
        seller_proceeds: i64,
        lot_basis_cents: i64,
        lot_sources: &mut Vec<String>,
        now_ms: i64,
    ) {
        use crate::progression::events::ProgressEvent;
        use domain::enums::ObjectiveKind;
        let (source, venue_key) = match lot.kind {
            LotKind::BundleBuyNow => ("lot", "bundle"),
            LotKind::CollectorAuction => ("auction", "auction"),
            LotKind::Liquidation => ("liquidation", "liquidation"),
        };
        let first_sku = lot.items.first().map(|item| item.sku.clone());
        let mut buy = ProgressEvent::new(ObjectiveKind::LotBuy, 1);
        buy.sku.clone_from(&first_sku);
        buy.venue = Some(venue_key.to_string());
        buy.source = Some(source.to_string());
        buy.value_cents = hammer_cents;
        buy.at_ms = Some(now_ms);
        self.record_progress_event(buyer_id, buy);
        if lot.kind != LotKind::BundleBuyNow {
            let mut win = ProgressEvent::new(ObjectiveKind::AuctionWin, 1);
            win.sku = first_sku;
            win.venue = Some(venue_key.to_string());
            win.source = Some(source.to_string());
            win.value_cents = hammer_cents;
            win.at_ms = Some(now_ms);
            self.record_progress_event(buyer_id, win);
        }
        if self.profile(&lot.owner_id).is_some() {
            if lot_sources.is_empty() {
                lot_sources.push(source.to_string());
            }
            let seller_realized = seller_proceeds.saturating_sub(lot_basis_cents);
            let mut profit = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
            profit.venue = Some(venue_key.to_string());
            profit.source = lot_sources.first().cloned();
            profit.sources.clone_from(&*lot_sources);
            profit.realized_cents = seller_realized;
            profit.at_ms = Some(now_ms);
            self.record_progress_event(&lot.owner_id, profit);
            let mut count = ProgressEvent::new(ObjectiveKind::TradeCount, 1);
            count.venue = Some(venue_key.to_string());
            count.source = Some(source.to_string());
            count.value_cents = hammer_cents;
            count.at_ms = Some(now_ms);
            self.record_progress_event(&lot.owner_id, count);
            let mut volume = ProgressEvent::new(ObjectiveKind::TradeVolume, 1);
            volume.venue = Some(venue_key.to_string());
            volume.source = Some(source.to_string());
            volume.value_cents = hammer_cents;
            volume.at_ms = Some(now_ms);
            self.record_progress_event(&lot.owner_id, volume);
        }
    }
}
