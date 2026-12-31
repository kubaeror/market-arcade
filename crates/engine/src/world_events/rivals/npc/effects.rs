use std::borrow::Cow;
use std::collections::BTreeSet;

use super::super::super::state::{
    GazetteNpcRivalRow, MAX_NPC_RIVALRY_RECORDS, MAX_NPC_RIVALRY_SKUS, NpcRivalryRecord,
    NpcRivalryStats, NpcRivalryView,
};
use super::stats::{MAX_NPC_PARTNER_PEERS, NPC_RIVALRY_PARTNER_MIN_SCORE};
use crate::world::World;

impl World {
    /// Borrowing equivalent of `firm_display_name` used while refreshing
    /// persisted rivalry records (avoids a per-pair name allocation).
    pub(super) fn rivalry_firm_display_name<'a>(&'a self, firm_id: &'a str) -> Cow<'a, str> {
        let trimmed = firm_id.trim();
        if let Some(bot) = self.bots.bots.get(trimmed) {
            if !bot.name.trim().is_empty() {
                return Cow::Borrowed(&bot.name);
            }
            return Cow::Borrowed(firm_id);
        }
        if let Some(former) = self.bots.former_agents.get(trimmed) {
            if !former.name.trim().is_empty() {
                return Cow::Borrowed(&former.name);
            }
            return Cow::Borrowed(firm_id);
        }
        if let Some(firm) = self.leagues.content.firm(trimmed) {
            if !firm.name.trim().is_empty() {
                return Cow::Borrowed(&firm.name);
            }
            return Cow::Borrowed(firm_id);
        }
        if let Some(firm) = self.firm_profile(firm_id)
            && !firm.name.trim().is_empty()
        {
            return Cow::Owned(firm.name);
        }
        Cow::Borrowed(firm_id)
    }

    /// Public bounded view of top NPC rivalries with catalog display names.
    #[must_use]
    pub fn npc_rivalries_view(&self, limit: usize) -> Vec<NpcRivalryView> {
        let mut records: Vec<&NpcRivalryRecord> = self.leagues.npc_rivalries.values().collect();
        records.sort_by(|a, b| {
            (a.status != "active")
                .cmp(&(b.status != "active"))
                .then_with(|| b.competition_score.cmp(&a.competition_score))
                .then_with(|| b.last_updated_ms.cmp(&a.last_updated_ms))
                .then_with(|| a.key.cmp(&b.key))
        });
        records
            .into_iter()
            .take(limit.clamp(1, MAX_NPC_RIVALRY_RECORDS))
            .map(|record| self.npc_rivalry_view(record))
            .collect()
    }

    /// Public bounded view of NPC rivalries involving one firm.
    #[must_use]
    pub fn npc_rivalries_for_firm(&self, firm_id: &str, limit: usize) -> Vec<NpcRivalryView> {
        let mut records: Vec<&NpcRivalryRecord> = self
            .leagues
            .npc_rivalries
            .values()
            .filter(|record| record.firm_a == firm_id || record.firm_b == firm_id)
            .collect();
        records.sort_by(|a, b| {
            (a.status != "active")
                .cmp(&(b.status != "active"))
                .then_with(|| b.competition_score.cmp(&a.competition_score))
                .then_with(|| a.key.cmp(&b.key))
        });
        records
            .into_iter()
            .take(limit.clamp(1, MAX_NPC_RIVALRY_RECORDS))
            .map(|record| self.npc_rivalry_view(record))
            .collect()
    }

    fn npc_rivalry_view(&self, record: &NpcRivalryRecord) -> NpcRivalryView {
        let mut shared_skus: Vec<String> = record
            .shared_fill_skus
            .iter()
            .chain(record.shared_quote_skus.iter())
            .cloned()
            .collect();
        shared_skus.sort();
        shared_skus.dedup();
        shared_skus.truncate(MAX_NPC_RIVALRY_SKUS);
        let shared_sku_names = shared_skus
            .iter()
            .map(|sku| self.item_display_name(sku))
            .collect();
        let top_sku = record
            .top_sku
            .clone()
            .filter(|sku| shared_skus.iter().any(|shared| shared == sku))
            .or_else(|| shared_skus.first().cloned());
        let top_sku_name = top_sku
            .as_deref()
            .map_or_else(String::new, |sku| self.item_display_name(sku));
        NpcRivalryView {
            key: record.key.clone(),
            firm_a: record.firm_a.clone(),
            firm_b: record.firm_b.clone(),
            firm_a_name: self.firm_display_name(&record.firm_a),
            firm_b_name: self.firm_display_name(&record.firm_b),
            shared_skus,
            shared_sku_names,
            top_sku,
            top_sku_name,
            a_fills: record.a_fills,
            b_fills: record.b_fills,
            a_volume_cents: record.a_volume_cents,
            b_volume_cents: record.b_volume_cents,
            a_liquidity_share_bps: record.a_liquidity_share_bps,
            b_liquidity_share_bps: record.b_liquidity_share_bps,
            price_war_bps: record.price_war_bps,
            competition_score: record.competition_score,
            intensity_bps: record.intensity_bps,
            status: if self.firm_is_active(&record.firm_a) && self.firm_is_active(&record.firm_b) {
                if record.status.is_empty() {
                    "active".to_string()
                } else {
                    record.status.clone()
                }
            } else {
                "archived".to_string()
            },
            first_seen_ms: record.first_seen_ms,
            last_updated_ms: record.last_updated_ms,
            history_points: record.history.len(),
        }
    }

