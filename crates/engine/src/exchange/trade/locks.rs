//! Deterministic, idempotent trade-lock expiry notification sweep.

use domain::enums::LockScope;

use crate::venues::{BOT_PREFIX, CONTACT_PREFIX, trade_desk_actor};
use crate::world::World;

enum LockCandidateKind {
    Instance { id: String },
    Stack { id: String, qty: u64 },
}

struct LockCandidate {
    key: String,
    sku: String,
    owner_id: String,
    lock_scope: LockScope,
    kind: LockCandidateKind,
}

fn lock_destination_label(scope: LockScope) -> &'static str {
    match scope {
        LockScope::Market => "Market",
        LockScope::NonMarket => "Vault/Trade",
        LockScope::Both => "Market and Vault/Trade",
    }
}

fn lock_notification_title(scope: LockScope) -> &'static str {
    match scope {
        LockScope::Market => "Market lock expired",
        LockScope::NonMarket => "Vault/Trade lock expired",
        LockScope::Both => "Trade lock expired",
    }
}

fn instance_lock_key(id: &str, unlock_at_ms: i64, scope: LockScope) -> String {
    format!("{id}:{unlock_at_ms}:{}", scope.as_str())
}

fn stack_lock_key(id: &str, unlock_at_ms: i64, scope: LockScope) -> String {
    format!("stack:{id}:{unlock_at_ms}:{}", scope.as_str())
}

/// Legacy pre-scope key format, still recognized so upgraded snapshots do
/// not emit duplicate expiry notifications for already-handled locks.
fn legacy_instance_key(id: &str, unlock_at_ms: i64) -> String {
    format!("{id}:{unlock_at_ms}")
}

fn legacy_stack_key(id: &str, unlock_at_ms: i64) -> String {
    format!("stack:{id}:{unlock_at_ms}")
}

/// Only profile owners and actual Trade partner actors (Trade Desk, contacts
/// and the four legacy bot firms) participate in lock-expiry notifications;
/// other simulation actors never surface in a partner book.
fn is_partner_actor(actor_id: &str) -> bool {
    if actor_id == trade_desk_actor() || actor_id.starts_with(CONTACT_PREFIX) {
        return true;
    }
    matches!(
        actor_id.strip_prefix(BOT_PREFIX),
        Some("collector" | "flipper" | "whale" | "sniper")
    )
}

impl World {
    /// Marks existing expired locks as already handled without notifying.
    /// Legacy hydration calls this so old player/partner locks never create a
    /// retroactive notification burst on the first tick after deploy.
    pub(crate) fn seed_expired_trade_lock_notifications(&mut self) {
        let now = self.world_time_ms;
        let mut keys = Vec::new();
        for instance in self.inventory.instances.values() {
            let Some(unlock_at) = instance.unlock_at_ms else {
                continue;
            };
            if unlock_at <= now
                && (self.profile(&instance.owner_id).is_some()
                    || is_partner_actor(&instance.owner_id))
            {
                keys.push(instance_lock_key(
                    &instance.id,
                    unlock_at,
                    instance.lock_scope,
                ));
            }
        }
        for stack in self.inventory.stacks.values() {
            let Some(unlock_at) = stack.unlock_at_ms else {
                continue;
            };
            if stack.qty > 0
                && unlock_at <= now
                && (self.profile(&stack.owner_id).is_some() || is_partner_actor(&stack.owner_id))
            {
                keys.push(stack_lock_key(&stack.id, unlock_at, stack.lock_scope));
            }
        }
        self.trade_lock_notified.extend(keys);
    }

