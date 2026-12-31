use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};

use super::super::super::news::ArticleDraft;
use super::super::super::state::{
    MAX_NPC_RIVALRY_DAILY_GUARDS, MAX_NPC_RIVALRY_FIRMS_PER_SKU, MAX_NPC_RIVALRY_HISTORY,
    MAX_NPC_RIVALRY_PAIR_SKUS, MAX_NPC_RIVALRY_QUOTE_SKUS, MAX_NPC_RIVALRY_RECORDS,
    MAX_NPC_RIVALRY_SKUS, NpcRivalryDailyGuard, NpcRivalryRecord, NpcRivalrySnapshot,
};
use crate::progression::time::day_index;
use crate::util::{FastHashMap, FastHashSet};
use crate::world::World;

const MAX_RIVALRY_SCAN_TAPE: usize = 2_000;
const MAX_RIVALRY_SCAN_ORDERS: usize = 500;
const MAX_RIVALRY_STORIES_PER_REFRESH: usize = 3;
pub(super) const MAX_NPC_PARTNER_PEERS: usize = 6;
/// Minimum competition score before a pair drives reputation, stories or
/// spread-tightening effects (low-score quote-only pairs still persist as
/// rivalry stats/pairs but do not perturb market flows).
const NPC_RIVALRY_EFFECT_MIN_SCORE: i64 = 120;
/// Minimum competition score before a pair prioritizes a rival partner in
/// exchange peer selection (intense rivalry threshold; bounded 0..=500 bonus).
pub(super) const NPC_RIVALRY_PARTNER_MIN_SCORE: i64 = 2_000;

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

pub(super) fn trim_npc_rivalry_daily_guards(
    daily_guards: &mut BTreeMap<String, NpcRivalryDailyGuard>,
) {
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

pub(super) fn assign_ranked_skus(target: &mut Vec<String>, indices: &[u8], pair_skus: &[String]) {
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
            let share_a = super::super::super::news::format_pct_bps(record.a_liquidity_share_bps);
            let share_b = super::super::super::news::format_pct_bps(record.b_liquidity_share_bps);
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
                super::super::super::news::format_usd(record.a_volume_cents),
                b_name,
                record.b_fills,
                super::super::super::news::format_usd(record.b_volume_cents),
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
}
