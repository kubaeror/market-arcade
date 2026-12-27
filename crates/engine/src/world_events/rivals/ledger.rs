//! Public-only Rivalry Ledger and rival profile views.

use std::collections::BTreeSet;

use super::super::content::FirmProfile;
use super::types::{
    ChallengeProgressView, PublicTapeStats, RivalMessageView, RivalProfileView, RivalView,
    RivalryLedgerEntry,
};
use crate::world::World;

fn bounded_rival_aliases(former_names: &[String], former_slugs: &[String]) -> Vec<String> {
    let mut aliases: Vec<String> = Vec::new();
    for value in former_names.iter().chain(former_slugs.iter()).rev() {
        let value = value.trim();
        if !value.is_empty()
            && !aliases
                .iter()
                .any(|existing: &String| existing.eq_ignore_ascii_case(value))
        {
            aliases.push(value.to_string());
            if aliases.len() >= 16 {
                break;
            }
        }
    }
    aliases.reverse();
    aliases
}

impl World {
    pub(super) fn public_tape_stats(&self, actor_id: &str) -> PublicTapeStats {
        let mut stats = PublicTapeStats::default();
        let mut sku_set = BTreeSet::new();
        for entry in &self.tape.entries {
            let buyer = entry.buyer_id == actor_id;
            let seller = entry.seller_id == actor_id;
            if !buyer && !seller {
                continue;
            }
            stats.prints = stats.prints.saturating_add(1);
            stats.volume_cents = stats.volume_cents.saturating_add(entry.gross_cents);
            if buyer {
                stats.buy_cents = stats.buy_cents.saturating_add(entry.gross_cents);
            }
            if seller {
                stats.sell_cents = stats.sell_cents.saturating_add(entry.gross_cents);
            }
            sku_set.insert(entry.sku.clone());
            stats.first_print_ms = Some(
                stats
                    .first_print_ms
                    .map_or(entry.world_time_ms, |old| old.min(entry.world_time_ms)),
            );
        }
        stats.skus = sku_set.into_iter().collect();
        stats
    }

    pub(crate) fn rival_public_tape_stats(&self, firm_id: &str) -> PublicTapeStats {
        let mut combined = PublicTapeStats::default();
        let mut sku_set = BTreeSet::new();
        for alias in self.firm_actor_aliases(firm_id) {
            let stats = self.public_tape_stats(&alias);
            combined.prints = combined.prints.saturating_add(stats.prints);
            combined.volume_cents = combined.volume_cents.saturating_add(stats.volume_cents);
            combined.buy_cents = combined.buy_cents.saturating_add(stats.buy_cents);
            combined.sell_cents = combined.sell_cents.saturating_add(stats.sell_cents);
            if let Some(first) = stats.first_print_ms {
                combined.first_print_ms =
                    Some(combined.first_print_ms.map_or(first, |old| old.min(first)));
            }
            sku_set.extend(stats.skus);
        }
        combined.skus = sku_set.into_iter().collect();
        combined
    }

    fn public_auction_wins(&self, actor_aliases: &[String]) -> u32 {
        self.lots
            .lots
            .values()
            .filter(|lot| {
                lot.kind == crate::lots::LotKind::CollectorAuction
                    && lot.settlement.as_ref().is_some_and(|settlement| {
                        actor_aliases
                            .iter()
                            .any(|alias| alias == &settlement.buyer_id)
                    })
            })
            .count()
            .try_into()
            .unwrap_or(u32::MAX)
    }

    fn public_wanted_posts(&self, actor_aliases: &[String]) -> u32 {
        self.wanted
            .ads
            .values()
            .filter(|ad| {
                ad.poster_profile_id
                    .as_ref()
                    .is_some_and(|id| actor_aliases.iter().any(|alias| alias == id))
                    || actor_aliases.iter().any(|alias| alias == &ad.poster_id)
            })
            .count()
            .try_into()
            .unwrap_or(u32::MAX)
    }

