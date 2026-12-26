//! World calendar helpers: known schedule, macro/regime summaries and the
//! deterministic V730 index snapshot used by the newsroom and Gazette.

use std::collections::BTreeSet;

use super::state::{IndexSummary, KnownEventView, WorldEvent, WorldEventsState};
use crate::progression::time::{
    DAY_MS, WEEK_DAYS, day_index, day_start_ms, rotation_end_ms, rotation_index, week_index,
    week_start_ms,
};
use crate::world::World;

/// Idle world event tick length in game milliseconds (12 game hours).
pub const DIRECTOR_SLOT_MS: i64 = 43_200_000;

/// Current world week number relative to world creation (1-based).
#[must_use]
pub fn world_week_number(state: &WorldEventsState, week: u64) -> u64 {
    week.saturating_sub(state.epoch_week_index)
        .saturating_add(1)
}

impl World {
    /// Current scheduled/known world event occurrences (pure, computed from
    /// the content templates and `now_ms`).
    #[must_use]
    pub fn known_world_events(&self, now_ms: i64) -> Vec<KnownEventView> {
        let mut out = Vec::new();
        for template in &self.world_events.content.world_events {
            if template.period_days <= 0 {
                continue;
            }
            let period = template.period_days.saturating_mul(DAY_MS).max(1);
            let offset = template.offset_days.saturating_mul(DAY_MS);
            let index = now_ms.saturating_sub(offset).div_euclid(period);
            let mut start = index.saturating_mul(period).saturating_add(offset);
            let duration = template.duration_ms.max(1);
            if now_ms >= start.saturating_add(duration) {
                start = start.saturating_add(period);
            }
            let end = start.saturating_add(duration);
            out.push(KnownEventView {
                template_id: template.id.clone(),
                kind: template.kind.clone(),
                name: template.name.clone(),
                description: template.description.clone(),
                starts_at_ms: start,
                ends_at_ms: end,
                active: now_ms >= start && now_ms < end,
                period_days: template.period_days,
                offset_days: template.offset_days,
                related_skus: Vec::new(),
            });
        }
        out
    }

    /// Active scheduled world event kinds at `now_ms` (pure).
    #[must_use]
    pub fn active_scheduled_world_kinds(&self, now_ms: i64) -> BTreeSet<String> {
        self.known_world_events(now_ms)
            .into_iter()
            .filter(|event| event.active)
            .map(|event| event.kind)
            .collect()
    }

    /// Active event instance views including known schedule entries.
    #[must_use]
    pub fn active_event_instances(&self, now_ms: i64) -> Vec<WorldEvent> {
        self.world_events
            .events
            .iter()
            .filter(|event| event.is_active(now_ms))
            .cloned()
            .collect()
    }

    /// Combined active event kinds (scheduled world events + active flash and
    /// macro instances), sorted and deduplicated.
    #[must_use]
    pub fn current_active_event_kinds(&self, now_ms: i64) -> Vec<String> {
        let mut kinds = self.active_scheduled_world_kinds(now_ms);
        for event in self
            .world_events
            .events
            .iter()
            .filter(|event| event.is_active(now_ms))
        {
            kinds.insert(event.kind.clone());
        }
        kinds.into_iter().collect()
    }

    /// Day/week/rotation indices at `now_ms`.
    #[must_use]
    pub fn calendar_day(&self, now_ms: i64) -> u64 {
        day_index(now_ms)
    }

    /// Week index at `now_ms`.
    #[must_use]
    pub fn calendar_week(&self, now_ms: i64) -> u64 {
        week_index(now_ms)
    }

    /// Next daily reset timestamp (milliseconds) after `now_ms`.
    #[must_use]
    pub fn next_day_boundary_ms(&self, now_ms: i64) -> i64 {
        day_start_ms(now_ms).saturating_add(DAY_MS)
    }

