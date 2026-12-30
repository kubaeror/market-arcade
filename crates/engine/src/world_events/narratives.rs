//! Task T33 config-gated syndicates/factions, inter-faction flow, seasonal
//! narrative arcs and legacy hall read models.
//!
//! Everything here is deterministic metadata derived from persisted seed,
//! game time, active firm metadata and the real public tape/archives. Factions
//! never own a shared account or pooled balance: each member keeps its own
//! isolated ledger account. When `simulation.narratives_enabled` is false no
//! state is read/mutated and read models stay empty.

use std::collections::{BTreeMap, BTreeSet};

use super::state::{
    FactionRecord, FactionView, InterFactionFlowRecord, InterFactionFlowView, LegacyHallEntry,
    LegacyHallEntryView, LegacyHallView, MAX_FACTION_ARCHIVED_MEMBERS, MAX_FACTION_MEMBERS,
    MAX_FACTIONS, MAX_INTER_FACTION_FLOWS, MAX_LEGACY_HALL_ENTRIES, MAX_NARRATIVE_ARCS,
    NarrativeArcRecord, NarrativeArcView, NarrativesState, NarrativesView,
};
use crate::progression::time::{day_index, week_index};
use crate::util::FastHashMap;
use crate::world::World;

const FACTION_DEFS: [(&str, &str, &str, &str, &[&str]); 5] = [
    (
        "faction_obsidian",
        "Obsidian Cartel",
        "syndicate",
        "Liquidity is leverage.",
        &["liquidity", "contrarian", "accumulation", "market_maker"],
    ),
    (
        "faction_foundry",
        "Foundry Guild",
        "syndicate",
        "Craft every edge.",
        &["craft", "value", "research", "unboxer_alchemist"],
    ),
    (
        "faction_momentum",
        "Momentum Bloc",
        "faction",
        "Ride the tape.",
        &["momentum", "event", "casual", "flipper"],
    ),
    (
        "faction_anchor",
        "Anchor Trust",
        "faction",
        "Price remembers value.",
        &["value", "long_horizon", "research", "collector_fund"],
    ),
    (
        "faction_ring",
        "Carnival Ring",
        "faction",
        "Open, trade, repeat.",
        &["event", "casual", "craft", "analyst"],
    ),
];

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn bounded_push<T>(items: &mut Vec<T>, value: T, cap: usize) {
    items.push(value);
    if items.len() > cap {
        let overflow = items.len() - cap;
        items.drain(0..overflow);
    }
}

fn add_faction_total(
    totals: &mut BTreeMap<String, (i64, u64)>,
    faction_id: &str,
    gross_cents: i64,
) {
    if let Some(stats) = totals.get_mut(faction_id) {
        stats.0 = stats.0.saturating_add(gross_cents);
        stats.1 = stats.1.saturating_add(1);
    } else {
        totals.insert(faction_id.to_string(), (gross_cents, 1));
    }
}

impl World {
    /// Whether config-gated narrative/faction metadata is enabled.
    #[must_use]
    pub fn narratives_enabled(&self) -> bool {
        self.rules.simulation.narratives_enabled
    }

