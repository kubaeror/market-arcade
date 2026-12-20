//! Weekly The Vault Gazette issue builder and archive. Pure building is used
//! for on-demand current-week reads (never mutating on GET); week-boundary
//! generation persists the issue and applies Featured provenance hooks.

use std::collections::BTreeMap;

use domain::rng::splitmix64;

use super::calendar::world_week_number;
use super::news::{format_index_micros, format_pct_bps, format_usd, sanitize_plain};
use super::state::{
    GazetteArmoryReview, GazetteFirmReport, GazetteFlipRow, GazetteIssue, GazetteLeakRow,
    GazettePrintRow, GazetteRumorVerdict, KnownEventView,
};
use crate::progression::time::{DAY_MS, WEEK_DAYS};
use crate::world::World;

mod archive;

const WEEK_MS: i64 = DAY_MS * WEEK_DAYS;

impl World {
    /// Builds a Gazette issue view for `reported_week` without mutating any
    /// state (safe for GET reads and deterministic tests).
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn build_gazette_issue(&self, reported_week: u64, now_ms: i64) -> GazetteIssue {
        let issue_number = world_week_number(&self.world_events, reported_week);
        let week_start_ms = i64::try_from(reported_week)
            .unwrap_or(i64::MAX)
            .saturating_mul(WEEK_MS);
        let week_end_ms = week_start_ms.saturating_add(WEEK_MS);
        let window_end = if now_ms < week_end_ms {
            now_ms.max(week_start_ms)
        } else {
            week_end_ms
        };
        let in_window =
            |at_ms: i64| at_ms >= week_start_ms && at_ms < window_end.max(week_start_ms + 1);
        let mut top_headlines: Vec<super::state::NewsArticle> = self
            .world_events
            .articles
            .iter()
            .filter(|article| {
                (article.channel == "newsroom_headlines" || article.channel == "gazette")
                    && in_window(article.world_time_ms)
            })
            .cloned()
            .collect();
        top_headlines.sort_by(|a, b| {
            b.world_time_ms
                .cmp(&a.world_time_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        top_headlines.truncate(6);
        let index_summary = self.market_index_summary(window_end);
        let mut prints: Vec<&crate::tape::TapeEntry> = self
            .tape
            .entries
            .iter()
            .filter(|entry| in_window(entry.world_time_ms))
            .collect();
        prints.sort_by(|a, b| {
            b.gross_cents
                .cmp(&a.gross_cents)
                .then_with(|| a.id.cmp(&b.id))
        });
        let top_prints: Vec<GazettePrintRow> = prints
            .iter()
            .take(8)
            .map(|entry| GazettePrintRow {
                tape_id: entry.id,
                sku: entry.sku.clone(),
                item_name: self.item_display_name(&entry.sku),
                qty: entry.qty,
                unit_price_cents: entry.unit_price_cents,
                gross_cents: entry.gross_cents,
                venue: entry.venue.as_str().to_string(),
                buyer: crate::items::provenance::actor_handle(self, &entry.buyer_id),
                seller: crate::items::provenance::actor_handle(self, &entry.seller_id),
                world_time_ms: entry.world_time_ms,
            })
            .collect();
        let top_flips = self.compute_top_flips(&prints, 8);
        let league_tables = self.league_gazette_tables(reported_week, window_end);
        let obituaries = self
            .world_events
            .obituaries
            .iter()
            .filter(|obituary| in_window(obituary.closed_at_ms))
            .cloned()
            .collect();
        let rotation_view = self.armory_rotation_view();
        let armory_review = GazetteArmoryReview {
            rotation_index: rotation_view.rotation_index,
            theme: rotation_view.theme.clone(),
            passes_bought_total: self.progression.armory.total_passes_bought,
            redemptions_total: self.progression.armory.total_redemptions,
            credits_spent_total: self.progression.armory.total_credits_spent,
            summary: format!(
                "Rotation #{} ({}) remains live with {} passes bought and {} redemptions totaling {} credits spent across the world.",
                rotation_view.rotation_index,
                rotation_view.theme,
                self.progression.armory.total_passes_bought,
                self.progression.armory.total_redemptions,
                self.progression.armory.total_credits_spent
            ),
        };
        let rumor_verdicts: Vec<GazetteRumorVerdict> = self
            .world_events
            .rumors
            .iter()
            .filter(|rumor| rumor.resolved_at_ms.is_some_and(&in_window))
            .map(|rumor| GazetteRumorVerdict {
                rumor_id: rumor.id.clone(),
                topic: rumor.topic.clone(),
                headline: rumor.headline.clone(),
                credibility: rumor.credibility_tier.clone(),
                verdict: rumor.status.clone(),
                resolved_at_ms: rumor.resolved_at_ms,
            })
            .collect();
        let analyst_desk = self.analyst_gazette_desk(window_end);
        let rival_watch = self.rivals_gazette_rows(window_end);
        let firm_reports = self.gazette_firm_reports(reported_week);
        let quiet_leaks: Vec<GazetteLeakRow> = self
            .quiet
            .leaks
            .iter()
            .filter(|leak| in_window(leak.at_ms))
            .map(|leak| GazetteLeakRow {
                tier: match leak.tier {
                    crate::quiet::QuietLeakTier::Rumor => "rumor".to_string(),
                    crate::quiet::QuietLeakTier::WhaleWatch => "whale_watch".to_string(),
                    crate::quiet::QuietLeakTier::Expose => "expose".to_string(),
                },
                headline: leak.headline.clone(),
                sku: leak.sku.clone(),
                qty: leak.qty,
                value_cents: leak.value_cents,
                credibility_bps: leak.tier.credibility_bps(),
                at_ms: leak.at_ms,
            })
            .collect();
        let upcoming_window = window_end.max(now_ms);
        let mut upcoming: Vec<KnownEventView> = self
            .known_world_events(upcoming_window)
            .into_iter()
            .filter(|event| !event.active)
            .collect();
        upcoming.sort_by_key(|event| event.starts_at_ms);
        upcoming.truncate(6);
        let featured_candidates =
            self.gazette_featured_candidates(top_prints.as_slice(), week_start_ms, window_end);
        let cover_article = top_headlines.first();
        let cover_headline = cover_article.map_or_else(
            || {
                format!(
                    "The Vault Gazette issue #{issue_number}: V730 at {:.2} ({})",
                    format_index_micros(index_summary.index_value_micros),
                    format_pct_bps(index_summary.change_7d_bps)
                )
            },
            |article| article.headline.clone(),
        );
        let cover_lead = cover_article.map_or_else(
            || {
                format!(
                    "Weekly edition covering week {issue_number}: V730 index at {:.2}, 24h volume {}.",
                    format_index_micros(index_summary.index_value_micros),
                    format_usd(index_summary.volume_gross_cents)
                )
            },
            |article| article.lead.clone(),
        );
        let biggest_print = top_prints.first();
        let cover_body = format!(
            "{} Week {issue_number} closed with the V730 index at {:.2} ({}) on 24h public volume of {}. Top headline: {}. Largest print: {}. League tables, armory review, rival watch and firm reports inside.",
            cover_lead,
            format_index_micros(index_summary.index_value_micros),
            format_pct_bps(index_summary.change_7d_bps),
            format_usd(index_summary.volume_gross_cents),
            cover_headline,
            biggest_print.map_or_else(
                || "no large prints".to_string(),
                |print| format!(
                    "{} x {} for {}",
                    print.qty,
                    print.item_name,
                    format_usd(print.gross_cents)
                )
            )
        );
        let sections = self
            .world_events
            .content
            .news
            .gazette_sections
            .iter()
            .map(|section| section.id.clone())
            .collect();
        GazetteIssue {
            issue_number,
            reported_week_index: reported_week,
            week_start_ms,
            week_end_ms,
            published_at_ms: window_end,
            title: "The Vault Gazette".to_string(),
            cover_headline: sanitize_plain(&cover_headline),
            cover_lead: sanitize_plain(&cover_lead),
            cover_body: sanitize_plain(&cover_body),
            cover_sku: biggest_print.map(|row| row.sku.clone()),
            top_headlines: top_headlines.clone(),
            index_summary,
            top_prints,
            top_flips,
            league_tables,
            obituaries,
            armory_review,
            rumor_verdicts,
            analyst_desk,
            rival_watch,
            firm_reports,
            quiet_leaks,
            upcoming,
            articles: top_headlines,
            featured_items: featured_candidates,
            sections,
        }
    }

    fn compute_top_flips(
        &self,
        prints: &[&crate::tape::TapeEntry],
        limit: usize,
    ) -> Vec<GazetteFlipRow> {
        #[derive(Default, Clone, Copy)]
        struct Agg {
            buy_qty: u64,
            buy_cost: i64,
            sell_qty: u64,
            sell_proceeds: i64,
        }
        let mut agg: BTreeMap<(String, String), Agg> = BTreeMap::new();
        for entry in prints {
            if entry.venue == domain::enums::Venue::Liquidation {
                // Liquidation buys are still buy-side public outflow for buyer.
            }
            let buy = agg
                .entry((entry.buyer_id.clone(), entry.sku.clone()))
                .or_default();
            buy.buy_qty = buy.buy_qty.saturating_add(entry.qty);
            buy.buy_cost = buy.buy_cost.saturating_add(entry.gross_cents);
            let sell_entry = agg
                .entry((entry.seller_id.clone(), entry.sku.clone()))
                .or_default();
            sell_entry.sell_qty = sell_entry.sell_qty.saturating_add(entry.qty);
            sell_entry.sell_proceeds = sell_entry.sell_proceeds.saturating_add(entry.gross_cents);
        }
        let mut rows: Vec<GazetteFlipRow> = agg
            .into_iter()
            .filter_map(|((actor, sku), value)| {
                let qty = value.buy_qty.min(value.sell_qty);
                if qty == 0 {
                    return None;
                }
                let buy_price = value.buy_cost / i64::try_from(value.buy_qty.max(1)).unwrap_or(1);
                let sell_price =
                    value.sell_proceeds / i64::try_from(value.sell_qty.max(1)).unwrap_or(1);
                let profit = sell_price
                    .saturating_sub(buy_price)
                    .saturating_mul(i64::try_from(qty).unwrap_or(1));
                if profit <= 0 {
                    return None;
                }
                Some(GazetteFlipRow {
                    handle: crate::items::provenance::actor_handle(self, &actor),
                    sku: sku.clone(),
                    item_name: self.item_display_name(&sku),
                    qty,
                    buy_price_cents: buy_price,
                    sell_price_cents: sell_price,
                    profit_cents: profit,
                })
            })
            .collect();
        rows.sort_by(|a, b| {
            b.profit_cents
                .cmp(&a.profit_cents)
                .then_with(|| a.handle.cmp(&b.handle))
                .then_with(|| a.sku.cmp(&b.sku))
        });
        rows.truncate(limit);
        rows
    }

    fn gazette_featured_candidates(
        &self,
        top_prints: &[GazettePrintRow],
        week_start_ms: i64,
        window_end: i64,
    ) -> Vec<String> {
        let mut candidates = Vec::new();
        // Record sales: find a provenance-eligible instance of the printed SKU
        // owned by the buyer (no private watchlist/quiet data involved).
        for row in top_prints {
            if candidates.len() >= 3 {
                break;
            }
            if self.catalog.sku(&row.sku).is_none() {
                continue;
            }
            let buyer_id = self
                .tape
                .entries
                .iter()
                .find(|entry| entry.id == row.tape_id)
                .map(|entry| entry.buyer_id.clone());
            let Some(buyer_id) = buyer_id else {
                continue;
            };
            let found = self
                .inventory
                .instances
                .values()
                .filter(|instance| {
                    instance.owner_id == buyer_id
                        && instance.sku == row.sku
                        && self.sku_is_provenance_eligible(&instance.sku)
                })
                .map(|instance| instance.id.clone())
                .min();
            if let Some(id) = found
                && !candidates.contains(&id)
            {
                candidates.push(id);
            }
        }
        // Auction wins settled this week.
        for lot in self.lots.lots.values() {
            if candidates.len() >= 3 {
                break;
            }
            if lot.kind != crate::lots::LotKind::CollectorAuction {
                continue;
            }
            let Some(settlement) = &lot.settlement else {
                continue;
            };
            if settlement.at_ms < week_start_ms
                || settlement.at_ms >= window_end.max(week_start_ms + 1)
            {
                continue;
            }
            for allocation in &settlement.allocations {
                if let Some(instance_id) = &allocation.instance_id
                    && self.inventory.instances.contains_key(instance_id)
                    && !candidates.contains(instance_id)
                {
                    candidates.push(instance_id.clone());
                    if candidates.len() >= 3 {
                        break;
                    }
                }
            }
        }
        candidates
    }

    fn gazette_firm_reports(&self, reported_week: u64) -> Vec<GazetteFirmReport> {
        let stored: Vec<GazetteFirmReport> = self
            .world_events
            .firm_reports
            .iter()
            .filter(|report| report.week_index == reported_week)
            .take(8)
            .map(|report| GazetteFirmReport {
                firm_id: report.firm_id.clone(),
                firm_name: report.firm_name.clone(),
                title: report.title.clone(),
                body: report.body.clone(),
                net_worth_change_cents: report.net_worth_change_cents,
                realized_pnl_cents: report.realized_pnl_cents,
                unrealized_pnl_cents: report.unrealized_pnl_cents,
                top_positions: report.top_positions.clone(),
                outlook: report.outlook.clone(),
            })
            .collect();
        if !stored.is_empty() || self.leagues.content.firms.is_empty() {
            return stored;
        }
        let mut firms: Vec<&super::content::FirmProfile> =
            self.leagues.content.firms.iter().collect();
        firms.sort_by(|a, b| a.id.cmp(&b.id));
        let mut out = Vec::new();
        let start = usize::try_from(splitmix64(self.seed ^ reported_week) % firms.len() as u64)
            .unwrap_or(0);
        for idx in 0..firms.len().min(3) {
            let firm = firms[(start + idx) % firms.len()];
            let category = firm
                .home_categories
                .first()
                .cloned()
                .unwrap_or_else(|| "skins".to_string());
            let tone = self
                .leagues
                .content
                .voices
                .get("market_wire")
                .and_then(|lines| lines.get(idx % lines.len()))
                .map_or_else(
                    || format!("{} stays focused on {category}.", firm.name),
                    |line| {
                        let mut ctx = BTreeMap::new();
                        ctx.insert("author".to_string(), firm.name.clone());
                        ctx.insert("comment".to_string(), firm.tagline.clone());
                        ctx.insert("item".to_string(), category.clone());
                        ctx.insert("qty".to_string(), "0".to_string());
                        ctx.insert("price".to_string(), "$0.00".to_string());
                        ctx.insert("handle".to_string(), firm.name.clone());
                        ctx.insert("pct".to_string(), "0.0%".to_string());
                        Self::render_placeholders(line, &ctx)
                    },
                );
            out.push(GazetteFirmReport {
                firm_id: firm.id.clone(),
                firm_name: firm.name.clone(),
                title: format!("{} weekly report", firm.name),
                body: format!(
                    "{} {} Strategy: {}",
                    firm.bio,
                    tone,
                    if firm.tagline.is_empty() {
                        format!(
                            "{}, holding {} exposure steady.",
                            firm.risk_profile, category
                        )
                    } else {
                        firm.tagline.clone()
                    }
                ),
                net_worth_change_cents: 0,
                realized_pnl_cents: 0,
                unrealized_pnl_cents: 0,
                top_positions: firm.home_categories.clone(),
                outlook: firm.tagline.clone(),
            });
        }
        out
    }
}