    /// Next weekly reset timestamp (milliseconds) after `now_ms`.
    #[must_use]
    pub fn next_week_boundary_ms(&self, now_ms: i64) -> i64 {
        week_start_ms(now_ms).saturating_add(DAY_MS.saturating_mul(WEEK_DAYS))
    }

    /// Current Armory rotation index.
    #[must_use]
    pub fn current_armory_rotation_index(&self, now_ms: i64) -> u32 {
        rotation_index(now_ms, self.rules.armory.rotation_weeks)
    }

    /// End of the current Armory rotation.
    #[must_use]
    pub fn current_armory_rotation_end_ms(&self, now_ms: i64) -> i64 {
        rotation_end_ms(
            rotation_index(now_ms, self.rules.armory.rotation_weeks),
            self.rules.armory.rotation_weeks,
        )
    }

    /// Next upcoming operation/content-update boundary from the calendar.
    #[must_use]
    pub fn next_operation_start_ms(&self, now_ms: i64) -> Option<i64> {
        self.known_world_events(now_ms)
            .into_iter()
            .find(|event| event.kind == "content_update")
            .map(|event| event.starts_at_ms)
    }

    /// Next upcoming major boundary from the calendar.
    #[must_use]
    pub fn next_major_start_ms(&self, now_ms: i64) -> Option<i64> {
        self.known_world_events(now_ms)
            .into_iter()
            .find(|event| event.kind == "major")
            .map(|event| event.starts_at_ms)
    }

