//! Task T32 firm personality metadata, careers, rebrands, ownership lineage
//! and bounded reputation/trust updates.
//!
//! This layer owns identity/career/reputation metadata only; T43 remains the
//! sole owner of behavioral model parameters (`AgentBehaviorProfile`). All
//! updates are deterministic, bounded, integer-only and driven by persisted
//! game state (seed, world time, realized outcomes).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::identity::{generate_rebrand_parts, personality_metadata_for_id};
use super::{BotFirm, FormerAgent};
use crate::progression::time::day_index;
use crate::valuation::mul_div_sat;
use crate::world::World;
use crate::world_events::state::{MAX_NPC_CHALLENGES, NpcChallengeRecord};

/// Maximum career audit events retained per firm.
pub const MAX_CAREER_EVENTS: usize = 8;
/// Maximum rebrand audit records retained per firm.
pub const MAX_REBRAND_HISTORY: usize = 8;
/// Maximum old names/slugs retained per firm. Older aliases are evicted
/// deterministically (oldest-first) once this cap is reached; the DTO exposes
/// at most 16 combined aliases from the bounded history.
pub const MAX_ALIAS_HISTORY: usize = 8;
/// Maximum career tier.
pub const MAX_CAREER_TIER: u8 = 5;
/// Maximum spin-off lineage generation retained.
pub const MAX_SPIN_OFF_GENERATION: u8 = 8;
/// Lower bound for personality risk tolerance metadata in bps.
pub const MIN_RISK_TOLERANCE_BPS: i64 = 1_000;
/// Upper bound for personality risk tolerance metadata in bps.
pub const MAX_RISK_TOLERANCE_BPS: i64 = 9_000;
/// Minimum planning horizon metadata in ticks.
pub const MIN_HORIZON_TICKS: u32 = 4;
/// Maximum planning horizon metadata in ticks.
pub const MAX_HORIZON_TICKS: u32 = 2_880;
/// Maximum persisted NPC challenge id serial.
pub const MAX_NPC_CHALLENGE_SERIAL: u64 = 1_000_000_000;
/// Minimum trust scalar in bps.
pub const MIN_TRUST_BPS: i64 = 0;
/// Maximum trust scalar in bps.
pub const MAX_TRUST_BPS: i64 = 10_000;
/// Neutral trust scalar in bps.
pub const NEUTRAL_TRUST_BPS: i64 = 5_000;
/// Hard reputation bound.
pub const MAX_REPUTATION: i64 = 1_000;
/// Maximum persisted T32 text/alias length in characters.
const MAX_ALIAS_TEXT_LEN: usize = 80;
const MAX_SHORT_TEXT_LEN: usize = 160;

fn sanitize_text(value: &str, max_len: usize) -> String {
    let cleaned: String = value
        .chars()
        .filter(|ch| !ch.is_control())
        .take(max_len)
        .collect();
    cleaned.trim().to_string()
}

fn sanitize_alias_list(items: &mut Vec<String>) {
    let mut kept_rev: Vec<String> = Vec::new();
    let mut seen = BTreeSet::new();
    for raw in items.iter().rev() {
        let cleaned = sanitize_text(raw, MAX_ALIAS_TEXT_LEN);
        if cleaned.is_empty() {
            continue;
        }
        let key = cleaned.to_ascii_lowercase();
        if seen.insert(key) {
            kept_rev.push(cleaned);
            if kept_rev.len() >= MAX_ALIAS_HISTORY {
                break;
            }
        }
    }
    kept_rev.reverse();
    *items = kept_rev;
}

