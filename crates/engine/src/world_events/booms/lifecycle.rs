//! Boom tick lifecycle: gradual growth, natural unwind/cooling, supply wave,
//! finalization, records and deterministic correction follow-ups.

use domain::rng::splitmix64;

use super::super::content::BoomEventTemplate;
use super::super::news::ArticleDraft;
use super::super::state::{BOOM_GROWTH_PHASE_BPS, BoomRecord, BoomRuntime};
use super::MAX_BOOM_HISTORY;
use crate::mib::MibSignal;
use crate::util::fnv1a;
use crate::world::World;

impl World {
    fn ensure_boom_event_article(&mut self, boom: &BoomRuntime, now_ms: i64) {
        let event = self
            .world_events
            .events
            .iter()
            .find(|event| event.id == boom.event_id && event.news_id.is_none())
            .cloned();
        if let Some(event) = event {
            let _ = self.publish_event_article(&event, now_ms);
        }
    }

    /// Applies one boom tick. Growth applies scheduled reference/meta increments;
    /// unwind stops growth, only applies bounded downward reference cooling
    /// (never upward against the market), injects the hard-capped supply wave
    /// and lets existing meta mean reversion fade demand naturally.
    pub(super) fn apply_boom_step(
        &mut self,
        boom: &mut BoomRuntime,
        now_ms: i64,
        tick_index: u64,
        books: &std::collections::HashMap<
            String,
            (crate::valuation::BookSide, crate::valuation::BookSide),
        >,
    ) {
        let progress = boom.progress_bps(now_ms);
        let growth = boom.progress_bps(now_ms) < BOOM_GROWTH_PHASE_BPS;
        if growth {
            let desired_ref = crate::valuation::mul_div_sat(
                boom.reference_rise_bps,
                progress,
                BOOM_GROWTH_PHASE_BPS,
            );
            let delta_ref = desired_ref.saturating_sub(boom.posted_reference_bps);
            if delta_ref != 0 {
                for sku in &boom.targets {
                    let _ = self.apply_reference_shock(sku, delta_ref);
                }
                boom.posted_reference_bps = desired_ref;
            }
            let desired_dem = crate::valuation::mul_div_sat(
                boom.demand_rise_bps,
                progress,
                BOOM_GROWTH_PHASE_BPS,
            );
            let delta_dem = desired_dem.saturating_sub(boom.posted_demand_bps);
            if delta_dem != 0 {
                let keys = self.boom_meta_keys(boom);
                for key in keys {
                    self.bump_vault_popularity(&key, delta_dem);
                }
                boom.posted_demand_bps = desired_dem;
            }
        } else if !boom.is_bust {
            // Downward-only bounded cooling toward the pre-boom reference
            // average: never applies upward shocks if the market trades below.
            if boom.entry_reference_cents > 0 {
                let current = self.boom_targets_reference_avg(&boom.targets);
                if current > boom.entry_reference_cents {
                    let delta_bps = crate::valuation::mul_div_sat(
                        boom.entry_reference_cents.saturating_sub(current),
                        10_000,
                        current.max(1),
                    )
                    .clamp(-250, 0);
                    if delta_bps != 0 {
                        for sku in &boom.targets {
                            let _ = self.apply_reference_shock_with_books(sku, delta_bps, books);
                        }
                        boom.posted_reference_bps =
                            boom.posted_reference_bps.saturating_add(delta_bps);
                    }
                }
            }
        }
        // Bust unwind applies no reference shocks; natural mean reversion and
        // the existing market/tape channels determine recovery.
        if !growth && boom.supply_injected_qty < boom.supply_wave_qty {
            self.inject_boom_supply_wave(boom, now_ms);
        }
        boom.phase = boom.phase_at(now_ms).to_string();
        if growth
            && tick_index.is_multiple_of(12)
            && boom.attention_bps > 0
            && !boom.targets.is_empty()
        {
            let collection_scoped =
                boom.target_mode == "collection" || !boom.collections.is_empty();
            let attention_sku = if collection_scoped {
                None
            } else {
                let idx = usize::try_from(boom.posted_attention_bps / 1_000).unwrap_or(0)
                    % boom.targets.len();
                Some(boom.targets[idx].clone())
            };
            self.emit_mib(MibSignal::AttentionSignal {
                sku: attention_sku,
                score_bps: boom.attention_bps.clamp(500, 6_000),
                reason: format!("boom_{}", boom.kind),
                related_id: Some(boom.id.clone()),
            });
            let strength = (boom.demand_rise_bps / 8).clamp(-1_200, 1_200);
            if strength != 0 {
                let demand_sku = if collection_scoped {
                    boom.collections
                        .first()
                        .map(|collection| Self::meta_collection_key(collection))
                } else {
                    boom.targets.first().cloned()
                };
                self.emit_mib(MibSignal::DemandSignal {
                    sku: demand_sku,
                    qty: 0,
                    gross_cents: 0,
                    side: None,
                    source: format!("boom_{}", boom.kind),
                    strength_bps: strength,
                });
            }
            boom.posted_attention_bps = boom
                .posted_attention_bps
                .saturating_add((boom.attention_bps / 10).max(1));
        }
        boom.last_update_tick = Some(tick_index);
    }

