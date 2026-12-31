use std::collections::BTreeMap;

use crate::util::FastHashMap;
use crate::world::World;
use crate::world_events::state::{
    FactionRecord, FactionView, InterFactionFlowView, LegacyHallEntry, LegacyHallEntryView,
    LegacyHallView, MAX_LEGACY_HALL_ENTRIES, NarrativeArcView, NarrativesView, SeasonChampion,
    SeasonChampionView,
};

impl World {
    pub(super) fn legacy_former_tape_stats(
        &self,
        formers_aliases: &[Vec<String>],
    ) -> Vec<(i64, u64)> {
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

    pub(super) fn build_legacy_entries(&self, factions: &[FactionRecord]) -> Vec<LegacyHallEntry> {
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
        let mut season_champions: Vec<SeasonChampionView> = Vec::new();
        for season in self.leagues.league.seasons.iter().rev().take(12) {
            let mut champions: Vec<&SeasonChampion> = season.champions.values().collect();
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
                season_champions.push(SeasonChampionView {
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
}