fn sanitize_career_history(items: &mut Vec<AgentCareerEvent>, max_ms: i64) {
    let mut cleaned: Vec<AgentCareerEvent> = Vec::new();
    for event in items.drain(..) {
        let kind = match event.kind.trim() {
            "promotion" => "promotion".to_string(),
            "demotion" => "demotion".to_string(),
            _ => continue,
        };
        cleaned.push(AgentCareerEvent {
            at_ms: event.at_ms.clamp(0, max_ms.max(0)),
            kind,
            from_tier: event.from_tier.clamp(1, MAX_CAREER_TIER),
            to_tier: event.to_tier.clamp(1, MAX_CAREER_TIER),
            note: sanitize_text(&event.note, MAX_SHORT_TEXT_LEN),
        });
    }
    cleaned.sort_by(|a, b| {
        a.at_ms
            .cmp(&b.at_ms)
            .then_with(|| a.kind.cmp(&b.kind))
            .then_with(|| a.from_tier.cmp(&b.from_tier))
            .then_with(|| a.to_tier.cmp(&b.to_tier))
            .then_with(|| a.note.cmp(&b.note))
    });
    cleaned.dedup();
    if cleaned.len() > MAX_CAREER_EVENTS {
        let overflow = cleaned.len() - MAX_CAREER_EVENTS;
        cleaned.drain(0..overflow);
    }
    *items = cleaned;
}

fn sanitize_rebrand_history(items: &mut Vec<AgentRebrandRecord>, max_ms: i64) {
    let mut cleaned: Vec<AgentRebrandRecord> = Vec::new();
    for record in items.drain(..) {
        let old_name = sanitize_text(&record.old_name, MAX_ALIAS_TEXT_LEN);
        let old_slug = sanitize_text(&record.old_slug, MAX_ALIAS_TEXT_LEN);
        let new_name = sanitize_text(&record.new_name, MAX_ALIAS_TEXT_LEN);
        let new_slug = sanitize_text(&record.new_slug, MAX_ALIAS_TEXT_LEN);
        if old_name.is_empty() && old_slug.is_empty() {
            continue;
        }
        cleaned.push(AgentRebrandRecord {
            at_ms: record.at_ms.clamp(0, max_ms.max(0)),
            old_name,
            old_slug,
            new_name,
            new_slug,
        });
    }
    cleaned.sort_by(|a, b| {
        a.at_ms
            .cmp(&b.at_ms)
            .then_with(|| a.old_slug.cmp(&b.old_slug))
            .then_with(|| a.new_slug.cmp(&b.new_slug))
            .then_with(|| a.old_name.cmp(&b.old_name))
            .then_with(|| a.new_name.cmp(&b.new_name))
    });
    cleaned.dedup();
    if cleaned.len() > MAX_REBRAND_HISTORY {
        let overflow = cleaned.len() - MAX_REBRAND_HISTORY;
        cleaned.drain(0..overflow);
    }
    *items = cleaned;
}

#[allow(clippy::too_many_arguments)]
fn sanitize_t32_scalars(
    id: &str,
    archetype: &str,
    strategy_style: &mut String,
    risk_tolerance_bps: &mut i64,
    horizon_ticks: &mut u32,
    career_tier: &mut u8,
    reputation: &mut i64,
    trust_bps: &mut i64,
    spin_off_generation: &mut u8,
    lineage_root_id: &mut String,
) {
    let (default_style, default_risk, default_horizon) = personality_metadata_for_id(id, archetype);
    let style = sanitize_text(strategy_style, 32);
    *strategy_style = if style.is_empty() {
        default_style
    } else {
        style
    };
    *risk_tolerance_bps = if *risk_tolerance_bps == 0 {
        default_risk
    } else {
        (*risk_tolerance_bps).clamp(MIN_RISK_TOLERANCE_BPS, MAX_RISK_TOLERANCE_BPS)
    };
    *horizon_ticks = if *horizon_ticks == 0 {
        default_horizon
    } else {
        (*horizon_ticks).clamp(MIN_HORIZON_TICKS, MAX_HORIZON_TICKS)
    };
    *career_tier = (*career_tier).clamp(1, MAX_CAREER_TIER);
    *reputation = clamp_reputation(*reputation);
    *trust_bps = clamp_trust(*trust_bps);
    *spin_off_generation = (*spin_off_generation).min(MAX_SPIN_OFF_GENERATION);
    *lineage_root_id = sanitize_text(lineage_root_id, MAX_ALIAS_TEXT_LEN);
}

