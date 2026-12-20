#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    /// Office tick hook: clears display slots whose items left inventory.
    /// Emits zero MIB/tape/ledger signals and touches no valuation.
    pub fn on_office_tick(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.office.last_tick_index == Some(tick_index) {
            return;
        }
        self.office.last_tick_index = Some(tick_index);
        let ids: Vec<String> = self
            .profiles
            .iter()
            .filter(|profile| !profile.retired)
            .map(|profile| profile.id.clone())
            .collect();
        let mut changed = false;
        for profile_id in ids {
            if !self.office.offices.contains_key(&profile_id) {
                continue;
            }
            let Some(mut office) = self.office.offices.remove(&profile_id) else {
                continue;
            };
            let cleaned = self.office_clean_profile(&profile_id, &mut office);
            if cleaned {
                changed = true;
            }
            self.office.offices.insert(profile_id, office);
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
    }
}
