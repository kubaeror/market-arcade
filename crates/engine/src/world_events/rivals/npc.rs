//! NPC-vs-NPC competition and rivalry model (T53).
//!
//! Derived strictly from real public activity: recent Global Tape fills and
//! open/derived quotes attributed to active agent accounts. Stats are bounded,
//! persisted for T31/T32/T56/T60, archived when a firm retires/bankrupts, and
//! drive bounded reputation, order-flow (spread) and partner-priority effects.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use super::super::news::ArticleDraft;
use super::super::state::{
    GazetteNpcRivalRow, MAX_NPC_RIVALRY_DAILY_GUARDS, MAX_NPC_RIVALRY_FIRMS_PER_SKU,
    MAX_NPC_RIVALRY_HISTORY, MAX_NPC_RIVALRY_PAIR_SKUS, MAX_NPC_RIVALRY_QUOTE_SKUS,
    MAX_NPC_RIVALRY_RECORDS, MAX_NPC_RIVALRY_SKUS, NpcRivalryDailyGuard, NpcRivalryRecord,
    NpcRivalrySnapshot, NpcRivalryStats, NpcRivalryView,
};
use crate::progression::time::day_index;
use crate::util::{FastHashMap, FastHashSet};
use crate::world::World;

const MAX_RIVALRY_SCAN_TAPE: usize = 2_000;
const MAX_RIVALRY_SCAN_ORDERS: usize = 500;
const MAX_RIVALRY_STORIES_PER_REFRESH: usize = 3;
const MAX_NPC_PARTNER_PEERS: usize = 6;
/// Minimum competition score before a pair drives reputation, stories or
/// spread-tightening effects (low-score quote-only pairs still persist as
/// rivalry stats/pairs but do not perturb market flows).
const NPC_RIVALRY_EFFECT_MIN_SCORE: i64 = 120;
/// Minimum competition score before a pair prioritizes a rival partner in
/// exchange peer selection (intense rivalry threshold; bounded 0..=500 bonus).
const NPC_RIVALRY_PARTNER_MIN_SCORE: i64 = 2_000;

#[derive(Default, Clone)]
struct FirmActivity {
    fills: u64,
    volume_cents: i64,
    quote_count: u64,
    fill_skus: HashMap<String, (u64, i64, u64)>, // sku -> (fills, volume_cents, qty)
    quote_skus: HashSet<String>,
}

impl FirmActivity {
    fn add_fill(&mut self, sku: &str, qty: u64, gross_cents: i64) {
        self.fills = self.fills.saturating_add(1);
        self.volume_cents = self.volume_cents.saturating_add(gross_cents);
        if let Some(entry) = self.fill_skus.get_mut(sku) {
            entry.0 = entry.0.saturating_add(1);
            entry.1 = entry.1.saturating_add(gross_cents);
            entry.2 = entry.2.saturating_add(qty.max(1));
        } else {
            self.fill_skus
                .insert(sku.to_string(), (1, gross_cents, qty.max(1)));
        }
    }
}

struct RivalryTapeContribution {
    id: u64,
    world_time_ms: i64,
    buyer_firm: Option<String>,
    seller_firm: Option<String>,
    sku: String,
    qty: u64,
    gross_cents: i64,
}

/// Transient incremental cache of tape fill activity for the bounded rivalry
/// rolling window. Rebuilt from the tape whenever the tape stops being an
/// append/evict-front continuation of the cached sequence.
#[derive(Default)]
pub(crate) struct RivalryTapeCache {
    valid: bool,
    last_now_ms: i64,
    last_processed_id: u64,
    tape_next_id_seen: u64,
    considered: VecDeque<RivalryTapeContribution>,
    activity: HashMap<String, FirmActivity>,
    sku_volume: HashMap<String, i64>,
}

impl RivalryTapeCache {
    fn clear(&mut self) {
        self.considered.clear();
        self.activity.clear();
        self.sku_volume.clear();
        self.valid = false;
    }
}

fn cache_add_contribution(
    activity: &mut HashMap<String, FirmActivity>,
    sku_volume: &mut HashMap<String, i64>,
    considered: &mut VecDeque<RivalryTapeContribution>,
    contribution: RivalryTapeContribution,
) {
    if let Some(firm) = &contribution.buyer_firm {
        add_activity_fill(
            activity,
            sku_volume,
            firm,
            &contribution.sku,
            contribution.qty,
            contribution.gross_cents,
        );
    }
    if let Some(firm) = &contribution.seller_firm {
        add_activity_fill(
            activity,
            sku_volume,
            firm,
            &contribution.sku,
            contribution.qty,
            contribution.gross_cents,
        );
    }
    considered.push_back(contribution);
}

fn cache_remove_contribution_firm(
    activity: &mut HashMap<String, FirmActivity>,
    sku_volume: &mut HashMap<String, i64>,
    firm: &str,
    sku: &str,
    qty: u64,
    gross_cents: i64,
) {
    if let Some(volume) = sku_volume.get_mut(sku) {
        *volume = volume.saturating_sub(gross_cents);
        if *volume == 0 {
            sku_volume.remove(sku);
        }
    }
    let mut remove_firm = false;
    if let Some(data) = activity.get_mut(firm) {
        data.fills = data.fills.saturating_sub(1);
        data.volume_cents = data.volume_cents.saturating_sub(gross_cents);
        if let Some(entry) = data.fill_skus.get_mut(sku) {
            entry.0 = entry.0.saturating_sub(1);
            entry.1 = entry.1.saturating_sub(gross_cents);
            entry.2 = entry.2.saturating_sub(qty.max(1));
            if entry.0 == 0 {
                data.fill_skus.remove(sku);
            }
        }
        remove_firm = data.fills == 0 && data.quote_count == 0 && data.fill_skus.is_empty();
    }
    if remove_firm {
        activity.remove(firm);
    }
}

fn trim_npc_rivalry_daily_guards(daily_guards: &mut BTreeMap<String, NpcRivalryDailyGuard>) {
    if daily_guards.len() <= MAX_NPC_RIVALRY_DAILY_GUARDS {
        return;
    }
    let overflow = daily_guards.len() - MAX_NPC_RIVALRY_DAILY_GUARDS;
    let mut guard_keys: Vec<(i64, &str)> = daily_guards
        .iter()
        .map(|(key, guard)| (guard.last_seen_ms, key.as_str()))
        .collect();
    if overflow < guard_keys.len() {
        guard_keys.select_nth_unstable_by(overflow.saturating_sub(1), |a, b| {
            a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1))
        });
    }
    let victims: Vec<String> = guard_keys
        .into_iter()
        .take(overflow)
        .map(|(_, key)| key.to_string())
        .collect();
    for key in victims {
        daily_guards.remove(&key);
    }
}

