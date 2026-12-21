//! Deterministic, idempotent trade-lock expiry notification sweep.

use crate::world::World;

impl World {
    /// Scans instances whose trade lock expired at or before `now_ms` and
    /// creates a `trade_lock_expired` profile notification once per
    /// `(instance_id, unlock_at_ms)` pair. Own items notify the owner; partner
    /// book items (Trade Desk, contacts, bot firms) notify every non-retired
    /// profile so unlocked showcase positions surface automatically without an
    /// operator action. Safe to call repeatedly for the same tick.
    pub fn sweep_trade_lock_notifications(&mut self, now_ms: i64) -> usize {
        let mut candidates: Vec<(String, String, String, String)> = Vec::new();
        for instance in self.inventory.instances.values() {
            let Some(unlock_at) = instance.unlock_at_ms else {
                continue;
            };
            if unlock_at > now_ms || instance.is_locked(now_ms) {
                continue;
            }
            let key = format!("{}:{unlock_at}", instance.id);
            if self.trade_lock_notified.contains(&key) {
                continue;
            }
            candidates.push((
                key,
                instance.id.clone(),
                instance.sku.clone(),
                instance.owner_id.clone(),
            ));
        }
        if candidates.is_empty() {
            return 0;
        }
        candidates.sort_by(|a, b| a.0.cmp(&b.0));
        let mut created = 0usize;
        let world_time_ms = self.world_time_ms;
        for (key, instance_id, sku, owner_id) in candidates {
            if !self.trade_lock_notified.insert(key) {
                continue;
            }
            let name = self.item_display_name(&sku);
            let is_profile_owner = self.profile(&owner_id).is_some();
            if is_profile_owner {
                if let Some(profile) = self.profile_mut(&owner_id) {
                    profile.push_notification(
                        now_ms,
                        world_time_ms,
                        "trade_lock_expired",
                        "Trade lock expired",
                        &format!(
                            "Your {name} ({sku} · {instance_id}) is now unlocked and available for Trade."
                        ),
                    );
                    created += 1;
                }
            } else {
                let is_trade_desk = owner_id == crate::venues::trade_desk_actor();
                let recipients: Vec<String> = self
                    .profiles
                    .iter()
                    .filter(|profile| !profile.retired)
                    .filter(|profile| {
                        is_trade_desk
                            || profile.watchlist.contains(&sku)
                            || profile.trade_favorites.contains(&sku)
                    })
                    .map(|profile| profile.id.clone())
                    .collect();
                let message = format!(
                    "A locked {name} ({sku}) on a partner book is now unlocked and available for Trade."
                );
                for profile_id in recipients {
                    if let Some(profile) = self.profile_mut(&profile_id) {
                        profile.push_notification(
                            now_ms,
                            world_time_ms,
                            "trade_lock_expired",
                            "Trade lock expired",
                            &message,
                        );
                        created += 1;
                    }
                }
            }
        }
        if created > 0 {
            self.revision = self.revision.saturating_add(1);
        }
        created
    }
}
