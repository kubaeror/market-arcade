//! World-driven profile notifications (event, boom and promo starts).
//! Bounded by the per-profile notification cap and safe on legacy hydration:
//! callers suppress seed-only hydration paths so old snapshots never burst.

use crate::world::World;

impl World {
    /// Pushes one notification to every non-retired profile. Returns the
    /// number of notifications added.
    pub(crate) fn notify_all_profiles(
        &mut self,
        kind: &str,
        title: &str,
        message: &str,
        at_ms: i64,
    ) -> usize {
        let world_time_ms = self.world_time_ms;
        let mut created = 0usize;
        for profile in &mut self.profiles {
            if profile.retired {
                continue;
            }
            profile.push_notification(at_ms, world_time_ms, kind, title, message);
            created += 1;
        }
        created
    }
}