fn cache_pop_front(cache: &mut RivalryTapeCache) {
    let Some(contribution) = cache.considered.pop_front() else {
        return;
    };
    if let Some(firm) = &contribution.buyer_firm {
        cache_remove_contribution_firm(
            &mut cache.activity,
            &mut cache.sku_volume,
            firm,
            &contribution.sku,
            contribution.qty,
            contribution.gross_cents,
        );
    }
    if let Some(firm) = &contribution.seller_firm {
        cache_remove_contribution_firm(
            &mut cache.activity,
            &mut cache.sku_volume,
            firm,
            &contribution.sku,
            contribution.qty,
            contribution.gross_cents,
        );
    }
}

struct SkuFirm {
    firm_idx: usize,
    fills: u64,
    volume_cents: i64,
    qty: u64,
    quoted: bool,
}

#[derive(Default)]
struct PairAccum {
    firm_a_idx: usize,
    firm_b_idx: usize,
    has_shared: bool,
    shared_fill_skus: [u8; MAX_NPC_RIVALRY_SKUS],
    shared_fill_len: usize,
    shared_quote_skus: [u8; MAX_NPC_RIVALRY_SKUS],
    shared_quote_len: usize,
    top_sku_idx: Option<usize>,
    top_sku_weight: i64,
    a_fills: u64,
    b_fills: u64,
    a_volume_cents: i64,
    b_volume_cents: i64,
    a_quotes: u64,
    b_quotes: u64,
    price_dispersion_sum_bps: i64,
    price_dispersion_count: i64,
}

struct PairRanked {
    firm_a_idx: usize,
    firm_b_idx: usize,
    top_sku_idx: Option<usize>,
    shared_fill_skus: [u8; MAX_NPC_RIVALRY_SKUS],
    shared_fill_len: usize,
    shared_quote_skus: [u8; MAX_NPC_RIVALRY_SKUS],
    shared_quote_len: usize,
    a_fills: u64,
    b_fills: u64,
    a_volume_cents: i64,
    b_volume_cents: i64,
    a_liquidity_share_bps: i64,
    b_liquidity_share_bps: i64,
    price_war_bps: i64,
    competition_score: i64,
    intensity_bps: i64,
}

fn compare_pair_keys(
    firm_ids: &[String],
    left: (usize, usize),
    right: (usize, usize),
) -> std::cmp::Ordering {
    let left_a = firm_ids[left.0].bytes();
    let left_b = firm_ids[left.1].bytes();
    let right_a = firm_ids[right.0].bytes();
    let right_b = firm_ids[right.1].bytes();
    let mut left_iter = left_a.chain(std::iter::once(b'|')).chain(left_b);
    let mut right_iter = right_a.chain(std::iter::once(b'|')).chain(right_b);
    loop {
        match (left_iter.next(), right_iter.next()) {
            (Some(l), Some(r)) => {
                let order = l.cmp(&r);
                if order != std::cmp::Ordering::Equal {
                    return order;
                }
            }
            (Some(_), None) => return std::cmp::Ordering::Greater,
            (None, Some(_)) => return std::cmp::Ordering::Less,
            (None, None) => return std::cmp::Ordering::Equal,
        }
    }
}

fn assign_ranked_skus(target: &mut Vec<String>, indices: &[u8], pair_skus: &[String]) {
    for (position, &index) in indices.iter().enumerate() {
        let sku = &pair_skus[usize::from(index)];
        if let Some(slot) = target.get_mut(position) {
            slot.clone_from(sku);
        } else {
            target.push(sku.clone());
        }
    }
    target.truncate(indices.len());
}

fn add_activity_fill(
    activity: &mut HashMap<String, FirmActivity>,
    sku_volume: &mut HashMap<String, i64>,
    firm: &str,
    sku: &str,
    qty: u64,
    gross_cents: i64,
) {
    if let Some(data) = activity.get_mut(firm) {
        data.add_fill(sku, qty, gross_cents);
    } else {
        let mut data = FirmActivity::default();
        data.add_fill(sku, qty, gross_cents);
        activity.insert(firm.to_string(), data);
    }
    if let Some(volume) = sku_volume.get_mut(sku) {
        *volume += gross_cents;
    } else {
        sku_volume.insert(sku.to_string(), gross_cents);
    }
}

fn add_overlay_quote<'a>(
    overlay: &mut FastHashMap<&'a str, FastHashSet<&'a str>>,
    activity: &HashMap<String, FirmActivity>,
    firm: &'a str,
    sku: &'a str,
) {
    if activity
        .get(firm)
        .is_some_and(|data| data.quote_skus.contains(sku))
    {
        return;
    }
    overlay.entry(firm).or_default().insert(sku);
}

