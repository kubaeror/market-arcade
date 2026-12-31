use std::collections::BTreeSet;

use crate::world::World;

use super::super::MAX_CAMPAIGN_RECORDS;
use super::super::rotate::{CampaignLeftIndex, campaign_state_with_left};

impl World {
    pub(in crate::vault::campaigns) fn prune_campaign_records(
        &mut self,
        index: &mut CampaignLeftIndex,
    ) {
        let now = self.world_time_ms;
        let mut removed_any = false;
        while self.vault.promo_campaigns.len() > MAX_CAMPAIGN_RECORDS {
            let oldest_ended = self
                .vault
                .promo_campaigns
                .iter()
                .enumerate()
                .filter(|(_, campaign)| {
                    campaign_state_with_left(campaign, now, index.left(&campaign.id)) == "ended"
                })
                .min_by_key(|(_, campaign)| (campaign.ends_at_ms, campaign.id.clone()))
                .map(|(index, _)| index);
            let remove_index = oldest_ended.unwrap_or(0);
            let removed = self.vault.promo_campaigns.remove(remove_index);
            self.vault
                .promos
                .retain(|promo| promo.campaign_id.as_deref() != Some(removed.id.as_str()));
            index.remove_campaign(&removed.id);
            removed_any = true;
        }
        if removed_any {
            index.rebuild(self);
        }
        // Bound the start-notification idempotency set to retained campaigns.
        let retained: BTreeSet<String> = self
            .vault
            .promo_campaigns
            .iter()
            .map(|campaign| campaign.id.clone())
            .collect();
        self.world_events
            .campaign_start_notified
            .retain(|id| retained.contains(id));
    }

    /// Ends a campaign early (used only to make room for a boom tie-in or the
    /// hard hero/global promo caps) and shortens its live promo windows.
    pub(in crate::vault::campaigns) fn end_campaign_early(
        &mut self,
        campaign_id: &str,
        now_ms: i64,
    ) {
        if let Some(campaign) = self
            .vault
            .promo_campaigns
            .iter_mut()
            .find(|campaign| campaign.id == campaign_id)
            && campaign.ended_early_ms.is_none()
        {
            campaign.ended_early_ms = Some(now_ms);
        }
        let mut updated = Vec::new();
        for promo in &mut self.vault.promos {
            if promo.campaign_id.as_deref() == Some(campaign_id) {
                promo.end_at_ms = promo.end_at_ms.min(now_ms);
                updated.push(promo.clone());
            }
        }
        for promo in updated {
            self.record_promo_overhang(&promo);
        }
    }
}