    fn challenge_counts(&self, profile_id: &str, rival_id: &str) -> (u32, u32) {
        let mut played = 0;
        let mut won = 0;
        for challenge in &self.leagues.rival_challenges {
            if challenge.profile_id == profile_id && challenge.rival_id == rival_id {
                if matches!(
                    challenge.status.as_str(),
                    "active" | "completed" | "claimed" | "expired" | "lost"
                ) {
                    played += 1;
                }
                if challenge.status == "claimed" {
                    won += 1;
                }
            }
        }
        (played, won)
    }

    /// Computes a Rivalry Ledger row from public data for one profile/rival.
    #[must_use]
    pub fn compute_rivalry_ledger(&self, profile_id: &str, firm_id: &str) -> RivalryLedgerEntry {
        let profile_stats = self.public_tape_stats(profile_id);
        let rival_stats = self.rival_public_tape_stats(firm_id);
        let profile_skus: BTreeSet<String> = profile_stats.skus.iter().cloned().collect();
        let rival_skus: BTreeSet<String> = rival_stats.skus.iter().cloned().collect();
        let shared_skus: Vec<String> = profile_skus.intersection(&rival_skus).cloned().collect();
        let shared_set: BTreeSet<&str> = shared_skus.iter().map(String::as_str).collect();
        let shared_flow = |aliases: &[String]| -> (i64, i64) {
            let mut volume = 0i64;
            let mut sale_total = 0i64;
            let mut buy = 0i64;
            for entry in &self.tape.entries {
                if !shared_set.contains(entry.sku.as_str()) {
                    continue;
                }
                let is_buyer = aliases.iter().any(|alias| alias == &entry.buyer_id);
                let is_seller = aliases.iter().any(|alias| alias == &entry.seller_id);
                if is_buyer {
                    buy = buy.saturating_add(entry.gross_cents);
                }
                if is_seller {
                    sale_total = sale_total.saturating_add(entry.gross_cents);
                }
                if is_buyer || is_seller {
                    volume = volume.saturating_add(entry.gross_cents);
                }
            }
            (volume, sale_total.saturating_sub(buy))
        };
        let (profile_shared_volume, profile_shared_pnl) = shared_flow(&[profile_id.to_string()]);
        let rival_aliases = self.firm_actor_aliases(firm_id);
        let (rival_shared_volume, rival_shared_pnl) = shared_flow(&rival_aliases);
        let profile_auctions = self.public_auction_wins(&[profile_id.to_string()]);
        let rival_auctions = self.public_auction_wins(&rival_aliases);
        let profile_wanted = self.public_wanted_posts(&[profile_id.to_string()]);
        let rival_wanted = self.public_wanted_posts(&rival_aliases);
        let first_shared_move = if shared_skus.is_empty() {
            "none".to_string()
        } else {
            let profile_first = self
                .tape
                .entries
                .iter()
                .find(|entry| entry.buyer_id == profile_id || entry.seller_id == profile_id)
                .map_or(i64::MAX, |entry| entry.world_time_ms);
            let rival_first = self
                .tape
                .entries
                .iter()
                .find(|entry| {
                    rival_aliases
                        .iter()
                        .any(|alias| alias == &entry.buyer_id || alias == &entry.seller_id)
                })
                .map_or(i64::MAX, |entry| entry.world_time_ms);
            if profile_first <= rival_first {
                "profile".to_string()
            } else {
                "rival".to_string()
            }
        };
        let (challenges_played, challenges_won) = self.challenge_counts(profile_id, firm_id);
        let mut score: i64 = profile_shared_volume.saturating_sub(rival_shared_volume) / 1_000i64;
        score = score.saturating_add((profile_shared_pnl - rival_shared_pnl) / 500i64);
        score =
            score.saturating_add(i64::from(profile_auctions) * 5 - i64::from(rival_auctions) * 5);
        score = score.saturating_add(i64::from(challenges_won) * 10);
        let label = if score >= 20 {
            "Fierce".to_string()
        } else if score >= 5 {
            "Rivalry".to_string()
        } else if score >= -5 {
            "Even".to_string()
        } else {
            "Grudging respect".to_string()
        };
        RivalryLedgerEntry {
            rival_id: firm_id.to_string(),
            shared_skus,
            profile_volume_cents: profile_shared_volume,
            rival_volume_cents: rival_shared_volume,
            profile_public_pnl_cents: profile_shared_pnl,
            rival_public_pnl_cents: rival_shared_pnl,
            profile_auction_wins: profile_auctions,
            rival_auction_wins: rival_auctions,
            profile_wanted_posts: profile_wanted,
            rival_wanted_posts: rival_wanted,
            first_shared_move,
            rivalry_score: score,
            rivalry_label: label,
            challenges_played,
            challenges_won,
        }
    }

