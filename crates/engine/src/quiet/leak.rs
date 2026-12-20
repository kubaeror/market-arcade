//! Quiet Desk exposure update and deterministic leak resolution.

use domain::rng::StreamRng;

use super::books::QUIET_CONTACT;
use super::plan::leak_chance_bps;
use super::state::{QuietCounterparty, QuietDeal, QuietLeak, QuietLeakTier};
use crate::mib::MibSignal;

impl crate::world::World {
    /// Updates exposure and resolves the deterministic leak for a settled deal.
    /// Returns `(exposure_before, exposure_after, leak_id?, leak_tier?)`.
    #[allow(clippy::too_many_lines)]
    pub(super) fn resolve_quiet_leak(
        &mut self,
        profile_id: &str,
        counterparty: &QuietCounterparty,
        deal: &QuietDeal,
    ) -> (i64, i64, Option<String>, Option<String>) {
        // --- Exposure and leak --------------------------------------------
        let trust_level = self.contact_level(profile_id, QUIET_CONTACT).0.max(1);
        let config = self.rules.quiet_desk.exposure.clone();
        let size_points =
            (deal.give_fvm_cents.saturating_add(deal.receive_fvm_cents) / 10_000).clamp(0, 20);
        let raw = config
            .base_increment_per_trade
            .max(0)
            .saturating_add(config.counterparty_risk_increment.max(0))
            .saturating_add(counterparty.archetype.risk_points())
            .saturating_add(size_points);
        let slot_index = usize::from(trust_level.saturating_sub(1));
        let reduction = config
            .trust_increment_reduction_bps
            .get(slot_index)
            .copied()
            .unwrap_or(0);
        let increment =
            crate::valuation::mul_div_sat(raw, 10_000 - reduction.clamp(0, 9_000), 10_000).max(1);
        let exposure_before = self.quiet_exposure_state(profile_id).exposure;
        let exposure_after_value = {
            let state = self.ensure_exposure_entry(profile_id);
            state.exposure = state
                .exposure
                .saturating_add(increment)
                .clamp(0, config.max.max(1));
            if state.exposure >= config.cooling_off_threshold {
                state.cooling_off = true;
            }
            state.exposure
        };
        let _ = exposure_after_value;
        let leak_chance = leak_chance_bps(
            self,
            exposure_before.saturating_add(increment).min(config.max),
            trust_level,
        );
        let mut stream = StreamRng::derive(self.seed, "quiet_leak", deal.serial);
        let leaked = stream.chance_bps(leak_chance);
        let mut leak_id = None;
        let mut leak_tier_key = None;
        if leaked {
            let tier = if exposure_before.saturating_add(increment) >= 70 {
                QuietLeakTier::Expose
            } else if exposure_before.saturating_add(increment) >= 35 {
                QuietLeakTier::WhaleWatch
            } else {
                QuietLeakTier::Rumor
            };
            leak_tier_key = Some(tier.as_str().to_string());
            let (primary_sku, primary_qty, primary_value, primary_pct) =
                if !deal.receive_stacks.is_empty() {
                    let line = &deal.receive_stacks[0];
                    (
                        line.sku.clone(),
                        line.qty,
                        deal.receive_value_cents,
                        deal.receive_pct_bps,
                    )
                } else if let Some(id) = deal.receive_instances.first() {
                    let sku = self
                        .inventory
                        .instances
                        .get(id)
                        .map_or_else(String::new, |instance| instance.sku.clone());
                    (sku, 1, deal.receive_value_cents, deal.receive_pct_bps)
                } else if !deal.give_stacks.is_empty() {
                    let line = &deal.give_stacks[0];
                    (
                        line.sku.clone(),
                        line.qty,
                        deal.give_value_cents,
                        deal.give_pct_bps,
                    )
                } else if let Some(id) = deal.give_instances.first() {
                    let sku = self
                        .inventory
                        .instances
                        .get(id)
                        .map_or_else(String::new, |instance| instance.sku.clone());
                    (sku, 1, deal.give_value_cents, deal.give_pct_bps)
                } else {
                    (String::new(), 0, 0, 10_000)
                };
            let profile_name = self
                .profile(profile_id)
                .map_or_else(|| profile_id.to_string(), |profile| profile.name.clone());
            let (headline, body, profile_ref) = match tier {
                QuietLeakTier::Rumor => (
                    format!("Rumor: quiet size moved in {primary_sku}"),
                    format!(
                        "An unconfirmed rumor says somebody moved size in {primary_sku} quietly off the public tape. No price or counterparty has been confirmed."
                    ),
                    None,
                ),
                QuietLeakTier::WhaleWatch => {
                    let low = primary_pct.saturating_sub(150) / 100;
                    let high = primary_pct.saturating_add(150) / 100;
                    (
                        format!("Whale Watch: confirmed quiet block in {primary_sku}"),
                        format!(
                            "A confirmed large quiet transfer moved {primary_qty} x {primary_sku} near {low}–{high}% of FVM. Counterparties remain anonymous."
                        ),
                        None,
                    )
                }
                QuietLeakTier::Expose => (
                    format!("Exposé: {profile_name} moved {primary_sku} quietly"),
                    format!(
                        "{profile_name} quietly traded {primary_qty} x {primary_sku} near {}% of FVM (about ${}.{:02}); the trade never printed on the Global Tape.",
                        primary_pct / 100,
                        primary_value / 100,
                        primary_value % 100
                    ),
                    Some(profile_id.to_string()),
                ),
            };
            let drift_bps = ((primary_pct - 10_000) / 4).clamp(-500, 500);
            let serial = self.quiet.next_leak_serial;
            self.quiet.next_leak_serial = serial.saturating_add(1);
            let leak = QuietLeak {
                id: format!("qleak_{serial:06}"),
                deal_id: deal.id.clone(),
                tier,
                headline,
                body,
                sku: primary_sku.clone(),
                qty: primary_qty,
                value_cents: primary_value,
                pct_bps: primary_pct,
                profile_id: profile_ref.clone(),
                reference_drift_bps: drift_bps,
                at_ms: self.world_time_ms,
            };
            leak_id = Some(leak.id.clone());
            self.quiet.leaks.push(leak.clone());
            if self.quiet.leaks.len() > 500 {
                let overflow = self.quiet.leaks.len() - 500;
                self.quiet.leaks.drain(0..overflow);
            }
            let penalty_delta = match tier {
                QuietLeakTier::Rumor => 150,
                QuietLeakTier::WhaleWatch => 300,
                QuietLeakTier::Expose => 600,
            };
            {
                let state = self.ensure_exposure_entry(profile_id);
                state.penalty_bps = state.penalty_bps.saturating_add(penalty_delta).min(2_000);
                state.leak_count = state.leak_count.saturating_add(1);
            }
            self.emit_mib(MibSignal::LeakSignal {
                profile_id: profile_ref,
                sku: Some(primary_sku.clone()),
                severity_bps: tier.severity_bps(),
                source: "quiet_leak".to_string(),
                related_id: Some(deal.id.clone()),
            });
            self.emit_mib(MibSignal::RumorSignal {
                sku: Some(primary_sku.clone()),
                credibility_bps: tier.credibility_bps(),
                direction: 0,
                source: "quiet_leak".to_string(),
                related_id: Some(deal.id.clone()),
            });
            self.emit_mib(MibSignal::AttentionSignal {
                sku: Some(primary_sku.clone()),
                score_bps: tier.severity_bps(),
                reason: format!("quiet_leak_{}", tier.as_str()),
                related_id: Some(deal.id.clone()),
            });
            if drift_bps != 0 {
                self.emit_mib(MibSignal::ExternalFlow {
                    profile_id: None,
                    sku: Some(primary_sku.clone()),
                    amount_cents: 0,
                    delta_bps: drift_bps,
                    source: "quiet_leak".to_string(),
                });
            }
        }
        let exposure_after = self.quiet_exposure_state(profile_id).exposure;
        (exposure_before, exposure_after, leak_id, leak_tier_key)
    }
}
