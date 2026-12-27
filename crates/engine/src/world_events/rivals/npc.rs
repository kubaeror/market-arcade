//! NPC-vs-NPC competition and rivalry model (T53).
//!
//! Derived strictly from real public activity: recent Global Tape fills and
//! open/derived quotes attributed to active agent accounts. Stats are bounded,
//! persisted for T31/T32/T56/T60, archived when a firm retires/bankrupts, and
//! drive bounded reputation, order-flow (spread) and partner-priority effects.

use std::collections::{BTreeMap, BTreeSet};

use super::super::news::ArticleDraft;
use super::super::state::{
    GazetteNpcRivalRow, MAX_NPC_RIVALRY_HISTORY, MAX_NPC_RIVALRY_RECORDS, MAX_NPC_RIVALRY_SKUS,
    NpcRivalryRecord, NpcRivalrySnapshot, NpcRivalryStats, NpcRivalryView,
};
use crate::progression::time::day_index;
use crate::world::World;

const MAX_RIVALRY_SCAN_TAPE: usize = 2_000;
const MAX_RIVALRY_SCAN_ORDERS: usize = 500;
const MAX_RIVALRY_QUOTE_SKUS: usize = 24;
const MAX_RIVALRY_PAIR_SKUS: usize = 64;
const MAX_FIRMS_PER_SKU_PAIRING: usize = 8;
const MAX_RIVALRY_STORIES_PER_REFRESH: usize = 3;

#[derive(Default)]
struct FirmActivity {
    fills: u64,
    volume_cents: i64,
    quote_count: u64,
    fill_skus: BTreeMap<String, (u64, i64, u64)>, // sku -> (fills, volume_cents, qty)
    quote_skus: BTreeSet<String>,
}

impl FirmActivity {
    fn add_fill(&mut self, sku: &str, qty: u64, gross_cents: i64) {
        self.fills = self.fills.saturating_add(1);
        self.volume_cents = self.volume_cents.saturating_add(gross_cents);
        let entry = self.fill_skus.entry(sku.to_string()).or_insert((0, 0, 0));
        entry.0 = entry.0.saturating_add(1);
        entry.1 = entry.1.saturating_add(gross_cents);
        entry.2 = entry.2.saturating_add(qty.max(1));
    }

    fn add_quote(&mut self, sku: &str) {
        if self.quote_skus.insert(sku.to_string()) {
            self.quote_count = self.quote_count.saturating_add(1);
        }
    }
}

struct SkuFirm {
    firm_id: String,
    fills: u64,
    volume_cents: i64,
    qty: u64,
    quoted: bool,
}

#[derive(Default)]
struct PairAccum {
    firm_a: String,
    firm_b: String,
    shared_skus: BTreeSet<String>,
    shared_fill_skus: BTreeSet<String>,
    shared_quote_skus: BTreeSet<String>,
    a_fills: u64,
    b_fills: u64,
    a_volume_cents: i64,
    b_volume_cents: i64,
    a_quotes: u64,
    b_quotes: u64,
    price_dispersion_sum_bps: i64,
    price_dispersion_count: i64,
}