    /// Firm-level public ledger summary for `/api/rivals/{firm_id}` (no viewer
    /// profile context): real public volume/PnL flow, bounded traded SKUs,
    /// auction/wanted counts and aggregate challenge record. Profile-relative
    /// fields stay zero; per-profile rows are returned in `ledger_with_profiles`.
    fn firm_public_ledger(&self, firm_id: &str, stats: &PublicTapeStats) -> RivalryLedgerEntry {
        let aliases = self.firm_actor_aliases(firm_id);
        let mut challenges_played = 0u32;
        let mut profile_challenge_wins = 0u32;
        for challenge in &self.leagues.rival_challenges {
            if challenge.rival_id != firm_id {
                continue;
            }
            if matches!(
                challenge.status.as_str(),
                "active" | "completed" | "claimed" | "expired" | "lost"
            ) {
                challenges_played = challenges_played.saturating_add(1);
                if challenge.status == "claimed" {
                    profile_challenge_wins = profile_challenge_wins.saturating_add(1);
                }
            }
        }
        let shared_skus: Vec<String> = stats.skus.iter().take(12).cloned().collect();
        RivalryLedgerEntry {
            rival_id: firm_id.to_string(),
            shared_skus,
            profile_volume_cents: 0,
            rival_volume_cents: stats.volume_cents,
            profile_public_pnl_cents: 0,
            rival_public_pnl_cents: stats.sell_cents.saturating_sub(stats.buy_cents),
            profile_auction_wins: 0,
            rival_auction_wins: self.public_auction_wins(&aliases),
            profile_wanted_posts: 0,
            rival_wanted_posts: self.public_wanted_posts(&aliases),
            first_shared_move: "none".to_string(),
            rivalry_score: 0,
            rivalry_label: "Neutral".to_string(),
            challenges_played,
            challenges_won: challenges_played.saturating_sub(profile_challenge_wins),
        }
    }