fn sanitize_former_agent_realism(former: &mut FormerAgent, max_ms: i64) {
    sanitize_t32_scalars(
        &former.id,
        &former.archetype,
        &mut former.strategy_style,
        &mut former.risk_tolerance_bps,
        &mut former.horizon_ticks,
        &mut former.career_tier,
        &mut former.reputation,
        &mut former.trust_bps,
        &mut former.spin_off_generation,
        &mut former.lineage_root_id,
    );
    sanitize_alias_list(&mut former.former_names);
    sanitize_alias_list(&mut former.former_slugs);
    sanitize_rebrand_history(&mut former.rebrand_history, max_ms);
    sanitize_career_history(&mut former.career_history, max_ms);
}

#[allow(clippy::similar_names)]
fn sanitize_npc_challenge(record: &NpcChallengeRecord, max_ms: i64) -> Option<NpcChallengeRecord> {
    let id = sanitize_text(&record.id, MAX_ALIAS_TEXT_LEN);
    if id.is_empty() {
        return None;
    }
    let status = match record.status.trim() {
        "active" | "offered" | "resolved" | "archived" | "declined" => {
            record.status.trim().to_string()
        }
        _ => "archived".to_string(),
    };
    let created_at_ms = record.created_at_ms.clamp(0, max_ms.max(0));
    let updated_at_ms = record.updated_at_ms.clamp(created_at_ms, max_ms.max(0));
    let resolved_at_ms = if status == "active" || status == "offered" || status == "declined" {
        None
    } else {
        Some(
            record
                .resolved_at_ms
                .unwrap_or(updated_at_ms)
                .clamp(created_at_ms, max_ms.max(0)),
        )
    };
    let mut resolution = sanitize_text(&record.resolution, 64);
    if status == "active" || status == "offered" || status == "declined" {
        resolution = if status == "declined" {
            "declined".to_string()
        } else {
            String::new()
        };
    } else if resolution.is_empty() {
        resolution = "expired".to_string();
    }
    let challenger_value_bps = record.challenger_value_bps.clamp(0, 10_000);
    let challenged_value_bps = record.challenged_value_bps.clamp(0, 10_000);
    Some(NpcChallengeRecord {
        id: id.clone(),
        key: if record.key.trim().is_empty() {
            id
        } else {
            sanitize_text(&record.key, MAX_ALIAS_TEXT_LEN)
        },
        firm_a: sanitize_text(&record.firm_a, MAX_ALIAS_TEXT_LEN),
        firm_b: sanitize_text(&record.firm_b, MAX_ALIAS_TEXT_LEN),
        challenger: sanitize_text(&record.challenger, MAX_ALIAS_TEXT_LEN),
        challenged: sanitize_text(&record.challenged, MAX_ALIAS_TEXT_LEN),
        kind: {
            let kind = sanitize_text(&record.kind, 32);
            if kind.is_empty() {
                "liquidity_share".to_string()
            } else {
                kind
            }
        },
        status,
        target_bps: record.target_bps.clamp(1, 5_000),
        challenger_value_bps,
        challenged_value_bps,
        created_at_ms,
        resolved_at_ms,
        updated_at_ms,
        resolution,
    })
}

fn npc_challenge_serial_from_id(id: &str) -> u64 {
    id.strip_prefix("npc_chal_")
        .and_then(|value| value.parse::<u64>().ok())
        .unwrap_or(0)
}

/// Default neutral trust scalar for legacy/new firms.
#[must_use]
pub const fn default_trust_bps() -> i64 {
    NEUTRAL_TRUST_BPS
}

/// Whether a trust value equals the neutral default (omitted from snapshots).
#[must_use]
pub const fn is_default_trust(value: &i64) -> bool {
    *value == NEUTRAL_TRUST_BPS
}

/// One bounded career transition record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentCareerEvent {
    /// Game time of the change.
    #[serde(default)]
    pub at_ms: i64,
    /// `promotion` or `demotion`.
    #[serde(default)]
    pub kind: String,
    /// Previous career tier.
    #[serde(default)]
    pub from_tier: u8,
    /// New career tier.
    #[serde(default)]
    pub to_tier: u8,
    /// Short public reason.
    #[serde(default)]
    pub note: String,
}

