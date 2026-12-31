use crate::mib::MibSignal;
use crate::world::World;
use crate::world_events::content::MarketEventTemplate;
use crate::world_events::news::ArticleDraft;
use crate::world_events::state::SignalStream;
use domain::rng::splitmix64;

use super::types::{MarketEventRuntime, family_label, fnv1a};

pub(super) fn family_enabled(
    cfg: &domain::content::config::SimulationMarketEventsConfig,
    family: &str,
) -> bool {
    match family {
        "tournament" => cfg.tournament_enabled,
        "regulatory" => cfg.regulatory_enabled,
        "narrative" => cfg.narrative_enabled,
        _ => false,
    }
}

impl World {
    pub(super) fn templates_for_schedule(&self) -> Vec<(String, MarketEventTemplate)> {
        let cfg = self.config_market_events();
        let content = &self.world_events.content;
        let mut out: Vec<(String, MarketEventTemplate)> = Vec::new();
        for (family, list) in [
            ("tournament", &content.tournament_events),
            ("regulatory", &content.regulatory_events),
            ("narrative", &content.narrative_events),
        ] {
            if !family_enabled(&cfg, family) {
                continue;
            }
            for template in list {
                out.push((family.to_string(), template.clone()));
            }
        }
        out.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.id.cmp(&b.1.id)));
        out
    }

    /// Deterministic weighted template selection for automatic scheduling.
    /// Uses `weight_bps` relative weights (lower bounded to 1) on a stable
    /// seed/serial roll, so higher-weight templates are scheduled more often
    /// while twins with the same seed stay identical.
    pub(super) fn select_scheduled_template<'a>(
        &self,
        templates: &'a [(String, MarketEventTemplate)],
        serial: u64,
    ) -> Option<&'a (String, MarketEventTemplate)> {
        if templates.is_empty() {
            return None;
        }
        let total_weight = templates
            .iter()
            .map(|(_, template)| u64::try_from(template.weight_bps.max(1)).unwrap_or(1))
            .sum::<u64>()
            .max(1);
        let roll = splitmix64(
            self.seed
                ^ fnv1a(b"market_event_schedule")
                ^ serial.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        ) % total_weight;
        let mut cumulative = 0u64;
        for item in templates {
            cumulative =
                cumulative.saturating_add(u64::try_from(item.1.weight_bps.max(1)).unwrap_or(1));
            if roll < cumulative {
                return Some(item);
            }
        }
        templates.last()
    }

    pub(super) fn pick_market_event_targets(
        &self,
        template: &MarketEventTemplate,
        serial: u64,
    ) -> Vec<String> {
        let cfg = self.config_market_events();
        let limit = usize::from(cfg.max_target_skus.max(1)).min(8);
        let mut candidates: Vec<String> = Vec::new();
        for category in &template.target_categories {
            candidates.extend(
                self.catalog
                    .tradable_skus_in_category(category)
                    .iter()
                    .cloned(),
            );
        }
        candidates.sort();
        candidates.dedup();
        let mut targets = Vec::with_capacity(limit.min(candidates.len()));
        if candidates.is_empty() {
            return targets;
        }
        let seed = self.seed
            ^ fnv1a(template.id.as_bytes()).rotate_left(13)
            ^ serial.wrapping_mul(0x9E37_79B9_7F4A_7C15);
        let mut salt = 0u64;
        while targets.len() < limit && salt < (candidates.len() as u64).saturating_mul(4).max(8) {
            let index =
                usize::try_from(splitmix64(seed.wrapping_add(salt)) % candidates.len() as u64)
                    .unwrap_or(0);
            let sku = &candidates[index];
            if !targets.iter().any(|existing| existing == sku) {
                targets.push(sku.clone());
            }
            salt = salt.saturating_add(1);
        }
        targets
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn apply_market_event_effects(
        &mut self,
        event: &MarketEventRuntime,
        now_ms: i64,
    ) -> bool {
        let cfg = self.config_market_events();
        let demand_limit = i64::try_from(cfg.max_demand_shock_bps.min(5_000)).unwrap_or(1_500);
        let supply_limit = i64::try_from(cfg.max_supply_shock_bps.min(5_000)).unwrap_or(500);
        let attention_limit = i64::try_from(cfg.max_attention_bps.min(10_000)).unwrap_or(2_500);
        let supply = event.supply_shock_bps.clamp(-supply_limit, supply_limit);
        let demand = event.demand_shock_bps.clamp(-demand_limit, demand_limit);
        let attention = event.attention_bps.clamp(0, attention_limit);
        let mut applied = false;
        for sku in &event.targets {
            if supply != 0 {
                let _ = self.apply_reference_shock(sku, supply);
                applied = true;
            }
        }
        if attention > 0 {
            self.emit_mib(MibSignal::AttentionSignal {
                sku: event.targets.first().cloned(),
                score_bps: attention,
                reason: format!("market_event_{}", event.family),
                related_id: Some(event.id.clone()),
            });
            applied = true;
        }
        if demand != 0 {
            self.emit_mib(MibSignal::DemandSignal {
                sku: event.targets.first().cloned(),
                qty: 0,
                gross_cents: 0,
                side: None,
                source: format!("market_event_{}", event.family),
                strength_bps: demand,
            });
            for category in &event.target_categories {
                self.bump_vault_popularity(category, demand / 4);
            }
            applied = true;
        }
        let topic = match event.family.as_str() {
            "tournament" => "tournament",
            "regulatory" => "regulatory",
            _ => "narrative",
        };
        let headline = format!(
            "{}: {} event begins",
            event.name,
            family_label(&event.family)
        );
        let body = format!(
            "{} {} Scheduled {} event-market window opened with bounded demand {} bps, supply/reference {} bps and attention {} bps on {} target item(s): {}. The deterministic outcome resolves at game time {}.",
            event.name,
            event.description,
            topic,
            demand,
            supply,
            attention,
            event.targets.len(),
            event
                .targets
                .iter()
                .map(|sku| self.item_display_name(sku))
                .collect::<Vec<_>>()
                .join(", "),
            crate::world_events::calendar::format_time_ms(event.resolves_at_ms)
        );
        let _ = self.insert_news_article(
            ArticleDraft {
                category: "calendar".to_string(),
                channel: "newsroom_headlines".to_string(),
                section: Some("calendar".to_string()),
                headline,
                lead: body.clone(),
                body,
                author_desk: "desk_events".to_string(),
                related_skus: event.targets.clone(),
                event_id: Some(event.id.clone()),
                ..ArticleDraft::default()
            },
            now_ms,
        );
        let signal_delta = if demand != 0 {
            demand.clamp(-2_000, 2_000)
        } else {
            supply.saturating_mul(2).clamp(-2_000, 2_000)
        };
        if signal_delta != 0 {
            let category = event.target_categories.first().map(String::as_str);
            let _ = self.publish_world_signal_at(
                now_ms,
                SignalStream::Event,
                &event.id,
                event.targets.first().map(String::as_str),
                category,
                signal_delta,
                attention.max(500),
                8_000,
                now_ms,
                u32::try_from(event.duration_ticks).unwrap_or(144).max(1),
            );
        }
        if applied {
            self.market_events.effects_applied_count =
                self.market_events.effects_applied_count.saturating_add(1);
        }
        applied
    }
}