impl World {
    /// Refreshes bounded NPC-vs-NPC rivalry stats from real tape fills, open
    /// orders and derived desk quotes. Idempotent per tick.
    #[allow(clippy::too_many_lines)]
    pub fn npc_rivalry_tick(&mut self, now_ms: i64) {
        let config = self.rules.simulation.rivalry.clone();
        if !config.enabled {
            return;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        if self.leagues.last_npc_rivalry_tick == Some(tick) {
            return;
        }
        self.leagues.last_npc_rivalry_tick = Some(tick);
        self.refresh_npc_rivalries(now_ms);
    }

    fn update_rivalry_tape_cache(&self, cache: &mut RivalryTapeCache, now_ms: i64, cutoff: i64) {
        let tape = &self.tape.entries;
        let Some(front) = tape.iter().next() else {
            cache.clear();
            return;
        };
        let first_id = front.id;
        let last_id = tape.last().map_or(first_id, |entry| entry.id);
        let next_id = self.tape.next_id;
        let reset = !cache.valid
            || now_ms < cache.last_now_ms
            || next_id < cache.tape_next_id_seen
            || last_id < cache.last_processed_id
            || first_id > cache.last_processed_id.saturating_add(1);
        if reset {
            cache.clear();
            cache.last_processed_id = first_id.saturating_sub(1);
        }
        loop {
            let stale = cache.considered.front().is_some_and(|contribution| {
                contribution.id < first_id || contribution.world_time_ms < cutoff
            });
            if !stale {
                break;
            }
            cache_pop_front(cache);
        }
        let start_index = if cache.last_processed_id >= first_id {
            usize::try_from(cache.last_processed_id - first_id + 1).unwrap_or(tape.len())
        } else {
            0
        };
        for index in start_index..tape.len() {
            let entry = &tape[index];
            if entry.world_time_ms > now_ms {
                break;
            }
            cache.last_processed_id = entry.id;
            if entry.world_time_ms < cutoff {
                continue;
            }
            let buyer_firm = self
                .firm_id_for_actor_alias_ref(&entry.buyer_id)
                .map(str::to_string);
            let seller_firm = self
                .firm_id_for_actor_alias_ref(&entry.seller_id)
                .map(str::to_string);
            if buyer_firm.is_some() && buyer_firm == seller_firm {
                continue;
            }
            let contribution = RivalryTapeContribution {
                id: entry.id,
                world_time_ms: entry.world_time_ms,
                buyer_firm,
                seller_firm,
                sku: entry.sku.clone(),
                qty: entry.qty,
                gross_cents: entry.gross_cents,
            };
            let RivalryTapeCache {
                activity,
                sku_volume,
                considered,
                ..
            } = &mut *cache;
            cache_add_contribution(activity, sku_volume, considered, contribution);
            while cache.considered.len() > MAX_RIVALRY_SCAN_TAPE {
                cache_pop_front(cache);
            }
        }
        while cache.considered.len() > MAX_RIVALRY_SCAN_TAPE {
            cache_pop_front(cache);
        }
        cache.valid = true;
        cache.last_now_ms = now_ms;
        cache.tape_next_id_seen = next_id;
    }

    #[allow(clippy::too_many_lines, clippy::similar_names)]
    fn compute_npc_rivalry_selection(
        &self,
        now_ms: i64,
        cutoff: i64,
        max_tracked: usize,
    ) -> (Vec<PairRanked>, Vec<String>, Vec<String>) {
        let mut cache = self
            .transient_caches
            .npc_tape
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        self.update_rivalry_tape_cache(&mut cache, now_ms, cutoff);
        let activity = &cache.activity;
        let sku_volume = &cache.sku_volume;
        let mut quote_skus: Vec<String>;
        let mut overlay_quotes: FastHashMap<&str, FastHashSet<&str>> = FastHashMap::default();
        let mut sku_rank_score: FastHashMap<&str, i64> = FastHashMap::default();
        for (sku, score) in sku_volume {
            sku_rank_score.insert(sku.as_str(), *score);
        }
        let mut order_scanned = 0usize;
        {
            for order in self.market.orders.values() {
                if order_scanned >= MAX_RIVALRY_SCAN_ORDERS {
                    break;
                }
                let Some(price_cents) = order.price_cents else {
                    continue;
                };
                if !order.status.is_open() {
                    continue;
                }
                order_scanned += 1;
                let order_notional = price_cents
                    .max(1)
                    .saturating_mul(i64::try_from(order.remaining_qty.max(1)).unwrap_or(1))
                    .clamp(1, 10_000_000);
                if let Some(score) = sku_rank_score.get_mut(order.sku.as_str()) {
                    *score = score.saturating_add(order_notional);
                } else {
                    sku_rank_score.insert(order.sku.as_str(), order_notional);
                }
                if let Some(firm) = self.firm_id_for_actor_alias_ref(&order.owner_id) {
                    add_overlay_quote(&mut overlay_quotes, activity, firm, order.sku.as_str());
                }
            }
        }

        {
            let mut ranked_skus: Vec<(i64, &str)> = sku_rank_score
                .iter()
                .map(|(sku, score)| (*score, *sku))
                .collect();
            ranked_skus.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
            quote_skus = ranked_skus
                .into_iter()
                .take(MAX_NPC_RIVALRY_QUOTE_SKUS)
                .map(|(_, sku)| sku.to_string())
                .collect::<Vec<String>>();
            if quote_skus.len() < MAX_NPC_RIVALRY_QUOTE_SKUS {
                let needed = MAX_NPC_RIVALRY_QUOTE_SKUS - quote_skus.len();
                let existing: BTreeSet<&str> = quote_skus.iter().map(String::as_str).collect();
                let mut sample: Vec<String> = self
                    .catalog
                    .skus
                    .keys()
                    .filter(|sku| self.is_sku_tradable(sku) && !existing.contains(sku.as_str()))
                    .take(needed)
                    .cloned()
                    .collect();
                sample.sort();
                quote_skus.extend(sample);
                quote_skus.truncate(MAX_NPC_RIVALRY_QUOTE_SKUS);
            }
            if self.liquidity_executable_enabled() {
                for sku in &quote_skus {
                    if !self.is_sku_tradable(sku) {
                        continue;
                    }
                    for owner_id in self.liquidity_quote_owners(sku) {
                        if let Some(firm) = self.firm_id_for_actor_alias_ref(owner_id) {
                            add_overlay_quote(&mut overlay_quotes, activity, firm, sku.as_str());
                        }
                    }
                }
            }
        }
        drop(sku_rank_score);

        // 4. Build one explicitly ranked, deduplicated pair-SKU list capped at
        // MAX_NPC_RIVALRY_PAIR_SKUS (fill volume + real quote presence).
        let mut quote_presence: FastHashMap<&str, i64> = FastHashMap::default();
        for data in activity.values() {
            for sku in &data.quote_skus {
                *quote_presence.entry(sku.as_str()).or_insert(0) += 1;
            }
        }
        for quotes in overlay_quotes.values() {
            for sku in quotes {
                *quote_presence.entry(*sku).or_insert(0) += 1;
            }
        }
        let mut candidate_skus: FastHashSet<&str> = FastHashSet::default();
        for sku in sku_volume.keys() {
            candidate_skus.insert(sku.as_str());
        }
        for sku in quote_presence.keys() {
            candidate_skus.insert(*sku);
        }
        let mut pair_rank: Vec<(i64, &str)> = candidate_skus
            .into_iter()
            .map(|sku| {
                let score = sku_volume.get(sku).copied().unwrap_or(0).saturating_add(
                    quote_presence
                        .get(sku)
                        .copied()
                        .unwrap_or(0)
                        .saturating_mul(10_000),
                );
                (score, sku)
            })
            .collect();
        pair_rank.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        let mut pair_skus: Vec<String> = pair_rank
            .into_iter()
            .take(MAX_NPC_RIVALRY_PAIR_SKUS)
            .map(|(_, sku)| sku.to_string())
            .collect();
        pair_skus.sort();
        let sku_index: FastHashMap<&str, usize> = pair_skus
            .iter()
            .enumerate()
            .map(|(index, sku)| (sku.as_str(), index))
            .collect();
        let mut firm_ids: Vec<String> = activity
            .keys()
            .filter(|firm_id| self.firm_is_active(firm_id))
            .cloned()
            .collect();
        for firm_id in overlay_quotes.keys() {
            if !activity.contains_key(*firm_id) && self.firm_is_active(firm_id) {
                firm_ids.push((*firm_id).to_string());
            }
        }
        firm_ids.sort_unstable();
        let firm_index: FastHashMap<&str, usize> = firm_ids
            .iter()
            .enumerate()
            .map(|(index, firm_id)| (firm_id.as_str(), index))
            .collect();
        let mut sku_firms: Vec<Vec<SkuFirm>> = (0..pair_skus.len()).map(|_| Vec::new()).collect();
        for (firm_id, data) in activity {
            let Some(&firm_idx) = firm_index.get(firm_id.as_str()) else {
                continue;
            };
            let extra_quotes = overlay_quotes.get(firm_id.as_str());
            for (sku, fill) in &data.fill_skus {
                let Some(&sku_idx) = sku_index.get(sku.as_str()) else {
                    continue;
                };
                let quoted = data.quote_skus.contains(sku)
                    || extra_quotes.is_some_and(|quotes| quotes.contains(sku.as_str()));
                sku_firms[sku_idx].push(SkuFirm {
                    firm_idx,
                    fills: fill.0,
                    volume_cents: fill.1,
                    qty: fill.2,
                    quoted,
                });
            }
            for sku in &data.quote_skus {
                let Some(&sku_idx) = sku_index.get(sku.as_str()) else {
                    continue;
                };
                if data.fill_skus.contains_key(sku) {
                    continue;
                }
                sku_firms[sku_idx].push(SkuFirm {
                    firm_idx,
                    fills: 0,
                    volume_cents: 0,
                    qty: 0,
                    quoted: true,
                });
            }
            if let Some(quotes) = extra_quotes {
                for sku in quotes {
                    let Some(&sku_idx) = sku_index.get(*sku) else {
                        continue;
                    };
                    if data.fill_skus.contains_key(*sku) || data.quote_skus.contains(*sku) {
                        continue;
                    }
                    sku_firms[sku_idx].push(SkuFirm {
                        firm_idx,
                        fills: 0,
                        volume_cents: 0,
                        qty: 0,
                        quoted: true,
                    });
                }
            }
        }
        for (firm_id, quotes) in &overlay_quotes {
            if activity.contains_key(*firm_id) {
                continue;
            }
            let Some(&firm_idx) = firm_index.get(*firm_id) else {
                continue;
            };
            for sku in quotes {
                let Some(&sku_idx) = sku_index.get(*sku) else {
                    continue;
                };
                sku_firms[sku_idx].push(SkuFirm {
                    firm_idx,
                    fills: 0,
                    volume_cents: 0,
                    qty: 0,
                    quoted: true,
                });
            }
        }
        let mut pair_map: FastHashMap<(usize, usize), PairAccum> = FastHashMap::default();
        for (sku_idx, mut firms) in sku_firms.into_iter().enumerate() {
            if firms.len() < 2 {
                continue;
            }
            firms.sort_by(|a, b| {
                b.volume_cents
                    .cmp(&a.volume_cents)
                    .then_with(|| b.quoted.cmp(&a.quoted))
                    .then_with(|| firm_ids[a.firm_idx].cmp(&firm_ids[b.firm_idx]))
            });
            firms.truncate(MAX_NPC_RIVALRY_FIRMS_PER_SKU);
            for i in 0..firms.len() {
                for j in (i + 1)..firms.len() {
                    let left = &firms[i];
                    let right = &firms[j];
                    if left.firm_idx == right.firm_idx {
                        continue;
                    }
                    let (a, b) = if left.firm_idx < right.firm_idx {
                        (left, right)
                    } else {
                        (right, left)
                    };
                    let acc =
                        pair_map
                            .entry((a.firm_idx, b.firm_idx))
                            .or_insert_with(|| PairAccum {
                                firm_a_idx: a.firm_idx,
                                firm_b_idx: b.firm_idx,
                                ..PairAccum::default()
                            });
                    acc.has_shared = true;
                    if a.fills > 0 && b.fills > 0 && acc.shared_fill_len < MAX_NPC_RIVALRY_SKUS {
                        acc.shared_fill_skus[acc.shared_fill_len] =
                            u8::try_from(sku_idx).unwrap_or(u8::MAX);
                        acc.shared_fill_len += 1;
                    }
                    if a.quoted && b.quoted && acc.shared_quote_len < MAX_NPC_RIVALRY_SKUS {
                        acc.shared_quote_skus[acc.shared_quote_len] =
                            u8::try_from(sku_idx).unwrap_or(u8::MAX);
                        acc.shared_quote_len += 1;
                    }
                    acc.a_fills = acc.a_fills.saturating_add(a.fills);
                    acc.b_fills = acc.b_fills.saturating_add(b.fills);
                    acc.a_volume_cents = acc.a_volume_cents.saturating_add(a.volume_cents);
                    acc.b_volume_cents = acc.b_volume_cents.saturating_add(b.volume_cents);
                    if a.quoted {
                        acc.a_quotes = acc.a_quotes.saturating_add(1);
                    }
                    if b.quoted {
                        acc.b_quotes = acc.b_quotes.saturating_add(1);
                    }
                    let sku_weight = a
                        .volume_cents
                        .saturating_add(b.volume_cents)
                        .max(0)
                        .saturating_add(if a.fills > 0 && b.fills > 0 {
                            100_000
                        } else {
                            0
                        })
                        .saturating_add(if a.quoted && b.quoted { 20_000 } else { 0 })
                        .max(1);
                    if acc.top_sku_idx.is_none()
                        || sku_weight > acc.top_sku_weight
                        || (sku_weight == acc.top_sku_weight
                            && sku_idx < acc.top_sku_idx.unwrap_or(usize::MAX))
                    {
                        acc.top_sku_idx = Some(sku_idx);
                        acc.top_sku_weight = sku_weight;
                    }
                    if a.fills > 0 && b.fills > 0 && a.qty > 0 && b.qty > 0 {
                        let avg_a = a.volume_cents / i64::try_from(a.qty.max(1)).unwrap_or(1);
                        let avg_b = b.volume_cents / i64::try_from(b.qty.max(1)).unwrap_or(1);
                        let denom = avg_a.max(avg_b).max(1);
                        let diff = crate::valuation::mul_div_sat(
                            avg_a.saturating_sub(avg_b).abs(),
                            10_000,
                            denom,
                        )
                        .clamp(0, 3_000);
                        acc.price_dispersion_sum_bps =
                            acc.price_dispersion_sum_bps.saturating_add(diff);
                        acc.price_dispersion_count = acc.price_dispersion_count.saturating_add(1);
                    }
                }
            }
        }

        // 5. Convert accumulators to bounded stats and select top pairs with
        // per-firm tracked rival caps.
        let mut candidates: Vec<PairRanked> = Vec::new();
        for acc in pair_map.into_values() {
            if !acc.has_shared {
                continue;
            }
            let total_volume = acc.a_volume_cents.saturating_add(acc.b_volume_cents).max(0);
            let (a_share, b_share) = if total_volume > 0 {
                let a = i64::try_from(
                    i128::from(acc.a_volume_cents.max(0)) * 10_000
                        / i128::from(total_volume.max(1)),
                )
                .unwrap_or(5_000)
                .clamp(0, 10_000);
                (a, 10_000 - a)
            } else {
                let total_quotes = acc.a_quotes.saturating_add(acc.b_quotes);
                if total_quotes > 0 {
                    let a = i64::try_from(
                        i128::from(acc.a_quotes) * 10_000 / i128::from(total_quotes.max(1)),
                    )
                    .unwrap_or(5_000)
                    .clamp(0, 10_000);
                    (a, 10_000 - a)
                } else {
                    (5_000, 5_000)
                }
            };
            let dispersion = if acc.price_dispersion_count > 0 {
                acc.price_dispersion_sum_bps / acc.price_dispersion_count
            } else {
                0
            };
            let quote_pressure = i64::try_from(acc.shared_quote_len)
                .unwrap_or(0)
                .saturating_mul(150)
                .min(2_000);
            let price_war_bps = dispersion.saturating_add(quote_pressure).clamp(0, 5_000);
            let intensity_bps = (i64::try_from(acc.shared_fill_len)
                .unwrap_or(0)
                .saturating_mul(800)
                .saturating_add(
                    i64::try_from(acc.shared_quote_len)
                        .unwrap_or(0)
                        .saturating_mul(400),
                )
                .saturating_add(price_war_bps / 4))
            .clamp(0, 10_000);
            let competition_score = (i64::try_from(acc.shared_fill_len)
                .unwrap_or(0)
                .saturating_mul(120)
                .saturating_add(
                    i64::try_from(acc.shared_quote_len)
                        .unwrap_or(0)
                        .saturating_mul(60),
                )
                .saturating_add(price_war_bps / 5)
                .saturating_add(total_volume / 50_000)
                .saturating_add(
                    i64::try_from(acc.a_fills.saturating_add(acc.b_fills))
                        .unwrap_or(0)
                        .saturating_mul(5),
                ))
            .clamp(0, 1_000_000);
            if competition_score <= 0 {
                continue;
            }
            candidates.push(PairRanked {
                firm_a_idx: acc.firm_a_idx,
                firm_b_idx: acc.firm_b_idx,
                top_sku_idx: acc.top_sku_idx,
                shared_fill_skus: acc.shared_fill_skus,
                shared_fill_len: acc.shared_fill_len,
                shared_quote_skus: acc.shared_quote_skus,
                shared_quote_len: acc.shared_quote_len,
                a_fills: acc.a_fills,
                b_fills: acc.b_fills,
                a_volume_cents: acc.a_volume_cents,
                b_volume_cents: acc.b_volume_cents,
                a_liquidity_share_bps: a_share,
                b_liquidity_share_bps: b_share,
                price_war_bps,
                competition_score,
                intensity_bps,
            });
        }
        candidates.sort_unstable_by(|a, b| {
            b.competition_score.cmp(&a.competition_score).then_with(|| {
                compare_pair_keys(
                    &firm_ids,
                    (a.firm_a_idx, a.firm_b_idx),
                    (b.firm_a_idx, b.firm_b_idx),
                )
            })
        });
        let mut per_firm_count = vec![0usize; firm_ids.len()];
        let mut selected: Vec<PairRanked> = Vec::new();
        for ranked in candidates {
            if selected.len() >= MAX_NPC_RIVALRY_RECORDS {
                break;
            }
            let count_a = per_firm_count[ranked.firm_a_idx];
            let count_b = per_firm_count[ranked.firm_b_idx];
            if count_a >= max_tracked || count_b >= max_tracked {
                continue;
            }
            per_firm_count[ranked.firm_a_idx] += 1;
            per_firm_count[ranked.firm_b_idx] += 1;
            selected.push(ranked);
        }
        (selected, pair_skus, firm_ids)
    }

    /// Borrowing equivalent of `firm_display_name` used while refreshing
    /// persisted rivalry records (avoids a per-pair name allocation).
    fn rivalry_firm_display_name<'a>(&'a self, firm_id: &'a str) -> Cow<'a, str> {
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

    /// Forces a deterministic NPC rivalry refresh (public for tests/operator).
    #[allow(clippy::too_many_lines, clippy::similar_names)]
    pub fn refresh_npc_rivalries(&mut self, now_ms: i64) {
        let config = self.rules.simulation.rivalry.clone();
        if !config.enabled {
            return;
        }
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        let window_ms = i64::from(config.score_window_ticks).saturating_mul(tick_ms);
        let cutoff = now_ms.saturating_sub(window_ms);
        let max_tracked = usize::from(config.max_tracked_rivals_per_agent).max(1);
        let day = day_index(now_ms);

        // 1-5. Incremental tape fills, open order/desk quote activity and
        // bounded pair selection computed from borrowed cache maps.
        let (selected, pair_skus, firm_ids): (Vec<PairRanked>, Vec<String>, Vec<String>) =
            self.compute_npc_rivalry_selection(now_ms, cutoff, max_tracked);

        let mut old_records = std::mem::take(&mut self.leagues.npc_rivalries);
        let mut daily_guards = std::mem::take(&mut self.leagues.npc_rivalry_daily_guards);
        for record in old_records.values() {
            if let Some(guard) = daily_guards.get_mut(&record.key) {
                if record.last_effect_day > guard.last_effect_day {
                    guard.last_effect_day = record.last_effect_day;
                }
                if record.last_story_day > guard.last_story_day {
                    guard.last_story_day = record.last_story_day;
                }
                guard.last_seen_ms = guard.last_seen_ms.max(record.last_updated_ms);
            } else {
                daily_guards.insert(
                    record.key.clone(),
                    NpcRivalryDailyGuard {
                        last_effect_day: record.last_effect_day,
                        last_story_day: record.last_story_day,
                        last_seen_ms: record.last_updated_ms.max(0),
                        ..NpcRivalryDailyGuard::default()
                    },
                );
            }
        }
        let mut new_records: BTreeMap<String, NpcRivalryRecord> = BTreeMap::new();
        let mut key_buf = String::new();
        for ranked in selected {
            let firm_a = firm_ids[ranked.firm_a_idx].as_str();
            let firm_b = firm_ids[ranked.firm_b_idx].as_str();
            key_buf.clear();
            key_buf.push_str(firm_a);
            key_buf.push('|');
            key_buf.push_str(firm_b);
            let (key, mut record) = match old_records.remove_entry(&key_buf) {
                Some((key, record)) => (key, record),
                None => (key_buf.clone(), NpcRivalryRecord::default()),
            };
            let (last_effect_day, last_story_day) =
                if let Some(guard) = daily_guards.get_mut(&key_buf) {
                    guard.last_seen_ms = now_ms;
                    (guard.last_effect_day, guard.last_story_day)
                } else {
                    daily_guards.insert(
                        key_buf.clone(),
                        NpcRivalryDailyGuard {
                            last_seen_ms: now_ms,
                            ..NpcRivalryDailyGuard::default()
                        },
                    );
                    (None, None)
                };
            let firm_a_name = self.rivalry_firm_display_name(firm_a);
            let firm_b_name = self.rivalry_firm_display_name(firm_b);
            if record.first_seen_ms == 0 {
                record.first_seen_ms = now_ms;
            }
            record.key.clone_from(&key_buf);
            record.firm_a.clear();
            record.firm_a.push_str(firm_a);
            record.firm_b.clear();
            record.firm_b.push_str(firm_b);
            record.firm_a_name.clear();
            record.firm_a_name.push_str(&firm_a_name);
            record.firm_b_name.clear();
            record.firm_b_name.push_str(&firm_b_name);
            match ranked.top_sku_idx {
                Some(index) => {
                    let sku = &pair_skus[index];
                    if let Some(existing) = record.top_sku.as_mut() {
                        existing.clone_from(sku);
                    } else {
                        record.top_sku = Some(sku.clone());
                    }
                }
                None => record.top_sku = None,
            }
            record.last_effect_day = last_effect_day;
            record.last_story_day = last_story_day;
            assign_ranked_skus(
                &mut record.shared_fill_skus,
                &ranked.shared_fill_skus[..ranked.shared_fill_len],
                &pair_skus,
            );
            assign_ranked_skus(
                &mut record.shared_quote_skus,
                &ranked.shared_quote_skus[..ranked.shared_quote_len],
                &pair_skus,
            );
            record.a_fills = ranked.a_fills;
            record.b_fills = ranked.b_fills;
            record.a_volume_cents = ranked.a_volume_cents;
            record.b_volume_cents = ranked.b_volume_cents;
            record.a_liquidity_share_bps = ranked.a_liquidity_share_bps;
            record.b_liquidity_share_bps = ranked.b_liquidity_share_bps;
            record.price_war_bps = ranked.price_war_bps;
            record.competition_score = ranked.competition_score;
            record.intensity_bps = ranked.intensity_bps;
            if record.status != "active" {
                record.status.clear();
                record.status.push_str("active");
            }
            record.last_updated_ms = now_ms;
            record.last_updated_tick = tick;
            let changed = record.history.last().is_none_or(|snapshot| {
                snapshot.competition_score != record.competition_score
                    || snapshot.intensity_bps != record.intensity_bps
                    || snapshot.price_war_bps != record.price_war_bps
                    || snapshot.a_liquidity_share_bps != record.a_liquidity_share_bps
                    || snapshot.b_liquidity_share_bps != record.b_liquidity_share_bps
            });
            if changed {
                record.history.push(NpcRivalrySnapshot {
                    at_ms: now_ms,
                    competition_score: record.competition_score,
                    intensity_bps: record.intensity_bps,
                    price_war_bps: record.price_war_bps,
                    a_liquidity_share_bps: record.a_liquidity_share_bps,
                    b_liquidity_share_bps: record.b_liquidity_share_bps,
                });
                if record.history.len() > MAX_NPC_RIVALRY_HISTORY {
                    let overflow = record.history.len() - MAX_NPC_RIVALRY_HISTORY;
                    record.history.drain(0..overflow);
                }
            }
            new_records.insert(key, record);
        }
        // Archive/tombstone pairs with an inactive firm; drop cooled active
        // records outside the bounded selection. Daily guards remain in the
        // bounded per-pair map so churn cannot re-fire a day's effects/story.
        for (key, mut record) in old_records {
            let inactive =
                !self.firm_is_active(&record.firm_a) || !self.firm_is_active(&record.firm_b);
            if inactive {
                record.status.clear();
                record.status.push_str("archived");
                new_records.insert(key, record);
            }
        }
        if new_records.len() > MAX_NPC_RIVALRY_RECORDS {
            let mut ranked: Vec<(bool, i64, i64, String)> = new_records
                .values()
                .map(|record| {
                    (
                        record.status != "active",
                        record.competition_score,
                        record.last_updated_ms,
                        record.key.clone(),
                    )
                })
                .collect();
            ranked.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| b.1.cmp(&a.1))
                    .then_with(|| b.2.cmp(&a.2))
                    .then_with(|| a.3.cmp(&b.3))
            });
            let keep: BTreeSet<String> = ranked
                .into_iter()
                .take(MAX_NPC_RIVALRY_RECORDS)
                .map(|row| row.3)
                .collect();
            new_records.retain(|key, _| keep.contains(key));
        }
        self.leagues.npc_rivalries = new_records;
        let guard_retention_ms = window_ms.max(2 * crate::progression::time::DAY_MS);
        daily_guards.retain(|_, guard| {
            guard.last_seen_ms == 0
                || now_ms.saturating_sub(guard.last_seen_ms) <= guard_retention_ms
        });
        trim_npc_rivalry_daily_guards(&mut daily_guards);
        self.leagues.npc_rivalry_daily_guards = daily_guards;