    /// Deterministic index-regime classifier used by the event director and
    /// newsroom before Task 11 owns the full regime state.
    #[must_use]
    pub fn market_regime_label(&self) -> &'static str {
        let summary = self.market_index_summary(self.world_time_ms);
        regime_for(summary.change_24h_bps, summary.breadth_bps)
    }

    /// Deterministic V730 index snapshot derived from the market anchor
    /// universe (base 1000.00 at `1_000_000` micros).
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub(crate) fn market_skus_by_liquidity_tier(&self) -> Vec<String> {
        if !self.market.index_universe.is_empty() {
            return self.market.index_universe.clone();
        }
        let mut tagged: Vec<(u8, String)> = self
            .market
            .skus
            .keys()
            .map(|sku| {
                let tier = match self.catalog.sku(sku).map(|m| m.liquidity_tier.as_str()) {
                    Some("high") => 0,
                    Some("medium") => 1,
                    _ => 2,
                };
                (tier, sku.clone())
            })
            .collect();
        tagged.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        tagged.into_iter().map(|(_, sku)| sku).collect()
    }

    #[allow(clippy::too_many_lines)]
    pub fn market_index_summary(&self, now_ms: i64) -> IndexSummary {
        let sku_ids = self.market_skus_by_liquidity_tier();
        let mut sum_seed = 0i128;
        let mut sum_fvm = 0i128;
        let mut above = 0u64;
        let mut counted = 0u64;
        let mut change_24h_weighted = 0i128;
        for sku in &sku_ids {
            let Ok(derived) = self.derived_market_state(sku) else {
                continue;
            };
            if self.market.seed(sku).is_none() {
                continue;
            }
            let seed = derived.anchor_cents.max(1);
            let fvm = derived.fvm_cents.max(1);
            sum_seed += i128::from(seed);
            sum_fvm += i128::from(fvm);
            counted += 1;
            if fvm >= seed {
                above += 1;
            }
            let previous = self
                .market
                .skus
                .get(sku)
                .and_then(|state| {
                    state
                        .daily_candles
                        .iter()
                        .rev()
                        .find(|candle| candle.start_ms < now_ms.saturating_sub(DAY_MS))
                        .map(|candle| candle.close_cents.max(1))
                })
                .unwrap_or_else(|| {
                    self.derived_market_state_at_world_time(sku, now_ms.saturating_sub(DAY_MS))
                        .map_or(seed, |old| old.reference_cents.max(1))
                });
            let change_bps =
                crate::valuation::mul_div_sat(fvm.saturating_sub(previous), 10_000, previous);
            change_24h_weighted += i128::from(change_bps) * i128::from(seed);
        }
        let index_value_micros = if sum_seed > 0 {
            i64::try_from((1_000_000i128 * sum_fvm) / sum_seed).unwrap_or(1_000_000)
        } else {
            1_000_000
        };
        let change_24h_bps = if sum_seed > 0 {
            i64::try_from(change_24h_weighted / sum_seed).unwrap_or(0)
        } else {
            0
        };
        let change_7d_bps = {
            let mut sum = 0i128;
            let mut weight = 0i128;
            for sku in &sku_ids {
                let Ok(derived) = self.derived_market_state(sku) else {
                    continue;
                };
                if self.market.seed(sku).is_none() {
                    continue;
                }
                let seed = derived.anchor_cents.max(1);
                let previous = self
                    .market
                    .skus
                    .get(sku)
                    .and_then(|state| {
                        state
                            .daily_candles
                            .iter()
                            .rev()
                            .find(|candle| candle.start_ms < now_ms.saturating_sub(7 * DAY_MS))
                            .map(|candle| candle.close_cents.max(1))
                    })
                    .unwrap_or_else(|| {
                        self.derived_market_state_at_world_time(
                            sku,
                            now_ms.saturating_sub(7 * DAY_MS),
                        )
                        .map_or(seed, |old| old.reference_cents.max(1))
                    });
                let change = crate::valuation::mul_div_sat(
                    derived.fvm_cents.max(1).saturating_sub(previous),
                    10_000,
                    previous,
                );
                sum += i128::from(change) * i128::from(seed);
                weight += i128::from(seed);
            }
            if weight > 0 {
                i64::try_from(sum / weight).unwrap_or(0)
            } else {
                0
            }
        };
        let breadth_bps = if counted > 0 {
            i64::try_from(i128::from(above) * 10_000 / i128::from(counted)).unwrap_or(5_000)
        } else {
            5_000
        };
        let cutoff = now_ms.saturating_sub(DAY_MS);
        let volume_gross_cents = self
            .tape
            .entries
            .iter()
            .filter(|entry| entry.world_time_ms >= cutoff)
            .map(|entry| entry.gross_cents.max(0))
            .fold(0i64, i64::saturating_add);
        IndexSummary {
            index_value_micros,
            change_24h_bps,
            change_7d_bps,
            breadth_bps,
            volume_gross_cents,
            regime: regime_for(change_24h_bps, breadth_bps).to_string(),
        }
    }

    /// Formats the current game week/day label for plain-text news.
    #[must_use]
    pub fn world_calendar_label(&self, now_ms: i64) -> String {
        let week = world_week_number(&self.world_events, week_index(now_ms));
        let day = day_index(now_ms) % 7 + 1;
        format!("Week {week}, Day {day}")
    }
}

#[must_use]
pub fn regime_for(change_24h_bps: i64, breadth_bps: i64) -> &'static str {
    if change_24h_bps <= -900 || breadth_bps < 3_000 {
        if change_24h_bps <= -1_500 {
            "crash"
        } else {
            "fear"
        }
    } else if change_24h_bps >= 900 && breadth_bps > 6_500 {
        "euphoria"
    } else if change_24h_bps >= 250 {
        "bull"
    } else if change_24h_bps > 0 && breadth_bps > 5_200 {
        "recovery"
    } else {
        "calm"
    }
}

/// Plain-text game-time label (`Day N, HH:MM game time`).
#[must_use]
pub fn format_time_ms(ms: i64) -> String {
    let day = ms.div_euclid(DAY_MS);
    let day_ms = ms.rem_euclid(DAY_MS);
    let hour = day_ms / 3_600_000;
    let minute = (day_ms % 3_600_000) / 60_000;
    format!("Day {day}, {hour:02}:{minute:02} game time")
}