    fn faction_defs() -> Vec<(
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static [&'static str],
    )> {
        FACTION_DEFS.to_vec()
    }

    fn score_faction_for_bot(
        &self,
        firm_id: &str,
        style: &str,
        traits: &[String],
        archetype: &str,
        alignment: &[String],
    ) -> i64 {
        let mut matches = 0i64;
        let style = style.trim();
        if !style.is_empty() && alignment.iter().any(|value| value.as_str() == style) {
            matches = matches.saturating_add(4);
        }
        if alignment.iter().any(|value| value.as_str() == archetype) {
            matches = matches.saturating_add(2);
        }
        for trait_id in traits.iter().take(6) {
            if alignment
                .iter()
                .any(|value| value.as_str() == trait_id.as_str())
            {
                matches = matches.saturating_add(1);
            }
        }
        let first_alignment = alignment.first().map_or("", String::as_str);
        let tie = i64::try_from(
            (self.seed
                ^ fnv1a(firm_id.as_bytes())
                ^ fnv1a(style.as_bytes())
                ^ fnv1a(archetype.as_bytes())
                ^ fnv1a(first_alignment.as_bytes()))
                % 97,
        )
        .unwrap_or(0);
        matches.saturating_mul(100).saturating_add(tie)
    }

    #[allow(clippy::too_many_lines)]
    fn form_factions(&self, now_ms: i64) -> Vec<FactionRecord> {
        let defs = Self::faction_defs();
        let old: BTreeMap<String, FactionRecord> = self
            .leagues
            .narratives
            .factions
            .iter()
            .map(|faction| (faction.id.clone(), faction.clone()))
            .collect();
        let mut factions: Vec<FactionRecord> = defs
            .into_iter()
            .take(MAX_FACTIONS)
            .map(|(id, name, kind, motto, alignment)| {
                let created_at_ms = old
                    .get(id)
                    .map_or(now_ms, |existing| existing.created_at_ms);
                FactionRecord {
                    id: id.to_string(),
                    name: name.to_string(),
                    kind: kind.to_string(),
                    motto: motto.to_string(),
                    alignment_traits: alignment.iter().map(|value| (*value).to_string()).collect(),
                    member_ids: Vec::new(),
                    archived_member_ids: Vec::new(),
                    leader_id: None,
                    created_at_ms,
                    updated_at_ms: now_ms,
                }
            })
            .collect();
        let faction_index: BTreeMap<String, usize> = factions
            .iter()
            .enumerate()
            .map(|(index, faction)| (faction.id.clone(), index))
            .collect();
        let mut assigned: BTreeMap<String, String> = old
            .iter()
            .flat_map(|(faction_id, record)| {
                record
                    .member_ids
                    .iter()
                    .chain(record.archived_member_ids.iter())
                    .map(move |member| (member.clone(), faction_id.clone()))
            })
            .collect();
        let active: Vec<_> = {
            let mut values: Vec<_> = self
                .bots
                .bots
                .values()
                .filter(|bot| bot.is_active())
                .collect();
            values.sort_by(|a, b| a.id.cmp(&b.id));
            values
        };
        for bot in active {
            if let Some(parent) = bot.parent_firm_id.as_deref()
                && let Some(parent_faction) = assigned.get(parent)
                && bot
                    .id
                    .bytes()
                    .fold(0_u64, |acc, byte| acc.wrapping_add(u64::from(byte)))
                    % 4
                    != 0
                && let Some(index) = faction_index.get(parent_faction).copied()
                && factions[index].member_ids.len() < MAX_FACTION_MEMBERS
            {
                factions[index].member_ids.push(bot.id.clone());
                assigned.insert(bot.id.clone(), parent_faction.clone());
                continue;
            }
            let mut best: Option<(i64, usize)> = None;
            for (index, faction) in factions.iter().enumerate() {
                if faction.member_ids.len() >= MAX_FACTION_MEMBERS {
                    continue;
                }
                let score = self.score_faction_for_bot(
                    &bot.id,
                    &bot.strategy_style,
                    &bot.strategy_traits,
                    &bot.archetype,
                    &faction.alignment_traits,
                );
                // Prefer existing ownership grouping deterministically.
                let ownership_bonus = if assigned
                    .get(bot.parent_firm_id.as_deref().unwrap_or(""))
                    .is_some_and(|parent_faction| parent_faction == &faction.id)
                {
                    25
                } else {
                    0
                };
                let total = score.saturating_add(ownership_bonus);
                let better = match best {
                    None => true,
                    Some((best_score, best_index)) => {
                        total > best_score
                            || (total == best_score
                                && faction.id.as_str() < factions[best_index].id.as_str())
                    }
                };
                if better {
                    best = Some((total, index));
                }
            }
            if let Some((_, index)) = best {
                let faction_id = factions[index].id.clone();
                factions[index].member_ids.push(bot.id.clone());
                assigned.insert(bot.id.clone(), faction_id);
            }
        }
        // Preserve prior membership for retired firms as archived members.
        let former_ids: BTreeSet<String> = self.bots.former_agents.keys().cloned().collect();
        for faction in &mut factions {
            let previous: Vec<String> = old.get(&faction.id).map_or_default(|record| {
                record
                    .member_ids
                    .iter()
                    .chain(record.archived_member_ids.iter())
                    .cloned()
                    .collect()
            });
            for member in previous {
                if former_ids.contains(&member) && !faction.archived_member_ids.contains(&member) {
                    bounded_push(
                        &mut faction.archived_member_ids,
                        member,
                        MAX_FACTION_ARCHIVED_MEMBERS,
                    );
                }
            }
            if faction
                .leader_id
                .as_ref()
                .is_none_or(|leader| !faction.member_ids.contains(leader))
            {
                faction.leader_id = faction.member_ids.first().cloned();
            }
        }
        factions.retain(|faction| {
            !faction.member_ids.is_empty() || !faction.archived_member_ids.is_empty()
        });
        for faction in &mut factions {
            faction.member_ids.sort();
            faction.member_ids.dedup();
            faction.archived_member_ids.sort();
            faction.archived_member_ids.dedup();
        }
        factions.sort_by(|a, b| a.id.cmp(&b.id));
        factions
    }

    fn compute_faction_flows(
        &self,
        factions: &[FactionRecord],
    ) -> (BTreeMap<String, (i64, u64)>, Vec<InterFactionFlowRecord>) {
        let mut firm_to_faction: BTreeMap<String, String> = BTreeMap::new();
        for faction in factions {
            for member_id in faction
                .member_ids
                .iter()
                .chain(faction.archived_member_ids.iter())
            {
                firm_to_faction.insert(member_id.clone(), faction.id.clone());
            }
        }
        let mut fallback_actor_firms: FastHashMap<&str, &str> = FastHashMap::default();
        for (id, bot) in &self.bots.bots {
            fallback_actor_firms
                .entry(bot.actor_id.as_str())
                .or_insert(id.as_str());
        }
        for (id, former) in &self.bots.former_agents {
            fallback_actor_firms
                .entry(former.actor_id.as_str())
                .or_insert(id.as_str());
        }
        let resolve_firm = |actor_id: &str| -> Option<&str> {
            if let Some(firm) = self.agent_alias_index.get(actor_id) {
                return Some(firm.as_str());
            }
            fallback_actor_firms.get(actor_id).copied()
        };
        let mut totals: BTreeMap<String, (i64, u64)> = BTreeMap::new();
        let mut flows: BTreeMap<String, InterFactionFlowRecord> = BTreeMap::new();
        for entry in &self.tape.entries {
            let buyer_firm = resolve_firm(&entry.buyer_id);
            let seller_firm = resolve_firm(&entry.seller_id);
            let buyer_faction = buyer_firm
                .and_then(|firm| firm_to_faction.get(firm))
                .map(String::as_str);
            let seller_faction = seller_firm
                .and_then(|firm| firm_to_faction.get(firm))
                .map(String::as_str);
            if let Some(faction_id) = buyer_faction {
                add_faction_total(&mut totals, faction_id, entry.gross_cents);
            }
            if let Some(faction_id) = seller_faction
                && Some(faction_id) != buyer_faction
            {
                add_faction_total(&mut totals, faction_id, entry.gross_cents);
            }
            if let (Some(a), Some(b)) = (buyer_faction, seller_faction)
                && a != b
            {
                let (first, second) = if a <= b { (a, b) } else { (b, a) };
                let key = format!("{first}|{second}");
                if let Some(flow) = flows.get_mut(&key) {
                    flow.volume_cents = flow.volume_cents.saturating_add(entry.gross_cents);
                    flow.trade_count = flow.trade_count.saturating_add(1);
                    flow.last_trade_ms = flow.last_trade_ms.max(entry.world_time_ms);
                } else {
                    flows.insert(
                        key.clone(),
                        InterFactionFlowRecord {
                            key,
                            faction_a: first.to_string(),
                            faction_b: second.to_string(),
                            volume_cents: entry.gross_cents,
                            trade_count: 1,
                            last_trade_ms: 0.max(entry.world_time_ms),
                        },
                    );
                }
            }
        }
        let mut flows: Vec<InterFactionFlowRecord> = flows.into_values().collect();
        flows.sort_by(|a, b| {
            b.volume_cents
                .cmp(&a.volume_cents)
                .then_with(|| b.trade_count.cmp(&a.trade_count))
                .then_with(|| a.key.cmp(&b.key))
        });
        flows.truncate(MAX_INTER_FACTION_FLOWS);
        (totals, flows)
    }

    fn build_narrative_arcs(
        &self,
        now_ms: i64,
        factions: &[FactionRecord],
        totals: &BTreeMap<String, (i64, u64)>,
    ) -> Vec<NarrativeArcRecord> {
        let season_weeks = u64::from(self.season_weeks()).max(1);
        let season_index = week_index(now_ms) / season_weeks;
        let meta = self.calendar_season_metadata(season_index);
        let leader = factions
            .iter()
            .max_by(|a, b| {
                let va = totals.get(&a.id).map_or(0, |v| v.0);
                let vb = totals.get(&b.id).map_or(0, |v| v.0);
                va.cmp(&vb).then_with(|| b.id.cmp(&a.id))
            })
            .map(|faction| (faction.id.clone(), faction.name.clone()));
        let summary = if let Some((_, leader_name)) = &leader {
            format!(
                "{} — {} leads the season book under the {} rotation.",
                meta.title, leader_name, meta.rotation
            )
        } else {
            format!(
                "{} — {} season opens across the agent economy.",
                meta.title, meta.rotation
            )
        };
        let existing_started = self
            .leagues
            .narratives
            .arcs
            .iter()
            .find(|arc| arc.season_index == season_index)
            .map_or(now_ms, |arc| arc.started_at_ms);
        let mut arcs = self.leagues.narratives.arcs.clone();
        let arc = NarrativeArcRecord {
            id: format!("arc_{season_index}"),
            season_index,
            title: meta.title,
            theme: meta.theme,
            rotation: meta.rotation,
            campaign: meta.campaign,
            leader_faction_id: leader.as_ref().map(|(id, _)| id.clone()),
            leader_faction_name: leader.map_or_else(String::new, |(_, name)| name),
            summary,
            started_at_ms: existing_started,
            updated_at_ms: now_ms,
        };
        if let Some(existing) = arcs.iter_mut().find(|a| a.season_index == season_index) {
            *existing = arc;
        } else {
            arcs.push(arc);
        }
        arcs.sort_by_key(|a| a.season_index);
        if arcs.len() > MAX_NARRATIVE_ARCS {
            let overflow = arcs.len() - MAX_NARRATIVE_ARCS;
            arcs.drain(0..overflow);
        }
        arcs
    }

    fn legacy_former_tape_stats(&self, formers_aliases: &[Vec<String>]) -> Vec<(i64, u64)> {
        let mut alias_stats: FastHashMap<&str, (i64, u64)> = FastHashMap::default();
        for aliases in formers_aliases {
            for alias in aliases {
                alias_stats.entry(alias.as_str()).or_insert((0, 0));
            }
        }
        for entry in &self.tape.entries {
            let buyer = entry.buyer_id.as_str();
            if let Some(stats) = alias_stats.get_mut(buyer) {
                stats.0 = stats.0.saturating_add(entry.gross_cents);
                stats.1 = stats.1.saturating_add(1);
            }
            let seller = entry.seller_id.as_str();
            if seller != buyer
                && let Some(stats) = alias_stats.get_mut(seller)
            {
                stats.0 = stats.0.saturating_add(entry.gross_cents);
                stats.1 = stats.1.saturating_add(1);
            }
        }
        formers_aliases
            .iter()
            .map(|aliases| {
                let mut volume = 0i64;
                let mut prints = 0u64;
                for alias in aliases {
                    if let Some((alias_volume, alias_prints)) = alias_stats.get(alias.as_str()) {
                        volume = volume.saturating_add(*alias_volume);
                        prints = prints.saturating_add(*alias_prints);
                    }
                }
                (volume, prints)
            })
            .collect()
    }

    fn build_legacy_entries(&self, factions: &[FactionRecord]) -> Vec<LegacyHallEntry> {
        let formers: Vec<_> = self.bots.former_agents.values().collect();
        let formers_aliases: Vec<Vec<String>> = formers
            .iter()
            .map(|former| self.firm_actor_aliases(&former.id))
            .collect();
        let former_stats = self.legacy_former_tape_stats(&formers_aliases);
        let mut entries: Vec<LegacyHallEntry> = formers
            .into_iter()
            .zip(former_stats)
            .map(|(former, (public_volume_cents, public_prints))| {
                let mut aliases: Vec<String> = Vec::new();
                let mut push = |value: &str| {
                    let value = value.trim();
                    if !value.is_empty()
                        && !aliases.iter().any(|existing: &String| existing == value)
                    {
                        aliases.push(value.to_string());
                    }
                };
                for record in &former.rebrand_history {
                    push(&record.old_name);
                    push(&record.old_slug);
                }
                for name in &former.former_names {
                    push(name);
                }
                for slug in &former.former_slugs {
                    push(slug);
                }
                aliases.truncate(16);
                let obituary = self
                    .world_events
                    .obituaries
                    .iter()
                    .find(|obituary| obituary.firm_id == former.id)
                    .map_or_else(
                        || match former.status {
                            crate::sim::bots::AgentStatus::Bankrupt => {
                                format!("{} closed its books in bankruptcy.", former.name)
                            }
                            crate::sim::bots::AgentStatus::Retired => {
                                format!("{} retired from active trading.", former.name)
                            }
                            _ => format!("{} left the active roster.", former.name),
                        },
                        |obituary| obituary.note.clone(),
                    );
                let faction = factions.iter().find(|faction| {
                    faction.archived_member_ids.contains(&former.id)
                        || faction.member_ids.contains(&former.id)
                });
                LegacyHallEntry {
                    firm_id: former.id.clone(),
                    slug: former.slug.clone(),
                    name: former.name.clone(),
                    archetype: former.archetype.clone(),
                    status: former.status.as_str().to_string(),
                    career_tier: former.career_tier.max(1),
                    reputation: former.reputation.clamp(-1_000, 1_000),
                    trust_bps: former.trust_bps.clamp(0, 10_000),
                    public_volume_cents,
                    public_prints,
                    aliases,
                    parent_firm_id: former.parent_firm_id.clone(),
                    archived_at_ms: former.archived_at_ms,
                    obituary,
                    faction_id: faction.map(|faction| faction.id.clone()),
                    faction_name: faction.map(|faction| faction.name.clone()),
                }
            })
            .collect();
        entries.sort_by(|a, b| {
            b.archived_at_ms
                .cmp(&a.archived_at_ms)
                .then_with(|| a.firm_id.cmp(&b.firm_id))
        });
        entries.truncate(MAX_LEGACY_HALL_ENTRIES);
        entries
    }

    /// Clears stale in-memory narrative state when the feature is disabled.
    /// Already-empty disabled worlds are untouched (no revision bump).
    fn clear_disabled_narratives(&mut self) {
        if self.narratives_enabled() {
            return;
        }
        if !self.leagues.narratives.is_empty() {
            self.leagues.narratives = NarrativesState::default();
            self.revision = self.revision.saturating_add(1);
        }
    }

    /// Deterministic narrative/faction/legacy refresh. When disabled this
    /// clears any previously populated narrative state deterministically and
    /// is a no-op when state is already empty.
    pub fn refresh_narratives(&mut self, now_ms: i64) {
        if !self.narratives_enabled() {
            self.clear_disabled_narratives();
            return;
        }
        let factions = self.form_factions(now_ms);
        let (totals, flows) = self.compute_faction_flows(&factions);
        let arcs = self.build_narrative_arcs(now_ms, &factions, &totals);
        let legacy_entries = self.build_legacy_entries(&factions);
        let day = day_index(now_ms);
        let state = NarrativesState {
            initialized: true,
            last_refresh_ms: now_ms,
            last_refresh_day: Some(day),
            factions,
            inter_faction_flows: flows,
            arcs,
            legacy_entries,
        };
        if self.leagues.narratives != state {
            self.leagues.narratives = state;
            self.revision = self.revision.saturating_add(1);
        }
    }

    /// Daily narrative hook called from world-events tick.
    pub(crate) fn narrative_daily_tick(&mut self, now_ms: i64) {
        if !self.narratives_enabled() {
            self.clear_disabled_narratives();
            return;
        }
        let day = day_index(now_ms);
        if self.leagues.narratives.initialized
            && self.leagues.narratives.last_refresh_day == Some(day)
        {
            return;
        }
        self.refresh_narratives(now_ms);
    }

    /// Public narratives overview read model.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn narratives_view(&self) -> NarrativesView {
        if !self.narratives_enabled() {
            return NarrativesView::default();
        }
        let state = &self.leagues.narratives;
        let (totals, _) = self.compute_faction_flows(&state.factions);
        let total_volume: i64 = totals.values().map(|(volume, _)| *volume).sum();
        let factions: Vec<FactionView> = state
            .factions
            .iter()
            .map(|faction| {
                let (volume, prints) = totals.get(&faction.id).copied().unwrap_or((0, 0));
                let account_count = faction
                    .member_ids
                    .iter()
                    .filter(|member| {
                        self.bots.bots.get(*member).is_some_and(|bot| {
                            bot.is_active()
                                && self.venue_accounts.accounts.contains_key(&bot.actor_id)
                        })
                    })
                    .count();
                FactionView {
                    id: faction.id.clone(),
                    name: faction.name.clone(),
                    kind: faction.kind.clone(),
                    motto: faction.motto.clone(),
                    alignment_traits: faction.alignment_traits.clone(),
                    member_ids: faction.member_ids.clone(),
                    archived_member_ids: faction.archived_member_ids.clone(),
                    member_count: u32::try_from(faction.member_ids.len()).unwrap_or(u32::MAX),
                    active_member_count: u32::try_from(faction.member_ids.len())
                        .unwrap_or(u32::MAX),
                    archived_member_count: u32::try_from(faction.archived_member_ids.len())
                        .unwrap_or(u32::MAX),
                    member_accounts: u32::try_from(account_count).unwrap_or(u32::MAX),
                    leader_id: faction.leader_id.clone(),
                    public_volume_cents: volume,
                    public_prints: prints,
                    trade_count: prints,
                    influence_bps: if total_volume > 0 {
                        i64::try_from(
                            i128::from(volume.max(0)) * 10_000 / i128::from(total_volume.max(1)),
                        )
                        .unwrap_or(0)
                        .clamp(0, 10_000)
                    } else {
                        0
                    },
                    created_at_ms: faction.created_at_ms,
                    updated_at_ms: faction.updated_at_ms,
                }
            })
            .collect();
        let faction_names: BTreeMap<&str, &str> = state
            .factions
            .iter()
            .map(|faction| (faction.id.as_str(), faction.name.as_str()))
            .collect();
        let flows: Vec<InterFactionFlowView> = state
            .inter_faction_flows
            .iter()
            .map(|flow| InterFactionFlowView {
                key: flow.key.clone(),
                faction_a: flow.faction_a.clone(),
                faction_b: flow.faction_b.clone(),
                faction_a_name: faction_names
                    .get(flow.faction_a.as_str())
                    .copied()
                    .unwrap_or(flow.faction_a.as_str())
                    .to_string(),
                faction_b_name: faction_names
                    .get(flow.faction_b.as_str())
                    .copied()
                    .unwrap_or(flow.faction_b.as_str())
                    .to_string(),
                volume_cents: flow.volume_cents,
                trade_count: flow.trade_count,
                last_trade_ms: flow.last_trade_ms,
            })
            .collect();
        let arcs: Vec<NarrativeArcView> = state
            .arcs
            .iter()
            .map(|arc| NarrativeArcView {
                id: arc.id.clone(),
                season_index: arc.season_index,
                title: arc.title.clone(),
                theme: arc.theme.clone(),
                rotation: arc.rotation.clone(),
                campaign: arc.campaign.clone(),
                leader_faction_id: arc.leader_faction_id.clone(),
                leader_faction_name: arc.leader_faction_name.clone(),
                summary: arc.summary.clone(),
                started_at_ms: arc.started_at_ms,
                updated_at_ms: arc.updated_at_ms,
            })
            .collect();
        NarrativesView {
            enabled: true,
            factions,
            inter_faction_flows: flows,
            arcs,
            legacy_entry_count: state.legacy_entries.len(),
        }
    }