        // 6. Bounded reputation effects once per pair per game day (persisted
        // guest list survives record eviction/churn).
        let mut reputation_effects: Vec<(String, String, i64)> = Vec::new();
        for (key, record) in &self.leagues.npc_rivalries {
            let guard_effect_day = self
                .leagues
                .npc_rivalry_daily_guards
                .get(key)
                .and_then(|guard| guard.last_effect_day);
            if record.status != "active"
                || guard_effect_day == Some(day)
                || record.competition_score < NPC_RIVALRY_EFFECT_MIN_SCORE
            {
                continue;
            }
            if record.a_liquidity_share_bps > record.b_liquidity_share_bps {
                reputation_effects.push((key.clone(), record.firm_a.clone(), 1));
                reputation_effects.push((key.clone(), record.firm_b.clone(), -1));
            } else if record.b_liquidity_share_bps > record.a_liquidity_share_bps {
                reputation_effects.push((key.clone(), record.firm_b.clone(), 1));
                reputation_effects.push((key.clone(), record.firm_a.clone(), -1));
            }
        }
        for (key, firm_id, delta) in reputation_effects {
            if let Some(bot) = self.bots.bots.get_mut(&firm_id)
                && bot.is_active()
            {
                bot.reputation = bot.reputation.saturating_add(delta).clamp(-1_000, 1_000);
            }
            if let Some(record) = self.leagues.npc_rivalries.get_mut(&key) {
                record.last_effect_day = Some(day);
            }
            if let Some(guard) = self.leagues.npc_rivalry_daily_guards.get_mut(&key) {
                guard.last_effect_day = Some(day);
                guard.last_seen_ms = guard.last_seen_ms.max(now_ms);
            }
        }