    /// Finalizes a boom whose window elapsed. Applies only remaining downward
    /// cooling for non-bust booms, completes the bounded supply wave and
    /// records the actual cumulative applied metrics.
    pub(super) fn finalize_boom(
        &mut self,
        boom: &mut BoomRuntime,
        now_ms: i64,
        books: &std::collections::HashMap<
            String,
            (crate::valuation::BookSide, crate::valuation::BookSide),
        >,
    ) {
        if !boom.is_bust && boom.entry_reference_cents > 0 {
            let current = self.boom_targets_reference_avg(&boom.targets);
            if current > boom.entry_reference_cents {
                let delta_bps = crate::valuation::mul_div_sat(
                    boom.entry_reference_cents.saturating_sub(current),
                    10_000,
                    current.max(1),
                )
                .clamp(-250, 0);
                if delta_bps != 0 {
                    for sku in &boom.targets {
                        let _ = self.apply_reference_shock_with_books(sku, delta_bps, books);
                    }
                    boom.posted_reference_bps = boom.posted_reference_bps.saturating_add(delta_bps);
                }
            }
        }
        if boom.supply_injected_qty < boom.supply_wave_qty {
            self.inject_boom_supply_wave(boom, now_ms);
        }
        if let Some(event) = self
            .world_events
            .events
            .iter_mut()
            .find(|event| event.id == boom.event_id)
        {
            event.finalized = true;
            event.summary = format!(
                "{} cooled off after a {} net reference shock; supply returned to the books.",
                boom.title,
                super::super::format_pct_bps(boom.posted_reference_bps)
            );
            event.effects.flags.push("finalized".to_string());
        }
        self.world_events.boom_history.push(BoomRecord {
            id: boom.id.clone(),
            template_id: boom.template_id.clone(),
            kind: boom.kind.clone(),
            title: boom.title.clone(),
            started_at_ms: boom.started_at_ms,
            ended_at_ms: now_ms,
            categories: boom.categories.clone(),
            collections: boom.collections.clone(),
            targets: boom.targets.clone(),
            reference_applied_bps: boom.posted_reference_bps,
            demand_applied_bps: boom.posted_demand_bps,
            supply_injected_qty: boom.supply_injected_qty,
            promo_campaign_id: boom.promo_campaign_id.clone(),
            is_bust: boom.is_bust,
        });
        if self.world_events.boom_history.len() > MAX_BOOM_HISTORY {
            let overflow = self.world_events.boom_history.len() - MAX_BOOM_HISTORY;
            self.world_events.boom_history.drain(0..overflow);
        }
        self.world_events.prune_start_notified();
        let headline = format!("{} ends: supply returns and momentum cools", boom.title);
        let lead = format!(
            "{} finished its scheduled window. Demand and reference prices fade as opened supply and profit-taking hit the book.",
            boom.title
        );
        let _ = self.insert_news_article(
            ArticleDraft {
                category: if boom.is_bust {
                    "updates".to_string()
                } else {
                    "market".to_string()
                },
                channel: "newsroom_headlines".to_string(),
                section: Some("movers".to_string()),
                headline,
                lead: lead.clone(),
                body: format!(
                    "{lead} Target set {} SKUs and {} units of supply returned during the unwind.",
                    boom.targets.len(),
                    boom.supply_injected_qty
                ),
                author_desk: "desk_market".to_string(),
                related_skus: boom.targets.clone(),
                event_id: Some(boom.event_id.clone()),
                featured_items: boom.targets.iter().take(3).cloned().collect(),
                ..ArticleDraft::default()
            },
            now_ms,
        );
    }