    /// Aggregate bounded NPC rivalry stats for API/feed/read models.
    #[must_use]
    pub fn npc_rivalry_stats(&self) -> NpcRivalryStats {
        let mut stats = NpcRivalryStats::default();
        let mut shared: BTreeSet<String> = BTreeSet::new();
        stats.total_pairs = self.leagues.npc_rivalries.len();
        for record in self.leagues.npc_rivalries.values() {
            if self.firm_is_active(&record.firm_a) && self.firm_is_active(&record.firm_b) {
                stats.active_pairs = stats.active_pairs.saturating_add(1);
            } else {
                stats.archived_pairs = stats.archived_pairs.saturating_add(1);
            }
            stats.max_intensity_bps = stats.max_intensity_bps.max(record.intensity_bps);
            shared.extend(record.shared_fill_skus.iter().cloned());
            shared.extend(record.shared_quote_skus.iter().cloned());
        }
        stats.tracked_shared_skus = shared.len();
        stats
    }

    /// Bounded spread tightening in bps driven by active rivalry pressure on
    /// one SKU (price wars and spread competition hook for liquidity desks).
    #[must_use]
    pub fn npc_rivalry_spread_tightening_bps(&self, firm_id: &str, sku: &str) -> i64 {
        let mut tightening = 0i64;
        let index = &self.npc_rivalry_tightening_index;
        if index.built && index.record_count == self.leagues.npc_rivalries.len() {
            if self.firm_is_active(firm_id)
                && let Some(keys) = index.by_firm.get(firm_id)
            {
                for key in keys {
                    let Some(record) = self.leagues.npc_rivalries.get(key) else {
                        continue;
                    };
                    if record.status != "active"
                        || (record.firm_a != firm_id && record.firm_b != firm_id)
                    {
                        continue;
                    }
                    let on_sku = record.shared_fill_skus.iter().any(|value| value == sku)
                        || record.shared_quote_skus.iter().any(|value| value == sku);
                    if !on_sku
                        || !self.firm_is_active(&record.firm_a)
                        || !self.firm_is_active(&record.firm_b)
                    {
                        continue;
                    }
                    let value =
                        (record.intensity_bps / 60 + record.price_war_bps / 50).clamp(1, 120);
                    tightening = tightening.max(value);
                }
            }
        } else {
            for record in self.leagues.npc_rivalries.values() {
                // Cheap participant filter before active-status and SKU matching:
                // this runs per desk per quoted SKU, so avoid touching the firm
                // registry for unrelated rival pairs.
                if record.status != "active"
                    || (record.firm_a != firm_id && record.firm_b != firm_id)
                {
                    continue;
                }
                let on_sku = record.shared_fill_skus.iter().any(|value| value == sku)
                    || record.shared_quote_skus.iter().any(|value| value == sku);
                if !on_sku
                    || !self.firm_is_active(&record.firm_a)
                    || !self.firm_is_active(&record.firm_b)
                {
                    continue;
                }
                tightening = tightening
                    .max((record.intensity_bps / 60 + record.price_war_bps / 50).clamp(1, 120));
            }
        }
        tightening
            .saturating_add(self.agent_order_flow_bonus_bps(firm_id))
            .clamp(0, 120)
    }

    /// Spread tightening for an actor id (resolves to its owning firm).
    #[must_use]
    pub fn npc_rivalry_spread_tightening_for_actor(&self, actor_id: &str, sku: &str) -> i64 {
        self.firm_id_for_actor_alias_ref(actor_id)
            .map_or(0, |firm_id| {
                self.npc_rivalry_spread_tightening_bps(firm_id, sku)
            })
    }

