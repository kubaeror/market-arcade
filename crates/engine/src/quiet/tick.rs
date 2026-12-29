//! Quiet Desk tick hook: private deal expiry, exposure decay, cooling-off
//! recovery and deterministic high-exposure day-boundary leak checks.

use domain::rng::StreamRng;

use super::books::QUIET_CONTACT;
use super::plan::leak_chance_bps;
use super::state::{QuietDealStatus, QuietLeak, QuietLeakTier, QuietLedgerEntry};
use crate::mib::MibSignal;

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

impl crate::world::World {
    fn tier_for_exposure(exposure: i64) -> QuietLeakTier {
        if exposure >= 70 {
            QuietLeakTier::Expose
        } else if exposure >= 35 {
            QuietLeakTier::WhaleWatch
        } else {
            QuietLeakTier::Rumor
        }
    }

    #[allow(clippy::too_many_lines)]
    fn emit_tick_leak(&mut self, profile_id: &str, tier: QuietLeakTier, entry: &QuietLedgerEntry) {
        let profile_name = self
            .profile(profile_id)
            .map_or_else(|| profile_id.to_string(), |profile| profile.name.clone());
        let (sku, qty, value_cents, pct_bps) = if let Some(line) = entry.receive_stacks.first() {
            (
                line.sku.clone(),
                line.qty,
                entry.receive_value_cents,
                entry.receive_pct_bps,
            )
        } else if let Some(line) = entry.give_stacks.first() {
            (
                line.sku.clone(),
                line.qty,
                entry.give_value_cents,
                entry.give_pct_bps,
            )
        } else if let Some(id) = entry.receive_instances.first() {
            (
                self.inventory
                    .instances
                    .get(id)
                    .map_or_else(String::new, |instance| instance.sku.clone()),
                1,
                entry.receive_value_cents,
                entry.receive_pct_bps,
            )
        } else if let Some(id) = entry.give_instances.first() {
            (
                self.inventory
                    .instances
                    .get(id)
                    .map_or_else(String::new, |instance| instance.sku.clone()),
                1,
                entry.give_value_cents,
                entry.give_pct_bps,
            )
        } else {
            (String::new(), 0, 0, 10_000)
        };
        let display_name = self.quiet_leak_display_name(&sku);
        let (headline, body, profile_ref) = match tier {
            QuietLeakTier::Rumor => (
                format!("Rumor: quiet size moved in {display_name}"),
                format!(
                    "An unconfirmed rumor says somebody moved size in {display_name} quietly off the public tape."
                ),
                None,
            ),
            QuietLeakTier::WhaleWatch => (
                format!("Whale Watch: confirmed quiet block in {display_name}"),
                format!(
                    "A confirmed large quiet transfer moved {qty} x {display_name} near {}% of FVM.",
                    pct_bps / 100
                ),
                None,
            ),
            QuietLeakTier::Expose => (
                format!("Exposé: {profile_name} moved {display_name} quietly"),
                format!(
                    "{profile_name} quietly traded {qty} x {display_name} near {}% of FVM (about {}).",
                    pct_bps / 100,
                    domain::format_usd_cents(value_cents)
                ),
                Some(profile_id.to_string()),
            ),
        };
        let drift_bps = ((pct_bps - 10_000) / 4).clamp(-500, 500);
        if let Some(stored) = self
            .quiet
            .ledger
            .iter_mut()
            .find(|stored_entry| stored_entry.id == entry.id)
        {
            stored.leaked = true;
            stored.leak_tier = Some(tier.as_str().to_string());
            stored.leaked_at_ms = Some(self.world_time_ms);
        }
        let serial = self.quiet.next_leak_serial;
        self.quiet.next_leak_serial = serial.saturating_add(1);
        let leak = QuietLeak {
            id: format!("qleak_{serial:06}"),
            deal_id: entry.deal_id.clone(),
            tier,
            headline,
            body,
            sku: sku.clone(),
            qty,
            value_cents,
            pct_bps,
            profile_id: profile_ref.clone(),
            reference_drift_bps: drift_bps,
            at_ms: self.world_time_ms,
        };
        self.quiet.leaks.push(leak);
        if self.quiet.leaks.len() > 500 {
            let overflow = self.quiet.leaks.len() - 500;
            self.quiet.leaks.drain(0..overflow);
        }
        let delta = match tier {
            QuietLeakTier::Rumor => 150,
            QuietLeakTier::WhaleWatch => 300,
            QuietLeakTier::Expose => 600,
        };
        let state = self.ensure_exposure_entry(profile_id);
        state.penalty_bps = state.penalty_bps.saturating_add(delta).min(2_000);
        state.leak_count = state.leak_count.saturating_add(1);
        self.emit_mib(MibSignal::LeakSignal {
            profile_id: profile_ref,
            sku: Some(sku.clone()),
            severity_bps: tier.severity_bps(),
            source: "quiet_tick_leak".to_string(),
            related_id: Some(entry.deal_id.clone()),
        });
        self.emit_mib(MibSignal::RumorSignal {
            sku: Some(sku.clone()),
            credibility_bps: tier.credibility_bps(),
            direction: 0,
            source: "quiet_tick_leak".to_string(),
            related_id: Some(entry.deal_id.clone()),
        });
        self.emit_mib(MibSignal::AttentionSignal {
            sku: Some(sku.clone()),
            score_bps: tier.severity_bps(),
            reason: format!("quiet_leak_{}", tier.as_str()),
            related_id: Some(entry.deal_id.clone()),
        });
        if drift_bps != 0 {
            self.emit_mib(MibSignal::ExternalFlow {
                profile_id: None,
                sku: Some(sku),
                amount_cents: 0,
                delta_bps: drift_bps,
                source: "quiet_tick_leak".to_string(),
            });
        }
    }