    /// Public legacy hall read model: archived former stats/old aliases,
    /// obituaries and seasonal arcs. Empty when narratives are disabled.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn legacy_hall_view(&self, now_ms: i64) -> LegacyHallView {
        if !self.narratives_enabled() {
            return LegacyHallView::default();
        }
        let state = &self.leagues.narratives;
        let entries: Vec<LegacyHallEntryView> = state
            .legacy_entries
            .iter()
            .map(|entry| LegacyHallEntryView {
                firm_id: entry.firm_id.clone(),
                slug: entry.slug.clone(),
                name: entry.name.clone(),
                archetype: entry.archetype.clone(),
                status: entry.status.clone(),
                career_tier: entry.career_tier,
                reputation: entry.reputation,
                trust_bps: entry.trust_bps,
                public_volume_cents: entry.public_volume_cents,
                public_prints: entry.public_prints,
                aliases: entry.aliases.clone(),
                parent_firm_id: entry.parent_firm_id.clone(),
                archived_at_ms: entry.archived_at_ms,
                obituary: entry.obituary.clone(),
                faction_id: entry.faction_id.clone(),
                faction_name: entry.faction_name.clone(),
            })
            .collect();
        let seasonal_arcs: Vec<NarrativeArcView> = state
            .arcs
            .iter()
            .map(|arc| NarrativeArcView {
                id: arc.id.clone(),
                season_index: arc.season_index,
                title: arc.title.clone(),
                theme: arc.theme.clone(),
                rotation: arc.rotation.clone(),
                campaign: arc.campaign.clone(),
                leader_faction_id: arc.leader_faction_id.clone(),
                leader_faction_name: arc.leader_faction_name.clone(),
                summary: arc.summary.clone(),
                started_at_ms: arc.started_at_ms,
                updated_at_ms: arc.updated_at_ms,
            })
            .collect();
        let mut obituaries = self.world_events.obituaries.clone();
        obituaries.sort_by(|a, b| {
            a.closed_at_ms
                .cmp(&b.closed_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        if obituaries.len() > 200 {
            let overflow = obituaries.len() - 200;
            obituaries.drain(0..overflow);
        }
        let mut season_champions: Vec<super::state::SeasonChampionView> = Vec::new();
        for season in self.leagues.league.seasons.iter().rev().take(12) {
            let mut champions: Vec<&super::state::SeasonChampion> =
                season.champions.values().collect();
            champions.sort_by(|a, b| {
                a.division_id
                    .cmp(&b.division_id)
                    .then_with(|| a.name.cmp(&b.name))
            });
            for champion in champions.into_iter().take(8) {
                let participant_type = if champion.bot_id.is_some() {
                    "bot"
                } else if champion.profile_id.is_some() {
                    "profile"
                } else {
                    "unknown"
                };
                let participant_id = champion
                    .bot_id
                    .clone()
                    .or_else(|| champion.profile_id.clone())
                    .unwrap_or_else(|| champion.name.clone());
                season_champions.push(super::state::SeasonChampionView {
                    season_index: season.season_index,
                    season_title: if season.title.is_empty() {
                        format!("Season {}", season.season_index.saturating_add(1))
                    } else {
                        season.title.clone()
                    },
                    rotation: season.rotation.clone(),
                    theme: season.theme.clone(),
                    division_id: champion.division_id.clone(),
                    participant_id,
                    participant_type: participant_type.to_string(),
                    name: champion.name.clone(),
                    points_cents: champion.points_cents,
                });
                if season_champions.len() >= 24 {
                    break;
                }
            }
            if season_champions.len() >= 24 {
                break;
            }
        }
        let narrative_event_history = if self.market_events_enabled() {
            let mut history: Vec<crate::market_events::MarketEventView> = self
                .market_events_view()
                .history
                .into_iter()
                .rev()
                .take(16)
                .collect();
            history.sort_by(|a, b| {
                b.resolved_at_ms
                    .cmp(&a.resolved_at_ms)
                    .then_with(|| a.id.cmp(&b.id))
            });
            history
        } else {
            Vec::new()
        };
        LegacyHallView {
            enabled: true,
            entries,
            obituaries,
            seasonal_arcs,
            season_champions,
            narrative_event_history,
            generated_at_ms: now_ms,
        }
    }

    /// Faction metadata (id, name) for one firm; `None` when disabled or not
    /// assigned.
    #[must_use]
    pub fn firm_faction_metadata(&self, firm_id: &str) -> (Option<String>, Option<String>) {
        if !self.narratives_enabled() {
            return (None, None);
        }
        let canonical = self.canonical_firm_id(firm_id);
        for faction in &self.leagues.narratives.factions {
            if faction.member_ids.iter().any(|id| id == &canonical)
                || faction
                    .archived_member_ids
                    .iter()
                    .any(|id| id == &canonical)
            {
                return (Some(faction.id.clone()), Some(faction.name.clone()));
            }
        }
        for entry in &self.leagues.narratives.legacy_entries {
            if entry.firm_id == canonical {
                return (entry.faction_id.clone(), entry.faction_name.clone());
            }
        }
        (None, None)
    }

    /// Hydrates/clamps narrative state on legacy snapshot load and clears it
    /// when narratives are disabled.
    pub fn hydrate_narratives(&mut self) {
        if !self.narratives_enabled() {
            self.leagues.narratives = NarrativesState::default();
            return;
        }
        let state = &mut self.leagues.narratives;
        state.factions.truncate(MAX_FACTIONS);
        for faction in &mut state.factions {
            faction.member_ids.truncate(MAX_FACTION_MEMBERS);
            faction.member_ids.sort();
            faction.member_ids.dedup();
            faction
                .archived_member_ids
                .truncate(MAX_FACTION_ARCHIVED_MEMBERS);
            faction.archived_member_ids.sort();
            faction.archived_member_ids.dedup();
        }
        state.factions.sort_by(|a, b| a.id.cmp(&b.id));
        state.inter_faction_flows.truncate(MAX_INTER_FACTION_FLOWS);
        state.arcs.truncate(MAX_NARRATIVE_ARCS);
        state.legacy_entries.truncate(MAX_LEGACY_HALL_ENTRIES);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::bots::BotFirm;

    const T0: i64 = 1_700_006_400_000;

    fn test_world() -> World {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        crate::world::initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
    }

    fn tape_entry(
        id: u64,
        world_time_ms: i64,
        sku: &str,
        gross_cents: i64,
        buyer: &str,
        seller: &str,
    ) -> crate::tape::TapeEntry {
        crate::tape::TapeEntry {
            id,
            world_time_ms,
            revision: 0,
            sku: sku.to_string(),
            qty: 1,
            unit_price_cents: gross_cents,
            gross_cents,
            venue: domain::enums::Venue::Market,
            buyer_id: buyer.to_string(),
            buyer_label: None,
            seller_id: seller.to_string(),
            seller_label: None,
            side: None,
            trade_id: None,
            order_id: None,
            maker_order_id: None,
            related_ids: Vec::new(),
            big_print: false,
            fee_cents: 0,
        }
    }

    fn faction(id: &str, members: &[&str], archived: &[&str]) -> FactionRecord {
        FactionRecord {
            id: id.to_string(),
            name: id.to_string(),
            member_ids: members.iter().map(|member| (*member).to_string()).collect(),
            archived_member_ids: archived
                .iter()
                .map(|member| (*member).to_string())
                .collect(),
            ..FactionRecord::default()
        }
    }

    #[allow(clippy::too_many_lines)]
    fn legacy_form_factions_reference(
        world: &World,
        now_ms: i64,
    ) -> (Vec<FactionRecord>, bool, bool) {
        let defs = World::faction_defs();
        let old: BTreeMap<String, FactionRecord> = world
            .leagues
            .narratives
            .factions
            .iter()
            .map(|faction| (faction.id.clone(), faction.clone()))
            .collect();
        let mut factions: Vec<FactionRecord> = defs
            .into_iter()
            .take(MAX_FACTIONS)
            .map(|(id, name, kind, motto, alignment)| {
                let created_at_ms = old
                    .get(id)
                    .map_or(now_ms, |existing| existing.created_at_ms);
                FactionRecord {
                    id: id.to_string(),
                    name: name.to_string(),
                    kind: kind.to_string(),
                    motto: motto.to_string(),
                    alignment_traits: alignment.iter().map(|value| (*value).to_string()).collect(),
                    member_ids: Vec::new(),
                    archived_member_ids: Vec::new(),
                    leader_id: None,
                    created_at_ms,
                    updated_at_ms: now_ms,
                }
            })
            .collect();
        let faction_index: BTreeMap<String, usize> = factions
            .iter()
            .enumerate()
            .map(|(index, faction)| (faction.id.clone(), index))
            .collect();
        let mut assigned: BTreeMap<String, String> = old
            .iter()
            .flat_map(|(faction_id, record)| {
                record
                    .member_ids
                    .iter()
                    .chain(record.archived_member_ids.iter())
                    .map(move |member| (member.clone(), faction_id.clone()))
            })
            .collect();
        let active: Vec<_> = {
            let mut values: Vec<_> = world
                .bots
                .bots
                .values()
                .filter(|bot| bot.is_active())
                .collect();
            values.sort_by(|a, b| a.id.cmp(&b.id));
            values
        };
        let mut saw_tie = false;
        let mut saw_capacity_skip = false;
        for bot in active {
            if let Some(parent) = bot.parent_firm_id.as_deref()
                && let Some(parent_faction) = assigned.get(parent)
                && bot
                    .id
                    .bytes()
                    .fold(0_u64, |acc, byte| acc.wrapping_add(u64::from(byte)))
                    % 4
                    != 0
                && let Some(index) = faction_index.get(parent_faction).copied()
                && factions[index].member_ids.len() < MAX_FACTION_MEMBERS
            {
                factions[index].member_ids.push(bot.id.clone());
                assigned.insert(bot.id.clone(), parent_faction.clone());
                continue;
            }
            let mut scored: Vec<(i64, String)> = factions
                .iter()
                .map(|faction| {
                    let score = world.score_faction_for_bot(
                        &bot.id,
                        &bot.strategy_style,
                        &bot.strategy_traits,
                        &bot.archetype,
                        &faction.alignment_traits,
                    );
                    let ownership_bonus = if assigned
                        .get(bot.parent_firm_id.as_deref().unwrap_or(""))
                        .is_some_and(|parent_faction| parent_faction == &faction.id)
                    {
                        25
                    } else {
                        0
                    };
                    (score.saturating_add(ownership_bonus), faction.id.clone())
                })
                .collect();
            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
            if scored.windows(2).any(|pair| pair[0].0 == pair[1].0) {
                saw_tie = true;
            }
            for (_, faction_id) in scored {
                if let Some(index) = faction_index.get(&faction_id).copied() {
                    if factions[index].member_ids.len() >= MAX_FACTION_MEMBERS {
                        saw_capacity_skip = true;
                        continue;
                    }
                    factions[index].member_ids.push(bot.id.clone());
                    assigned.insert(bot.id.clone(), faction_id);
                    break;
                }
            }
        }
        let former_ids: BTreeSet<String> = world.bots.former_agents.keys().cloned().collect();
        for faction in &mut factions {
            let previous: Vec<String> = old.get(&faction.id).map_or_default(|record| {
                record
                    .member_ids
                    .iter()
                    .chain(record.archived_member_ids.iter())
                    .cloned()
                    .collect()
            });
            for member in previous {
                if former_ids.contains(&member) && !faction.archived_member_ids.contains(&member) {
                    bounded_push(
                        &mut faction.archived_member_ids,
                        member,
                        MAX_FACTION_ARCHIVED_MEMBERS,
                    );
                }
            }
            if faction
                .leader_id
                .as_ref()
                .is_none_or(|leader| !faction.member_ids.contains(leader))
            {
                faction.leader_id = faction.member_ids.first().cloned();
            }
        }
        factions.retain(|faction| {
            !faction.member_ids.is_empty() || !faction.archived_member_ids.is_empty()
        });
        for faction in &mut factions {
            faction.member_ids.sort();
            faction.member_ids.dedup();
            faction.archived_member_ids.sort();
            faction.archived_member_ids.dedup();
        }
        factions.sort_by(|a, b| a.id.cmp(&b.id));
        (factions, saw_tie, saw_capacity_skip)
    }

    #[test]
    fn form_factions_matches_legacy_sorted_selection_with_capacity_and_ties() {
        let mut world = test_world();
        let now_ms = T0 + 86_400_000;
        world.bots.bots.clear();
        world.bots.former_agents.clear();
        world.leagues.narratives.factions = vec![FactionRecord {
            id: "faction_foundry".to_string(),
            member_ids: vec!["parent_owner".to_string()],
            ..FactionRecord::default()
        }];
        let owner_id = (0..10_000)
            .map(|index| format!("firm_owner_{index:04}"))
            .find(|id| {
                id.bytes()
                    .fold(0_u64, |acc, byte| acc.wrapping_add(u64::from(byte)))
                    % 4
                    == 0
            })
            .expect("ownership test firm id");
        world.bots.bots.insert(
            owner_id.clone(),
            BotFirm {
                id: owner_id,
                status: "active".to_string(),
                parent_firm_id: Some("parent_owner".to_string()),
                strategy_style: "value".to_string(),
                archetype: "collector_fund".to_string(),
                ..BotFirm::default()
            },
        );
        for index in 0..70 {
            let id = format!("firm_cap_{index:03}");
            world.bots.bots.insert(
                id.clone(),
                BotFirm {
                    id,
                    status: "active".to_string(),
                    strategy_style: "liquidity".to_string(),
                    strategy_traits: vec!["liquidity".to_string()],
                    archetype: "market_maker".to_string(),
                    ..BotFirm::default()
                },
            );
        }
        let defs = World::faction_defs();
        let tie_id = (0..10_000)
            .map(|index| format!("firm_tie_{index:04}"))
            .find(|id| {
                let mut scores: Vec<i64> = defs
                    .iter()
                    .map(|(_, _, _, _, alignment)| {
                        let alignment: Vec<String> =
                            alignment.iter().map(|value| (*value).to_string()).collect();
                        world.score_faction_for_bot(id, "", &[], "", &alignment)
                    })
                    .collect();
                scores.sort_unstable_by(|a, b| b.cmp(a));
                scores[0] == scores[1]
            })
            .expect("tie test firm id");
        world.bots.bots.insert(
            tie_id.clone(),
            BotFirm {
                id: tie_id,
                status: "active".to_string(),
                ..BotFirm::default()
            },
        );

        let actual = world.form_factions(now_ms);
        let (expected, saw_tie, saw_capacity_skip) = legacy_form_factions_reference(&world, now_ms);
        assert!(saw_tie, "test must exercise a faction score tie");
        assert!(
            saw_capacity_skip,
            "test must exercise a full-capacity faction skip"
        );
        assert_eq!(
            actual
                .iter()
                .find(|faction| faction.id == "faction_obsidian")
                .map(|faction| faction.member_ids.len()),
            Some(MAX_FACTION_MEMBERS)
        );
        assert_eq!(actual, expected);
    }

    #[test]
    fn legacy_former_tape_stats_match_rival_public_tape_stats() {
        let mut world = test_world();
        let firm_ids = ["legacy_firm_a", "legacy_firm_b"];
        let aliases: Vec<Vec<String>> = firm_ids
            .iter()
            .map(|firm_id| world.firm_actor_aliases(firm_id))
            .collect();
        assert!(aliases.iter().all(|aliases| aliases.len() >= 3));
        let a0 = aliases[0][0].as_str();
        let a1 = aliases[0][1].as_str();
        let b0 = aliases[1][0].as_str();
        let b1 = aliases[1][1].as_str();
        world.tape.entries = vec![
            tape_entry(1, T0, "sku-1", 100, a0, b0),
            tape_entry(2, T0 + 1, "sku-2", 250, b0, a0),
            tape_entry(3, T0 + 2, "sku-3", 40, a0, a0),
            tape_entry(4, T0 + 3, "sku-1", 70, a1, "unrelated"),
            tape_entry(5, T0 + 4, "sku-2", 90, b1, b1),
            tape_entry(6, T0 + 5, "sku-2", 30, "unrelated", b0),
        ]
        .into();
        let expected: Vec<(i64, u64)> = firm_ids
            .iter()
            .map(|firm_id| {
                let stats = world.rival_public_tape_stats(firm_id);
                (stats.volume_cents, stats.prints)
            })
            .collect();
        assert_eq!(world.legacy_former_tape_stats(&aliases), expected);
    }

    #[test]
    #[allow(clippy::too_many_lines)]
    fn compute_faction_flows_matches_reference_including_fallback_actor_resolution() {
        let mut world = test_world();
        world.agent_alias_index = std::collections::HashMap::from([
            ("actor_a".to_string(), "firm_a".to_string()),
            ("actor_b".to_string(), "firm_b".to_string()),
        ])
        .into();
        let fallback_bot = BotFirm {
            id: "firm_c".to_string(),
            actor_id: "actor_c".to_string(),
            status: "active".to_string(),
            ..BotFirm::default()
        };
        world.bots.bots.insert("firm_c".to_string(), fallback_bot);
        let factions = vec![
            faction("faction_a", &["firm_a"], &[]),
            faction("faction_b", &["firm_b"], &["firm_c"]),
        ];
        world.tape.entries = vec![
            tape_entry(1, T0, "sku-1", 100, "actor_a", "actor_b"),
            tape_entry(2, T0 + 5, "sku-2", 250, "actor_b", "actor_c"),
            tape_entry(3, T0 + 7, "sku-3", 40, "actor_a", "actor_a"),
            tape_entry(4, T0 + 11, "sku-1", 70, "actor_c", "unknown"),
            tape_entry(5, T0 + 20, "sku-2", 90, "actor_b", "actor_a"),
        ]
        .into();
        let (totals, flows) = world.compute_faction_flows(&factions);

        let mut firm_to_faction: BTreeMap<String, String> = BTreeMap::new();
        for faction in &factions {
            for member_id in faction
                .member_ids
                .iter()
                .chain(faction.archived_member_ids.iter())
            {
                firm_to_faction.insert(member_id.clone(), faction.id.clone());
            }
        }
        let active_actor_to_firm: BTreeMap<String, String> = world
            .agent_alias_index
            .iter()
            .map(|(alias, firm)| (alias.clone(), firm.clone()))
            .collect();
        let resolve = |actor_id: &str| -> Option<String> {
            if let Some(firm) = active_actor_to_firm.get(actor_id) {
                return Some(firm.clone());
            }
            world
                .bots
                .bots
                .values()
                .find(|bot| bot.actor_id == actor_id)
                .map(|bot| bot.id.clone())
                .or_else(|| {
                    world
                        .bots
                        .former_agents
                        .values()
                        .find(|former| former.actor_id == actor_id)
                        .map(|former| former.id.clone())
                })
        };
        let mut expected_totals: BTreeMap<String, (i64, u64)> = BTreeMap::new();
        let mut expected_flows: BTreeMap<String, InterFactionFlowRecord> = BTreeMap::new();
        for entry in &world.tape.entries {
            let buyer_firm = resolve(&entry.buyer_id);
            let seller_firm = resolve(&entry.seller_id);
            let buyer_faction = buyer_firm
                .as_deref()
                .and_then(|firm| firm_to_faction.get(firm))
                .cloned();
            let seller_faction = seller_firm
                .as_deref()
                .and_then(|firm| firm_to_faction.get(firm))
                .cloned();
            let mut involved: BTreeSet<String> = BTreeSet::new();
            if let Some(faction) = &buyer_faction {
                involved.insert(faction.clone());
            }
            if let Some(faction) = &seller_faction {
                involved.insert(faction.clone());
            }
            for faction_id in involved {
                let stats = expected_totals.entry(faction_id).or_insert((0, 0));
                stats.0 = stats.0.saturating_add(entry.gross_cents);
                stats.1 = stats.1.saturating_add(1);
            }
            if let (Some(a), Some(b)) = (buyer_faction, seller_faction)
                && a != b
            {
                let (key, first, second) = if a <= b {
                    (format!("{a}|{b}"), a, b)
                } else {
                    (format!("{b}|{a}"), b, a)
                };
                let flow =
                    expected_flows
                        .entry(key.clone())
                        .or_insert_with(|| InterFactionFlowRecord {
                            key,
                            faction_a: first,
                            faction_b: second,
                            volume_cents: 0,
                            trade_count: 0,
                            last_trade_ms: 0,
                        });
                flow.volume_cents = flow.volume_cents.saturating_add(entry.gross_cents);
                flow.trade_count = flow.trade_count.saturating_add(1);
                flow.last_trade_ms = flow.last_trade_ms.max(entry.world_time_ms);
            }
        }
        let mut expected_flows: Vec<InterFactionFlowRecord> =
            expected_flows.into_values().collect();
        expected_flows.sort_by(|a, b| {
            b.volume_cents
                .cmp(&a.volume_cents)
                .then_with(|| b.trade_count.cmp(&a.trade_count))
                .then_with(|| a.key.cmp(&b.key))
        });
        expected_flows.truncate(MAX_INTER_FACTION_FLOWS);
        assert_eq!(totals, expected_totals);
        assert_eq!(flows, expected_flows);
        let flow = flows
            .iter()
            .find(|flow| flow.key == "faction_a|faction_b")
            .expect("cross faction flow");
        assert_eq!(flow.volume_cents, 100 + 90);
        assert_eq!(flow.trade_count, 2);
        assert_eq!(flow.last_trade_ms, T0 + 20);
    }
}
