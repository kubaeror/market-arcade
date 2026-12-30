use domain::rng::splitmix64;

use crate::progression::time::day_index;
use crate::world::World;
use crate::world_events::news::ArticleDraft;
use crate::world_events::state::SignalStream;

use super::fnv1a;
use super::types::{
    AnalystTrackRecordView, AnalystTrackRecordsView, MAX_ANALYST_TRACK_RECORDS, MAX_RUMOR_CYCLES,
    RumorCycleRecord,
};

fn rumor_event_matches_cycle(
    event: &crate::world_events::state::WorldEvent,
    cycle: &RumorCycleRecord,
    expected_kind: &str,
    now_ms: i64,
) -> bool {
    if event.kind != expected_kind
        || event.start_at_ms < cycle.opened_at_ms
        || event.start_at_ms > now_ms
    {
        return false;
    }
    if let Some(rumor_id) = event
        .params
        .get("rumor_id")
        .and_then(serde_json::Value::as_str)
    {
        return cycle.rumor_id.as_deref() == Some(rumor_id);
    }
    if let Some(target_sku) = event
        .params
        .get("target_sku")
        .and_then(serde_json::Value::as_str)
    {
        return cycle.target_sku.as_deref() == Some(target_sku);
    }
    cycle
        .target_sku
        .as_deref()
        .is_some_and(|sku| event.targets.iter().any(|target| target == sku))
}

impl World {
    /// Public analyst track-record view consuming T44 forecast stats/metrics.
    #[must_use]
    pub fn analyst_track_records_view(&self) -> AnalystTrackRecordsView {
        if !self.realism_enabled() {
            return AnalystTrackRecordsView::default();
        }
        let mut records: Vec<AnalystTrackRecordView> = self
            .forecasts
            .stats
            .values()
            .map(|stats| {
                let accuracy_bps = if stats.evaluated > 0 {
                    i64::try_from(
                        u128::from(stats.correct.min(stats.evaluated)) * 10_000
                            / u128::from(stats.evaluated.max(1)),
                    )
                    .unwrap_or(0)
                    .clamp(0, 10_000)
                } else {
                    0
                };
                AnalystTrackRecordView {
                    firm_id: stats.firm_id.clone(),
                    name: self.realism_label(&stats.firm_id),
                    issued: stats.issued,
                    updates: stats.updates,
                    evaluated: stats.evaluated,
                    correct: stats.correct.min(stats.evaluated),
                    accuracy_bps,
                    score_bps: stats.score_bps.clamp(0, 10_000),
                    bias_bps: stats.bias_bps.clamp(-100_000, 100_000),
                    last_evaluated_tick: stats.last_evaluated_tick,
                }
            })
            .collect();
        records.sort_by(|a, b| {
            b.score_bps
                .cmp(&a.score_bps)
                .then_with(|| b.accuracy_bps.cmp(&a.accuracy_bps))
                .then_with(|| b.evaluated.cmp(&a.evaluated))
                .then_with(|| a.firm_id.cmp(&b.firm_id))
        });
        records.truncate(MAX_ANALYST_TRACK_RECORDS);
        AnalystTrackRecordsView {
            enabled: true,
            records,
            metrics: self.analyst_forecast_metrics(),
        }
    }

