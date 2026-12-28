//! Task T57 config-gated narrative, regulatory and esports tournament event
//! markets. Events are scheduled deterministically from `events.json`
//! templates, apply bounded demand/supply/attention effects (no money or item
//! minting), and resolve deterministic YES/NO outcomes at their scheduled
//! time. YES resolutions publish a linked `WorldEvent` kind so T45 event
//! instruments settle through their real escrow/ledger path; prediction
//! markets using the `market_event_outcome` resolver read persisted
//! resolutions through the normal prediction settlement/escrow path.
//!
//! Disabled worlds leave state, snapshots and content-driven prediction
//! templates unchanged. All state is bounded and omitted from snapshots while
//! empty. No wall clock, OS RNG or network is used.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::WorldError;
use crate::mib::MibSignal;
use crate::progression::time::week_index;
use crate::world::World;
use crate::world_events::content::MarketEventTemplate;
use crate::world_events::news::ArticleDraft;
use crate::world_events::state::{EventEffects, MAX_WORLD_EVENTS, SignalStream, WorldEvent};
use domain::rng::splitmix64;

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

/// Hard caps for T57 runtime state (config lowers these further).
pub const MAX_MARKET_EVENTS_LIVE: usize = 16;
/// Maximum retained resolved event history records.
pub const MAX_MARKET_EVENTS_HISTORY: usize = 128;
/// Maximum retained durable event-id → resolution outcome records (kept
/// independently of bounded public history eviction for late-settling T45 and
/// prediction contracts).
pub const MAX_MARKET_EVENT_RESOLUTIONS: usize = 512;
/// Maximum stored template-text chars.
const MAX_TEXT_CHARS: usize = 320;

fn truncate_chars(value: &str, max: usize) -> String {
    value.trim().chars().take(max).collect()
}

fn family_enabled(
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

fn family_label(family: &str) -> &'static str {
    match family {
        "tournament" => "esports tournament",
        "regulatory" => "regulatory",
        "narrative" => "narrative",
        _ => "event",
    }
}

/// One scheduled, active or resolved event-market runtime record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MarketEventRuntime {
    /// Stable runtime id (`mevent_000001`).
    pub id: String,
    /// Monotonic serial.
    #[serde(default)]
    pub serial: u64,
    /// Content template id.
    pub template_id: String,
    /// Family (`tournament`, `regulatory`, `narrative`).
    pub family: String,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Description.
    #[serde(default)]
    pub description: String,
    /// World-event kind published on a YES resolution (T45 linkage).
    #[serde(default)]
    pub outcome_event_kind: String,
    /// Linked prediction template id.
    #[serde(default)]
    pub linked_prediction_template: String,
    /// Descriptive influence-channel tags copied from the content template and
    /// surfaced in public views/audit rows. Runtime effect gating uses the
    /// bounded shock fields below; channels are not branched on.
    #[serde(default)]
    pub channels: Vec<String>,
    /// Target catalog categories.
    #[serde(default)]
    pub target_categories: Vec<String>,
    /// Deterministically selected target SKUs.
    #[serde(default)]
    pub targets: Vec<String>,
    /// Scheduled start game time.
    pub starts_at_ms: i64,
    /// Scheduled resolution game time.
    pub resolves_at_ms: i64,
    /// Duration in game ticks.
    #[serde(default)]
    pub duration_ticks: u64,
    /// Bounded demand shock in bps.
    #[serde(default)]
    pub demand_shock_bps: i64,
    /// Bounded supply/reference shock in bps.
    #[serde(default)]
    pub supply_shock_bps: i64,
    /// Bounded attention shock in bps.
    #[serde(default)]
    pub attention_bps: i64,
    /// Baseline YES probability weight in bps.
    #[serde(default)]
    pub outcome_yes_weight_bps: i64,
    /// Whether bounded effects were applied once.
    #[serde(default)]
    pub effects_applied: bool,
    /// `scheduled`, `active` or `resolved`.
    #[serde(default)]
    pub status: String,
    /// Resolved outcome (`None` until resolution; never leaks early).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome_yes: Option<bool>,
    /// Resolution game time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at_ms: Option<i64>,
    /// Season index when scheduled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub season_index: Option<u64>,
}

