use std::collections::{BTreeMap, BTreeSet};

use super::super::AgentStatus;
use super::tape::bounded_tail;
use super::types::{
    AgentDirectoryPage, AgentDirectoryQuery, AgentDirectorySeed, AgentPublicPrintView,
    AgentPublicProfileView, AgentPublicStats, ResolvedAgent,
};
use crate::world::World;

impl World {
    fn resolve_agent<'a>(&'a self, firm_id: &str) -> Option<ResolvedAgent<'a>> {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
        if firm_id.is_empty() {
            return None;
        }
        let bot = self.bots.bots.get(firm_id);
        let former = self.bots.former_agents.get(firm_id);
        let frozen = self.bots.frozen_agents.get(firm_id);
        let has_content = self.leagues.content.firm(firm_id).is_some()
            || self
                .leagues
                .content
                .analysts
                .iter()
                .any(|analyst| analyst.id == firm_id);
        if bot.is_none() && former.is_none() {
            if self.bots.initialized
                || !self.bots.bots.is_empty()
                || !self.bots.former_agents.is_empty()
                || !self.bots.frozen_agents.is_empty()
            {
                if frozen.is_none() || !has_content {
                    return None;
                }
            } else if !has_content {
                return None;
            }
        }
        Some(ResolvedAgent { bot, former })
    }

    fn agent_status_for_view(&self, firm_id: &str) -> (AgentStatus, bool, Option<i64>, i64, u8) {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
        if let Some(bot) = self.bots.bots.get(firm_id) {
            let status = if self.leagues.bankrupt_firms.contains(firm_id) {
                AgentStatus::Bankrupt
            } else {
                bot.agent_status()
            };
            let became = bot.became_former_at_ms.or_else(|| {
                if status.is_active() {
                    None
                } else {
                    Some(bot.joined_at_ms)
                }
            });
            return (
                status,
                bot.is_analyst || bot.archetype == "analyst",
                became,
                bot.joined_at_ms,
                bot.capital_tier.max(1),
            );
        }
        if let Some(former) = self.bots.former_agents.get(firm_id) {
            return (
                former.status,
                former.is_analyst || former.archetype == "analyst",
                Some(former.became_former_at_ms),
                former.joined_at_ms,
                former.capital_tier.max(1),
            );
        }
        let is_content_analyst = self
            .leagues
            .content
            .analysts
            .iter()
            .any(|analyst| analyst.id == firm_id);
        if let Some(frozen) = self.bots.frozen_agents.get(firm_id) {
            let capital_tier = self
                .leagues
                .content
                .firm(firm_id)
                .map_or(1, |firm| firm.capital_tier.max(1));
            return (
                frozen.status,
                frozen.is_analyst || is_content_analyst,
                Some(frozen.archived_at_ms),
                0,
                capital_tier,
            );
        }
        (AgentStatus::Active, is_content_analyst, None, 0, 1)
    }

    /// Plan-review compatible alias for [`Self::agent_public_profile`].
    #[must_use]
    pub fn agent_public_profile_view(
        &self,
        firm_id: &str,
        now_ms: i64,
    ) -> Option<AgentPublicProfileView> {
        self.agent_public_profile(firm_id, now_ms)
    }

    #[allow(clippy::too_many_lines)]
    fn build_agent_public_profile(
        &self,
        firm_id: &str,
        now_ms: i64,
        public_stats: AgentPublicStats,
        recent_prints: Vec<AgentPublicPrintView>,
    ) -> Option<AgentPublicProfileView> {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
        let resolved = self.resolve_agent(firm_id)?;
        let profile = self.firm_profile(firm_id)?;
        let (status, is_analyst, became_former_at_ms, joined_at_ms, capital_tier) =
            self.agent_status_for_view(firm_id);
        let (slug, strategy_traits, tagline, bio, risk_profile, initials, avatar_color) =
            if let Some(bot) = resolved.bot {
                (
                    if bot.slug.is_empty() {
                        bot.id.to_ascii_lowercase()
                    } else {
                        bot.slug.clone()
                    },
                    bot.strategy_traits.clone(),
                    bot.tagline.clone(),
                    bot.bio.clone(),
                    bot.risk_profile.clone(),
                    bot.initials.clone(),
                    bot.avatar_color.clone(),
                )
            } else if let Some(former) = resolved.former {
                (
                    if former.slug.is_empty() {
                        former.id.to_ascii_lowercase()
                    } else {
                        former.slug.clone()
                    },
                    former.strategy_traits.clone(),
                    former.tagline.clone(),
                    former.bio.clone(),
                    former.risk_profile.clone(),
                    former.initials.clone(),
                    former.avatar_color.clone(),
                )
            } else {
                (
                    firm_id.to_ascii_lowercase(),
                    Vec::new(),
                    profile.tagline.clone(),
                    profile.bio.clone(),
                    profile.risk_profile.clone(),
                    profile.initials.clone(),
                    profile.avatar_color.clone(),
                )
            };
        let archetype_label = self
            .leagues
            .content
            .archetype_name(&profile.archetype)
            .unwrap_or(profile.archetype.as_str())
            .to_string();
        let tenure_ms = if joined_at_ms > 0 {
            now_ms.saturating_sub(joined_at_ms).max(0)
        } else {
            0
        };
        let (
            strategy_style,
            risk_tolerance_bps,
            horizon_ticks,
            career_tier,
            promotions,
            demotions,
            reputation,
            trust_bps,
            parent_firm_id,
            lineage_root_id,
            aliases,
            rebrand_history,
            career_history,
        ) = if let Some(bot) = resolved.bot {
            (
                bot.strategy_style.clone(),
                bot.risk_tolerance_bps,
                bot.horizon_ticks,
                bot.career_tier.clamp(1, super::super::MAX_CAREER_TIER),
                bot.promotions,
                bot.demotions,
                bot.reputation.clamp(-1_000, 1_000),
                bot.trust_bps.clamp(0, 10_000),
                bot.parent_firm_id.clone(),
                if bot.lineage_root_id.trim().is_empty() {
                    bot.id.clone()
                } else {
                    bot.lineage_root_id.clone()
                },
                Self::agent_alias_list(&bot.former_names, &bot.former_slugs, &bot.rebrand_history),
                bounded_tail(&bot.rebrand_history, super::super::MAX_REBRAND_HISTORY),
                bounded_tail(&bot.career_history, super::super::MAX_CAREER_EVENTS),
            )
        } else if let Some(former) = resolved.former {
            (
                former.strategy_style.clone(),
                former.risk_tolerance_bps,
                former.horizon_ticks,
                former.career_tier.clamp(1, super::super::MAX_CAREER_TIER),
                former.promotions,
                former.demotions,
                former.reputation.clamp(-1_000, 1_000),
                former.trust_bps.clamp(0, 10_000),
                former.parent_firm_id.clone(),
                if former.lineage_root_id.trim().is_empty() {
                    former.id.clone()
                } else {
                    former.lineage_root_id.clone()
                },
                Self::agent_alias_list(
                    &former.former_names,
                    &former.former_slugs,
                    &former.rebrand_history,
                ),
                bounded_tail(&former.rebrand_history, super::super::MAX_REBRAND_HISTORY),
                bounded_tail(&former.career_history, super::super::MAX_CAREER_EVENTS),
            )
        } else {
            let (style, risk_tol, horizon) =
                super::super::personality_metadata_for_id(&profile.id, &profile.archetype);
            (
                style,
                risk_tol,
                horizon,
                1,
                0,
                0,
                0,
                super::super::default_trust_bps(),
                None,
                profile.id.clone(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            )
        };
        let (strategy_style, risk_tolerance_bps, horizon_ticks) =
            if strategy_style.trim().is_empty() || risk_tolerance_bps <= 0 || horizon_ticks == 0 {
                let (style, risk_tol, horizon) =
                    super::super::personality_metadata_for_id(&profile.id, &profile.archetype);
                (
                    if strategy_style.trim().is_empty() {
                        style
                    } else {
                        strategy_style
                    },
                    if risk_tolerance_bps <= 0 {
                        risk_tol
                    } else {
                        risk_tolerance_bps
                    },
                    if horizon_ticks == 0 {
                        horizon
                    } else {
                        horizon_ticks
                    },
                )
            } else {
                (strategy_style, risk_tolerance_bps, horizon_ticks)
            };
        let (faction_id, faction_name) = self.firm_faction_metadata(&profile.id);
        let sponsorships = self.sponsor_contracts_for_firm(&profile.id);
        let analyst_track_record = if self.realism_enabled() {
            self.analyst_track_records_view()
                .records
                .into_iter()
                .find(|record| record.firm_id == profile.id)
        } else {
            None
        };
        Some(AgentPublicProfileView {
            id: profile.id.clone(),
            slug,
            name: profile.name,
            archetype: profile.archetype,
            archetype_label,
            initials,
            avatar_color,
            tagline,
            bio,
            strategy_traits,
            home_categories: profile.home_categories,
            risk_profile,
            capital_tier,
            status: status.as_str().to_string(),
            is_former: !status.is_active(),
            is_analyst,
            joined_at_ms,
            became_former_at_ms,
            tenure_ms,
            public_stats,
            recent_prints,
            strategy_style,
            risk_tolerance_bps: risk_tolerance_bps.clamp(1_000, 9_000),
            horizon_ticks: horizon_ticks.clamp(4, 2_880),
            career_tier: career_tier.clamp(1, super::super::MAX_CAREER_TIER),
            promotions,
            demotions,
            reputation: reputation.clamp(-1_000, 1_000),
            trust_bps: trust_bps.clamp(0, 10_000),
            parent_firm_id,
            lineage_root_id,
            aliases,
            rebrand_history,
            career_history,
            npc_rivalries: self.npc_rivalries_for_firm(&profile.id, 6),
            npc_challenges: self.npc_challenges_for_firm(&profile.id, 6),
            faction_id,
            faction_name,
            sponsorships,
            analyst_track_record,
        })
    }

    fn agent_alias_list(
        former_names: &[String],
        former_slugs: &[String],
        history: &[super::super::AgentRebrandRecord],
    ) -> Vec<String> {
        let mut aliases: Vec<String> = Vec::new();
        let mut push = |value: &str| {
            let value = value.trim();
            if !value.is_empty() && !aliases.iter().any(|existing| existing == value) {
                aliases.push(value.to_string());
            }
        };
        for record in history {
            push(&record.old_name);
            push(&record.old_slug);
        }
        for name in former_names {
            push(name);
        }
        for slug in former_slugs {
            push(slug);
        }
        aliases.truncate(16);
        aliases
    }

    /// Public agent profile view for an active or archived firm. Returns
    /// `None` for unknown ids/actors.
    #[must_use]
    pub fn agent_public_profile(
        &self,
        firm_id: &str,
        now_ms: i64,
    ) -> Option<AgentPublicProfileView> {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
        self.resolve_agent(firm_id)?;
        let aliases = self.firm_actor_aliases(firm_id);
        let (public_stats, recent_prints) = self.agent_public_tape(&aliases);
        self.build_agent_public_profile(firm_id, now_ms, public_stats, recent_prints)
    }

    fn directory_seed(&self, firm_id: &str) -> Option<AgentDirectorySeed> {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
        let resolved = self.resolve_agent(firm_id)?;
        let profile = self.firm_profile(firm_id)?;
        let (status, _, _, _, _) = self.agent_status_for_view(firm_id);
        let (slug, name) = if let Some(bot) = resolved.bot {
            (
                if bot.slug.is_empty() {
                    bot.id.to_ascii_lowercase()
                } else {
                    bot.slug.clone()
                },
                bot.name.clone(),
            )
        } else if let Some(former) = resolved.former {
            (
                if former.slug.is_empty() {
                    former.id.to_ascii_lowercase()
                } else {
                    former.slug.clone()
                },
                former.name.clone(),
            )
        } else {
            (firm_id.to_ascii_lowercase(), profile.name.clone())
        };
        Some(AgentDirectorySeed {
            id: profile.id,
            slug,
            name,
            archetype: profile.archetype,
            tagline: profile.tagline,
            bio: profile.bio,
            initials: profile.initials,
            status,
        })
    }

    /// Stable-cursor generated-agent directory page. Lightweight metadata
    /// filtering/cursors run over all ids; tape aggregates are computed once
    /// in a single pass and full profile views are built only for the page.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn agent_directory(&self, query: &AgentDirectoryQuery) -> AgentDirectoryPage {
        let limit = query.limit.clamp(1, 500);
        let needle = query
            .query
            .as_deref()
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty());
        let archetype = query
            .archetype
            .as_deref()
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty());
        let status_filter = query
            .status
            .as_deref()
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty());
        let cursor = query
            .cursor
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());

        let mut ids: BTreeSet<String> = self.bots.bots.keys().cloned().collect();
        ids.extend(self.bots.former_agents.keys().cloned());
        if self.bots.bots.is_empty() && self.bots.former_agents.is_empty() && !self.bots.initialized
        {
            ids.extend(
                self.leagues
                    .content
                    .firms
                    .iter()
                    .map(|firm| firm.id.clone()),
            );
        }
        let mut filtered: Vec<AgentDirectorySeed> = Vec::new();
        for firm_id in ids {
            let Some(seed) = self.directory_seed(&firm_id) else {
                continue;
            };
            if let Some(archetype) = &archetype
                && seed.archetype.to_ascii_lowercase() != *archetype
            {
                continue;
            }
            if let Some(status) = &status_filter {
                let matches = match status.as_str() {
                    "all" => true,
                    "active" => seed.status.as_str() == "active",
                    "former" => !seed.status.is_active(),
                    other => seed.status.as_str() == other,
                };
                if !matches {
                    continue;
                }
            }
            if let Some(needle) = &needle {
                let aliases: Vec<String> = self
                    .bots
                    .bots
                    .get(&seed.id)
                    .map(|bot| {
                        bot.former_names
                            .iter()
                            .chain(bot.former_slugs.iter())
                            .cloned()
                            .collect()
                    })
                    .or_else(|| {
                        self.bots.former_agents.get(&seed.id).map(|former| {
                            former
                                .former_names
                                .iter()
                                .chain(former.former_slugs.iter())
                                .cloned()
                                .collect()
                        })
                    })
                    .unwrap_or_default();
                let matches = [
                    seed.id.as_str(),
                    seed.slug.as_str(),
                    seed.name.as_str(),
                    seed.archetype.as_str(),
                    seed.tagline.as_str(),
                    seed.bio.as_str(),
                    seed.initials.as_str(),
                ]
                .iter()
                .map(|value| value.to_ascii_lowercase())
                .chain(aliases.into_iter().map(|value| value.to_ascii_lowercase()))
                .any(|value| value.contains(needle));
                if !matches {
                    continue;
                }
            }
            filtered.push(seed);
        }
        filtered.sort_by(|a, b| a.id.cmp(&b.id));
        let total = filtered.len();
        let page_seeds: Vec<AgentDirectorySeed> = filtered
            .into_iter()
            .filter(|seed| cursor.is_none_or(|cursor| seed.id.as_str() > cursor))
            .take(limit + 1)
            .collect();
        let has_more = page_seeds.len() > limit;
        let page_ids: Vec<String> = page_seeds
            .into_iter()
            .take(limit)
            .map(|seed| seed.id)
            .collect();
        let next_cursor = if has_more {
            page_ids.last().cloned()
        } else {
            None
        };
        let tape_map = if page_ids.is_empty() {
            BTreeMap::new()
        } else {
            self.collect_agent_tape_map()
        };
        let items: Vec<AgentPublicProfileView> = page_ids
            .into_iter()
            .filter_map(|firm_id| {
                let (public_stats, recent_prints) =
                    self.tape_aggregate_to_view(tape_map.get(&firm_id));
                self.build_agent_public_profile(
                    &firm_id,
                    self.world_time_ms,
                    public_stats,
                    recent_prints,
                )
            })
            .collect();
        AgentDirectoryPage {
            items,
            total,
            limit,
            next_cursor,
        }
    }
}
