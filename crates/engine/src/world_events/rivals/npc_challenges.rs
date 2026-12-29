//! Bounded NPC-vs-NPC challenge lifecycle (Task T32).
//!
//! Challenges are deterministic metadata derived from real active rivalry
//! records (public fill/quote overlap and liquidity share). They never move
//! funds or mint rewards; storage is bounded and challenges archive when a
//! participant retires/bankrupts.

use super::super::state::{
    MAX_NPC_CHALLENGES, MAX_NPC_CHALLENGES_PER_FIRM, NpcChallengeRecord, NpcChallengeView,
};
use crate::progression::time::{DAY_MS, day_index};
use crate::sim::bots::MAX_NPC_CHALLENGE_SERIAL;
use crate::world::World;

const NPC_CHALLENGE_MIN_SCORE: i64 = 100;
const NPC_CHALLENGE_LEAD_BPS: i64 = 300;
const NPC_CHALLENGE_TTL_MS: i64 = 7 * DAY_MS;
const MAX_NEW_CHALLENGES_PER_REFRESH: usize = 4;

impl World {
    /// Refreshes bounded NPC challenge records from active rivalry stats.
    #[allow(clippy::similar_names, clippy::too_many_lines)]
    pub(crate) fn update_npc_challenges(&mut self, now_ms: i64, day: u64) {
        let mut challenges = std::mem::take(&mut self.leagues.npc_challenges);
        let records = std::mem::take(&mut self.leagues.npc_rivalries);
        for challenge in &mut challenges {
            if challenge.status != "offered" && challenge.status != "active" {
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
            if challenge.status == "offered" {
                if now_ms.saturating_sub(challenge.created_at_ms) >= NPC_CHALLENGE_TTL_MS {
                    challenge.status = "resolved".to_string();
                    challenge.resolved_at_ms = Some(now_ms);
                    challenge.resolution = "expired".to_string();
                    challenge.updated_at_ms = now_ms;
                }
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
        let mut open_keys: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
        for challenge in &challenges {
            if challenge.status == "active" || challenge.status == "offered" {
                *active_counts
                    .entry(challenge.challenger.clone())
                    .or_insert(0) += 1;
                *active_counts
                    .entry(challenge.challenged.clone())
                    .or_insert(0) += 1;
                open_keys.insert(challenge.key.clone());
            }
        }
        let mut candidates: Vec<(i64, &str)> = records
            .iter()
            .filter(|(key, record)| {
                record.status == "active"
                    && record.competition_score >= NPC_CHALLENGE_MIN_SCORE
                    && !open_keys.contains(key.as_str())
                    && self.firm_is_active(&record.firm_a)
                    && self.firm_is_active(&record.firm_b)
                    && self
                        .leagues
                        .npc_rivalry_daily_guards
                        .get(key.as_str())
                        .and_then(|guard| guard.last_challenge_day)
                        != Some(day)
            })
            .map(|(key, record)| (record.competition_score, key.as_str()))
            .collect();
        candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        let mut created = 0usize;
        for (_, key) in candidates {
            if created >= MAX_NEW_CHALLENGES_PER_REFRESH {
                break;
            }
            let Some(record) = records.get(key) else {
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
            let serial = self
                .leagues
                .next_npc_challenge_serial
                .clamp(1, MAX_NPC_CHALLENGE_SERIAL);
            self.leagues.next_npc_challenge_serial =
                serial.saturating_add(1).min(MAX_NPC_CHALLENGE_SERIAL);
            let (challenger_value_bps, challenged_value_bps) = if challenger == record.firm_a {
                (record.a_liquidity_share_bps, record.b_liquidity_share_bps)
            } else {
                (record.b_liquidity_share_bps, record.a_liquidity_share_bps)
            };
            challenges.push(NpcChallengeRecord {
                id: format!("npc_chal_{serial}"),
                key: key.to_string(),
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
            if let Some(guard) = self.leagues.npc_rivalry_daily_guards.get_mut(key) {
                guard.last_challenge_day = Some(day);
                guard.last_seen_ms = guard.last_seen_ms.max(now_ms);
            }
            created += 1;
        }
        self.leagues.npc_rivalries = records;
        Self::trim_npc_challenges(&mut challenges);
        if created > 0 || challenges.windows(2).any(|pair| pair[0].id > pair[1].id) {
            challenges.sort_by(|a, b| a.id.cmp(&b.id));
        }
        self.leagues.npc_challenges = challenges;
    }

    /// Deterministically trims NPC challenges to the persisted cap, evicting
    /// non-open/oldest records first.
    fn trim_npc_challenges(challenges: &mut Vec<NpcChallengeRecord>) {
        while challenges.len() > MAX_NPC_CHALLENGES {
            let victim = challenges
                .iter()
                .enumerate()
                .min_by(|(_, a), (_, b)| {
                    let a_open = a.status == "active" || a.status == "offered";
                    let b_open = b.status == "active" || b.status == "offered";
                    a_open
                        .cmp(&b_open)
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
    }

    fn open_npc_challenge_count(&self, firm_id: &str) -> usize {
        self.leagues
            .npc_challenges
            .iter()
            .filter(|record| {
                (record.status == "active" || record.status == "offered")
                    && (record.challenger == firm_id || record.challenged == firm_id)
            })
            .count()
    }

    fn next_npc_challenge_id(&mut self) -> String {
        let serial = self
            .leagues
            .next_npc_challenge_serial
            .clamp(1, MAX_NPC_CHALLENGE_SERIAL);
        self.leagues.next_npc_challenge_serial =
            serial.saturating_add(1).min(MAX_NPC_CHALLENGE_SERIAL);
        format!("npc_chal_{serial}")
    }

    /// Public deterministic refresh helper for tests/operator hooks; applies
    /// the same bounded challenge lifecycle as the normal rivalry tick.
    pub fn refresh_npc_challenges(&mut self, now_ms: i64) {
        let day = day_index(now_ms);
        self.update_npc_challenges(now_ms, day);
    }

    /// Deterministically proposes a bounded offered NPC challenge between two
    /// active firms (metadata only; no ledger/account movement).
    #[must_use]
    #[allow(clippy::similar_names)]
    pub fn propose_npc_challenge(
        &mut self,
        challenger_firm: &str,
        challenged_firm: &str,
        now_ms: i64,
    ) -> Option<NpcChallengeRecord> {
        let challenger = self.canonical_firm_id(challenger_firm);
        let challenged = self.canonical_firm_id(challenged_firm);
        if challenger.is_empty()
            || challenged.is_empty()
            || challenger == challenged
            || !self.firm_is_active(&challenger)
            || !self.firm_is_active(&challenged)
        {
            return None;
        }
        let max_open = usize::from(self.rules.simulation.rivalry.max_open_challenges_per_agent)
            .clamp(1, MAX_NPC_CHALLENGES_PER_FIRM);
        if self.open_npc_challenge_count(&challenger) >= max_open
            || self.open_npc_challenge_count(&challenged) >= max_open
        {
            return None;
        }
        if self.leagues.npc_challenges.len() >= MAX_NPC_CHALLENGES {
            let mut challenges = self.leagues.npc_challenges.clone();
            Self::trim_npc_challenges(&mut challenges);
            self.leagues.npc_challenges = challenges;
            if self.leagues.npc_challenges.len() >= MAX_NPC_CHALLENGES {
                return None;
            }
        }
        let (key, firm_a, firm_b) = if challenger <= challenged {
            (
                format!("{challenger}|{challenged}"),
                challenger.clone(),
                challenged.clone(),
            )
        } else {
            (
                format!("{challenged}|{challenger}"),
                challenged.clone(),
                challenger.clone(),
            )
        };
        if self.leagues.npc_challenges.iter().any(|record| {
            record.key == key && (record.status == "active" || record.status == "offered")
        }) {
            return None;
        }
        let record = NpcChallengeRecord {
            id: self.next_npc_challenge_id(),
            key,
            firm_a,
            firm_b,
            challenger: challenger.clone(),
            challenged,
            kind: "liquidity_share".to_string(),
            status: "offered".to_string(),
            target_bps: NPC_CHALLENGE_LEAD_BPS,
            challenger_value_bps: 0,
            challenged_value_bps: 0,
            created_at_ms: now_ms.max(0),
            resolved_at_ms: None,
            updated_at_ms: now_ms.max(0),
            resolution: String::new(),
        };
        self.leagues.npc_challenges.push(record.clone());
        self.leagues.npc_challenges.sort_by(|a, b| a.id.cmp(&b.id));
        self.revision = self.revision.saturating_add(1);
        Some(record)
    }

    /// Accepts an offered NPC challenge (idempotent for already-active).
    pub fn accept_npc_challenge(
        &mut self,
        challenge_id: &str,
        now_ms: i64,
    ) -> Option<NpcChallengeRecord> {
        let challenge_id = challenge_id.trim();
        let record = self
            .leagues
            .npc_challenges
            .iter_mut()
            .find(|record| record.id == challenge_id)?;
        match record.status.as_str() {
            "active" => Some(record.clone()),
            "offered" => {
                record.status = "active".to_string();
                record.updated_at_ms = now_ms.max(0);
                let result = record.clone();
                self.revision = self.revision.saturating_add(1);
                Some(result)
            }
            _ => None,
        }
    }

    /// Declines an offered/active NPC challenge (idempotent for already
    /// declined). No funds move; status resolves as `declined`.
    pub fn decline_npc_challenge(
        &mut self,
        challenge_id: &str,
        now_ms: i64,
    ) -> Option<NpcChallengeRecord> {
        let challenge_id = challenge_id.trim();
        let record = self
            .leagues
            .npc_challenges
            .iter_mut()
            .find(|record| record.id == challenge_id)?;
        if record.status == "resolved" && record.resolution == "declined" {
            return Some(record.clone());
        }
        if record.status != "offered" && record.status != "active" {
            return None;
        }
        record.status = "resolved".to_string();
        record.resolution = "declined".to_string();
        record.resolved_at_ms = Some(now_ms.max(0));
        record.updated_at_ms = now_ms.max(0);
        let result = record.clone();
        self.revision = self.revision.saturating_add(1);
        Some(result)
    }

    fn npc_challenge_view(&self, record: &NpcChallengeRecord) -> NpcChallengeView {
        let status = if (record.status == "active" || record.status == "offered")
            && (!self.firm_is_active(&record.firm_a) || !self.firm_is_active(&record.firm_b))
        {
            "archived".to_string()
        } else {
            record.status.clone()
        };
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
            target_bps: record.target_bps,
            challenger_value_bps: record.challenger_value_bps,
            challenged_value_bps: record.challenged_value_bps,
            created_at_ms: record.created_at_ms,
            resolved_at_ms: record.resolved_at_ms,
            updated_at_ms: record.updated_at_ms,
            resolution: record.resolution.clone(),
            status,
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