/// Durable bounded event-id → outcome record retained beyond history pruning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MarketEventResolutionRecord {
    /// Runtime event id.
    pub event_id: String,
    /// Template id.
    #[serde(default)]
    pub template_id: String,
    /// Event family.
    #[serde(default)]
    pub family: String,
    /// Outcome world-event kind (T45 linkage).
    #[serde(default)]
    pub outcome_event_kind: String,
    /// Resolved binary outcome.
    #[serde(default)]
    pub outcome_yes: bool,
    /// Resolution game time.
    #[serde(default)]
    pub resolved_at_ms: i64,
    /// Monotonic serial.
    #[serde(default)]
    pub serial: u64,
}

/// Persisted T57 event-market state (omitted while empty).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MarketEventsState {
    #[serde(default)]
    pub initialized: bool,
    #[serde(default)]
    pub next_serial: u64,
    #[serde(default)]
    pub last_tick: Option<u64>,
    #[serde(default)]
    pub last_schedule_tick: Option<u64>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scheduled: Vec<MarketEventRuntime>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub history: Vec<MarketEventRuntime>,
    /// Durable bounded resolution index keyed by event id; survives history
    /// eviction so late-settling contracts still observe the outcome.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub resolutions: BTreeMap<String, MarketEventResolutionRecord>,
    #[serde(default)]
    pub total_scheduled: u64,
    #[serde(default)]
    pub total_resolved: u64,
    #[serde(default)]
    pub total_yes: u64,
    #[serde(default)]
    pub total_no: u64,
    #[serde(default)]
    pub effects_applied_count: u64,
}

impl MarketEventsState {
    /// Whether no T57 state has been recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        // Idle tick guards (`initialized`, `last_tick`, `last_schedule_tick`)
        // are intentionally not part of emptiness so enabled-but-idle worlds
        // omit T57 state from snapshots.
        self.next_serial == 0
            && self.scheduled.is_empty()
            && self.history.is_empty()
            && self.resolutions.is_empty()
            && self.total_scheduled == 0
            && self.total_resolved == 0
            && self.total_yes == 0
            && self.total_no == 0
            && self.effects_applied_count == 0
    }
}

/// Public view of one event-market runtime record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MarketEventView {
    /// Runtime id.
    pub id: String,
    /// Template id.
    pub template_id: String,
    /// Family.
    pub family: String,
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// World-event kind on a YES resolution.
    pub outcome_event_kind: String,
    /// Linked prediction template id.
    pub linked_prediction_template: String,
    /// Descriptive influence-channel tags copied from the content template;
    /// surfaced for audit/UI and not branched on by runtime effects.
    #[serde(default)]
    pub channels: Vec<String>,
    /// Target categories.
    pub target_categories: Vec<String>,
    /// Target SKUs.
    pub targets: Vec<String>,
    /// Target catalog display names.
    pub target_names: Vec<String>,
    /// Start game time.
    pub starts_at_ms: i64,
    /// Resolution game time.
    pub resolves_at_ms: i64,
    /// Duration in game ticks.
    pub duration_ticks: u64,
    /// Bounded demand shock in bps.
    pub demand_shock_bps: i64,
    /// Bounded supply/reference shock in bps.
    pub supply_shock_bps: i64,
    /// Bounded attention shock in bps.
    pub attention_bps: i64,
    /// Whether bounded effects were applied once.
    pub effects_applied: bool,
    /// `scheduled`, `active` or `resolved`.
    pub status: String,
    /// Resolved outcome (`None` while scheduled/active).
    #[serde(default)]
    pub outcome_yes: Option<bool>,
    /// Resolution game time.
    #[serde(default)]
    pub resolved_at_ms: Option<i64>,
    /// Season index when scheduled.
    #[serde(default)]
    pub season_index: Option<u64>,
}

/// Public T57 event-market overview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct MarketEventsView {
    /// Whether T57 event markets are enabled.
    pub enabled: bool,
    /// Scheduled/active event rows.
    pub scheduled: Vec<MarketEventView>,
    /// Resolved event history rows (oldest first, bounded).
    pub history: Vec<MarketEventView>,
    /// Total scheduled count.
    pub total_scheduled: u64,
    /// Total resolved count.
    pub total_resolved: u64,
    /// Total YES outcomes.
    pub total_yes: u64,
    /// Total NO outcomes.
    pub total_no: u64,
    /// Total bounded effect applications.
    pub effects_applied_count: u64,
}

