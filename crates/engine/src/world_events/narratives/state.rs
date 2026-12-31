use std::collections::{BTreeMap, BTreeSet};

use crate::progression::time::day_index;
use crate::util::FastHashMap;
use crate::world::World;
use crate::world_events::state::{
    FactionRecord, InterFactionFlowRecord, MAX_FACTION_ARCHIVED_MEMBERS, MAX_FACTION_MEMBERS,
    MAX_FACTIONS, MAX_INTER_FACTION_FLOWS, MAX_LEGACY_HALL_ENTRIES, MAX_NARRATIVE_ARCS,
    NarrativesState,
};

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

pub(super) fn bounded_push<T>(items: &mut Vec<T>, value: T, cap: usize) {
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

    pub(super) fn faction_defs() -> Vec<(
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static [&'static str],
    )> {
        FACTION_DEFS.to_vec()
    }

    pub(super) fn score_faction_for_bot(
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
    pub(super) fn form_factions(&self, now_ms: i64) -> Vec<FactionRecord> {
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

    pub(super) fn compute_faction_flows(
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
