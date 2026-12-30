//! Daily newsroom headlines with real numbers.

use super::super::calendar::world_week_number;
use super::super::news::{format_index_micros, format_pct_bps};
use super::super::state::IndexSummary;
use super::{ArticleDraft, BTreeMap, World, format_usd, sanitize_plain};
use crate::items::provenance::actor_handle;
use crate::market::{OrderSide, SkuMarketState};
use crate::progression::time::{DAY_MS, week_index};

struct DailyMoverScan {
    top: Option<(i64, String)>,
    movers: Vec<(i64, String)>,
}

fn daily_whale_top<'a>(
    entries: impl IntoIterator<Item = &'a crate::tape::TapeEntry>,
    cutoff: i64,
) -> Option<&'a crate::tape::TapeEntry> {
    let mut top: Option<&'a crate::tape::TapeEntry> = None;
    for entry in entries {
        if !entry.big_print || entry.world_time_ms < cutoff {
            continue;
        }
        let better = top.is_none_or(|best| {
            entry.gross_cents > best.gross_cents
                || (entry.gross_cents == best.gross_cents && entry.id < best.id)
        });
        if better {
            top = Some(entry);
        }
    }
    top
}

fn daily_change_bps(state: &SkuMarketState, day_cutoff: i64) -> Option<i64> {
    let previous = state
        .daily_candles
        .iter()
        .rev()
        .find(|candle| candle.start_ms < day_cutoff)
        .map_or(state.seed_price_cents.max(1), |candle| {
            candle.close_cents.max(1)
        });
    if previous <= 0 {
        return None;
    }
    Some(crate::valuation::mul_div_sat(
        state.fvm_cents.saturating_sub(previous),
        10_000,
        previous,
    ))
}

impl World {
    fn scan_daily_movers(&self, now_ms: i64) -> DailyMoverScan {
        let day_cutoff = now_ms.saturating_sub(DAY_MS);
        let mut top: Option<(i64, String)> = None;
        let mut movers: Vec<(i64, String)> = Vec::new();
        for (sku, state) in &self.market.skus {
            let Some(change) = daily_change_bps(state, day_cutoff) else {
                continue;
            };
            if top.as_ref().is_none_or(|(best, best_sku)| {
                change.abs() > best.abs() || (change.abs() == best.abs() && *sku < *best_sku)
            }) {
                top = Some((change, sku.clone()));
            }
            if change.abs() >= 100 {
                movers.push((change, sku.clone()));
            }
        }
        movers.sort_by(|a, b| b.0.abs().cmp(&a.0.abs()).then_with(|| a.1.cmp(&b.1)));
        DailyMoverScan { top, movers }
    }

    /// Daily newsroom refresh: market pulse, movers, calendar, promo, rumor
    /// mill and whale-watch summaries with real numbers.
    #[allow(clippy::too_many_lines)]
    pub fn news_on_day_boundary(&mut self, now_ms: i64) {
        let summary = self.market_index_summary(now_ms);
        let scan = self.scan_daily_movers(now_ms);
        let mut ctx = BTreeMap::new();
        ctx.insert("regime".to_string(), summary.regime.clone());
        ctx.insert(
            "trigger".to_string(),
            format!(
                "a {} 24h move across the V730 basket",
                format_pct_bps(summary.change_24h_bps)
            ),
        );
        let headline = self.render_headline_template(
            "head_regime",
            "Market regime shifts to {regime} after {trigger}.",
            &ctx,
        );
        let pulse_lead = format!(
            "The V730 index stands at {} ({}) with 24h volume of {}.",
            format_index_micros(summary.index_value_micros),
            format_pct_bps(summary.change_24h_bps),
            format_usd(summary.volume_gross_cents)
        );
        let pulse_body = format!(
            "Market regime: {}. Newsroom tone: {}. 24h change {}; 7d change {}; breadth {} of tracked SKUs at or above seed. Total public tape volume in the last 24h was {}.",
            summary.regime,
            self.sim_news_tone(),
            format_pct_bps(summary.change_24h_bps),
            format_pct_bps(summary.change_7d_bps),
            format_pct_bps(summary.breadth_bps),
            format_usd(summary.volume_gross_cents)
        );
        let _ = self.insert_news_article(
            ArticleDraft {
                category: "market".to_string(),
                channel: "newsroom_headlines".to_string(),
                section: Some("market_pulse".to_string()),
                headline,
                lead: pulse_lead,
                body: pulse_body,
                author_desk: "desk_market".to_string(),
                ..ArticleDraft::default()
            },
            now_ms,
        );
        self.publish_mover_articles(now_ms, scan.movers);
        self.publish_promo_article(now_ms);
        self.publish_calendar_article(now_ms);
        let _ = self.publish_rumor(None, now_ms);
        self.publish_daily_whale_watch(now_ms);
        self.record_daily_recap_with(now_ms, &summary, scan.top.as_ref());
    }