/// One bounded rebrand audit record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentRebrandRecord {
    /// Game time of the rebrand.
    #[serde(default)]
    pub at_ms: i64,
    /// Previous display name.
    #[serde(default)]
    pub old_name: String,
    /// Previous slug.
    #[serde(default)]
    pub old_slug: String,
    /// New display name.
    #[serde(default)]
    pub new_name: String,
    /// New slug.
    #[serde(default)]
    pub new_slug: String,
}

fn push_bounded<T>(items: &mut Vec<T>, value: T, cap: usize) {
    items.push(value);
    if items.len() > cap {
        let overflow = items.len() - cap;
        items.drain(0..overflow);
    }
}

fn push_alias_bounded(items: &mut Vec<String>, value: &str, cap: usize) {
    let value = value.trim();
    if value.is_empty() {
        return;
    }
    if items
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(value))
    {
        return;
    }
    items.push(value.to_string());
    if items.len() > cap {
        let overflow = items.len() - cap;
        items.drain(0..overflow);
    }
}

fn clamp_reputation(value: i64) -> i64 {
    value.clamp(-MAX_REPUTATION, MAX_REPUTATION)
}

fn clamp_trust(value: i64) -> i64 {
    value.clamp(MIN_TRUST_BPS, MAX_TRUST_BPS)
}

impl World {
    /// Deterministically clamps/prunes all persisted T32/T33 state on snapshot
    /// load: bot/former personality scalar bounds, bounded histories/aliases,
    /// invalid/future timestamps, and bounded NPC challenge records/serial.
    pub fn hydrate_agent_realism(&mut self) {
        let max_ms = self.world_time_ms.max(0);
        let current_day = day_index(max_ms);
        for bot in self.bots.bots.values_mut() {
            sanitize_t32_scalars(
                &bot.id,
                &bot.archetype,
                &mut bot.strategy_style,
                &mut bot.risk_tolerance_bps,
                &mut bot.horizon_ticks,
                &mut bot.career_tier,
                &mut bot.reputation,
                &mut bot.trust_bps,
                &mut bot.spin_off_generation,
                &mut bot.lineage_root_id,
            );
            sanitize_alias_list(&mut bot.former_names);
            sanitize_alias_list(&mut bot.former_slugs);
            sanitize_rebrand_history(&mut bot.rebrand_history, max_ms);
            sanitize_career_history(&mut bot.career_history, max_ms);
            bot.last_reputation_day = bot.last_reputation_day.filter(|day| *day <= current_day);
            bot.last_career_review_day =
                bot.last_career_review_day.filter(|day| *day <= current_day);
        }
        for former in self.bots.former_agents.values_mut() {
            sanitize_former_agent_realism(former, max_ms);
        }
        let mut challenges: Vec<NpcChallengeRecord> = self
            .leagues
            .npc_challenges
            .drain(..)
            .filter_map(|record| sanitize_npc_challenge(&record, max_ms))
            .collect();
        challenges.sort_by(|a, b| {
            let a_open = a.status == "active" || a.status == "offered";
            let b_open = b.status == "active" || b.status == "offered";
            b_open
                .cmp(&a_open)
                .then_with(|| b.updated_at_ms.cmp(&a.updated_at_ms))
                .then_with(|| a.id.cmp(&b.id))
        });
        let mut seen_ids = BTreeSet::new();
        challenges.retain(|challenge| seen_ids.insert(challenge.id.clone()));
        challenges.truncate(MAX_NPC_CHALLENGES);
        challenges.sort_by(|a, b| a.id.cmp(&b.id));
        let has_challenges = !challenges.is_empty();
        let next_from_ids = challenges
            .iter()
            .map(|challenge| npc_challenge_serial_from_id(&challenge.id))
            .max()
            .unwrap_or(0)
            .saturating_add(1);
        let persisted_serial = self
            .leagues
            .next_npc_challenge_serial
            .min(MAX_NPC_CHALLENGE_SERIAL);
        self.leagues.npc_challenges = challenges;
        self.leagues.next_npc_challenge_serial = if persisted_serial == 0 && !has_challenges {
            0
        } else {
            persisted_serial.max(next_from_ids).max(1)
        };
        let guard_cap = 4_096;
        if self.leagues.npc_rivalry_daily_guards.len() > guard_cap {
            let mut keys: Vec<(i64, String)> = self
                .leagues
                .npc_rivalry_daily_guards
                .iter()
                .map(|(key, guard)| (guard.last_seen_ms, key.clone()))
                .collect();
            keys.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            let overflow = keys.len().saturating_sub(guard_cap);
            for (_, key) in keys.into_iter().take(overflow) {
                self.leagues.npc_rivalry_daily_guards.remove(&key);
            }
        }
        for guard in self.leagues.npc_rivalry_daily_guards.values_mut() {
            guard.last_seen_ms = guard.last_seen_ms.clamp(0, max_ms);
            guard.last_effect_day = guard.last_effect_day.filter(|day| *day <= current_day);
            guard.last_story_day = guard.last_story_day.filter(|day| *day <= current_day);
            guard.last_challenge_day = guard.last_challenge_day.filter(|day| *day <= current_day);
        }
    }

