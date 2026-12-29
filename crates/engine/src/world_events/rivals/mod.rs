//! Rivals: deterministic assignment, public-only Rivalry Ledger, capital
//! condition indicators, 7-day challenges with sponsor rewards and rival inbox
//! messages. Rival logic reads only public data.

mod challenge_actions;
mod challenges;
mod hooks;
mod ledger;
pub(crate) mod npc;
mod npc_challenges;
mod types;

pub use types::*;

use domain::rng::splitmix64;

use super::news::sanitize_plain;
use super::state::{
    MAX_RIVAL_MESSAGES, MAX_RIVALRY_ACTIONS, RivalAssignment, RivalMessage, RivalryAction,
};
use crate::progression::time::DAY_MS;
use crate::world::World;

pub const MAX_ACTIVE_CHALLENGES_PER_PROFILE: usize = 3;
pub const CHALLENGE_OFFER_WINDOW_MS: i64 = 3 * DAY_MS;
pub(super) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

impl World {
    pub(super) fn profile_rival_path(&self, profile_id: &str) -> String {
        if let Some(progression) = self.player_progression(profile_id) {
            if let Some(path) = &progression.active_path
                && !path.is_empty()
            {
                return path.clone();
            }
            let stats = &progression.stats;
            let mut scores = [
                (
                    "architect",
                    stats.market_trade_count + stats.place_orders_count + stats.lot_buy_count,
                ),
                (
                    "curator",
                    stats.trade_up_count + stats.stickers_applied + stats.open_containers_count,
                ),
                (
                    "syndicate",
                    stats.quiet_trade_count + stats.exchange_trade_count + stats.wanted_post_count,
                ),
                (
                    "signal",
                    stats.prediction_trade_count + stats.read_article_count,
                ),
            ];
            scores.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(b.0)));
            if scores[0].1 > 0 {
                return scores[0].0.to_string();
            }
        }
        "architect".to_string()
    }

    pub(super) fn profile_rival_tier(&self, profile_id: &str) -> u8 {
        let net_worth = self
            .profile(profile_id)
            .map_or(0, super::super::profile::Profile::net_worth_cents);
        let tiers = &self.rules.bots.capital_tiers;
        let mut tier = 1u8;
        for capital in tiers {
            if net_worth >= capital.max_cents {
                tier = tier.max(capital.tier.saturating_sub(1).clamp(1, 3));
            } else if net_worth >= capital.min_cents {
                tier = tier.max(capital.tier.clamp(1, 3));
                break;
            }
        }
        if tiers.is_empty() {
            tier = if net_worth >= 1_500_000 {
                3
            } else if net_worth >= 500_000 {
                2
            } else {
                1
            };
        }
        tier.clamp(1, 3)
    }

    fn rival_path_archetypes(path: &str) -> &'static [&'static str] {
        match path {
            "curator" => &[
                "collector_fund",
                "unboxer_alchemist",
                "flipper",
                "casual_cohort",
            ],
            "syndicate" => &[
                "whale",
                "market_maker",
                "flipper",
                "collector_fund",
                "sniper",
            ],
            "signal" => &["analyst", "whale", "flipper", "collector_fund"],
            _ => &[
                "market_maker",
                "flipper",
                "sniper",
                "collector_fund",
                "whale",
                "casual_cohort",
                "unboxer_alchemist",
            ],
        }
    }

    /// Deterministic rival assignment computation (no mutation). 1–3 distinct
    /// active generated/founder agents (or content fallback before population
    /// initialization) matching path/tier, excluding archived/bankrupt firms.
    #[must_use]
    pub fn compute_rival_assignment(
        &self,
        profile_id: &str,
        path: &str,
        tier: u8,
        now_ms: i64,
    ) -> Vec<RivalAssignment> {
        let archetypes = Self::rival_path_archetypes(path);
        let firms = self.active_firm_profiles();
        let mut candidates: Vec<String> = firms
            .iter()
            .filter(|firm| {
                !firm.id.starts_with("contact_")
                    && archetypes.contains(&firm.archetype.as_str())
                    && firm.capital_tier.abs_diff(tier) <= 1
            })
            .map(|firm| firm.id.clone())
            .collect();
        if candidates.is_empty() {
            candidates = firms
                .iter()
                .filter(|firm| {
                    !firm.id.starts_with("contact_")
                        && archetypes.contains(&firm.archetype.as_str())
                })
                .map(|firm| firm.id.clone())
                .collect();
        }
        if candidates.is_empty() {
            candidates = firms
                .iter()
                .filter(|firm| !firm.id.starts_with("contact_"))
                .map(|firm| firm.id.clone())
                .collect();
        }
        candidates.retain(|id| self.firm_is_active(id));
        candidates.sort();
        candidates.dedup();
        if candidates.is_empty() {
            return Vec::new();
        }
        let mut state = splitmix64(
            self.seed ^ fnv1a(b"rival_assignment") ^ splitmix64(fnv1a(profile_id.as_bytes())),
        );
        let count = 1 + usize::try_from(splitmix64(state) % 3).unwrap_or(0);
        let mut chosen = Vec::new();
        let mut remaining = candidates;
        for _ in 0..count.min(remaining.len()) {
            state = splitmix64(state.wrapping_add(0x9E37_79B9_7F4A_7C15));
            let idx = usize::try_from(splitmix64(state) % remaining.len() as u64).unwrap_or(0);
            let firm_id = remaining.remove(idx);
            chosen.push(RivalAssignment {
                firm_id,
                path: path.to_string(),
                tier,
                assigned_at_ms: now_ms,
            });
        }
        chosen
    }

    /// Ensures stored rival assignments exist for `profile_id` and creates
    /// initial inbox welcome + challenge offer once.
    pub fn ensure_rivals_for_profile(
        &mut self,
        profile_id: &str,
        now_ms: i64,
    ) -> Vec<RivalAssignment> {
        if self.profile(profile_id).is_none() {
            return Vec::new();
        }
        let existing = self
            .leagues
            .rival_assignments
            .get(profile_id)
            .cloned()
            .unwrap_or_default();
        let needs_reassign = existing.is_empty()
            || existing
                .iter()
                .any(|assignment| !self.firm_is_active(&assignment.firm_id));
        if !needs_reassign {
            return existing;
        }
        let path = self.profile_rival_path(profile_id);
        let tier = self.profile_rival_tier(profile_id);
        let assignments = self.compute_rival_assignment(profile_id, &path, tier, now_ms);
        self.leagues
            .rival_assignments
            .insert(profile_id.to_string(), assignments.clone());
        let had_existing = !existing.is_empty();
        for (index, assignment) in assignments.iter().enumerate() {
            if index == 0 || !had_existing {
                let firm_name = self.firm_display_name(&assignment.firm_id);
                let subject = if had_existing {
                    "A new rival enters the floor"
                } else {
                    "I'll be watching your tape"
                };
                let body = format!(
                    "{firm_name} is now tracking your public moves. Shared SKUs, auction battles and challenges will appear in the Rivalry Ledger. No hard feelings — just better fills."
                );
                self.push_rival_message(profile_id, &assignment.firm_id, subject, &body, now_ms);
            }
            self.record_rivalry_action(
                Some(profile_id),
                Some(&assignment.firm_id),
                "assignment",
                None,
                0,
                "Rival assigned from public path/tier pool",
                now_ms,
            );
            if self.leagues.rival_challenges.iter().all(|challenge| {
                !(challenge.profile_id == profile_id && challenge.rival_id == assignment.firm_id)
            }) {
                let template_ids: Vec<String> = self
                    .world_events
                    .content
                    .rival_challenges
                    .iter()
                    .map(|template| template.id.clone())
                    .collect();
                if !template_ids.is_empty() {
                    let pick = usize::try_from(
                        splitmix64(
                            self.seed
                                ^ fnv1a(profile_id.as_bytes())
                                ^ fnv1a(assignment.firm_id.as_bytes()),
                        ) % template_ids.len() as u64,
                    )
                    .unwrap_or(0);
                    let _ = self.offer_rival_challenge(
                        profile_id,
                        &assignment.firm_id,
                        &template_ids[pick],
                        now_ms,
                    );
                }
            }
        }
        assignments
    }

    pub(super) fn push_rival_message(
        &mut self,
        profile_id: &str,
        rival_id: &str,
        subject: &str,
        body: &str,
        now_ms: i64,
    ) -> RivalMessage {
        let serial = self.leagues.next_rival_message_serial;
        self.leagues.next_rival_message_serial = serial.saturating_add(1);
        let message = RivalMessage {
            id: serial,
            profile_id: profile_id.to_string(),
            rival_id: rival_id.to_string(),
            subject: sanitize_plain(subject),
            body: sanitize_plain(body),
            at_ms: now_ms,
            read: false,
        };
        self.leagues.rival_messages.push(message.clone());
        if self.leagues.rival_messages.len() > MAX_RIVAL_MESSAGES {
            let overflow = self.leagues.rival_messages.len() - MAX_RIVAL_MESSAGES;
            self.leagues.rival_messages.drain(0..overflow);
        }
        let rival_name = self.firm_display_name(rival_id);
        let world_time_ms = self.world_time_ms;
        if let Some(profile) = self.profile_mut(profile_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "rival_message",
                &format!("{rival_name}: {subject}"),
                body,
            );
        }
        message
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn record_rivalry_action(
        &mut self,
        profile_id: Option<&str>,
        rival_id: Option<&str>,
        kind: &str,
        sku: Option<&str>,
        value_cents: i64,
        note: &str,
        now_ms: i64,
    ) -> RivalryAction {
        let serial = self.leagues.next_rival_action_serial;
        self.leagues.next_rival_action_serial = serial.saturating_add(1);
        let action = RivalryAction {
            id: serial,
            profile_id: profile_id.map(str::to_string),
            rival_id: rival_id.map(str::to_string),
            kind: kind.to_string(),
            sku: sku.map(str::to_string),
            value_cents,
            note: sanitize_plain(note),
            at_ms: now_ms,
        };
        self.leagues.rivalry_actions.push(action.clone());
        if self.leagues.rivalry_actions.len() > MAX_RIVALRY_ACTIONS {
            let overflow = self.leagues.rivalry_actions.len() - MAX_RIVALRY_ACTIONS;
            self.leagues.rivalry_actions.drain(0..overflow);
        }
        action
    }

    /// Hook for Task 11 bots: update a rival firm's public capital snapshot.
    #[allow(clippy::too_many_arguments)]
    pub fn update_rival_capital_observation(
        &mut self,
        firm_id: &str,
        net_worth_cents: i64,
        cash_cents: i64,
        debt_cents: i64,
        weekly_budget_cents: i64,
        source: &str,
        now_ms: i64,
    ) {
        if let Some(observation) = self.leagues.rival_capital.get_mut(firm_id) {
            observation.net_worth_cents = net_worth_cents;
            observation.cash_cents = cash_cents;
            observation.debt_cents = debt_cents;
            observation.weekly_budget_cents = weekly_budget_cents;
            observation.updated_at_ms = now_ms;
            observation.source.clear();
            observation.source.push_str(source);
        } else {
            self.leagues.rival_capital.insert(
                firm_id.to_string(),
                super::state::RivalCapitalObservation {
                    firm_id: firm_id.to_string(),
                    net_worth_cents,
                    cash_cents,
                    debt_cents,
                    weekly_budget_cents,
                    updated_at_ms: now_ms,
                    source: source.to_string(),
                },
            );
        }
    }

    /// Public capital condition indicator (`deep`, `stretching`, `thin`)
    /// derived from public/bot state only.
    #[must_use]
    pub fn rival_capital_condition(&self, firm_id: &str) -> &'static str {
        if let Some(observation) = self.leagues.rival_capital.get(firm_id) {
            if observation.net_worth_cents <= 0
                || observation.cash_cents <= 0
                || observation.debt_cents.saturating_mul(4)
                    >= observation.net_worth_cents.max(0).saturating_mul(3)
                || (observation.weekly_budget_cents > 0
                    && observation.cash_cents < observation.weekly_budget_cents / 10)
            {
                return "thin";
            }
            if observation.debt_cents.saturating_mul(2) >= observation.net_worth_cents
                || (observation.weekly_budget_cents > 0
                    && observation.cash_cents < observation.weekly_budget_cents / 2)
            {
                return "stretching";
            }
            return "deep";
        }
        let aliases = self.firm_actor_aliases(firm_id);
        let mut cash = 0i64;
        let mut found = false;
        for alias in &aliases {
            if let Some(account) = self.venue_accounts.accounts.get(alias) {
                cash = cash
                    .saturating_add(account.market_cents)
                    .saturating_add(account.vault_cents);
                found = true;
            }
        }
        let tier = self
            .firm_profile(firm_id)
            .map_or(2, |firm| firm.capital_tier);
        if !found {
            return match tier {
                1 => "thin",
                2 => "stretching",
                _ => "deep",
            };
        }
        let threshold = self
            .rules
            .bots
            .capital_tiers
            .iter()
            .find(|entry| entry.tier == tier)
            .map_or(500_000, |entry| entry.min_cents);
        if cash <= threshold / 3 {
            "thin"
        } else if cash < threshold {
            "stretching"
        } else {
            "deep"
        }
    }
}