    /// Builds/updates the bounded daily market recap card for the current game
    /// day (exposed through `/api/calendar`, the Newsroom and Offline Report).
    pub fn record_daily_recap(&mut self, now_ms: i64) {
        let summary = self.market_index_summary(now_ms);
        let scan = self.scan_daily_movers(now_ms);
        self.record_daily_recap_with(now_ms, &summary, scan.top.as_ref());
    }

    #[allow(clippy::too_many_lines)]
    fn record_daily_recap_with(
        &mut self,
        now_ms: i64,
        summary: &IndexSummary,
        top: Option<&(i64, String)>,
    ) {
        use super::super::state::MAX_DAILY_RECAPS;
        let day = crate::progression::time::day_index(now_ms);
        let mut active_events: Vec<String> = self
            .world_events
            .events
            .iter()
            .filter(|event| event.is_active(now_ms))
            .map(|event| event.name.clone())
            .collect();
        active_events.sort();
        active_events.dedup();
        let mut active_boom_kinds: Vec<String> = self
            .world_events
            .active_booms
            .iter()
            .filter(|boom| boom.is_active_at(now_ms))
            .map(|boom| boom.kind.clone())
            .collect();
        active_boom_kinds.sort();
        active_boom_kinds.dedup();
        let top_sku = top.map(|(_, sku)| sku.clone());
        let top_change = top.map_or(0, |(change, _)| *change);
        let mover_label = top_sku.as_deref().map_or_else(
            || "the basket".to_string(),
            |sku| self.item_display_name(sku),
        );
        let mut recap_ctx = BTreeMap::new();
        recap_ctx.insert("regime".to_string(), summary.regime.clone());
        recap_ctx.insert("item".to_string(), mover_label.clone());
        recap_ctx.insert("day".to_string(), day.to_string());
        let recap_headline = self.render_headline_template(
            "head_vault_today",
            "Daily Vault recap: {regime} tape with {item} leading.",
            &recap_ctx,
        );
        let mover_suffix = if top_sku.is_some() {
            format!("; top mover at {}.", format_pct_bps(top_change))
        } else {
            ".".to_string()
        };
        let headline = format!(
            "Day {day}: {recap_headline} V730 {} ({}), {} volume{mover_suffix}",
            format_index_micros(summary.index_value_micros),
            format_pct_bps(summary.change_24h_bps),
            format_usd(summary.volume_gross_cents)
        );
        let recap = super::super::state::DailyRecap {
            day_index: day,
            world_time_ms: now_ms,
            regime: summary.regime.clone(),
            index_value_micros: summary.index_value_micros,
            change_24h_bps: summary.change_24h_bps,
            volume_gross_cents: summary.volume_gross_cents,
            active_events,
            active_boom_kinds,
            top_mover_sku: top_sku,
            top_mover_name: top.map(|(_, sku)| self.item_display_name(sku)),
            top_mover_change_bps: top_change,
            headline: sanitize_plain(&headline),
        };
        if let Some(existing) = self
            .world_events
            .daily_recaps
            .iter_mut()
            .find(|item| item.day_index == day)
        {
            *existing = recap;
        } else {
            self.world_events.daily_recaps.push(recap);
        }
        self.world_events
            .daily_recaps
            .sort_by_key(|item| item.day_index);
        while self.world_events.daily_recaps.len() > MAX_DAILY_RECAPS {
            self.world_events.daily_recaps.remove(0);
        }
    }

    /// Returns bounded daily recap cards (oldest first).
    #[must_use]
    pub fn daily_recaps(&self) -> Vec<super::super::state::DailyRecap> {
        self.world_events.daily_recaps.clone()
    }

    #[allow(clippy::too_many_lines)]
    fn publish_mover_articles(&mut self, now_ms: i64, movers: Vec<(i64, String)>) {
        for (idx, (change, sku)) in movers.into_iter().take(2).enumerate() {
            let item = self.item_display_name(&sku);
            let active_kind = self
                .world_events
                .events
                .iter()
                .find(|event| event.is_active(now_ms))
                .map(|event| event.name.clone());
            let context = active_kind.unwrap_or_else(|| {
                if change >= 0 {
                    "steady demand".to_string()
                } else {
                    "profit taking".to_string()
                }
            });
            let mut ctx = BTreeMap::new();
            ctx.insert("item".to_string(), item.clone());
            ctx.insert("pct".to_string(), format_pct_bps(change.abs()));
            ctx.insert("context".to_string(), context.clone());
            let (template_id, fallback) = if change >= 0 {
                ("head_move_up", "{item} jumps {pct} after {context}.")
            } else {
                ("head_move_down", "{item} slides {pct} as {context}.")
            };
            let headline = self.render_headline_template(template_id, fallback, &ctx);
            let fvm = self.sku_fvm_cents(&sku);
            let body = format!(
                "{} moved {} over the last 24 game hours to an FVM of {}. Context: {}. The move is measured against the simulated reference basket and recent tape prints.",
                item,
                format_pct_bps(change),
                format_usd(fvm),
                context
            );
            let _ = self.insert_news_article(
                ArticleDraft {
                    category: "market".to_string(),
                    channel: "newsroom_headlines".to_string(),
                    section: Some("movers".to_string()),
                    headline,
                    lead: body.clone(),
                    body,
                    author_desk: "desk_market".to_string(),
                    related_skus: vec![sku],
                    ..ArticleDraft::default()
                },
                now_ms + i64::try_from(idx).unwrap_or(0),
            );
        }
    }