    /// Resolves a firm id, slug, display name or historical alias to its
    /// stable canonical firm id. Unknown inputs are returned trimmed.
    #[must_use]
    pub fn canonical_firm_id(&self, firm_id: &str) -> String {
        let trimmed = firm_id.trim();
        if trimmed.is_empty() {
            return String::new();
        }
        if self.bots.bots.contains_key(trimmed)
            || self.bots.former_agents.contains_key(trimmed)
            || self.bots.frozen_agents.contains_key(trimmed)
            || self.leagues.content.firm(trimmed).is_some()
            || self
                .leagues
                .content
                .analysts
                .iter()
                .any(|analyst| analyst.id == trimmed)
        {
            return trimmed.to_string();
        }
        if let Some(mapped) = self.agent_alias_index.get(trimmed) {
            return mapped.clone();
        }
        if let Some((_, mapped)) = self
            .agent_alias_index
            .iter()
            .find(|(alias, _)| alias.eq_ignore_ascii_case(trimmed))
        {
            return mapped.clone();
        }
        let matches_alias =
            |name: &str, slug: &str, former_names: &[String], former_slugs: &[String]| {
                name.eq_ignore_ascii_case(trimmed)
                    || (!slug.is_empty() && slug.eq_ignore_ascii_case(trimmed))
                    || former_names.iter().any(|n| n.eq_ignore_ascii_case(trimmed))
                    || former_slugs.iter().any(|s| s.eq_ignore_ascii_case(trimmed))
            };
        for (id, bot) in &self.bots.bots {
            if matches_alias(&bot.name, &bot.slug, &bot.former_names, &bot.former_slugs) {
                return id.clone();
            }
        }
        for (id, former) in &self.bots.former_agents {
            if matches_alias(
                &former.name,
                &former.slug,
                &former.former_names,
                &former.former_slugs,
            ) {
                return id.clone();
            }
        }
        for (id, frozen) in &self.bots.frozen_agents {
            if frozen.name.eq_ignore_ascii_case(trimmed) {
                return id.clone();
            }
        }
        for firm in &self.leagues.content.firms {
            if firm.name.eq_ignore_ascii_case(trimmed) || firm.id.eq_ignore_ascii_case(trimmed) {
                return firm.id.clone();
            }
        }
        for analyst in &self.leagues.content.analysts {
            if analyst.name.eq_ignore_ascii_case(trimmed)
                || analyst.id.eq_ignore_ascii_case(trimmed)
            {
                return analyst.id.clone();
            }
        }
        trimmed.to_string()
    }