    /// Public rival profile view for any resolvable active/archived firm.
    #[must_use]
    pub fn rival_profile_view(&self, firm_id: &str, now_ms: i64) -> Option<RivalProfileView> {
        let firm = self.firm_profile(firm_id)?;
        let stats = self.rival_public_tape_stats(firm_id);
        let aliases = self.firm_actor_aliases(firm_id);
        let mut recent_public_prints: Vec<crate::tape::TapeEntry> = self
            .tape
            .entries
            .iter()
            .filter(|entry| {
                aliases
                    .iter()
                    .any(|alias| alias == &entry.buyer_id || alias == &entry.seller_id)
            })
            .rev()
            .take(15)
            .cloned()
            .collect();
        recent_public_prints.sort_by_key(|entry| std::cmp::Reverse(entry.id));
        let mut ledger_with_profiles = Vec::new();
        for profile in &self.profiles {
            if profile.retired {
                continue;
            }
            ledger_with_profiles.push(self.compute_rivalry_ledger(&profile.id, firm_id));
        }
        let mut view = self.rival_view(&firm, &stats, now_ms, Vec::new(), Vec::new());
        view.ledger = self.firm_public_ledger(firm_id, &stats);
        let canonical = self.canonical_firm_id(firm_id);
        Some(RivalProfileView {
            firm: view,
            recent_public_prints,
            ledger_with_profiles,
            npc_rivalries: self.npc_rivalries_for_firm(&canonical, 8),
            npc_challenges: self.npc_challenges_for_firm(&canonical, 8),
        })
    }

    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    pub(super) fn rival_view(
        &self,
        firm: &FirmProfile,
        stats: &PublicTapeStats,
        _now_ms: i64,
        challenges: Vec<ChallengeProgressView>,
        messages: Vec<RivalMessageView>,
    ) -> RivalView {
        let archetype_label = self
            .leagues
            .content
            .archetype_name(&firm.archetype)
            .unwrap_or(&firm.archetype)
            .to_string();
        let ledger = RivalryLedgerEntry {
            rival_id: firm.id.clone(),
            ..RivalryLedgerEntry::default()
        };
        let financials = self
            .firm_actor_id(&firm.id)
            .and_then(|actor_id| self.agent_financials(&actor_id));
        let canonical = self.canonical_firm_id(&firm.id);
        let (
            strategy_style,
            risk_tolerance_bps,
            horizon_ticks,
            career_tier,
            reputation,
            trust_bps,
            parent_firm_id,
            aliases,
        ) = if let Some(bot) = self.bots.bots.get(&canonical) {
            (
                bot.strategy_style.clone(),
                bot.risk_tolerance_bps,
                bot.horizon_ticks,
                bot.career_tier.max(1),
                bot.reputation.clamp(-1_000, 1_000),
                bot.trust_bps.clamp(0, 10_000),
                bot.parent_firm_id.clone(),
                bounded_rival_aliases(&bot.former_names, &bot.former_slugs),
            )
        } else if let Some(former) = self.bots.former_agents.get(&canonical) {
            (
                former.strategy_style.clone(),
                former.risk_tolerance_bps,
                former.horizon_ticks,
                former.career_tier.max(1),
                former.reputation.clamp(-1_000, 1_000),
                former.trust_bps.clamp(0, 10_000),
                former.parent_firm_id.clone(),
                bounded_rival_aliases(&former.former_names, &former.former_slugs),
            )
        } else {
            (String::new(), 0, 0, 1, 0, 5_000, None, Vec::new())
        };
        let (faction_id, faction_name) = self.firm_faction_metadata(&canonical);
        RivalView {
            firm_id: firm.id.clone(),
            name: firm.name.clone(),
            spokesperson: firm.name.clone(),
            archetype: firm.archetype.clone(),
            archetype_label,
            initials: firm.initials.clone(),
            avatar_color: firm.avatar_color.clone(),
            tagline: firm.tagline.clone(),
            bio: firm.bio.clone(),
            home_categories: firm.home_categories.clone(),
            risk_profile: firm.risk_profile.clone(),
            capital_tier: firm.capital_tier,
            capital_condition: self.rival_capital_condition(&firm.id).to_string(),
            public_volume_cents: stats.volume_cents,
            public_prints: stats.prints,
            net_worth_cents: financials.map_or(0, |f| f.net_worth_cents),
            realized_pnl_cents: financials.map_or(0, |f| f.realized_pnl_cents),
            unrealized_pnl_cents: financials.map_or(0, |f| f.unrealized_pnl_cents),
            fees_cents: financials.map_or(0, |f| f.fees_cents),
            weekly_budget_cents: financials.map_or(0, |f| f.weekly_budget_cents),
            status: self.firm_status(&firm.id).map_or_else(
                || "active".to_string(),
                |status| status.as_str().to_string(),
            ),
            strategy_style,
            risk_tolerance_bps: risk_tolerance_bps.clamp(1_000, 9_000),
            horizon_ticks: horizon_ticks.clamp(4, 2_880),
            career_tier: career_tier.clamp(1, crate::sim::bots::MAX_CAREER_TIER),
            reputation: reputation.clamp(-1_000, 1_000),
            trust_bps: trust_bps.clamp(0, 10_000),
            parent_firm_id,
            aliases,
            faction_id,
            faction_name,
            assigned_at_ms: 0,
            path: String::new(),
            ledger,
            challenges,
            messages,
        }
    }
}