    fn npc_partner_bonus_between_firms(&self, firm_id: &str, partner_firm: &str) -> i64 {
        if firm_id == partner_firm || self.leagues.npc_rivalries.is_empty() {
            return 0;
        }
        let key = if firm_id <= partner_firm {
            format!("{firm_id}|{partner_firm}")
        } else {
            format!("{partner_firm}|{firm_id}")
        };
        self.leagues
            .npc_rivalries
            .get(&key)
            .filter(|record| {
                record.status == "active"
                    && record.competition_score >= NPC_RIVALRY_PARTNER_MIN_SCORE
                    && self.firm_is_active(&record.firm_a)
                    && self.firm_is_active(&record.firm_b)
            })
            .map_or(0, |record| (record.competition_score / 50).clamp(1, 500))
    }

    /// Bounded partner-priority bonus (bps) for two rival firms (or actor ids).
    #[must_use]
    pub fn npc_rivalry_partner_bonus_bps(&self, firm_id: &str, partner_actor: &str) -> i64 {
        let Some(partner_firm) = self.firm_id_for_actor_alias_ref(partner_actor) else {
            return 0;
        };
        self.npc_partner_bonus_between_firms(firm_id, partner_firm)
    }

    /// Deterministic bounded exchange peer ordering: active rival bonuses
    /// reorder peers whenever any rival is present (including <=6 peers);
    /// otherwise preserve the legacy deterministic rotation, then truncate.
    #[must_use]
    pub fn npc_partner_priority_order(
        &self,
        firm_id: &str,
        firm_actor: &str,
        peers: &[String],
        tick_index: u64,
        limit: usize,
    ) -> Vec<String> {
        let mut peers: Vec<&str> = peers
            .iter()
            .map(String::as_str)
            .filter(|actor| *actor != firm_actor)
            .collect();
        peers.sort_unstable();
        peers.dedup();
        let limit = limit.clamp(1, MAX_NPC_PARTNER_PEERS);
        if peers.is_empty() {
            return Vec::new();
        }
        let scored: Vec<(i64, &str)> = peers
            .iter()
            .map(|actor| {
                let peer_firm = self.firm_id_for_actor_alias_ref(actor);
                let rival = peer_firm.map_or(0, |peer| {
                    self.npc_partner_bonus_between_firms(firm_id, peer)
                });
                let reliability =
                    peer_firm.map_or(0, |peer| self.agent_partner_reliability_bonus_bps(peer));
                (
                    rival.saturating_mul(1_000).saturating_add(reliability),
                    *actor,
                )
            })
            .collect();
        let any_preference = scored.iter().any(|(score, _)| *score != 0);
        let mut order: Vec<&str> = if any_preference {
            let mut scored = scored;
            scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
            scored.into_iter().map(|(_, actor)| actor).collect()
        } else {
            let mut order = peers;
            if order.len() > limit {
                let start = usize::try_from(
                    tick_index.wrapping_add(crate::sim::bots::fnv1a_local(firm_id.as_bytes())),
                )
                .unwrap_or(0)
                    % order.len();
                order.rotate_left(start);
            }
            order
        };
        order.truncate(limit);
        order.into_iter().map(str::to_string).collect()
    }

    /// Gazette NPC Rival Watch rows (top active pairs, bounded).
    #[must_use]
    pub fn npc_rivalries_gazette_rows(&self) -> Vec<GazetteNpcRivalRow> {
        let mut records: Vec<&NpcRivalryRecord> = self
            .leagues
            .npc_rivalries
            .values()
            .filter(|record| {
                record.status == "active"
                    && self.firm_is_active(&record.firm_a)
                    && self.firm_is_active(&record.firm_b)
            })
            .collect();
        records.sort_by(|a, b| {
            b.competition_score
                .cmp(&a.competition_score)
                .then_with(|| a.key.cmp(&b.key))
        });
        records
            .into_iter()
            .take(10)
            .map(|record| {
                let top_sku = record
                    .top_sku
                    .clone()
                    .or_else(|| record.shared_fill_skus.first().cloned())
                    .or_else(|| record.shared_quote_skus.first().cloned())
                    .unwrap_or_default();
                GazetteNpcRivalRow {
                    firm_a: record.firm_a.clone(),
                    firm_b: record.firm_b.clone(),
                    firm_a_name: self.firm_display_name(&record.firm_a),
                    firm_b_name: self.firm_display_name(&record.firm_b),
                    shared_skus: {
                        let mut all: Vec<String> = record
                            .shared_fill_skus
                            .iter()
                            .chain(record.shared_quote_skus.iter())
                            .cloned()
                            .collect();
                        all.sort();
                        all.dedup();
                        all.len()
                    },
                    top_sku_name: if top_sku.is_empty() {
                        "the market".to_string()
                    } else {
                        self.item_display_name(&top_sku)
                    },
                    competition_score: record.competition_score,
                    intensity_bps: record.intensity_bps,
                    price_war_bps: record.price_war_bps,
                    status: record.status.clone(),
                }
            })
            .collect()
    }
}