    fn used_brand_sets(&self) -> (BTreeSet<String>, BTreeSet<String>) {
        let mut names = BTreeSet::new();
        let mut slugs = BTreeSet::new();
        for bot in self.bots.bots.values() {
            names.insert(bot.name.clone());
            if !bot.slug.is_empty() {
                slugs.insert(bot.slug.clone());
            }
            for name in &bot.former_names {
                names.insert(name.clone());
            }
            for slug in &bot.former_slugs {
                slugs.insert(slug.clone());
            }
        }
        for former in self.bots.former_agents.values() {
            names.insert(former.name.clone());
            if !former.slug.is_empty() {
                slugs.insert(former.slug.clone());
            }
            for name in &former.former_names {
                names.insert(name.clone());
            }
            for slug in &former.former_slugs {
                slugs.insert(slug.clone());
            }
        }
        for frozen in self.bots.frozen_agents.values() {
            if !frozen.name.is_empty() {
                names.insert(frozen.name.clone());
            }
        }
        for firm in &self.leagues.content.firms {
            names.insert(firm.name.clone());
            slugs.insert(firm.id.clone());
        }
        for analyst in &self.leagues.content.analysts {
            names.insert(analyst.name.clone());
            slugs.insert(analyst.id.clone());
        }
        (names, slugs)
    }

    /// Deterministic, collision-safe rebrand preserving the stable firm id,
    /// actor id, accounts and historical alias resolution. Returns `None` for
    /// unknown/inactive firms.
    pub fn rebrand_agent(&mut self, firm_id: &str, now_ms: i64) -> Option<AgentRebrandRecord> {
        let canonical = self.canonical_firm_id(firm_id);
        let is_active = self
            .bots
            .bots
            .get(&canonical)
            .is_some_and(BotFirm::is_active);
        if !is_active {
            return None;
        }
        let bot = self.bots.bots.get(&canonical)?.clone();
        let old_name = bot.name.clone();
        let old_slug = bot.slug.clone();
        let (used_names, used_slugs) = self.used_brand_sets();
        let pools = self.agent_identities.clone();
        let rebrand_serial =
            u64::try_from(bot.rebrand_history.len().saturating_add(1)).unwrap_or(1);
        let seed = self.seed
            ^ u64::try_from(now_ms).unwrap_or(0).rotate_left(17)
            ^ rebrand_serial.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let (new_name, new_slug, initials, tagline, bio) = generate_rebrand_parts(
            seed,
            &bot.id,
            &old_slug,
            &bot.archetype,
            &pools,
            &used_names,
            &used_slugs,
        );
        if new_name.eq_ignore_ascii_case(&old_name) && new_slug == old_slug {
            return None;
        }
        let record = AgentRebrandRecord {
            at_ms: now_ms,
            old_name: old_name.clone(),
            old_slug: old_slug.clone(),
            new_name: new_name.clone(),
            new_slug: new_slug.clone(),
        };
        let stored = self.bots.bots.get_mut(&canonical)?;
        stored.name.clone_from(&new_name);
        stored.slug.clone_from(&new_slug);
        stored.initials = initials;
        stored.tagline = tagline;
        stored.bio = bio;
        push_alias_bounded(&mut stored.former_names, &old_name, MAX_ALIAS_HISTORY);
        push_alias_bounded(&mut stored.former_slugs, &old_slug, MAX_ALIAS_HISTORY);
        push_bounded(
            &mut stored.rebrand_history,
            record.clone(),
            MAX_REBRAND_HISTORY,
        );
        self.rebuild_agent_alias_indexes();
        self.revision = self.revision.saturating_add(1);
        Some(record)
    }

    /// Records a bounded deterministic behavior outcome for one firm.
    /// `now_ms` is an audit-compatibility parameter reserved for future
    /// persisted outcome timestamps; clamping is immediate and revision-based.
    pub fn record_agent_behavior_outcome(
        &mut self,
        firm_id: &str,
        reputation_delta: i64,
        trust_delta: i64,
        now_ms: i64,
    ) -> bool {
        let canonical = self.canonical_firm_id(firm_id);
        let Some(bot) = self.bots.bots.get_mut(&canonical) else {
            return false;
        };
        if !bot.is_active() {
            return false;
        }
        let before = (bot.reputation, bot.trust_bps);
        bot.reputation = clamp_reputation(bot.reputation.saturating_add(reputation_delta));
        bot.trust_bps = clamp_trust(bot.trust_bps.saturating_add(trust_delta));
        let changed = before != (bot.reputation, bot.trust_bps);
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
        let _ = now_ms;
        changed
    }

