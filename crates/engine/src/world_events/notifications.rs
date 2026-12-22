//! World-driven profile notifications (event, boom and promo starts).
//! Bounded by the per-profile notification cap and safe on legacy hydration:
//! callers suppress seed-only hydration paths so old snapshots never burst.

use crate::world::World;

/// Start-notification idempotency namespace. Each world event, boom and promo
/// campaign is announced at most once, keyed by its own id rather than by
/// kind/day, so distinct same-day starts still reach profiles while repeated
/// processing of the same start cannot duplicate alerts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum StartNotifyScope {
    Event,
    Boom,
    Campaign,
}

impl World {
    /// Pushes one notification to every non-retired profile for a specific
    /// event/boom/campaign start. Returns the number of notifications created
    /// and records the id only after at least one notification was queued.
    pub(crate) fn notify_all_profiles_once(
        &mut self,
        scope: StartNotifyScope,
        kind: &str,
        source_id: &str,
        title: &str,
        message: &str,
        at_ms: i64,
    ) -> usize {
        if source_id.is_empty() {
            return 0;
        }
        let already_notified = match scope {
            StartNotifyScope::Event => self.world_events.event_start_notified.contains(source_id),
            StartNotifyScope::Boom => self.world_events.boom_start_notified.contains(source_id),
            StartNotifyScope::Campaign => self
                .world_events
                .campaign_start_notified
                .contains(source_id),
        };
        if already_notified {
            return 0;
        }
        let world_time_ms = self.world_time_ms;
        let mut created = 0usize;
        for profile in &mut self.profiles {
            if profile.retired {
                continue;
            }
            profile.push_notification(at_ms, world_time_ms, kind, title, message);
            created += 1;
        }
        if created > 0 {
            match scope {
                StartNotifyScope::Event => {
                    self.world_events
                        .event_start_notified
                        .insert(source_id.to_string());
                }
                StartNotifyScope::Boom => {
                    self.world_events
                        .boom_start_notified
                        .insert(source_id.to_string());
                }
                StartNotifyScope::Campaign => {
                    self.world_events
                        .campaign_start_notified
                        .insert(source_id.to_string());
                }
            }
        }
        created
    }
}