        // 7. Bounded generated-firm rivalry stories (one per pair per day
        // using the persistent daily guard map).
        let mut story_candidates: Vec<(i64, String)> = self
            .leagues
            .npc_rivalries
            .values()
            .filter(|record| {
                let guard_story_day = self
                    .leagues
                    .npc_rivalry_daily_guards
                    .get(&record.key)
                    .and_then(|guard| guard.last_story_day);
                record.status == "active"
                    && record.competition_score >= NPC_RIVALRY_EFFECT_MIN_SCORE
                    && guard_story_day != Some(day)
            })
            .map(|record| (record.competition_score, record.key.clone()))
            .collect();
        story_candidates.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        story_candidates.truncate(MAX_RIVALRY_STORIES_PER_REFRESH);
        let mut story_keys: Vec<String> = Vec::new();
        for (_, key) in story_candidates {
            let Some(record) = self.leagues.npc_rivalries.get(&key).cloned() else {
                continue;
            };
            let shared_skus: Vec<String> = {
                let mut all: Vec<String> = record
                    .shared_fill_skus
                    .iter()
                    .chain(record.shared_quote_skus.iter())
                    .cloned()
                    .collect();
                all.sort();
                all.dedup();
                all.truncate(MAX_NPC_RIVALRY_SKUS);
                all
            };
            if shared_skus.is_empty() {
                continue;
            }
            let top_sku = record
                .top_sku
                .clone()
                .filter(|sku| shared_skus.iter().any(|shared| shared == sku))
                .unwrap_or_else(|| shared_skus[0].clone());
            let top_item = self.item_display_name(&top_sku);
            let a_name = self.firm_display_name(&record.firm_a);
            let b_name = self.firm_display_name(&record.firm_b);
            let related: Vec<String> = shared_skus.iter().take(3).cloned().collect();
            let headline =
                format!("Rivalry watch: {a_name} and {b_name} contest {top_item} liquidity");
            let share_a = super::super::news::format_pct_bps(record.a_liquidity_share_bps);
            let share_b = super::super::news::format_pct_bps(record.b_liquidity_share_bps);
            let lead = match record
                .a_liquidity_share_bps
                .cmp(&record.b_liquidity_share_bps)
            {
                std::cmp::Ordering::Greater => format!(
                    "{} and {} overlap on {} public SKU(s); {} leads with {} vs {} liquidity share and {} price-war intensity.",
                    a_name,
                    b_name,
                    shared_skus.len(),
                    a_name,
                    share_a,
                    share_b,
                    record.price_war_bps
                ),
                std::cmp::Ordering::Less => format!(
                    "{} and {} overlap on {} public SKU(s); {} leads with {} vs {} liquidity share and {} price-war intensity.",
                    a_name,
                    b_name,
                    shared_skus.len(),
                    b_name,
                    share_b,
                    share_a,
                    record.price_war_bps
                ),
                std::cmp::Ordering::Equal => format!(
                    "{} and {} overlap on {} public SKU(s); liquidity share is split evenly at {} vs {} with {} price-war intensity.",
                    a_name,
                    b_name,
                    shared_skus.len(),
                    share_a,
                    share_b,
                    record.price_war_bps
                ),
            };
            let body = format!(
                "Top contested item: {}. Public fill and quote overlap now spans {} shared quote SKU(s) and {} shared fill SKU(s). {} printed {} fills for {} while {} printed {} fills for {}. Competition score {} and intensity {} bps are computed from the real public tape and executable desk quotes; no private or future order flow is used.",
                top_item,
                record.shared_quote_skus.len(),
                record.shared_fill_skus.len(),
                a_name,
                record.a_fills,
                super::super::news::format_usd(record.a_volume_cents),
                b_name,
                record.b_fills,
                super::super::news::format_usd(record.b_volume_cents),
                record.competition_score,
                record.intensity_bps
            );
            let _ = self.insert_news_article(
                ArticleDraft {
                    category: "market".to_string(),
                    channel: "newsroom_headlines".to_string(),
                    section: Some("rivalry_watch".to_string()),
                    headline,
                    lead,
                    body,
                    author_desk: "desk_market".to_string(),
                    related_skus: related,
                    ..ArticleDraft::default()
                },
                now_ms,
            );
            story_keys.push(key);
        }
        for key in story_keys {
            if let Some(record) = self.leagues.npc_rivalries.get_mut(&key) {
                record.last_story_day = Some(day);
            }
            if let Some(guard) = self.leagues.npc_rivalry_daily_guards.get_mut(&key) {
                guard.last_story_day = Some(day);
                guard.last_seen_ms = guard.last_seen_ms.max(now_ms);
            }
        }
        self.rebuild_npc_rivalry_tightening_index();
        // 8. Bounded NPC-vs-NPC challenge lifecycle from active rivalry stats.
        {
            self.update_npc_challenges(now_ms, day);
        }
    }

    fn rebuild_npc_rivalry_tightening_index(&mut self) {
        let mut by_firm: HashMap<String, Vec<String>> =
            HashMap::with_capacity(self.leagues.npc_rivalries.len());
        for (key, record) in &self.leagues.npc_rivalries {
            if record.status != "active" {
                continue;
            }
            by_firm
                .entry(record.firm_a.clone())
                .or_default()
                .push(key.clone());
            if record.firm_b != record.firm_a {
                by_firm
                    .entry(record.firm_b.clone())
                    .or_default()
                    .push(key.clone());
            }
        }
        self.npc_rivalry_tightening_index = crate::world_events::state::NpcRivalryTighteningIndex {
            built: true,
            record_count: self.leagues.npc_rivalries.len(),
            by_firm,
        };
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::bots::{AgentStatus, BotFirm, FormerAgent, FrozenAgentMarker};
    use crate::world::{World, initialize_new_world};
    use crate::world_events::content::FirmProfile;

    const T0: i64 = 1_700_006_400_000;

    fn curated_world() -> World {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
    }

    #[test]
    fn daily_guard_cap_trim_matches_legacy_sort_and_remove() {
        for extra in [1usize, 17, 113] {
            let mut guards: BTreeMap<String, NpcRivalryDailyGuard> = BTreeMap::new();
            let total = MAX_NPC_RIVALRY_DAILY_GUARDS + extra;
            for index in 0..total {
                let key = format!("firm_{:04}|firm_{:04}", index % 257, index / 257);
                guards.insert(
                    key,
                    NpcRivalryDailyGuard {
                        last_seen_ms: i64::try_from(index % 29).unwrap_or(0),
                        last_effect_day: (index % 3 == 0).then_some(index as u64),
                        last_story_day: (index % 5 == 0).then_some(index as u64),
                        last_challenge_day: None,
                    },
                );
            }
            let mut legacy = guards.clone();
            let mut legacy_keys: Vec<(i64, String)> = legacy
                .iter()
                .map(|(key, guard)| (guard.last_seen_ms, key.clone()))
                .collect();
            legacy_keys.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
            for (_, key) in legacy_keys.into_iter().take(extra) {
                legacy.remove(&key);
            }
            trim_npc_rivalry_daily_guards(&mut guards);
            assert_eq!(guards.len(), MAX_NPC_RIVALRY_DAILY_GUARDS);
            assert_eq!(guards, legacy, "cap trim differs for extra={extra}");
        }
    }

    #[test]
    fn borrowing_firm_display_name_matches_legacy_display_name() {
        let mut world = curated_world();
        world.bots.bots.insert(
            "firm_named".to_string(),
            BotFirm {
                id: "firm_named".to_string(),
                name: "  Named Firm  ".to_string(),
                status: "active".to_string(),
                ..BotFirm::default()
            },
        );
        world.bots.bots.insert(
            "firm_blank".to_string(),
            BotFirm {
                id: "firm_blank".to_string(),
                name: "   ".to_string(),
                status: "active".to_string(),
                ..BotFirm::default()
            },
        );
        world.leagues.content.firms.push(FirmProfile {
            id: "content_firm".to_string(),
            name: "Content Firm".to_string(),
            ..FirmProfile::default()
        });
        for (former_id, name) in [("former_named", " Former Firm "), ("former_blank", "   ")] {
            let former = FormerAgent::from_bot(
                &BotFirm {
                    id: former_id.to_string(),
                    actor_id: format!("actor_{former_id}"),
                    name: name.to_string(),
                    status: "former".to_string(),
                    ..BotFirm::default()
                },
                AgentStatus::Former,
                T0,
            );
            world.bots.former_agents.insert(former.id.clone(), former);
        }
        for (frozen_id, name) in [("frozen_named", " Frozen Firm "), ("frozen_blank", "   ")] {
            world.bots.frozen_agents.insert(
                frozen_id.to_string(),
                FrozenAgentMarker {
                    id: frozen_id.to_string(),
                    actor_id: format!("actor_{frozen_id}"),
                    name: name.to_string(),
                    status: AgentStatus::Retired,
                    is_analyst: false,
                    archived_at_ms: T0,
                },
            );
        }
        for firm_id in [
            "firm_named",
            "firm_blank",
            "content_firm",
            "former_named",
            "former_blank",
            " frozen_named ",
            "frozen_named",
            "frozen_blank",
            "missing_firm",
            " missing_firm ",
            "",
        ] {
            assert_eq!(
                world.rivalry_firm_display_name(firm_id).as_ref(),
                world.firm_display_name(firm_id),
                "display name parity failed for {firm_id:?}"
            );
        }
    }

    #[test]
    fn assign_ranked_skus_matches_collect_reference_and_reuses_slots() {
        let pair_skus: Vec<String> = (0..12).map(|index| format!("sku_{index:02}")).collect();
        let mut target = vec!["old_a".to_string(), "old_b".to_string()];
        target.reserve(16);
        for indices in [vec![0u8, 2, 4], vec![], vec![11u8, 3, 7, 1], vec![5u8]] {
            assign_ranked_skus(&mut target, &indices, &pair_skus);
            let expected: Vec<String> = indices
                .iter()
                .map(|&index| pair_skus[usize::from(index)].clone())
                .collect();
            assert_eq!(target, expected);
        }
    }
}