    /// Deterministic daily reputation/trust update and decay from persisted
    /// realized outcomes and repution events. Idempotent per game day.
    pub fn refresh_agent_reputation(&mut self, now_ms: i64) -> usize {
        let day = day_index(now_ms);
        let ids: Vec<String> = self
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active() && bot.last_reputation_day != Some(day))
            .map(|bot| bot.id.clone())
            .collect();
        if ids.is_empty() {
            return 0;
        }
        let mut changed = 0usize;
        for firm_id in ids {
            let Some(bot_snapshot) = self.bots.bots.get(&firm_id).cloned() else {
                continue;
            };
            let realized_delta = bot_snapshot
                .realized_pnl_cents
                .saturating_sub(bot_snapshot.last_reputation_realized_pnl_cents);
            let edge_bps = mul_div_sat(
                realized_delta,
                10_000,
                bot_snapshot.initial_capital_cents.max(1),
            )
            .clamp(-2_000, 2_000);
            let rep_decayed = bot_snapshot.reputation.saturating_sub(mul_div_sat(
                bot_snapshot.reputation,
                500,
                10_000,
            ));
            let trust_decayed = bot_snapshot.trust_bps.saturating_sub(mul_div_sat(
                bot_snapshot.trust_bps.saturating_sub(NEUTRAL_TRUST_BPS),
                500,
                10_000,
            ));
            let next_rep = clamp_reputation(rep_decayed.saturating_add(edge_bps / 40));
            let next_trust = clamp_trust(trust_decayed.saturating_add(edge_bps / 20));
            let Some(bot) = self.bots.bots.get_mut(&firm_id) else {
                continue;
            };
            if bot.reputation != next_rep || bot.trust_bps != next_trust {
                changed = changed.saturating_add(1);
            }
            bot.reputation = next_rep;
            bot.trust_bps = next_trust;
            bot.last_reputation_day = Some(day);
            bot.last_reputation_realized_pnl_cents = bot.realized_pnl_cents;
        }
        if changed > 0 {
            self.revision = self.revision.saturating_add(1);
        }
        changed
    }

    fn push_career_event(bot: &mut BotFirm, event: AgentCareerEvent) {
        push_bounded(&mut bot.career_history, event, MAX_CAREER_EVENTS);
    }

    /// Promotes one active firm by one bounded career tier.
    pub fn promote_agent(&mut self, firm_id: &str, now_ms: i64) -> Option<AgentCareerEvent> {
        let canonical = self.canonical_firm_id(firm_id);
        let bot = self.bots.bots.get_mut(&canonical)?;
        if !bot.is_active() || bot.career_tier >= MAX_CAREER_TIER {
            return None;
        }
        let from_tier = bot.career_tier.max(1);
        let to_tier = from_tier.saturating_add(1).min(MAX_CAREER_TIER);
        bot.career_tier = to_tier;
        bot.promotions = bot.promotions.saturating_add(1);
        let event = AgentCareerEvent {
            at_ms: now_ms,
            kind: "promotion".to_string(),
            from_tier,
            to_tier,
            note: "Promoted on strong reputation and trust".to_string(),
        };
        Self::push_career_event(bot, event.clone());
        self.revision = self.revision.saturating_add(1);
        Some(event)
    }

    /// Demotes one active firm by one bounded career tier (never below 1).
    pub fn demote_agent(&mut self, firm_id: &str, now_ms: i64) -> Option<AgentCareerEvent> {
        let canonical = self.canonical_firm_id(firm_id);
        let bot = self.bots.bots.get_mut(&canonical)?;
        if !bot.is_active() || bot.career_tier <= 1 {
            return None;
        }
        let from_tier = bot.career_tier.max(1);
        let to_tier = from_tier.saturating_sub(1).max(1);
        bot.career_tier = to_tier;
        bot.demotions = bot.demotions.saturating_add(1);
        let event = AgentCareerEvent {
            at_ms: now_ms,
            kind: "demotion".to_string(),
            from_tier,
            to_tier,
            note: "Demoted on weak outcomes and trust".to_string(),
        };
        Self::push_career_event(bot, event.clone());
        self.revision = self.revision.saturating_add(1);
        Some(event)
    }

    /// Deterministic daily career review: promotions/demotions from bounded
    /// reputation/trust. Idempotent per game day.
    pub fn refresh_agent_careers(&mut self, now_ms: i64) -> usize {
        let day = day_index(now_ms);
        let ids: Vec<String> = self
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active() && bot.last_career_review_day != Some(day))
            .map(|bot| bot.id.clone())
            .collect();
        if ids.is_empty() {
            return 0;
        }
        let mut changes = 0usize;
        for firm_id in ids {
            let Some(bot) = self.bots.bots.get(&firm_id).cloned() else {
                continue;
            };
            if let Some(stored) = self.bots.bots.get_mut(&firm_id) {
                stored.last_career_review_day = Some(day);
            }
            let tier = bot.career_tier.max(1);
            let promote = tier < MAX_CAREER_TIER
                && (bot.reputation >= 200_i64.saturating_mul(i64::from(tier))
                    || bot.trust_bps >= 6_500_i64.saturating_add(400 * i64::from(tier)));
            let demote = tier > 1
                && (bot.reputation <= -200_i64.saturating_mul(i64::from(tier))
                    || bot.trust_bps <= 2_000);
            let event = if promote {
                self.promote_agent(&firm_id, now_ms)
            } else if demote {
                self.demote_agent(&firm_id, now_ms)
            } else {
                None
            };
            if event.is_some() {
                changes = changes.saturating_add(1);
            }
        }
        changes
    }

    /// Per-tick hook for bounded reputation/career updates (daily idempotent).
    pub fn on_agent_realism_tick(&mut self, now_ms: i64) {
        if !self.bots.initialized {
            return;
        }
        let _ = self.refresh_agent_reputation(now_ms);
        let _ = self.refresh_agent_careers(now_ms);
    }

    fn firm_reputation_trust(&self, firm_id: &str) -> (i64, i64) {
        let canonical = self.canonical_firm_id(firm_id);
        if let Some(bot) = self.bots.bots.get(&canonical) {
            return (clamp_reputation(bot.reputation), clamp_trust(bot.trust_bps));
        }
        if let Some(former) = self.bots.former_agents.get(&canonical) {
            return (
                clamp_reputation(former.reputation),
                clamp_trust(former.trust_bps),
            );
        }
        (0, NEUTRAL_TRUST_BPS)
    }

    /// Bounded partner reliability preference bonus in bps.
    #[must_use]
    pub fn agent_partner_reliability_bonus_bps(&self, firm_id: &str) -> i64 {
        let (rep, trust) = self.firm_reputation_trust(firm_id);
        (rep / 20)
            .saturating_add((trust - NEUTRAL_TRUST_BPS) / 100)
            .clamp(-100, 100)
    }

    /// Bounded order-flow preference bonus in bps (spread tightening credit).
    #[must_use]
    pub fn agent_order_flow_bonus_bps(&self, firm_id: &str) -> i64 {
        let (rep, trust) = self.firm_reputation_trust(firm_id);
        (rep / 100)
            .saturating_add((trust - NEUTRAL_TRUST_BPS) / 500)
            .clamp(-40, 40)
    }

    /// Bounded credit pricing adjustment in bps (positive = better risk).
    #[must_use]
    pub fn agent_credit_reputation_adjustment_bps(&self, firm_id: &str) -> i64 {
        let (rep, trust) = self.firm_reputation_trust(firm_id);
        (rep / 10)
            .saturating_add((trust - NEUTRAL_TRUST_BPS) / 50)
            .clamp(-250, 250)
    }

    /// Public helper used by credit risk pricing.
    #[must_use]
    pub(crate) fn agent_trust_credit_component_bps(&self, actor_id: &str) -> i64 {
        self.bots
            .bots
            .values()
            .find(|bot| bot.actor_id == actor_id)
            .map_or(0, |bot| {
                (clamp_trust(bot.trust_bps) - NEUTRAL_TRUST_BPS) / 2
            })
            .clamp(-2_500, 2_500)
    }
}