struct PairCandidate {
    key: String,
    firm_a: String,
    firm_b: String,
    shared_fill_skus: Vec<String>,
    shared_quote_skus: Vec<String>,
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

fn canonical_pair(firm_a: &str, firm_b: &str) -> (String, String, String) {
    if firm_a <= firm_b {
        (
            format!("{firm_a}|{firm_b}"),
            firm_a.to_string(),
            firm_b.to_string(),
        )
    } else {
        (
            format!("{firm_b}|{firm_a}"),
            firm_b.to_string(),
            firm_a.to_string(),
        )
    }
}

fn truncate_skus(mut skus: Vec<String>) -> Vec<String> {
    skus.sort();
    skus.dedup();
    skus.truncate(MAX_NPC_RIVALRY_SKUS);
    skus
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

        let mut activity: BTreeMap<String, FirmActivity> = BTreeMap::new();
        let mut sku_volume: BTreeMap<String, i64> = BTreeMap::new();

        // 1. Recent public tape fills within the bounded rolling window.
        let mut tape_entries: Vec<&crate::tape::TapeEntry> = self
            .tape
            .entries
            .iter()
            .filter(|entry| entry.world_time_ms >= cutoff && entry.world_time_ms <= now_ms)
            .collect();
        if tape_entries.len() > MAX_RIVALRY_SCAN_TAPE {
            let skip = tape_entries.len() - MAX_RIVALRY_SCAN_TAPE;
            tape_entries.drain(0..skip);
        }
        for entry in &tape_entries {
            let buyer_firm = self.firm_id_for_actor_alias(&entry.buyer_id);
            let seller_firm = self.firm_id_for_actor_alias(&entry.seller_id);
            if buyer_firm.is_some() && buyer_firm == seller_firm {
                continue;
            }
            if let Some(firm) = buyer_firm {
                activity.entry(firm).or_default().add_fill(
                    &entry.sku,
                    entry.qty,
                    entry.gross_cents,
                );
                *sku_volume.entry(entry.sku.clone()).or_insert(0) += entry.gross_cents;
            }
            if let Some(firm) = seller_firm {
                activity.entry(firm).or_default().add_fill(
                    &entry.sku,
                    entry.qty,
                    entry.gross_cents,
                );
                *sku_volume.entry(entry.sku.clone()).or_insert(0) += entry.gross_cents;
            }
        }

        // 2. Open real market orders (bounded deterministic scan by order id).
        let mut quote_candidates: BTreeSet<String> = sku_volume.keys().cloned().collect();
        let mut order_scanned = 0usize;
        for order in self.market.orders.values() {
            if order_scanned >= MAX_RIVALRY_SCAN_ORDERS {
                break;
            }
            if !order.status.is_open() || order.price_cents.is_none() {
                continue;
            }
            order_scanned += 1;
            if let Some(firm) = self.firm_id_for_actor_alias(&order.owner_id) {
                activity.entry(firm).or_default().add_quote(&order.sku);
                quote_candidates.insert(order.sku.clone());
            }
        }

        // 3. Derived executable desk quotes for the most active bounded SKUs.
        let mut ranked_skus: Vec<(i64, String)> = sku_volume
            .iter()
            .map(|(sku, volume)| (*volume, sku.clone()))
            .collect();
        ranked_skus.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        for (_, sku) in ranked_skus.into_iter().take(MAX_RIVALRY_QUOTE_SKUS) {
            quote_candidates.insert(sku);
        }
        if quote_candidates.len() < MAX_RIVALRY_QUOTE_SKUS {
            // Include a bounded deterministic sample of tradable SKUs when no
            // tape/order activity exists yet so quote-only competition can
            // still be represented from real derived desk quotes.
            let mut sample: Vec<String> = self
                .catalog
                .skus
                .keys()
                .filter(|sku| self.is_sku_tradable(sku))
                .take(8)
                .cloned()
                .collect();
            sample.sort();
            quote_candidates.extend(sample.into_iter().take(8));
        }
        if self.liquidity_executable_enabled() {
            for sku in quote_candidates.iter().take(MAX_RIVALRY_QUOTE_SKUS) {
                if !self.is_sku_tradable(sku) {
                    continue;
                }
                let Ok(book) = self.liquidity_book(sku) else {
                    continue;
                };
                if !book.executable {
                    continue;
                }
                for level in book.levels() {
                    if let Some(firm) = self.firm_id_for_actor_alias(&level.owner_id) {
                        activity.entry(firm).or_default().add_quote(sku);
                    }
                }
            }
        }

        // 4. Build real overlapping activity pairs per bounded top SKU set.
        let mut pair_skus: Vec<(i64, String)> = sku_volume
            .iter()
            .map(|(sku, volume)| (*volume, sku.clone()))
            .collect();
        pair_skus.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        let pair_sku_set: BTreeSet<String> = pair_skus
            .into_iter()
            .take(MAX_RIVALRY_PAIR_SKUS)
            .map(|(_, sku)| sku)
            .chain(
                quote_candidates
                    .iter()
                    .filter(|sku| sku_volume.contains_key(*sku))
                    .take(MAX_RIVALRY_PAIR_SKUS)
                    .cloned(),
            )
            .collect();
        let mut sku_firm_map: BTreeMap<(String, String), SkuFirm> = BTreeMap::new();
        for (firm_id, data) in &activity {
            for (sku, fill) in &data.fill_skus {
                if !pair_sku_set.contains(sku) {
                    continue;
                }
                sku_firm_map.insert(
                    (sku.clone(), firm_id.clone()),
                    SkuFirm {
                        firm_id: firm_id.clone(),
                        fills: fill.0,
                        volume_cents: fill.1,
                        qty: fill.2,
                        quoted: data.quote_skus.contains(sku),
                    },
                );
            }
            for sku in &data.quote_skus {
                if !pair_sku_set.contains(sku) || data.fill_skus.contains_key(sku) {
                    continue;
                }
                sku_firm_map.insert(
                    (sku.clone(), firm_id.clone()),
                    SkuFirm {
                        firm_id: firm_id.clone(),
                        fills: 0,
                        volume_cents: 0,
                        qty: 0,
                        quoted: true,
                    },
                );
            }
        }
        let mut sku_firms: BTreeMap<String, Vec<SkuFirm>> = BTreeMap::new();
        for ((sku, _), entry) in sku_firm_map {
            sku_firms.entry(sku).or_default().push(entry);
        }
        let mut pair_map: BTreeMap<String, PairAccum> = BTreeMap::new();
        for (sku, mut firms) in sku_firms {
            if firms.len() < 2 {
                continue;
            }
            firms.sort_by(|a, b| {
                b.volume_cents
                    .cmp(&a.volume_cents)
                    .then_with(|| b.quoted.cmp(&a.quoted))
                    .then_with(|| a.firm_id.cmp(&b.firm_id))
            });
            firms.truncate(MAX_FIRMS_PER_SKU_PAIRING);
            for i in 0..firms.len() {
                for j in (i + 1)..firms.len() {
                    let left = &firms[i];
                    let right = &firms[j];
                    if left.firm_id == right.firm_id
                        || !self.firm_is_active(&left.firm_id)
                        || !self.firm_is_active(&right.firm_id)
                    {
                        continue;
                    }
                    let (key, a_firm, b_firm) = canonical_pair(&left.firm_id, &right.firm_id);
                    let (a, b) = if left.firm_id == a_firm {
                        (left, right)
                    } else {
                        (right, left)
                    };
                    let acc = pair_map.entry(key).or_insert_with(|| PairAccum {
                        firm_a: a_firm,
                        firm_b: b_firm,
                        ..PairAccum::default()
                    });
                    acc.shared_skus.insert(sku.clone());
                    if a.fills > 0 && b.fills > 0 {
                        acc.shared_fill_skus.insert(sku.clone());
                    }
                    if a.quoted && b.quoted {
                        acc.shared_quote_skus.insert(sku.clone());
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
        let mut candidates: Vec<PairCandidate> = Vec::new();
        for (key, acc) in &pair_map {
            if acc.shared_skus.is_empty() {
                continue;
            }
            let shared_fill_skus = truncate_skus(acc.shared_fill_skus.iter().cloned().collect());
            let shared_quote_skus = truncate_skus(acc.shared_quote_skus.iter().cloned().collect());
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
            let quote_pressure = i64::try_from(shared_quote_skus.len())
                .unwrap_or(0)
                .saturating_mul(150)
                .min(2_000);
            let price_war_bps = dispersion.saturating_add(quote_pressure).clamp(0, 5_000);
            let intensity_bps = (i64::try_from(shared_fill_skus.len())
                .unwrap_or(0)
                .saturating_mul(800)
                .saturating_add(
                    i64::try_from(shared_quote_skus.len())
                        .unwrap_or(0)
                        .saturating_mul(400),
                )
                .saturating_add(price_war_bps / 4))
            .clamp(0, 10_000);
            let competition_score = (i64::try_from(shared_fill_skus.len())
                .unwrap_or(0)
                .saturating_mul(120)
                .saturating_add(
                    i64::try_from(shared_quote_skus.len())
                        .unwrap_or(0)
                        .saturating_mul(40),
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
            candidates.push(PairCandidate {
                key: key.clone(),
                firm_a: acc.firm_a.clone(),
                firm_b: acc.firm_b.clone(),
                shared_fill_skus,
                shared_quote_skus,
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
        candidates.sort_by(|a, b| {
            b.competition_score
                .cmp(&a.competition_score)
                .then_with(|| a.key.cmp(&b.key))
        });
        let mut per_firm_count: BTreeMap<String, usize> = BTreeMap::new();
        let mut selected: Vec<PairCandidate> = Vec::new();
        for candidate in candidates {
            if selected.len() >= MAX_NPC_RIVALRY_RECORDS {
                break;
            }
            let count_a = per_firm_count.get(&candidate.firm_a).copied().unwrap_or(0);
            let count_b = per_firm_count.get(&candidate.firm_b).copied().unwrap_or(0);
            if count_a >= max_tracked || count_b >= max_tracked {
                continue;
            }
            *per_firm_count.entry(candidate.firm_a.clone()).or_insert(0) += 1;
            *per_firm_count.entry(candidate.firm_b.clone()).or_insert(0) += 1;
            selected.push(candidate);
        }

        let old_records = self.leagues.npc_rivalries.clone();
        let mut new_records: BTreeMap<String, NpcRivalryRecord> = BTreeMap::new();
        let selected_keys: BTreeSet<String> = selected
            .iter()
            .map(|candidate| candidate.key.clone())
            .collect();
        for candidate in &selected {
            let firm_a_name = self.firm_display_name(&candidate.firm_a);
            let firm_b_name = self.firm_display_name(&candidate.firm_b);
            let mut record = old_records.get(&candidate.key).cloned().unwrap_or_default();
            if record.first_seen_ms == 0 {
                record.first_seen_ms = now_ms;
            }
            record.key.clone_from(&candidate.key);
            record.firm_a.clone_from(&candidate.firm_a);
            record.firm_b.clone_from(&candidate.firm_b);
            record.firm_a_name = firm_a_name;
            record.firm_b_name = firm_b_name;
            record
                .shared_fill_skus
                .clone_from(&candidate.shared_fill_skus);
            record
                .shared_quote_skus
                .clone_from(&candidate.shared_quote_skus);
            record.a_fills = candidate.a_fills;
            record.b_fills = candidate.b_fills;
            record.a_volume_cents = candidate.a_volume_cents;
            record.b_volume_cents = candidate.b_volume_cents;
            record.a_liquidity_share_bps = candidate.a_liquidity_share_bps;
            record.b_liquidity_share_bps = candidate.b_liquidity_share_bps;
            record.price_war_bps = candidate.price_war_bps;
            record.competition_score = candidate.competition_score;
            record.intensity_bps = candidate.intensity_bps;
            record.status = "active".to_string();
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
            new_records.insert(candidate.key.clone(), record);
        }
        // Archive/tombstone pairs with an inactive firm; drop cooled active
        // pairs outside the bounded selection.
        for (key, mut record) in old_records {
            if selected_keys.contains(&key) {
                continue;
            }
            let inactive =
                !self.firm_is_active(&record.firm_a) || !self.firm_is_active(&record.firm_b);
            if inactive {
                record.status = "archived".to_string();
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

        // 6. Bounded reputation effects once per pair per game day.
        let mut reputation_effects: Vec<(String, String, i64)> = Vec::new();
        for (key, record) in &self.leagues.npc_rivalries {
            if record.status != "active"
                || record.last_effect_day == Some(day)
                || record.competition_score < 80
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
        }

        // 7. Bounded generated-firm rivalry stories (one per pair per day).
        let mut story_candidates: Vec<(i64, String)> = self
            .leagues
            .npc_rivalries
            .values()
            .filter(|record| {
                record.status == "active"
                    && record.competition_score >= 80
                    && record.last_story_day != Some(day)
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
            let top_sku = shared_skus[0].clone();
            let top_item = self.item_display_name(&top_sku);
            let a_name = self.firm_display_name(&record.firm_a);
            let b_name = self.firm_display_name(&record.firm_b);
            let related: Vec<String> = shared_skus.iter().take(3).cloned().collect();
            let headline =
                format!("Rivalry watch: {a_name} and {b_name} contest {top_item} liquidity");
            let lead = format!(
                "{} and {} overlap on {} public SKU(s); {} leads with {} vs {} liquidity share and {} price-war intensity.",
                a_name,
                b_name,
                shared_skus.len(),
                top_item,
                super::super::news::format_pct_bps(record.a_liquidity_share_bps),
                super::super::news::format_pct_bps(record.b_liquidity_share_bps),
                record.price_war_bps
            );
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
        }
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
        NpcRivalryView {
            key: record.key.clone(),
            firm_a: record.firm_a.clone(),
            firm_b: record.firm_b.clone(),
            firm_a_name: self.firm_display_name(&record.firm_a),
            firm_b_name: self.firm_display_name(&record.firm_b),
            shared_skus,
            shared_sku_names,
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
        for record in self.leagues.npc_rivalries.values() {
            if record.status != "active"
                || (record.firm_a != firm_id && record.firm_b != firm_id)
                || !self.firm_is_active(&record.firm_a)
                || !self.firm_is_active(&record.firm_b)
            {
                continue;
            }
            let on_sku = record.shared_fill_skus.iter().any(|value| value == sku)
                || record.shared_quote_skus.iter().any(|value| value == sku);
            if !on_sku {
                continue;
            }
            tightening = tightening
                .max((record.intensity_bps / 60 + record.price_war_bps / 50).clamp(1, 120));
        }
        tightening.clamp(0, 120)
    }

    /// Spread tightening for an actor id (resolves to its owning firm).
    #[must_use]
    pub fn npc_rivalry_spread_tightening_for_actor(&self, actor_id: &str, sku: &str) -> i64 {
        self.firm_id_for_actor_alias(actor_id).map_or(0, |firm_id| {
            self.npc_rivalry_spread_tightening_bps(&firm_id, sku)
        })
    }

    /// Bounded partner-priority bonus (bps) for two rival firms (or actor ids).
    #[must_use]
    pub fn npc_rivalry_partner_bonus_bps(&self, firm_id: &str, partner_actor: &str) -> i64 {
        let Some(partner_firm) = self.firm_id_for_actor_alias(partner_actor) else {
            return 0;
        };
        if firm_id == partner_firm {
            return 0;
        }
        let (key, _, _) = canonical_pair(firm_id, &partner_firm);
        self.leagues
            .npc_rivalries
            .get(&key)
            .filter(|record| {
                record.status == "active"
                    && self.firm_is_active(&record.firm_a)
                    && self.firm_is_active(&record.firm_b)
            })
            .map_or(0, |record| (record.competition_score / 50).clamp(0, 500))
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
                    .shared_fill_skus
                    .first()
                    .or_else(|| record.shared_quote_skus.first())
                    .cloned()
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