impl World {
    /// Whether T57 event markets are enabled.
    #[must_use]
    pub fn market_events_enabled(&self) -> bool {
        self.rules.simulation.market_events.enabled
    }

    fn config_market_events(&self) -> domain::content::config::SimulationMarketEventsConfig {
        self.rules.simulation.market_events.clone()
    }

    fn clear_disabled_market_events(&mut self) {
        if self.market_events_enabled() {
            return;
        }
        if !self.market_events.is_empty() {
            self.market_events = MarketEventsState::default().into();
            self.revision = self.revision.saturating_add(1);
        }
    }

    fn templates_for_schedule(&self) -> Vec<(String, MarketEventTemplate)> {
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
    fn select_scheduled_template<'a>(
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

    fn pick_market_event_targets(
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

    /// Schedules one event-market runtime from a content template.
    ///
    /// # Errors
    ///
    /// Returns disabled, unknown-template, family-disabled, cap or validation
    /// errors without mutating state.
    pub fn schedule_market_event(
        &mut self,
        template_id: &str,
        starts_at_ms: i64,
        duration_ticks: u64,
        now_ms: i64,
    ) -> Result<MarketEventRuntime, WorldError> {
        if !self.market_events_enabled() {
            return Err(WorldError::MarketEventsDisabled);
        }
        let cfg = self.config_market_events();
        let Some((family, template)) = self
            .world_events
            .content
            .market_event_template(template_id.trim())
            .map(|(family, template)| (family.to_string(), template.clone()))
        else {
            return Err(WorldError::EventNotFound(template_id.to_string()));
        };
        if !family_enabled(&cfg, &family) {
            return Err(WorldError::MarketEventsRuleViolation(format!(
                "event-market family `{family}` is disabled"
            )));
        }
        if starts_at_ms < now_ms {
            return Err(WorldError::MarketEventsRuleViolation(
                "event start must not be in the past".to_string(),
            ));
        }
        if duration_ticks == 0 || duration_ticks > cfg.max_duration_ticks {
            return Err(WorldError::MarketEventsRuleViolation(format!(
                "duration_ticks must be within 1..={}",
                cfg.max_duration_ticks
            )));
        }
        let max_live = usize::from(cfg.max_active_events.max(1)).min(MAX_MARKET_EVENTS_LIVE);
        if self.market_events.scheduled.len() >= max_live {
            return Err(WorldError::MarketEventsRuleViolation(
                "market event live cap reached".to_string(),
            ));
        }
        let serial = self.market_events.next_serial.max(1);
        let tick_ms = self.rules.tick_ms.max(1);
        let duration_ms = i64::try_from(duration_ticks)
            .unwrap_or(i64::MAX / 2)
            .saturating_mul(tick_ms);
        let targets = self.pick_market_event_targets(&template, serial);
        let demand_limit = i64::try_from(cfg.max_demand_shock_bps.min(5_000)).unwrap_or(1_500);
        let supply_limit = i64::try_from(cfg.max_supply_shock_bps.min(5_000)).unwrap_or(500);
        let attention_limit = i64::try_from(cfg.max_attention_bps.min(10_000)).unwrap_or(2_500);
        let season_weeks = u64::from(self.rules.leagues.season_weeks.max(1));
        let runtime = MarketEventRuntime {
            id: format!("mevent_{serial:06}"),
            serial,
            template_id: template.id.clone(),
            family,
            name: truncate_chars(&template.name, 80),
            description: truncate_chars(&template.description, MAX_TEXT_CHARS),
            outcome_event_kind: template.outcome_event_kind.clone(),
            linked_prediction_template: template.linked_prediction_template.clone(),
            channels: template.channels.clone(),
            target_categories: template.target_categories.clone(),
            targets,
            starts_at_ms,
            resolves_at_ms: starts_at_ms.saturating_add(duration_ms),
            duration_ticks,
            demand_shock_bps: template.demand_shock_bps.clamp(-demand_limit, demand_limit),
            supply_shock_bps: template.supply_shock_bps.clamp(-supply_limit, supply_limit),
            attention_bps: template.attention_bps.clamp(0, attention_limit),
            outcome_yes_weight_bps: template.outcome_yes_weight_bps.clamp(1, 9_999),
            effects_applied: false,
            status: "scheduled".to_string(),
            outcome_yes: None,
            resolved_at_ms: None,
            season_index: Some(week_index(starts_at_ms) / season_weeks),
        };
        self.market_events.next_serial = serial.saturating_add(1);
        self.market_events.initialized = true;
        self.market_events.total_scheduled = self.market_events.total_scheduled.saturating_add(1);
        self.market_events.scheduled.push(runtime.clone());
        self.revision = self.revision.saturating_add(1);
        Ok(runtime)
    }

    #[allow(clippy::too_many_lines)]
    fn apply_market_event_effects(&mut self, event: &MarketEventRuntime, now_ms: i64) -> bool {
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

    #[allow(clippy::too_many_lines)]
    fn resolve_market_event_record(
        &mut self,
        mut event: MarketEventRuntime,
        now_ms: i64,
    ) -> MarketEventRuntime {
        let roll = splitmix64(
            self.seed
                ^ event.serial.wrapping_mul(0x9E37_79B9_7F4A_7C15)
                ^ fnv1a(event.template_id.as_bytes())
                ^ fnv1a(event.id.as_bytes()).rotate_left(23),
        ) % 10_000;
        let outcome_yes = i64::try_from(roll).unwrap_or(0) < event.outcome_yes_weight_bps;
        event.outcome_yes = Some(outcome_yes);
        event.resolved_at_ms = Some(now_ms);
        event.status = "resolved".to_string();
        event.effects_applied = true;
        self.market_events.resolutions.insert(
            event.id.clone(),
            MarketEventResolutionRecord {
                event_id: event.id.clone(),
                template_id: event.template_id.clone(),
                family: event.family.clone(),
                outcome_event_kind: event.outcome_event_kind.clone(),
                outcome_yes,
                resolved_at_ms: now_ms,
                serial: event.serial,
            },
        );
        while self.market_events.resolutions.len() > MAX_MARKET_EVENT_RESOLUTIONS {
            let Some(victim) = self
                .market_events
                .resolutions
                .iter()
                .min_by_key(|(_, record)| (record.resolved_at_ms, record.serial))
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            self.market_events.resolutions.remove(&victim);
        }
        self.market_events.total_resolved = self.market_events.total_resolved.saturating_add(1);
        if outcome_yes {
            self.market_events.total_yes = self.market_events.total_yes.saturating_add(1);
        } else {
            self.market_events.total_no = self.market_events.total_no.saturating_add(1);
        }
        if outcome_yes {
            let event_id = format!("wev_{}", event.id);
            let world_event = WorldEvent {
                id: event_id.clone(),
                template_id: event.template_id.clone(),
                kind: event.outcome_event_kind.clone(),
                name: event.name.clone(),
                description: event.description.clone(),
                tier: "flash".to_string(),
                source: "market_event".to_string(),
                start_at_ms: now_ms,
                end_at_ms: now_ms.saturating_add(self.rules.tick_ms.max(1)),
                announced_at_ms: now_ms,
                params: json!({
                    "event_market_id": event.id,
                    "outcome_yes": true,
                    "family": event.family,
                }),
                targets: event.targets.clone(),
                categories: event.target_categories.clone(),
                summary: format!("{} resolved YES.", event.name),
                headline: event.name.clone(),
                effects: EventEffects::default(),
                news_id: None,
                finalized: true,
                boom_id: None,
            };
            self.world_events.events.push(world_event);
            if self.world_events.events.len() > MAX_WORLD_EVENTS {
                let overflow = self.world_events.events.len() - MAX_WORLD_EVENTS;
                self.world_events.events.drain(0..overflow);
            }
        }
        let verdict = if outcome_yes { "YES" } else { "NO" };
        let headline = format!("{} resolved {}", event.name, verdict);
        let body = format!(
            "The {} event market {} resolved {} at game time {}. Demand {} bps, supply/reference {} bps, attention {} bps. {}",
            family_label(&event.family),
            event.name,
            verdict,
            crate::world_events::calendar::format_time_ms(now_ms),
            event.demand_shock_bps,
            event.supply_shock_bps,
            event.attention_bps,
            if outcome_yes {
                "The linked outcome event kind is now public for T45 event contracts and prediction settlement."
            } else {
                "No linked outcome event was published; event-linked contracts and predictions resolve NO."
            }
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
        let signal_delta = if outcome_yes { 250 } else { -250 };
        let _ = self.publish_world_signal_at(
            now_ms,
            SignalStream::Event,
            &format!("{}_result", event.id),
            event.targets.first().map(String::as_str),
            event.target_categories.first().map(String::as_str),
            signal_delta,
            event.attention_bps.max(500),
            9_000,
            now_ms,
            96,
        );
        event
    }

    /// Main deterministic T57 event-market tick hook. Idempotent per tick
    /// index; disabled worlds clear stale state and otherwise do nothing.
    #[allow(clippy::too_many_lines)]
    pub fn on_market_events_tick(&mut self, now_ms: i64) {
        if !self.market_events_enabled() {
            self.clear_disabled_market_events();
            return;
        }
        let cfg = self.config_market_events();
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        if self.market_events.last_tick == Some(tick) {
            return;
        }
        self.market_events.last_tick = Some(tick);
        self.market_events.initialized = true;

        // Activate due scheduled events once with bounded effects.
        let due_activate: Vec<MarketEventRuntime> = self
            .market_events
            .scheduled
            .iter()
            .filter(|event| event.status == "scheduled" && now_ms >= event.starts_at_ms)
            .cloned()
            .collect();
        for event in due_activate {
            let applied = if event.effects_applied {
                false
            } else {
                self.apply_market_event_effects(&event, now_ms)
            };
            if let Some(stored) = self
                .market_events
                .scheduled
                .iter_mut()
                .find(|item| item.id == event.id)
            {
                stored.status = "active".to_string();
                stored.effects_applied = true;
                let _ = applied;
                self.revision = self.revision.saturating_add(1);
            }
        }

        // Resolve due events deterministically.
        let due_resolve: Vec<MarketEventRuntime> = self
            .market_events
            .scheduled
            .iter()
            .filter(|event| now_ms >= event.resolves_at_ms)
            .cloned()
            .collect();
        if !due_resolve.is_empty() {
            for event in due_resolve {
                if let Some(position) = self
                    .market_events
                    .scheduled
                    .iter()
                    .position(|item| item.id == event.id)
                {
                    self.market_events.scheduled.remove(position);
                }
                let resolved = self.resolve_market_event_record(event, now_ms);
                self.market_events.history.push(resolved);
                let history_cap = usize::try_from(cfg.max_history_events)
                    .unwrap_or(MAX_MARKET_EVENTS_HISTORY)
                    .min(MAX_MARKET_EVENTS_HISTORY);
                if self.market_events.history.len() > history_cap {
                    let overflow = self.market_events.history.len() - history_cap;
                    self.market_events.history.drain(0..overflow);
                }
                self.revision = self.revision.saturating_add(1);
            }
        }

        // Auto-schedule on the configured cadence when live capacity allows.
        let templates = self.templates_for_schedule();
        if !templates.is_empty() {
            let interval = cfg.schedule_interval_ticks.max(1);
            let due_schedule = self
                .market_events
                .last_schedule_tick
                .is_none_or(|last| tick.saturating_sub(last) >= interval);
            let max_live = usize::from(cfg.max_active_events.max(1)).min(MAX_MARKET_EVENTS_LIVE);
            let serial = self.market_events.next_serial.max(1);
            if due_schedule
                && self.market_events.scheduled.len() < max_live
                && let Some(selected) = self.select_scheduled_template(&templates, serial)
            {
                let template = &selected.1;
                let lead_ms = i64::try_from(cfg.lead_ticks)
                    .unwrap_or(0)
                    .saturating_mul(tick_ms);
                let starts_at_ms = now_ms.saturating_add(lead_ms);
                let day_ticks = (86_400_000 / tick_ms.max(1)).max(1);
                let duration_days = u64::try_from(template.duration_days.max(1)).unwrap_or(1);
                let nominal = duration_days.saturating_mul(u64::try_from(day_ticks).unwrap_or(1));
                let duration_ticks = nominal.clamp(
                    cfg.min_duration_ticks.max(1),
                    cfg.max_duration_ticks.max(cfg.min_duration_ticks.max(1)),
                );
                if self
                    .schedule_market_event(&template.id, starts_at_ms, duration_ticks, now_ms)
                    .is_ok()
                {
                    self.market_events.last_schedule_tick = Some(tick);
                }
            }
        }
        // Keep live count bounded even if config changed mid-world.
        let max_live = usize::from(cfg.max_active_events.max(1)).min(MAX_MARKET_EVENTS_LIVE);
        while self.market_events.scheduled.len() > max_live {
            self.market_events.scheduled.remove(0);
        }
    }

    /// Returns the latest resolved event-market outcome matching an
    /// outcome-event kind (T45 event-linked instrument hook). Only resolutions
    /// with `created_at_ms <= resolved_at <= as_of_ms` are considered.
    #[must_use]
    pub fn market_event_outcome_for_kind(
        &self,
        outcome_event_kind: &str,
        created_at_ms: i64,
        as_of_ms: i64,
    ) -> Option<bool> {
        if !self.market_events_enabled() {
            return None;
        }
        self.market_events
            .resolutions
            .values()
            .filter(|record| {
                record.outcome_event_kind == outcome_event_kind
                    && record.resolved_at_ms >= created_at_ms
                    && record.resolved_at_ms <= as_of_ms
            })
            .max_by_key(|record| (record.resolved_at_ms, record.serial))
            .map(|record| record.outcome_yes)
    }

    /// Returns the latest resolved outcome for a market-event family within a
    /// prediction market window (T57 prediction resolver hook).
    #[must_use]
    pub fn market_event_family_outcome(
        &self,
        family: &str,
        created_at_ms: i64,
        as_of_ms: i64,
    ) -> Option<bool> {
        if !self.market_events_enabled() {
            return None;
        }
        self.market_events
            .resolutions
            .values()
            .filter(|record| {
                record.family == family
                    && record.resolved_at_ms >= created_at_ms
                    && record.resolved_at_ms <= as_of_ms
            })
            .max_by_key(|record| (record.resolved_at_ms, record.serial))
            .map(|record| record.outcome_yes)
    }

    fn market_event_view(&self, event: &MarketEventRuntime) -> MarketEventView {
        MarketEventView {
            id: event.id.clone(),
            template_id: event.template_id.clone(),
            family: event.family.clone(),
            name: event.name.clone(),
            description: event.description.clone(),
            outcome_event_kind: event.outcome_event_kind.clone(),
            linked_prediction_template: event.linked_prediction_template.clone(),
            channels: event.channels.clone(),
            target_categories: event.target_categories.clone(),
            targets: event.targets.clone(),
            target_names: event
                .targets
                .iter()
                .map(|sku| self.item_display_name(sku))
                .collect(),
            starts_at_ms: event.starts_at_ms,
            resolves_at_ms: event.resolves_at_ms,
            duration_ticks: event.duration_ticks,
            demand_shock_bps: event.demand_shock_bps,
            supply_shock_bps: event.supply_shock_bps,
            attention_bps: event.attention_bps,
            effects_applied: event.effects_applied,
            status: event.status.clone(),
            outcome_yes: if event.status == "resolved" {
                event.outcome_yes
            } else {
                None
            },
            resolved_at_ms: if event.status == "resolved" {
                event.resolved_at_ms
            } else {
                None
            },
            season_index: event.season_index,
        }
    }

    /// Public T57 event-market overview. Disabled configs return an empty
    /// disabled view without touching state.
    #[must_use]
    pub fn market_events_view(&self) -> MarketEventsView {
        if !self.market_events_enabled() {
            return MarketEventsView::default();
        }
        MarketEventsView {
            enabled: true,
            scheduled: self
                .market_events
                .scheduled
                .iter()
                .map(|event| self.market_event_view(event))
                .collect(),
            history: self
                .market_events
                .history
                .iter()
                .map(|event| self.market_event_view(event))
                .collect(),
            total_scheduled: self.market_events.total_scheduled,
            total_resolved: self.market_events.total_resolved,
            total_yes: self.market_events.total_yes,
            total_no: self.market_events.total_no,
            effects_applied_count: self.market_events.effects_applied_count,
        }
    }

    /// Hydrates/clamps T57 state on snapshot load. Disabled configs clear
    /// stale state so snapshots stay clean.
    #[allow(clippy::items_after_statements)]
    pub fn hydrate_market_events(&mut self) {
        if !self.market_events_enabled() {
            self.market_events = MarketEventsState::default().into();
            return;
        }
        let cfg = self.config_market_events();
        let max_live = usize::from(cfg.max_active_events.max(1)).min(MAX_MARKET_EVENTS_LIVE);
        if self.market_events.scheduled.len() > max_live {
            let overflow = self.market_events.scheduled.len() - max_live;
            self.market_events.scheduled.drain(0..overflow);
        }
        let history_cap = usize::try_from(cfg.max_history_events)
            .unwrap_or(MAX_MARKET_EVENTS_HISTORY)
            .min(MAX_MARKET_EVENTS_HISTORY);
        let demand_limit = i64::try_from(cfg.max_demand_shock_bps.min(5_000)).unwrap_or(1_500);
        let supply_limit = i64::try_from(cfg.max_supply_shock_bps.min(5_000)).unwrap_or(500);
        let attention_limit = i64::try_from(cfg.max_attention_bps.min(10_000)).unwrap_or(2_500);
        fn sanitize_event(
            event: &mut MarketEventRuntime,
            demand_limit: i64,
            supply_limit: i64,
            attention_limit: i64,
        ) {
            event.demand_shock_bps = event.demand_shock_bps.clamp(-demand_limit, demand_limit);
            event.supply_shock_bps = event.supply_shock_bps.clamp(-supply_limit, supply_limit);
            event.attention_bps = event.attention_bps.clamp(0, attention_limit);
            event.outcome_yes_weight_bps = event.outcome_yes_weight_bps.clamp(1, 9_999);
            event.name = truncate_chars(&event.name, 80);
            event.description = truncate_chars(&event.description, MAX_TEXT_CHARS);
            event.targets.truncate(8);
            event.target_categories.truncate(8);
            match event.status.as_str() {
                "scheduled" | "active" => {
                    event.outcome_yes = None;
                    event.resolved_at_ms = None;
                }
                "resolved" => {
                    event.status = "resolved".to_string();
                }
                _ => {
                    event.status = "resolved".to_string();
                    event.outcome_yes = event.outcome_yes.or(Some(false));
                }
            }
        }
        for event in &mut self.market_events.scheduled {
            sanitize_event(event, demand_limit, supply_limit, attention_limit);
        }
        for event in &mut self.market_events.history {
            sanitize_event(event, demand_limit, supply_limit, attention_limit);
        }
        // Legacy snapshots without a durable resolution index seed it from
        // resolved history rows before history is pruned to cap.
        let legacy_resolutions: Vec<MarketEventResolutionRecord> = self
            .market_events
            .history
            .iter()
            .filter_map(|event| {
                if event.status == "resolved" {
                    Some(MarketEventResolutionRecord {
                        event_id: event.id.clone(),
                        template_id: event.template_id.clone(),
                        family: event.family.clone(),
                        outcome_event_kind: event.outcome_event_kind.clone(),
                        outcome_yes: event.outcome_yes?,
                        resolved_at_ms: event.resolved_at_ms?,
                        serial: event.serial,
                    })
                } else {
                    None
                }
            })
            .collect();
        for record in legacy_resolutions {
            self.market_events
                .resolutions
                .entry(record.event_id.clone())
                .or_insert(record);
        }
        if self.market_events.history.len() > history_cap {
            let overflow = self.market_events.history.len() - history_cap;
            self.market_events.history.drain(0..overflow);
        }
        while self.market_events.resolutions.len() > MAX_MARKET_EVENT_RESOLUTIONS {
            let Some(victim) = self
                .market_events
                .resolutions
                .iter()
                .min_by_key(|(_, record)| (record.resolved_at_ms, record.serial))
                .map(|(id, _)| id.clone())
            else {
                break;
            };
            self.market_events.resolutions.remove(&victim);
        }
    }
}
