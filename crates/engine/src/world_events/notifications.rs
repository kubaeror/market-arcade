//! World-driven profile notifications (event, boom and promo starts).
//! Bounded by the per-profile notification cap and safe on legacy hydration:
//! callers suppress seed-only hydration paths so old snapshots never burst.

use crate::progression::time::day_index;
use crate::world::World;

impl World {
    /// Pushes one notification to every non-retired profile, at most once per
    /// profile per kind per game day (catch-up/restart bounded and clean).
    /// Returns the number of notifications added.
    pub(crate) fn notify_all_profiles(
        &mut self,
        kind: &str,
        title: &str,
        message: &str,
        at_ms: i64,
    ) -> usize {
        let world_time_ms = self.world_time_ms;
        let day = day_index(world_time_ms);
        let mut created = 0usize;
        for profile in &mut self.profiles {
            if profile.retired {
                continue;
            }
            let already_today = profile
                .notifications
                .iter()
                .rev()
                .any(|note| note.kind == kind && day_index(note.world_time_ms) == day);
            if already_today {
                continue;
            }
            profile.push_notification(at_ms, world_time_ms, kind, title, message);
            created += 1;
        }
        created
    }
}
