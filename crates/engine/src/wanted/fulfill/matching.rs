//! Deterministic bot fulfillment selection and request construction.

use super::super::state::{WantedFulfillRequest, WantedFulfillResult, WantedStatus};
use crate::error::WorldError;
use crate::venues::StackLine;

impl crate::world::World {
    /// Deterministic bot fulfillment hook (Task 11 calls): picks matching
    /// inventory from `actor_id` and fulfills the ad automatically.
    ///
    /// # Errors
    ///
    /// Returns structured ad/criteria/items errors (for example
    /// `wanted_no_match` when the actor has no matching units).
    pub fn bot_fulfill_wanted_ad(
        &mut self,
        ad_id: &str,
        actor_id: &str,
        now_ms: i64,
    ) -> Result<WantedFulfillResult, WorldError> {
        self.ensure_actor_can_act(actor_id)?;
        let ad = self
            .wanted
            .ads
            .get(ad_id)
            .cloned()
            .ok_or(WorldError::WantedAdNotFound)?;
        if ad.status != WantedStatus::Open {
            return Err(WorldError::WantedAdClosed);
        }
        if ad.poster_id == actor_id || ad.poster_profile_id.as_deref() == Some(actor_id) {
            return Err(WorldError::InvalidWantedAd(
                "cannot fulfill your own wanted ad".to_string(),
            ));
        }
        let matches = self.wanted_matches_for_profile(actor_id, &ad);
        let available: u64 = matches.iter().map(|item| item.qty).sum();
        if available == 0 {
            return Err(WorldError::WantedNoMatch);
        }
        let needed = if ad.partial_fill {
            ad.remaining.min(available)
        } else {
            if available < ad.remaining {
                return Err(WorldError::WantedNoMatch);
            }
            ad.remaining
        };
        let mut left = needed;
        let mut instance_ids = Vec::new();
        let mut stacks = Vec::new();
        for item in matches {
            if left == 0 {
                break;
            }
            match item.kind.as_str() {
                "instance" => {
                    if let Some(id) = item.instance_id {
                        instance_ids.push(id);
                        left -= 1;
                    }
                }
                "stack" => {
                    let take = left.min(item.qty);
                    if take > 0 {
                        stacks.push(StackLine {
                            sku: item.sku,
                            qty: take,
                        });
                        left -= take;
                    }
                }
                _ => {}
            }
        }
        if left > 0 {
            return Err(WorldError::WantedNoMatch);
        }
        let request = WantedFulfillRequest {
            instance_ids,
            stacks,
        };
        self.fulfill_wanted_ad_as(actor_id, ad_id, &request, now_ms)
    }
}