    fn choose_rumor_analyst(&self, serial: u64) -> Option<String> {
        let view = self.analyst_track_records_view();
        if !view.records.is_empty() {
            let span = u64::try_from(view.records.len()).unwrap_or(1);
            let index = usize::try_from(serial % span.max(1)).unwrap_or(0);
            return Some(view.records[index].firm_id.clone());
        }
        let mut analysts: Vec<String> = self
            .active_analyst_personas()
            .into_iter()
            .map(|persona| persona.id)
            .collect();
        analysts.sort();
        if analysts.is_empty() {
            return None;
        }
        let index =
            usize::try_from(serial % u64::try_from(analysts.len()).unwrap_or(1)).unwrap_or(0);
        analysts.get(index).cloned()
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn run_rumor_cycles_tick(&mut self, now_ms: i64) {
        let cfg = self.rules.simulation.realism.clone();
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        if self.realism.rumor_cycles.last_tick == Some(tick) {
            return;
        }
        self.realism.rumor_cycles.last_tick = Some(tick);

        // Resolve due open cycles deterministically.
        let due_ids: Vec<String> = self
            .realism
            .rumor_cycles
            .cycles
            .iter()
            .filter(|cycle| cycle.status == "open" && cycle.resolves_at_ms <= now_ms)
            .map(|cycle| cycle.id.clone())
            .collect();
        for cycle_id in due_ids {
            let Some(cycle) = self
                .realism
                .rumor_cycles
                .cycles
                .iter()
                .find(|item| item.id == cycle_id)
                .cloned()
            else {
                continue;
            };
            let rumor_status = cycle.rumor_id.as_deref().and_then(|id| {
                self.world_events
                    .rumors
                    .iter()
                    .find(|rumor| rumor.id == id)
                    .map(|rumor| rumor.status.clone())
            });
            let outcome = match rumor_status.as_deref() {
                Some("confirmed") => "confirmed",
                Some("denied") => "denied",
                _ => {
                    let confirmed_event = self.world_events.events.iter().any(|event| {
                        rumor_event_matches_cycle(event, &cycle, "rumor_confirmed", now_ms)
                    });
                    let denied_event = self.world_events.events.iter().any(|event| {
                        rumor_event_matches_cycle(event, &cycle, "rumor_denied", now_ms)
                    });
                    if confirmed_event {
                        "confirmed"
                    } else if denied_event {
                        "denied"
                    } else {
                        let roll = splitmix64(
                            self.seed
                                ^ fnv1a(cycle.id.as_bytes())
                                ^ fnv1a(cycle.template_id.as_bytes()).rotate_left(11),
                        ) % 10_000;
                        if i64::try_from(roll).unwrap_or(5_000)
                            < cycle.credibility_bps.clamp(1_000, 9_000)
                        {
                            "confirmed"
                        } else {
                            "denied"
                        }
                    }
                }
            };
            let outcome_bps = if outcome == "confirmed" {
                (cycle.credibility_bps / 2).clamp(50, 1_500)
            } else {
                -(cycle.credibility_bps / 2).clamp(50, 1_500)
            };
            let target_sku = cycle.target_sku.clone();
            let topic = cycle.topic.clone();
            let credibility_bps = cycle.credibility_bps;
            let analyst_id = cycle.analyst_id.clone();
            if let Some(rumor_id) = cycle.rumor_id.as_deref()
                && let Some(rumor) = self
                    .world_events
                    .rumors
                    .iter_mut()
                    .find(|rumor| rumor.id == rumor_id)
                && rumor.status == "open"
            {
                rumor.status = outcome.to_string();
                rumor.resolved_at_ms = Some(now_ms);
            }
            let item_name = target_sku.as_deref().map_or_else(
                || "the market".to_string(),
                |sku| self.item_display_name(sku),
            );
            let headline = format!(
                "Rumor {}: {}",
                if outcome == "confirmed" {
                    "confirmed"
                } else {
                    "denied"
                },
                topic.replace('_', " ")
            );
            let body = format!(
                "The {topic} rumor around {item_name} resolved {outcome} at {} credibility ({} bps) on game day {}. Analyst attribution: {}.",
                cycle.credibility_bps,
                cycle.credibility_bps,
                day_index(now_ms),
                analyst_id
                    .as_deref()
                    .map_or_else(|| "unattributed".to_string(), |id| self.realism_label(id))
            );
            let article = self.insert_news_article(
                ArticleDraft {
                    category: if outcome == "confirmed" {
                        "updates"
                    } else {
                        "rumours"
                    }
                    .to_string(),
                    channel: "newsroom_headlines".to_string(),
                    section: Some("rumor_mill".to_string()),
                    headline,
                    lead: body.clone(),
                    body,
                    author_desk: "desk_opinion".to_string(),
                    related_skus: target_sku.iter().cloned().collect(),
                    rumor_id: cycle.rumor_id.clone(),
                    credibility: Some(
                        if outcome == "confirmed" {
                            "confirmed"
                        } else {
                            "denied"
                        }
                        .to_string(),
                    ),
                    credibility_bps: Some(credibility_bps),
                    is_rumor: true,
                    ..ArticleDraft::default()
                },
                now_ms,
            );
            if let Some(rumor_id) = cycle.rumor_id.as_deref()
                && let Some(rumor) = self
                    .world_events
                    .rumors
                    .iter_mut()
                    .find(|rumor| rumor.id == rumor_id)
            {
                rumor.article_id = Some(article.id.clone());
            }
            let category = target_sku
                .as_deref()
                .and_then(|sku| self.catalog.sku(sku).map(|meta| meta.category.clone()));
            let _ = self.publish_world_signal_at(
                now_ms,
                SignalStream::Rumor,
                &cycle.id,
                target_sku.as_deref(),
                category.as_deref(),
                outcome_bps,
                6_000,
                credibility_bps.clamp(0, 10_000),
                now_ms,
                96,
            );
            if let Some(stored) = self
                .realism
                .rumor_cycles
                .cycles
                .iter_mut()
                .find(|item| item.id == cycle.id)
            {
                stored.status = outcome.to_string();
                stored.resolved_at_ms = Some(now_ms);
                stored.outcome_bps = outcome_bps;
            }
            self.realism.rumor_cycles.total_resolved =
                self.realism.rumor_cycles.total_resolved.saturating_add(1);
            if outcome == "confirmed" {
                self.realism.rumor_cycles.total_confirmed =
                    self.realism.rumor_cycles.total_confirmed.saturating_add(1);
            } else {
                self.realism.rumor_cycles.total_denied =
                    self.realism.rumor_cycles.total_denied.saturating_add(1);
            }
            self.revision = self.revision.saturating_add(1);
        }

        // Open a new cycle on the configured cadence while below active cap.
        let interval = cfg.rumor_cycle_interval_ticks.max(1);
        let due_open = self
            .realism
            .rumor_cycles
            .last_open_tick
            .is_none_or(|last| tick.saturating_sub(last) >= interval);
        let open_count = self
            .realism
            .rumor_cycles
            .cycles
            .iter()
            .filter(|cycle| cycle.status == "open")
            .count();
        if due_open && open_count < usize::from(cfg.max_active_rumor_cycles.max(1)) {
            let templates = self.world_events.content.rumors.clone();
            if !templates.is_empty() {
                let serial = self.realism.rumor_cycles.next_serial.max(1);
                let index = usize::try_from(serial % u64::try_from(templates.len()).unwrap_or(1))
                    .unwrap_or(0);
                let template = &templates[index.min(templates.len() - 1)];
                if let Some(rumor) = self.publish_rumor(Some(&template.id), now_ms) {
                    let analyst_id = self.choose_rumor_analyst(serial);
                    let ttl_ms = i64::try_from(cfg.rumor_cycle_ttl_ticks.max(1))
                        .unwrap_or(1)
                        .saturating_mul(tick_ms);
                    let cycle = RumorCycleRecord {
                        id: format!("rumor_cycle_{serial:06}"),
                        rumor_id: Some(rumor.id.clone()),
                        analyst_id,
                        template_id: template.id.clone(),
                        topic: rumor.topic.clone(),
                        target_sku: rumor.target_sku.clone(),
                        credibility_bps: rumor.credibility_bps.clamp(0, 10_000),
                        status: "open".to_string(),
                        opened_at_ms: now_ms,
                        resolves_at_ms: now_ms.saturating_add(ttl_ms),
                        resolved_at_ms: None,
                        outcome_bps: 0,
                    };
                    self.realism.rumor_cycles.next_serial = serial.saturating_add(1);
                    self.realism.rumor_cycles.cycles.push(cycle);
                    self.realism.rumor_cycles.last_open_tick = Some(tick);
                    self.realism.rumor_cycles.total_opened =
                        self.realism.rumor_cycles.total_opened.saturating_add(1);
                    self.revision = self.revision.saturating_add(1);
                }
            }
        }
        // Bound cycle history: evict oldest non-open records first.
        let cap = usize::try_from(cfg.max_rumor_cycles)
            .unwrap_or(MAX_RUMOR_CYCLES)
            .min(MAX_RUMOR_CYCLES);
        while self.realism.rumor_cycles.cycles.len() > cap {
            let victim = self
                .realism
                .rumor_cycles
                .cycles
                .iter()
                .position(|cycle| cycle.status != "open")
                .unwrap_or(0);
            self.realism.rumor_cycles.cycles.remove(victim);
        }
    }
}
