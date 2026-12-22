//! Wanted fulfillment progress, XP and contact trust hooks.

use super::super::state::WantedAd;

impl crate::world::World {
    pub(super) fn record_wanted_fill_progress(
        &mut self,
        seller_id: &str,
        ad: &WantedAd,
        payout: i64,
        realized_pnl_cents: i64,
        sold_sources: &mut Vec<String>,
        now_ms: i64,
    ) {
        use crate::progression::events::ProgressEvent;
        use domain::enums::ObjectiveKind;
        let contact_key = if ad.poster_kind == "contact" {
            ad.poster_id
                .strip_prefix(crate::venues::CONTACT_PREFIX)
                .map(str::to_string)
        } else {
            None
        };
        let mut fulfill = ProgressEvent::new(ObjectiveKind::WantedFulfill, 1);
        fulfill.sku.clone_from(&ad.criteria.sku);
        fulfill.venue = Some("wanted".to_string());
        fulfill.source = Some("wanted".to_string());
        fulfill.contact.clone_from(&contact_key);
        fulfill.value_cents = payout;
        fulfill.realized_cents = realized_pnl_cents;
        fulfill.at_ms = Some(now_ms);
        self.record_progress_event(seller_id, fulfill);
        let mut count = ProgressEvent::new(ObjectiveKind::TradeCount, 1);
        count.sku.clone_from(&ad.criteria.sku);
        count.venue = Some("wanted".to_string());
        count.source = Some("wanted".to_string());
        count.contact.clone_from(&contact_key);
        count.value_cents = payout;
        count.at_ms = Some(now_ms);
        self.record_progress_event(seller_id, count);
        let mut volume = ProgressEvent::new(ObjectiveKind::TradeVolume, 1);
        volume.sku.clone_from(&ad.criteria.sku);
        volume.venue = Some("wanted".to_string());
        volume.source = Some("wanted".to_string());
        volume.contact.clone_from(&contact_key);
        volume.value_cents = payout;
        volume.at_ms = Some(now_ms);
        self.record_progress_event(seller_id, volume);
        if sold_sources.is_empty() {
            sold_sources.push("wanted".to_string());
        }
        let mut profit = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
        profit.venue = Some("wanted".to_string());
        profit.source = sold_sources.first().cloned();
        profit.sources.clone_from(&*sold_sources);
        profit.realized_cents = realized_pnl_cents;
        profit.at_ms = Some(now_ms);
        self.record_progress_event(seller_id, profit);
        let _ = crate::progression::armory::earn_profile_xp(
            self,
            seller_id,
            "trade",
            crate::progression::armory::XP_VAULT_TRADE,
            now_ms,
        );
        if let Some(contact_raw) = contact_key
            && let Ok(contact) = domain::enums::ContactId::parse(&contact_raw)
        {
            crate::progression::contacts::grant_service_trust(
                self,
                seller_id,
                contact,
                crate::progression::contacts::TRUST_XP_WANTED_FULFILL,
                "wanted_fulfill",
                now_ms,
            );
        }
    }
}
