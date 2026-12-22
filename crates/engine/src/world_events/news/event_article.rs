//! Event-start newsroom article generation.

use super::{ArticleDraft, BTreeMap, NewsArticle, World, WorldEvent, format_usd};

impl World {
    /// Publishes the newsroom article for a started flash/macro/world event
    /// and links it back on the event record.
    ///
    /// # Errors
    ///
    /// Returns a world error only if internal event storage fails.
    #[allow(clippy::too_many_lines)]
    pub fn publish_event_article(
        &mut self,
        event: &WorldEvent,
        now_ms: i64,
    ) -> Result<NewsArticle, crate::error::WorldError> {
        let category = match event.kind.as_str() {
            "vault_clearance_sale"
            | "vault_flash_sale"
            | "vault_anniversary"
            | "wholesale_shock" => "vault",
            "quiet_desk_expose" => "quiet_desk",
            "armory_reveal" | "armory_drop" | "armory_rotation" => "armory",
            "whale_liquidation" => "whale_watch",
            "rumor_confirmed" | "rumor_denied" | "streamer_hype" => "market",
            _ => "updates",
        };
        let desk = match category {
            "market" | "whale_watch" => "desk_market",
            _ => "desk_vault",
        };
        let category_label = if event.categories.is_empty() {
            "the market".to_string()
        } else {
            event
                .categories
                .iter()
                .map(|category| {
                    self.catalog
                        .category_names
                        .get(category)
                        .cloned()
                        .unwrap_or_else(|| category.clone())
                })
                .collect::<Vec<_>>()
                .join(", ")
        };
        let mut context = BTreeMap::new();
        context.insert("event".to_string(), event.name.clone());
        context.insert("summary".to_string(), event.summary.clone());
        context.insert("when".to_string(), self.world_calendar_label(now_ms));
        context.insert("category".to_string(), category_label);
        let (headline_id, headline_fallback) = if event.tier == "boom" {
            ("head_boom", "{event} sweeps {category}: {summary}")
        } else {
            ("head_event", "{event} begins {when}: {summary}")
        };
        let headline = self.render_headline_template(headline_id, headline_fallback, &context);
        let targets: Vec<String> = event
            .targets
            .iter()
            .map(|sku| self.item_display_name(sku))
            .collect();
        let target_text = if targets.is_empty() {
            "the broad market".to_string()
        } else {
            targets.join(", ")
        };
        let lead = format!(
            "{} started on {} and touches {}. {}",
            event.name,
            self.world_calendar_label(now_ms),
            target_text,
            event.description
        );
        let mut body_parts = vec![event.summary.clone()];
        for sku in &event.targets {
            let name = self.item_display_name(sku);
            let fvm = self.sku_fvm_cents(sku);
            let reference = self
                .market
                .skus
                .get(sku)
                .map_or(fvm, |state| state.reference_price_cents);
            body_parts.push(format!(
                "{name} now carries a reference price of {} and an FVM of {}.",
                format_usd(reference),
                format_usd(fvm)
            ));
        }
        if !event.effects.promo_ids.is_empty() {
            body_parts.push(format!(
                "{} storefront promotion(s) are active with limited stock.",
                event.effects.promo_ids.len()
            ));
        }
        if event.effects.supply_injected_qty > 0 {
            body_parts.push(format!(
                "{} new units entered VAULT730 stock, shifting intake states.",
                event.effects.supply_injected_qty
            ));
        }
        if event.effects.market_fee_cut_bps > 0 || event.effects.exchange_fee_cut_bps > 0 {
            body_parts.push(format!(
                "Seller fees are reduced by {} bps on the Market and Exchange commission by {} bps; rates never go below zero.",
                event.effects.market_fee_cut_bps, event.effects.exchange_fee_cut_bps
            ));
        }
        let trade_lock_bps = event.effects.effective_trade_lock_multiplier_bps();
        if trade_lock_bps != 10_000 {
            body_parts.push(format!(
                "Trade lock multiplier is now {trade_lock_bps} bps."
            ));
        }
        let leak_multiplier_bps = event.effects.effective_leak_chance_multiplier_bps();
        if leak_multiplier_bps > 10_000 {
            body_parts.push(format!(
                "Quiet Desk leak chances are multiplied by {leak_multiplier_bps} bps during the investigation."
            ));
        }
        body_parts.push(format!(
            "The event remains active until game time {}.",
            super::super::calendar::format_time_ms(event.end_at_ms)
        ));
        let draft = ArticleDraft {
            category: category.to_string(),
            channel: "newsroom_headlines".to_string(),
            section: Some("calendar".to_string()),
            headline,
            lead,
            body: body_parts.join(" "),
            author_desk: desk.to_string(),
            related_skus: event.targets.clone(),
            event_id: Some(event.id.clone()),
            ..ArticleDraft::default()
        };
        let article = self.insert_news_article(draft, now_ms);
        if let Some(stored) = self
            .world_events
            .events
            .iter_mut()
            .find(|e| e.id == event.id)
        {
            stored.news_id = Some(article.id.clone());
        }
        self.publish_event_wire(event, &context, now_ms);
        Ok(article)
    }

    /// Publishes the event's channel wire when a wire template exists for its
    /// kind (e.g. `armory_drop` / `vault_flash_sale` on Market Wire). Guarded
    /// by `(trigger, event_id)` so repeated article refreshes never duplicate.
    fn publish_event_wire(
        &mut self,
        event: &WorldEvent,
        context: &BTreeMap<String, String>,
        now_ms: i64,
    ) {
        let Some(template) = self
            .world_events
            .content
            .render_wire_template(&event.kind, "market_wire")
            .map(str::to_owned)
        else {
            return;
        };
        if self.world_events.wires.iter().any(|wire| {
            wire.trigger == event.kind && wire.event_id.as_deref() == Some(event.id.as_str())
        }) {
            return;
        }
        let body = Self::render_placeholders(&template, context);
        let _ = self.push_wire(
            "market_wire",
            &event.kind,
            &body,
            &body,
            "desk_market",
            event.targets.clone(),
            Some(event.id.clone()),
            Vec::new(),
            now_ms,
        );
    }
}