    /// Runs the Quiet Desk tick for one crossed boundary.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn tick_quiet(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.quiet.last_tick_index == Some(tick_index) {
            return;
        }
        self.quiet.last_tick_index = Some(tick_index);
        let now = self.world_time_ms.max(tick_end_ms);
        // Expire open private offers from the serial-ordered live window.
        let start = self.venue_expiry_cursors.quiet_deals.clone();
        let lower = start
            .as_deref()
            .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
        let mut expired_ids: Vec<String> = Vec::new();
        let mut first_open: Option<String> = None;
        let mut last_seen: Option<&str> = None;
        for (id, deal) in self
            .quiet
            .deals
            .range::<str, _>((lower, std::ops::Bound::Unbounded))
        {
            last_seen = Some(id.as_str());
            if deal.status.is_open() {
                if deal.expires_at_ms <= now {
                    expired_ids.push(id.clone());
                } else if first_open.is_none() {
                    first_open = Some(id.clone());
                }
            }
        }
        self.venue_expiry_cursors.quiet_deals = first_open.or_else(|| last_seen.map(str::to_owned));
        let mut changed = false;
        for deal_id in expired_ids {
            if let Some(mut deal) = self.quiet.deals.get(&deal_id).cloned() {
                self.release_quiet_escrow(&mut deal, now);
                deal.status = QuietDealStatus::Expired;
                deal.decline_reason = Some("deal expired".to_string());
                self.quiet.deals.insert(deal_id, deal);
                changed = true;
            }
        }
        let has_active_indications = self
            .quiet
            .indications
            .values()
            .any(|indication| indication.qty_remaining > 0 && indication.expires_at_ms > now);
        if !has_active_indications {
            self.ensure_quiet_indications();
            changed = true;
        }
        // Daily exposure decay and cooling-off recovery.
        let day = u64::try_from(tick_end_ms.div_euclid(86_400_000)).unwrap_or(0);
        let previous_day =
            u64::try_from(tick_end_ms.saturating_sub(tick_ms).div_euclid(86_400_000)).unwrap_or(0);
        let day_boundary = day > previous_day;
        let config = self.rules.quiet_desk.exposure.clone();
        let profiles: Vec<String> = self.quiet.exposures.keys().cloned().collect();
        let mut high_exposure = Vec::new();
        for profile_id in profiles {
            let trust = self.contact_level(&profile_id, QUIET_CONTACT).0;
            let trust_bonus: i64 = match trust {
                4.. => 2,
                2..=3 => 1,
                _ => 0,
            };
            let Some(state) = self.quiet.exposures.get_mut(&profile_id) else {
                continue;
            };
            if state.last_decay_day == 0 {
                state.last_decay_day = day;
            } else if day > state.last_decay_day {
                let days = day - state.last_decay_day;
                let daily = config.decay_per_game_day.max(0) + trust_bonus;
                let decay = i64::try_from(days)
                    .unwrap_or(i64::MAX)
                    .saturating_mul(daily);
                state.exposure = state.exposure.saturating_sub(decay).max(0);
                state.penalty_bps = state
                    .penalty_bps
                    .saturating_sub(i64::try_from(days).unwrap_or(i64::MAX).saturating_mul(100))
                    .max(0);
                state.last_decay_day = day;
                changed = true;
            }
            if state.cooling_off && state.exposure < config.resume_threshold {
                state.cooling_off = false;
                changed = true;
            }
            if state.cooling_off || state.exposure >= config.cooling_off_threshold {
                high_exposure.push(profile_id);
            }
        }
        if day_boundary {
            for profile_id in high_exposure {
                let exposure = self.quiet_exposure_state(&profile_id).exposure;
                let trust = self.contact_level(&profile_id, QUIET_CONTACT).0.max(1);
                let chance = leak_chance_bps(self, exposure, trust);
                let salt = day
                    .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                    .wrapping_add(fnv1a(profile_id.as_bytes()));
                let mut stream = StreamRng::derive(self.seed, "quiet_tick_leak", salt);
                if !stream.chance_bps(chance) {
                    continue;
                }
                let last_entry = self
                    .quiet
                    .ledger
                    .iter()
                    .rev()
                    .find(|entry| entry.profile_id == profile_id && !entry.leaked)
                    .cloned();
                if let Some(entry) = last_entry {
                    let tier = Self::tier_for_exposure(exposure);
                    self.emit_tick_leak(&profile_id, tier, &entry);
                    changed = true;
                }
            }
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
    }
}