    fn publish_promo_article(&mut self, now_ms: i64) {
        let promos = self.vault_active_promo_views();
        let Some(promo) = promos.first() else {
            return;
        };
        let item = self.item_display_name(&promo.sku);
        let mut ctx = BTreeMap::new();
        ctx.insert("item".to_string(), item.clone());
        ctx.insert(
            "discount".to_string(),
            format_pct_bps(i64::try_from(promo.discount_bps).unwrap_or(0)),
        );
        ctx.insert("stock".to_string(), promo.remaining_qty.to_string());
        let headline = self.render_headline_template(
            "head_promo",
            "In the Vault: {item} at {discount} off Steam Price, {stock} left.",
            &ctx,
        );
        let lead = format!(
            "{item} is on a clearance promotion at {} off reference with {} units remaining.",
            format_pct_bps(i64::try_from(promo.discount_bps).unwrap_or(0)),
            promo.remaining_qty
        );
        let body = format!(
            "{lead} The promotion runs until game time {} and cannot be arbitraged against the VAULT730 buyback guard.",
            super::super::calendar::format_time_ms(promo.end_at_ms)
        );
        let _ = self.insert_news_article(
            ArticleDraft {
                category: "vault".to_string(),
                channel: "newsroom_headlines".to_string(),
                section: Some("in_the_vault".to_string()),
                headline,
                lead,
                body,
                author_desk: "desk_vault".to_string(),
                related_skus: vec![promo.sku.clone()],
                ..ArticleDraft::default()
            },
            now_ms,
        );
    }

    fn publish_calendar_article(&mut self, now_ms: i64) {
        let upcoming = self.known_world_events(now_ms);
        let next = upcoming
            .iter()
            .find(|event| !event.active)
            .or_else(|| upcoming.iter().find(|event| event.active));
        let Some(event) = next else {
            return;
        };
        let mut ctx = BTreeMap::new();
        ctx.insert("event".to_string(), event.name.clone());
        ctx.insert(
            "when".to_string(),
            super::super::calendar::format_time_ms(event.starts_at_ms),
        );
        ctx.insert("summary".to_string(), event.description.clone());
        let headline =
            self.render_headline_template("head_event", "{event} begins {when}: {summary}", &ctx);
        let lead = format!(
            "{} {} {} Scheduled world event: {}.",
            event.name,
            if event.active {
                "is active now."
            } else {
                "is next on the world calendar."
            },
            event.description,
            event.name
        );
        let body = format!(
            "{lead} It starts at game time {} and ends at {}. Exact times and countdowns are available in the Calendar.",
            super::super::calendar::format_time_ms(event.starts_at_ms),
            super::super::calendar::format_time_ms(event.ends_at_ms)
        );
        let _ = self.insert_news_article(
            ArticleDraft {
                category: "updates".to_string(),
                channel: "newsroom_headlines".to_string(),
                section: Some("calendar".to_string()),
                headline,
                lead,
                body,
                author_desk: "desk_vault".to_string(),
                ..ArticleDraft::default()
            },
            now_ms + 1,
        );
    }

