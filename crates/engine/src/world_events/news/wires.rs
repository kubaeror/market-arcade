//! Wire feeds: captured events, `QuietLeak` consumption and armory/MIB synthesis.

use super::super::state::RumorRecord;
use super::super::state::{MAX_WIRE_ENTRIES, PendingWireEvent, WireEntry};
use super::{
    ArticleDraft, BTreeMap, World, format_pct_bps, format_usd, leak_serial, sanitize_plain,
};
use crate::items::provenance::actor_handle;

impl World {
    /// Queues a captured unboxing event for the next tick's Unboxing Wire.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub fn record_unboxing_wire_event(
        &mut self,
        opener_id: &str,
        container_sku: &str,
        opened_qty: u64,
        best_item_sku: Option<&str>,
        best_value_cents: i64,
        big_pull: bool,
    ) {
        let mut context = BTreeMap::new();
        context.insert("handle".to_string(), actor_handle(self, opener_id));
        context.insert(
            "container".to_string(),
            self.item_display_name(container_sku),
        );
        context.insert(
            "item".to_string(),
            best_item_sku.map_or_else(
                || self.item_display_name(container_sku),
                |sku| self.item_display_name(sku),
            ),
        );
        context.insert("value".to_string(), format_usd(best_value_cents));
        context.insert("count".to_string(), opened_qty.to_string());
        context.insert(
            "rarity".to_string(),
            best_item_sku
                .and_then(|sku| self.catalog.sku(sku))
                .map_or_else(|| "rare".to_string(), |meta| meta.rarity.clone()),
        );
        let (trigger, fallback) = if opened_qty > 1 && !big_pull {
            (
                "container_open_batch",
                "{handle} opened {count} {container}s; best pull {item}.",
            )
        } else {
            (
                "container_open",
                "{handle} unboxed {item} from {container} — valued at {value}.",
            )
        };
        let _ = self.render_wire_by_channel("unboxing_wire", trigger, fallback, &context);
        let pending = PendingWireEvent {
            trigger: trigger.to_string(),
            channel: "unboxing_wire".to_string(),
            context,
            related_skus: best_item_sku
                .map(|sku| vec![sku.to_string()])
                .unwrap_or_default(),
        };
        self.world_events.next_pending_wire_serial =
            self.world_events.next_pending_wire_serial.saturating_add(1);
        self.world_events.pending_wire_events.push(pending);
        if self.world_events.pending_wire_events.len()
            > super::super::state::MAX_PENDING_WIRE_EVENTS
        {
            let overflow = self.world_events.pending_wire_events.len()
                - super::super::state::MAX_PENDING_WIRE_EVENTS;
            self.world_events.pending_wire_events.drain(0..overflow);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn push_wire(
        &mut self,
        channel: &str,
        trigger: &str,
        headline: &str,
        body: &str,
        author_desk: &str,
        related_skus: Vec<String>,
        event_id: Option<String>,
        featured_items: Vec<String>,
        now_ms: i64,
    ) -> WireEntry {
        let serial = self.world_events.next_wire_serial;
        self.world_events.next_wire_serial = serial.saturating_add(1);
        let (author, _, _) = self.news_author(author_desk);
        let entry = WireEntry {
            id: serial,
            channel: channel.to_string(),
            headline: sanitize_plain(headline).chars().take(160).collect(),
            body: sanitize_plain(body).chars().take(600).collect(),
            author: sanitize_plain(&author),
            world_time_ms: now_ms,
            related_skus,
            event_id,
            trigger: trigger.to_string(),
            featured_items,
        };
        self.world_events.wires.push(entry.clone());
        if self.world_events.wires.len() > MAX_WIRE_ENTRIES {
            let overflow = self.world_events.wires.len() - MAX_WIRE_ENTRIES;
            self.world_events.wires.drain(0..overflow);
        }
        entry
    }

    fn wire_author_desk(channel: &str) -> &'static str {
        match channel {
            "unboxing_wire" => "desk_unboxing",
            "armory_wire" => "desk_armory",
            "liquidation_wire" => "desk_liquidation",
            _ => "desk_market",
        }
    }

    /// Processes new MIB/tape/armory/leak/lot events into bounded wire feeds
    /// and newsroom entries. Called each event tick and safe on catch-up.
    #[allow(clippy::too_many_lines)]
    #[allow(clippy::too_many_lines)]
    pub fn news_tick(&mut self, now_ms: i64) {
        self.process_pending_wire_events(now_ms);
        self.process_quiet_leaks(now_ms);
        self.process_new_tape(now_ms);
        self.process_armory_wire(now_ms);
        self.process_mib_wire_events(now_ms);
    }

    pub(super) fn process_pending_wire_events(&mut self, now_ms: i64) {
        let pending = std::mem::take(&mut self.world_events.pending_wire_events);
        for event in pending {
            let desk = Self::wire_author_desk(&event.channel);
            let body = self.render_wire_by_channel(
                &event.channel,
                &event.trigger,
                "{handle}: {item}",
                &event.context,
            );
            let headline = body.clone();
            let _ = self.push_wire(
                &event.channel,
                &event.trigger,
                &headline,
                &body,
                desk,
                event.related_skus,
                None,
                Vec::new(),
                now_ms,
            );
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn process_quiet_leaks(&mut self, now_ms: i64) {
        let cursor = self.world_events.cursors.last_leak_serial;
        let new_leaks: Vec<crate::quiet::QuietLeak> = self
            .quiet
            .leaks
            .iter()
            .filter(|leak| leak_serial(&leak.id) >= cursor)
            .cloned()
            .collect();
        if new_leaks.is_empty() {
            return;
        }
        let mut max_serial = cursor;
        for leak in new_leaks {
            let serial = leak_serial(&leak.id);
            if serial < max_serial {
                continue;
            }
            max_serial = serial.saturating_add(1);
            // Only QuietLeak records are consumed; never inspect quiet ledger.
            let item = self.item_display_name(&leak.sku);
            let tier_label = match leak.tier {
                crate::quiet::QuietLeakTier::Rumor => "rumor",
                crate::quiet::QuietLeakTier::WhaleWatch => "whale_watch",
                crate::quiet::QuietLeakTier::Expose => "expose",
            };
            let (category, section, credibility) = match leak.tier {
                crate::quiet::QuietLeakTier::Rumor => ("rumours", "rumor_mill", "low"),
                crate::quiet::QuietLeakTier::WhaleWatch => ("whale_watch", "whale_watch", "medium"),
                crate::quiet::QuietLeakTier::Expose => ("quiet_desk", "quiet_desk", "high"),
            };
            let credibility_bps = leak.tier.credibility_bps();
            let body = format!(
                "{} Public leak record {} ({}): {} SKU {} moved near {}% of FVM with an estimated value of {}. No transactional print was published on the Global Tape; this item exists only because the Quiet Desk leak fired.",
                sanitize_plain(&leak.body),
                leak.id,
                tier_label,
                leak.qty,
                item,
                leak.pct_bps / 100,
                format_usd(leak.value_cents)
            );
            let draft = ArticleDraft {
                category: category.to_string(),
                channel: "newsroom_headlines".to_string(),
                section: Some(section.to_string()),
                headline: sanitize_plain(&leak.headline),
                lead: format!(
                    "Quiet Desk leak {}: {} x {} near {}. Credibility {} bps.",
                    tier_label,
                    leak.qty,
                    item,
                    format_pct_bps(leak.pct_bps),
                    credibility_bps
                ),
                body,
                author_desk: "desk_opinion".to_string(),
                related_skus: vec![leak.sku.clone()],
                rumor_id: None,
                credibility: Some(credibility.to_string()),
                credibility_bps: Some(credibility_bps),
                is_rumor: matches!(leak.tier, crate::quiet::QuietLeakTier::Rumor),
                ..ArticleDraft::default()
            };
            let article = self.insert_news_article(draft, leak.at_ms.max(now_ms));
            if matches!(leak.tier, crate::quiet::QuietLeakTier::Rumor) {
                let rumor_serial = self.world_events.next_rumor_serial;
                self.world_events.next_rumor_serial = rumor_serial.saturating_add(1);
                self.world_events.rumors.push(RumorRecord {
                    id: format!("rumor_ql_{rumor_serial:06}"),
                    template_id: "quiet_leak".to_string(),
                    topic: "quiet_leak".to_string(),
                    credibility_tier: credibility.to_string(),
                    credibility_bps,
                    headline: sanitize_plain(&leak.headline),
                    body: sanitize_plain(&leak.body),
                    target_sku: Some(leak.sku.clone()),
                    target_category: self
                        .catalog
                        .sku(&leak.sku)
                        .map(|meta| meta.category.clone()),
                    status: "open".to_string(),
                    created_at_ms: leak.at_ms.max(now_ms),
                    resolved_at_ms: None,
                    article_id: Some(article.id.clone()),
                });
            }
            if matches!(leak.tier, crate::quiet::QuietLeakTier::Expose) {
                let author = "Theo Ghost";
                let mut ctx = BTreeMap::new();
                ctx.insert("author".to_string(), author.to_string());
                ctx.insert("comment".to_string(), sanitize_plain(&leak.headline));
                let body = self.render_wire_by_channel(
                    "market_wire",
                    "market_comment",
                    "{author}: \"{comment}\"",
                    &ctx,
                );
                let _ = self.push_wire(
                    "market_wire",
                    "market_comment",
                    &body,
                    &body,
                    "desk_market",
                    vec![leak.sku.clone()],
                    None,
                    Vec::new(),
                    now_ms,
                );
            }
        }
        self.world_events.cursors.last_leak_serial = max_serial;
    }
}
