use std::collections::{BTreeMap, BTreeSet};

use super::super::{GeneratedIdentity, generate_agent_identity};
use crate::world::World;

pub(super) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

pub(super) fn lifecycle_bias_bps(seed: u64, actor_id: &str, serial: u64) -> i64 {
    let mixed = domain::rng::splitmix64(
        seed ^ fnv1a(b"agent_lifecycle_bias")
            ^ domain::rng::splitmix64(fnv1a(actor_id.as_bytes()) ^ serial),
    );
    i64::try_from(mixed % 701).unwrap_or(0) - 350
}

pub(super) struct LifecycleUsedSets {
    pub(super) ids: BTreeSet<String>,
    pub(super) names: BTreeSet<String>,
    pub(super) slugs: BTreeSet<String>,
}

impl LifecycleUsedSets {
    pub(super) fn record(&mut self, id: &str, name: &str, slug: &str) {
        self.ids.insert(id.to_string());
        self.names.insert(name.to_string());
        self.slugs.insert(if slug.is_empty() {
            id.to_ascii_lowercase()
        } else {
            slug.to_ascii_lowercase()
        });
    }
}

impl World {
    pub(super) fn lifecycle_tick_index(&self, now_ms: i64) -> u64 {
        let tick_ms = self.rules.tick_ms.max(1);
        u64::try_from(now_ms.div_euclid(tick_ms)).unwrap_or(0)
    }

    pub(super) fn lifecycle_used_sets(&self) -> LifecycleUsedSets {
        let mut ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut slugs = BTreeSet::new();
        for bot in self.bots.bots.values() {
            ids.insert(bot.id.clone());
            names.insert(bot.name.clone());
            slugs.insert(if bot.slug.is_empty() {
                bot.id.to_ascii_lowercase()
            } else {
                bot.slug.to_ascii_lowercase()
            });
        }
        for former in self.bots.former_agents.values() {
            ids.insert(former.id.clone());
            names.insert(former.name.clone());
            slugs.insert(if former.slug.is_empty() {
                former.id.to_ascii_lowercase()
            } else {
                former.slug.to_ascii_lowercase()
            });
        }
        for frozen in self.bots.frozen_agents.values() {
            ids.insert(frozen.id.clone());
        }
        for firm in &self.leagues.content.firms {
            ids.insert(firm.id.clone());
            names.insert(firm.name.clone());
            slugs.insert(firm.id.to_ascii_lowercase());
        }
        for analyst in &self.leagues.content.analysts {
            ids.insert(analyst.id.clone());
            names.insert(analyst.name.clone());
            slugs.insert(analyst.id.to_ascii_lowercase());
        }
        LifecycleUsedSets { ids, names, slugs }
    }

    pub(super) fn lifecycle_founder_counts(&self) -> BTreeMap<String, usize> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for firm in &self.leagues.content.firms {
            let archetype = if firm.archetype.trim().is_empty() {
                "casual_cohort".to_string()
            } else {
                firm.archetype.clone()
            };
            *counts.entry(archetype).or_insert(0) += 1;
        }
        for _ in &self.leagues.content.analysts {
            *counts.entry("analyst".to_string()).or_insert(0) += 1;
        }
        counts
    }

    pub(super) fn lifecycle_active_by_archetype(&self) -> BTreeMap<String, usize> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for bot in self.bots.bots.values().filter(|bot| bot.is_active()) {
            *counts.entry(bot.archetype.clone()).or_insert(0) += 1;
        }
        counts
    }

    pub(super) fn lifecycle_generate_identity_with_used(
        &self,
        archetype: &str,
        start_serial: u64,
        used: &LifecycleUsedSets,
    ) -> Option<(u64, GeneratedIdentity)> {
        for attempt in 0..64_u64 {
            let serial = start_serial.saturating_add(attempt);
            let identity = generate_agent_identity(
                self.seed,
                archetype,
                serial,
                &self.agent_identities,
                &used.ids,
                &used.names,
                &used.slugs,
            );
            if !used.ids.contains(&identity.id)
                && !self.bots.former_agents.contains_key(&identity.id)
                && !self.bots.frozen_agents.contains_key(&identity.id)
            {
                return Some((serial, identity));
            }
        }
        None
    }

    pub(super) fn lifecycle_generate_identity(
        &self,
        archetype: &str,
        start_serial: u64,
    ) -> Option<(u64, GeneratedIdentity)> {
        let used = self.lifecycle_used_sets();
        self.lifecycle_generate_identity_with_used(archetype, start_serial, &used)
    }

    pub(super) fn lifecycle_difficulty(&self) -> String {
        if !self.bots.difficulty.trim().is_empty() {
            return self.bots.difficulty.clone();
        }
        self.active_profile()
            .map(|profile| profile.difficulty.as_str().to_string())
            .or_else(|| {
                self.profiles
                    .iter()
                    .find(|profile| !profile.retired)
                    .map(|profile| profile.difficulty.as_str().to_string())
            })
            .unwrap_or_else(|| "standard".to_string())
    }
}