    #[allow(clippy::too_many_lines)]
    fn publish_daily_whale_watch(&mut self, now_ms: i64) {
        let cutoff = now_ms.saturating_sub(DAY_MS);
        let Some(top) = daily_whale_top(self.tape.entries.iter(), cutoff) else {
            return;
        };
        let handle = match top.side {
            Some(OrderSide::Sell) => actor_handle(self, &top.seller_id),
            _ => actor_handle(self, &top.buyer_id),
        };
        let item = self.item_display_name(&top.sku);
        let pct = crate::valuation::mul_div_sat(
            i64::try_from(top.qty.min(10_000)).unwrap_or(10_000),
            100,
            1,
        )
        .clamp(1, 100);
        let mut ctx = BTreeMap::new();
        ctx.insert("handle".to_string(), handle.clone());
        ctx.insert("pct".to_string(), format_pct_bps(pct));
        ctx.insert("item".to_string(), item.clone());
        let headline = self.render_headline_template(
            "head_whale",
            "Whale Watch: {handle} absorbed {pct} of tracked float in {item}.",
            &ctx,
        );
        let lead = format!(
            "The largest public print of the day was {} x {} for {}.",
            top.qty,
            item,
            format_usd(top.gross_cents)
        );
        let body = format!(
            "{lead} Buyer {}, seller {}, venue {}. Watch public float concentration and further prints on the Global Tape.",
            actor_handle(self, &top.buyer_id),
            actor_handle(self, &top.seller_id),
            top.venue.as_str()
        );
        let _ = self.insert_news_article(
            ArticleDraft {
                category: "whale_watch".to_string(),
                channel: "newsroom_headlines".to_string(),
                section: Some("whale_watch".to_string()),
                headline,
                lead,
                body,
                author_desk: "desk_market".to_string(),
                related_skus: vec![top.sku.clone()],
                ..ArticleDraft::default()
            },
            now_ms + 2,
        );
    }

    /// Weekly wrap headline inserted on week boundary (in addition to the
    /// Gazette issue).
    pub fn news_on_week_boundary(&mut self, now_ms: i64) {
        let summary = self.market_index_summary(now_ms);
        let week = week_index(now_ms.saturating_sub(1));
        let issue_number = world_week_number(&self.world_events, week);
        let headline = format!(
            "The Vault Gazette issue #{issue_number} is out: V730 at {} ({} on the week).",
            format_index_micros(summary.index_value_micros),
            format_pct_bps(summary.change_7d_bps)
        );
        let lead = format!(
            "The weekly edition covers the biggest prints, league tables, armory review and rumor verdicts for week {issue_number}."
        );
        let body = format!(
            "{lead} The V730 index closed at {} with breadth {} and 24h public tape volume {}.",
            format_index_micros(summary.index_value_micros),
            format_pct_bps(summary.breadth_bps),
            format_usd(summary.volume_gross_cents)
        );
        let _ = self.insert_news_article(
            ArticleDraft {
                category: "updates".to_string(),
                channel: "newsroom_headlines".to_string(),
                section: Some("weekly_wrap".to_string()),
                headline,
                lead,
                body,
                author_desk: "desk_vault".to_string(),
                ..ArticleDraft::default()
            },
            now_ms,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tape_entry(
        id: u64,
        world_time_ms: i64,
        gross_cents: i64,
        big_print: bool,
    ) -> crate::tape::TapeEntry {
        crate::tape::TapeEntry {
            id,
            world_time_ms,
            revision: 0,
            sku: format!("sku-{id}"),
            qty: 1,
            unit_price_cents: gross_cents,
            gross_cents,
            venue: domain::enums::Venue::Market,
            buyer_id: format!("buyer-{id}"),
            buyer_label: None,
            seller_id: format!("seller-{id}"),
            seller_label: None,
            side: None,
            trade_id: None,
            order_id: None,
            maker_order_id: None,
            related_ids: Vec::new(),
            big_print,
            fee_cents: 0,
        }
    }

    fn legacy_daily_whale_top(
        entries: &[crate::tape::TapeEntry],
        cutoff: i64,
    ) -> Option<&crate::tape::TapeEntry> {
        let mut big: Vec<&crate::tape::TapeEntry> = entries
            .iter()
            .filter(|entry| entry.big_print && entry.world_time_ms >= cutoff)
            .collect();
        big.sort_by(|a, b| {
            b.gross_cents
                .cmp(&a.gross_cents)
                .then_with(|| a.id.cmp(&b.id))
        });
        big.first().copied()
    }

    #[test]
    fn daily_whale_top_matches_legacy_sort_and_tie_break() {
        let cutoff = 1_000;
        let entries = vec![
            tape_entry(5, 1_000, 50_000, true),
            tape_entry(3, 1_200, 50_000, true),
            tape_entry(9, 500, 99_000, true),
            tape_entry(2, 1_500, 80_000, false),
            tape_entry(7, 1_500, 60_000, true),
            tape_entry(4, 1_000, 70_000, true),
        ];
        assert_eq!(
            daily_whale_top(entries.iter(), cutoff),
            legacy_daily_whale_top(&entries, cutoff)
        );
        assert_eq!(
            daily_whale_top(entries.iter(), cutoff).map(|entry| entry.id),
            Some(4)
        );
        assert_eq!(
            daily_whale_top(entries[..4].iter(), cutoff),
            legacy_daily_whale_top(&entries[..4], cutoff)
        );
        assert!(daily_whale_top(entries[2..4].iter(), cutoff).is_none());
        assert!(daily_whale_top(std::iter::empty::<&crate::tape::TapeEntry>(), cutoff).is_none());
    }
}
