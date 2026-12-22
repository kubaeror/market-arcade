//! Bounded Exchange offer inbox notifications and journal entries.

use super::super::state::ExchangeOffer;

impl crate::world::World {
    /// Pushes one bounded `exchange_offer_received` notification (and journal
    /// entry) to the recipient profile. Idempotent per offer id.
    pub(in crate::exchange) fn notify_exchange_offer_received(
        &mut self,
        recipient_id: &str,
        offer: &ExchangeOffer,
        counterpart_label: &str,
        at_ms: i64,
    ) {
        let world_time_ms = self.world_time_ms;
        let Some(profile) = self.profile_mut(recipient_id) else {
            return;
        };
        let marker = format!("offer {}", offer.id);
        if profile
            .notifications
            .iter()
            .rev()
            .take(20)
            .any(|note| note.kind == "exchange_offer_received" && note.message.contains(&marker))
        {
            return;
        }
        profile.push_notification(
            at_ms,
            world_time_ms,
            "exchange_offer_received",
            "New Exchange offer",
            &format!(
                "Incoming {marker} from {counterpart_label} awaits your decision; it expires at game time {}.",
                crate::world_events::calendar::format_time_ms(offer.expires_at_ms)
            ),
        );
        profile.push_journal(
            at_ms,
            world_time_ms,
            "exchange_offer_received",
            &format!("New incoming Exchange {marker}"),
        );
    }
}