    fn maybe_start_correction(&mut self, record: &BoomRecord, now_ms: i64) {
        if record.is_bust {
            return;
        }
        let chance = self.rules.booms.bust_chance_bps.min(10_000);
        if chance == 0 {
            return;
        }
        let hash = splitmix64(
            self.seed
                ^ fnv1a(record.kind.as_bytes())
                ^ splitmix64(record.started_at_ms.cast_unsigned()),
        ) % 10_000;
        if hash >= chance {
            return;
        }
        let templates = self.world_events.content.boom_events.clone();
        let mut candidates: Vec<BoomEventTemplate> = templates
            .into_iter()
            .filter(|template| template.is_bust && template.weight_bps > 0)
            .filter(|template| self.boom_template_cooldown_ok(&template.id, now_ms))
            .filter(|template| {
                template.categories.is_empty()
                    || record
                        .categories
                        .iter()
                        .any(|category| template.categories.contains(category))
            })
            .filter(|template| {
                !self
                    .world_events
                    .active_booms
                    .iter()
                    .any(|boom| boom.kind == template.kind && boom.is_active_at(now_ms))
            })
            .collect();
        candidates.sort_by_key(|template| template.id.clone());
        let Some(template) = candidates.first().cloned() else {
            return;
        };
        if self.active_boom_count(now_ms) < usize::from(self.rules.booms.max_active.max(1)) {
            let _ = self.start_boom_template(&template, "correction", now_ms);
        }
    }

    /// Runs active boom updates, finalization/aftermath and the deterministic
    /// scheduler. Idempotent per tick index.
    pub fn process_booms_tick(&mut self, now_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(now_ms.div_euclid(tick_ms)).unwrap_or(0);
        let runtimes = std::mem::take(&mut self.world_events.active_booms);
        // Keep the active boom targets visible to sparse-market-map
        // protection while each runtime below is processed/updated.
        self.world_events.active_booms.clone_from(&runtimes);
        let books = if runtimes.is_empty() {
            std::collections::HashMap::new()
        } else {
            // Only membership/iteration into a HashMap-backed lookup is needed;
            // ordering does not affect any persisted state or calculation.
            let targets: std::collections::HashSet<&str> = runtimes
                .iter()
                .flat_map(|boom| boom.targets.iter().map(String::as_str))
                .collect();
            crate::valuation::top_of_book_for_skus(&self.market, targets)
        };
        let mut kept: Vec<BoomRuntime> = Vec::new();
        let mut finished: Vec<BoomRuntime> = Vec::new();
        for mut boom in runtimes {
            if boom.last_update_tick == Some(tick_index) && now_ms < boom.ends_at_ms {
                kept.push(boom);
                continue;
            }
            if now_ms >= boom.ends_at_ms {
                self.finalize_boom(&mut boom, now_ms, &books);
                finished.push(boom);
            } else {
                self.ensure_boom_event_article(&boom, now_ms);
                self.apply_boom_step(&mut boom, now_ms, tick_index, &books);
                kept.push(boom);
            }
        }
        self.world_events.active_booms = kept;
        for boom in &finished {
            let record = BoomRecord {
                id: boom.id.clone(),
                template_id: boom.template_id.clone(),
                kind: boom.kind.clone(),
                title: boom.title.clone(),
                started_at_ms: boom.started_at_ms,
                ended_at_ms: now_ms,
                categories: boom.categories.clone(),
                collections: boom.collections.clone(),
                targets: boom.targets.clone(),
                reference_applied_bps: boom.posted_reference_bps,
                demand_applied_bps: boom.posted_demand_bps,
                supply_injected_qty: boom.supply_injected_qty,
                promo_campaign_id: boom.promo_campaign_id.clone(),
                is_bust: boom.is_bust,
            };
            self.maybe_start_correction(&record, now_ms);
        }
        self.schedule_next_booms_tick(now_ms);
    }
}