    /// Scans instances and stacks whose trade lock expired at or before
    /// `now_ms` and creates a `trade_lock_expired` profile notification once
    /// per `(instance_id|stack:stack_id, unlock_at_ms)` pair. Own items notify
    /// the owner; partner book items (Trade Desk, contacts, legacy bot firms)
    /// notify every non-retired profile for the Trade Desk and profiles that
    /// track the SKU via watchlist or Trade favorites for other partners.
    /// Safe to call repeatedly for the same tick.
    #[allow(clippy::too_many_lines)]
    pub fn sweep_trade_lock_notifications(&mut self, now_ms: i64) -> usize {
        let mut candidates: Vec<LockCandidate> = Vec::new();
        for instance in self.inventory.instances.values() {
            let Some(unlock_at) = instance.unlock_at_ms else {
                continue;
            };
            if unlock_at > now_ms {
                continue;
            }
            if self.profile(&instance.owner_id).is_none() && !is_partner_actor(&instance.owner_id) {
                continue;
            }
            let key = instance_lock_key(&instance.id, unlock_at, instance.lock_scope);
            if self.trade_lock_notified.contains(&key)
                || self
                    .trade_lock_notified
                    .contains(&legacy_instance_key(&instance.id, unlock_at))
            {
                continue;
            }
            candidates.push(LockCandidate {
                key,
                sku: instance.sku.clone(),
                owner_id: instance.owner_id.clone(),
                lock_scope: instance.lock_scope,
                kind: LockCandidateKind::Instance {
                    id: instance.id.clone(),
                },
            });
        }
        for stack in self.inventory.stacks.values() {
            let Some(unlock_at) = stack.unlock_at_ms else {
                continue;
            };
            if stack.qty == 0 || unlock_at > now_ms {
                continue;
            }
            if self.profile(&stack.owner_id).is_none() && !is_partner_actor(&stack.owner_id) {
                continue;
            }
            let key = stack_lock_key(&stack.id, unlock_at, stack.lock_scope);
            if self.trade_lock_notified.contains(&key)
                || self
                    .trade_lock_notified
                    .contains(&legacy_stack_key(&stack.id, unlock_at))
            {
                continue;
            }
            candidates.push(LockCandidate {
                key,
                sku: stack.sku.clone(),
                owner_id: stack.owner_id.clone(),
                lock_scope: stack.lock_scope,
                kind: LockCandidateKind::Stack {
                    id: stack.id.clone(),
                    qty: stack.qty,
                },
            });
        }
        if candidates.is_empty() {
            return 0;
        }
        candidates.sort_by(|a, b| a.key.cmp(&b.key));
        let mut created = 0usize;
        let world_time_ms = self.world_time_ms;
        for candidate in candidates {
            if !self.trade_lock_notified.insert(candidate.key) {
                continue;
            }
            let name = self.item_display_name(&candidate.sku);
            let destination = lock_destination_label(candidate.lock_scope);
            let is_profile_owner = self.profile(&candidate.owner_id).is_some();
            let message = match (&candidate.kind, is_profile_owner) {
                (LockCandidateKind::Instance { id }, true) => format!(
                    "Your {name} ({sku} · {id}) is now unlocked and available on {destination}.",
                    sku = candidate.sku
                ),
                (LockCandidateKind::Instance { .. }, false) => format!(
                    "A locked {name} ({sku}) on a partner book is now unlocked and available on {destination}.",
                    sku = candidate.sku
                ),
                (LockCandidateKind::Stack { id, qty }, true) => format!(
                    "Your {name} stack ({sku} · {id} ×{qty}) is now unlocked and available on {destination}.",
                    sku = candidate.sku
                ),
                (LockCandidateKind::Stack { qty, .. }, false) => format!(
                    "A locked {name} stack ({sku} ×{qty}) on a partner book is now unlocked and available on {destination}.",
                    sku = candidate.sku
                ),
            };
            let title = lock_notification_title(candidate.lock_scope);
            if is_profile_owner {
                if let Some(profile) = self.profile_mut(&candidate.owner_id) {
                    profile.push_notification_scoped(
                        now_ms,
                        world_time_ms,
                        "trade_lock_expired",
                        title,
                        &message,
                        Some(candidate.lock_scope),
                    );
                    created += 1;
                }
            } else {
                let is_trade_desk = candidate.owner_id == trade_desk_actor();
                let recipients: Vec<String> = self
                    .profiles
                    .iter()
                    .filter(|profile| !profile.retired)
                    .filter(|profile| {
                        is_trade_desk
                            || profile.watchlist.contains(&candidate.sku)
                            || profile.trade_favorites.contains(&candidate.sku)
                    })
                    .map(|profile| profile.id.clone())
                    .collect();
                for profile_id in recipients {
                    if let Some(profile) = self.profile_mut(&profile_id) {
                        profile.push_notification_scoped(
                            now_ms,
                            world_time_ms,
                            "trade_lock_expired",
                            title,
                            &message,
                            Some(candidate.lock_scope),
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
