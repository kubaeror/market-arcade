//! Bounded NPC-vs-NPC challenge lifecycle (Task T32).
//!
//! Challenges are deterministic metadata derived from real active rivalry
//! records (public fill/quote overlap and liquidity share). They never move
//! funds or mint rewards; storage is bounded and challenges archive when a
//! participant retires/bankrupts.

use super::super::state::{
    MAX_NPC_CHALLENGES, MAX_NPC_CHALLENGES_PER_FIRM, NpcChallengeRecord, NpcChallengeView,
};
use crate::progression::time::DAY_MS;
use crate::world::World;

const NPC_CHALLENGE_MIN_SCORE: i64 = 100;
const NPC_CHALLENGE_LEAD_BPS: i64 = 300;
const NPC_CHALLENGE_TTL_MS: i64 = 7 * DAY_MS;
const MAX_NEW_CHALLENGES_PER_REFRESH: usize = 4;

impl World {
    /// Refreshes bounded NPC challenge records from active rivalry stats.
    #[allow(clippy::similar_names, clippy::too_many_lines)]
    pub(crate) fn update_npc_challenges(&mut self, now_ms: i64, day: u64) {
        let mut challenges = self.leagues.npc_challenges.clone();
        let records = self.leagues.npc_rivalries.clone();
        for challenge in &mut challenges {
            if challenge.status != "active" {
                continue;
            }
            let active_a = self.firm_is_active(&challenge.firm_a);
            let active_b = self.firm_is_active(&challenge.firm_b);
            if !active_a || !active_b {
                challenge.status = "archived".to_string();
                challenge.resolved_at_ms = Some(now_ms);
                challenge.resolution = "archived_firm_inactive".to_string();
                challenge.updated_at_ms = now_ms;
                continue;
            }
            if let Some(record) = records.get(&challenge.key) {
                let (challenger_value, challenged_value) = if record.firm_a == challenge.challenger
                {
                    (record.a_liquidity_share_bps, record.b_liquidity_share_bps)
                } else {
                    (record.b_liquidity_share_bps, record.a_liquidity_share_bps)
                };
                challenge.challenger_value_bps = challenger_value;
                challenge.challenged_value_bps = challenged_value;
                if challenger_value >= challenged_value.saturating_add(NPC_CHALLENGE_LEAD_BPS) {
                    challenge.status = "resolved".to_string();
                    challenge.resolved_at_ms = Some(now_ms);
                    challenge.resolution = "challenger_won".to_string();
                } else if challenged_value
                    >= challenger_value.saturating_add(NPC_CHALLENGE_LEAD_BPS)
                {
                    challenge.status = "resolved".to_string();
                    challenge.resolved_at_ms = Some(now_ms);
                    challenge.resolution = "challenged_won".to_string();
                } else if now_ms.saturating_sub(challenge.created_at_ms) >= NPC_CHALLENGE_TTL_MS {
                    challenge.status = "resolved".to_string();
                    challenge.resolved_at_ms = Some(now_ms);
                    challenge.resolution = "expired".to_string();
                }
            } else if now_ms.saturating_sub(challenge.created_at_ms) >= NPC_CHALLENGE_TTL_MS {
                challenge.status = "resolved".to_string();
                challenge.resolved_at_ms = Some(now_ms);
                challenge.resolution = "expired_no_rivalry".to_string();
            }
            challenge.updated_at_ms = now_ms;
        }

        let max_open = usize::from(self.rules.simulation.rivalry.max_open_challenges_per_agent)
            .clamp(1, MAX_NPC_CHALLENGES_PER_FIRM);
        let mut active_counts: std::collections::BTreeMap<String, usize> =
            std::collections::BTreeMap::new();
        for challenge in &challenges {
            if challenge.status == "active" {
                *active_counts
                    .entry(challenge.challenger.clone())
                    .or_insert(0) += 1;
                *active_counts
                    .entry(challenge.challenged.clone())
                    .or_insert(0) += 1;
            }
        }
        let mut candidates: Vec<(i64, String)> = records
            .iter()
            .filter(|(_, record)| {
                record.status == "active"
                    && record.competition_score >= NPC_CHALLENGE_MIN_SCORE
                    && self.firm_is_active(&record.firm_a)
                    && self.firm_is_active(&record.firm_b)
                    && self
                        .leagues
                        .npc_rivalry_daily_guards
                        .get(&record.key)
                        .and_then(|guard| guard.last_challenge_day)
                        != Some(day)
            })
            .map(|(key, record)| (record.competition_score, key.clone()))
            .collect();
        candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let mut created = 0usize;
        for (_, key) in candidates {
            if created >= MAX_NEW_CHALLENGES_PER_REFRESH {
                break;
            }
            let Some(record) = records.get(&key) else {
                continue;
            };
            let (challenger, challenged) =
                if record.a_liquidity_share_bps >= record.b_liquidity_share_bps {
                    (record.firm_a.clone(), record.firm_b.clone())
                } else {
                    (record.firm_b.clone(), record.firm_a.clone())
                };
            let challenger_open = active_counts.get(&challenger).copied().unwrap_or(0);
            let challenged_open = active_counts.get(&challenged).copied().unwrap_or(0);
            if challenger_open >= max_open || challenged_open >= max_open {
                continue;
            }
            let serial = self.leagues.next_npc_challenge_serial.max(1);
            self.leagues.next_npc_challenge_serial = serial.saturating_add(1);
            let (challenger_value_bps, challenged_value_bps) = if challenger == record.firm_a {
                (record.a_liquidity_share_bps, record.b_liquidity_share_bps)
            } else {
                (record.b_liquidity_share_bps, record.a_liquidity_share_bps)
            };
            challenges.push(NpcChallengeRecord {
                id: format!("npc_chal_{serial}"),
                key: key.clone(),
                firm_a: record.firm_a.clone(),
                firm_b: record.firm_b.clone(),
                challenger: challenger.clone(),
                challenged: challenged.clone(),
                kind: "liquidity_share".to_string(),
                status: "active".to_string(),
                target_bps: (challenger_value_bps - challenged_value_bps).clamp(1, 5_000),
                challenger_value_bps,
                challenged_value_bps,
                created_at_ms: now_ms,
                resolved_at_ms: None,
                updated_at_ms: now_ms,
                resolution: String::new(),
            });
            *active_counts.entry(challenger).or_insert(0) += 1;
            *active_counts.entry(challenged).or_insert(0) += 1;
            if let Some(guard) = self.leagues.npc_rivalry_daily_guards.get_mut(&key) {
                guard.last_challenge_day = Some(day);
                guard.last_seen_ms = guard.last_seen_ms.max(now_ms);
            }
            created += 1;
        }
        while challenges.len() > MAX_NPC_CHALLENGES {
            let victim = challenges
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    (a.status == "active")
                        .cmp(&(b.status == "active"))
                        .then_with(|| a.created_at_ms.cmp(&b.created_at_ms))
                        .then_with(|| a.id.cmp(&b.id))
                })
                .map(|(index, _)| index);
            match victim {
                Some(index) => {
                    challenges.remove(index);
                }
                None => break,
            }
        }
        self.leagues.npc_challenges = challenges;
    }

    fn npc_challenge_view(&self, record: &NpcChallengeRecord) -> NpcChallengeView {
        NpcChallengeView {
            id: record.id.clone(),
            key: record.key.clone(),
            firm_a: record.firm_a.clone(),
            firm_b: record.firm_b.clone(),
            firm_a_name: self.firm_display_name(&record.firm_a),
            firm_b_name: self.firm_display_name(&record.firm_b),
            challenger: record.challenger.clone(),
            challenged: record.challenged.clone(),
            challenger_name: self.firm_display_name(&record.challenger),
            challenged_name: self.firm_display_name(&record.challenged),
            kind: record.kind.clone(),
            status: record.status.clone(),
            target_bps: record.target_bps,
            challenger_value_bps: record.challenger_value_bps,
            challenged_value_bps: record.challenged_value_bps,
            created_at_ms: record.created_at_ms,
            resolved_at_ms: record.resolved_at_ms,
            updated_at_ms: record.updated_at_ms,
            resolution: record.resolution.clone(),
        }
    }

    /// Public bounded NPC challenge feed.
    #[must_use]
    pub fn npc_challenges_view(&self, limit: usize) -> Vec<NpcChallengeView> {
        let mut records: Vec<&NpcChallengeRecord> = self.leagues.npc_challenges.iter().collect();
        records.sort_by(|a, b| {
            (a.status != "active")
                .cmp(&(b.status != "active"))
                .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
                .then_with(|| a.id.cmp(&b.id))
        });
        records
            .into_iter()
            .take(limit.clamp(1, MAX_NPC_CHALLENGES))
            .map(|record| self.npc_challenge_view(record))
            .collect()
    }

    /// Public bounded NPC challenges involving one firm.
    #[must_use]
    pub fn npc_challenges_for_firm(&self, firm_id: &str, limit: usize) -> Vec<NpcChallengeView> {
        let canonical = self.canonical_firm_id(firm_id);
        let mut records: Vec<&NpcChallengeRecord> = self
            .leagues
            .npc_challenges
            .iter()
            .filter(|record| {
                record.firm_a == canonical
                    || record.firm_b == canonical
                    || record.challenger == canonical
                    || record.challenged == canonical
            })
            .collect();
        records.sort_by(|a, b| {
            (a.status != "active")
                .cmp(&(b.status != "active"))
                .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
                .then_with(|| a.id.cmp(&b.id))
        });
        records
            .into_iter()
            .take(limit.clamp(1, MAX_NPC_CHALLENGES))
            .map(|record| self.npc_challenge_view(record))
            .collect()
    }
}
