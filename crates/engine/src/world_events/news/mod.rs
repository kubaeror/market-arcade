//! Deterministic template-driven newsroom, wires, rumors and `QuietLeak`
//! consumption (R9). All generated text is plain safe English with real
//! numbers formatted from engine integers.

use std::collections::BTreeMap;

use serde_json::Value;

use super::content::{param_i64, param_string_list};
use super::state::{MAX_NEWS_ARTICLES, NewsArticle, WorldEvent};
use crate::world::World;

mod daily;
mod event_article;
mod rumors;
mod wire_tape;
mod wires;
/// One article draft prior to id/author assignment.
#[derive(Debug, Clone, Default)]
pub struct ArticleDraft {
    pub category: String,
    pub channel: String,
    pub section: Option<String>,
    pub headline: String,
    pub lead: String,
    pub body: String,
    pub author_desk: String,
    pub related_skus: Vec<String>,
    pub event_id: Option<String>,
    pub rumor_id: Option<String>,
    pub credibility: Option<String>,
    pub credibility_bps: Option<i64>,
    pub featured_items: Vec<String>,
    pub is_rumor: bool,
    pub tone: Option<String>,
}

/// Strips HTML angle brackets, control characters and collapses whitespace so
/// generated copy is always safe plain text.
#[must_use]
pub fn sanitize_plain(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        if ch == '<' || ch == '>' {
            continue;
        }
        if ch.is_control() {
            out.push(' ');
        } else {
            out.push(ch);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Formats integer cents as plain USD (`$1,234.56`).
#[must_use]
pub fn format_usd(cents: i64) -> String {
    let negative = cents < 0;
    let abs = cents.unsigned_abs();
    let dollars = abs / 100;
    let rest = abs % 100;
    let raw = dollars.to_string();
    let mut grouped = String::new();
    for (index, ch) in raw.chars().rev().enumerate() {
        if index > 0 && index % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let grouped: String = grouped.chars().rev().collect();
    format!(
        "{}${}.{:02}",
        if negative { "-" } else { "" },
        grouped,
        rest
    )
}

/// Formats an index micro value (`1_000_000` = 1000.00) with two decimals.
#[must_use]
pub fn format_index_micros(value_micros: i64) -> String {
    let whole = value_micros / 1_000_000;
    let fraction = (value_micros % 1_000_000).abs() / 10_000;
    format!("{whole}.{fraction:02}")
}

/// Formats bps as a one-decimal percent.
#[must_use]
pub fn format_pct_bps(bps: i64) -> String {
    let abs = bps.abs();
    let whole = abs / 100;
    let tenth = (abs % 100) / 10;
    format!("{}{}.{}%", if bps < 0 { "-" } else { "" }, whole, tenth)
}

impl World {
    /// Human-readable item name from the catalog index (base name + variant).
    #[must_use]
    pub fn item_display_name(&self, sku: &str) -> String {
        if let Some(meta) = self.catalog.sku(sku) {
            if let Some(base) = self.catalog.base(&meta.base_id) {
                if let Some(container) = self.catalog.container_by_sku(sku) {
                    return container.name.clone();
                }
                let suffix = match (meta.wear.as_deref(), meta.edition.as_deref()) {
                    (Some(wear), Some(edition)) if edition != "normal" => {
                        format!(" ({wear} {edition})")
                    }
                    (Some(wear), _) => format!(" ({wear})"),
                    _ => String::new(),
                };
                return format!("{}{}", base.name, suffix);
            }
            return sku.to_string();
        }
        if let Some(container) = self.catalog.container_by_sku(sku) {
            return container.name.clone();
        }
        sku.to_string()
    }

    fn news_author(&self, desk: &str) -> (String, String, String) {
        self.leagues.content.author_for(desk).map_or_else(
            || {
                (
                    "VAULT730 Desk".to_string(),
                    "V7".to_string(),
                    "#c9a227".to_string(),
                )
            },
            |author| {
                (
                    author.name.clone(),
                    author.initials.clone(),
                    author.avatar_color.clone(),
                )
            },
        )
    }

    /// Inserts a sanitized article into the bounded newsroom archive.
    #[allow(clippy::too_many_arguments)]
    pub fn insert_news_article(&mut self, draft: ArticleDraft, now_ms: i64) -> NewsArticle {
        let serial = self.world_events.next_article_serial;
        self.world_events.next_article_serial = serial.saturating_add(1);
        let (author, initials, color) = if draft.author_desk.is_empty() {
            self.news_author("desk_vault")
        } else {
            self.news_author(&draft.author_desk)
        };
        let article = NewsArticle {
            id: format!("news_{serial:06}"),
            category: draft.category,
            channel: draft.channel,
            section: draft.section,
            headline: sanitize_plain(&draft.headline).chars().take(200).collect(),
            lead: sanitize_plain(&draft.lead).chars().take(600).collect(),
            body: sanitize_plain(&draft.body).chars().take(4_000).collect(),
            author: sanitize_plain(&author),
            author_initials: initials,
            author_color: color,
            world_time_ms: now_ms,
            related_skus: draft.related_skus,
            event_id: draft.event_id,
            rumor_id: draft.rumor_id,
            credibility: draft.credibility,
            credibility_bps: draft.credibility_bps,
            featured_items: draft.featured_items,
            wire_id: None,
            gazette_issue: None,
            is_rumor: draft.is_rumor,
            tone: draft
                .tone
                .unwrap_or_else(|| self.sim_news_tone().to_string()),
        };
        self.world_events.articles.push(article.clone());
        if self.world_events.articles.len() > MAX_NEWS_ARTICLES {
            let overflow = self.world_events.articles.len() - MAX_NEWS_ARTICLES;
            self.world_events.articles.drain(0..overflow);
        }
        self.revision = self.revision.saturating_add(1);
        article
    }

    /// Renders `{placeholders}` using a context map; unknown tokens become an
    /// em dash so no raw template braces reach a reader.
    #[must_use]
    pub fn render_placeholders(template: &str, context: &BTreeMap<String, String>) -> String {
        let mut out = String::with_capacity(template.len());
        let mut chars = template.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '{' {
                let mut token = String::new();
                let mut closed = false;
                for next in chars.by_ref() {
                    if next == '}' {
                        closed = true;
                        break;
                    }
                    token.push(next);
                }
                if closed {
                    let value = context.get(&token).cloned().unwrap_or_else(|| {
                        if token.is_empty() {
                            String::new()
                        } else {
                            "—".to_string()
                        }
                    });
                    out.push_str(&value);
                } else {
                    out.push('{');
                    out.push_str(&token);
                }
            } else {
                out.push(ch);
            }
        }
        sanitize_plain(&out)
    }

    fn render_headline_template(
        &self,
        id: &str,
        fallback: &str,
        context: &BTreeMap<String, String>,
    ) -> String {
        let template = self
            .world_events
            .content
            .news
            .headline_templates
            .iter()
            .find(|template| template.id == id)
            .map_or(fallback, |template| template.template.as_str());
        Self::render_placeholders(template, context)
    }

    fn render_wire_by_channel(
        &self,
        channel: &str,
        trigger: &str,
        fallback: &str,
        context: &BTreeMap<String, String>,
    ) -> String {
        let template = self
            .world_events
            .content
            .render_wire_template(trigger, channel)
            .unwrap_or(fallback);
        Self::render_placeholders(template, context)
    }
}

impl World {
    /// Generates a deterministic morning summary (helper for tests and daily
    /// newsroom generation).
    pub fn ensure_daily_headline_for_test(&mut self, now_ms: i64) {
        self.on_day_boundary(now_ms);
    }

    /// Returns the template context for a scalar event effect (useful for
    /// placeholders in tests).
    #[must_use]
    pub fn event_param_summary(event: &WorldEvent) -> BTreeMap<String, String> {
        let mut ctx = BTreeMap::new();
        ctx.insert("event".to_string(), event.name.clone());
        ctx.insert("summary".to_string(), event.summary.clone());
        if let Some(discount) = param_i64(&event.params, "discount_range_bps") {
            ctx.insert("discount".to_string(), discount.to_string());
        }
        for category in param_string_list(&event.params, "categories") {
            ctx.entry("category".to_string()).or_insert(category);
        }
        if let Some(Value::String(theme)) = event.params.get("theme") {
            ctx.insert("theme".to_string(), theme.clone());
        }
        ctx
    }
}

pub(super) fn leak_serial(id: &str) -> u64 {
    id.rsplit('_')
        .next()
        .and_then(|part| part.parse::<u64>().ok())
        .unwrap_or(0)
}

pub(super) fn tier_credibility_bps(tier: &str, weight_bps: i64) -> i64 {
    // Higher confidence tiers get higher credibility; weight provides the
    // deterministic per-tier anchor within a bounded band.
    let base = match tier {
        "high" => 8_500,
        "medium" => 6_000,
        "low" => 3_500,
        _ => 1_500,
    };
    let jitter = weight_bps.rem_euclid(10) * 10;
    (base + jitter).clamp(0, 10_000)
}
