//! Tape, armory and MIB-fed wire synthesis.

use super::{ArticleDraft, BTreeMap, World, format_pct_bps, format_usd};
use crate::items::provenance::actor_handle;
use crate::market::OrderSide;

impl World {
    #[allow(clippy::too_many_lines)]
    pub(super) fn process_new_tape(&mut self, now_ms: i64) {
        let cursor = self.world_events.cursors.last_tape_id;
        let mut entries: Vec<crate::tape::TapeEntry> = self
            .tape
            .entries
            .iter()
            .rev()
            .take_while(|entry| entry.id > cursor)
            .cloned()
            .collect();
        if entries.is_empty() {
            return;
        }
        entries.reverse();
        let mut max_id = cursor;
        let mut big_articles = 0usize;
        for entry in entries {
            max_id = max_id.max(entry.id);
            let item = self.item_display_name(&entry.sku);
            if entry.venue == domain::enums::Venue::Liquidation {
                let handle = actor_handle(self, &entry.buyer_id);
                let mut ctx = BTreeMap::new();
                let lot_title = entry
                    .related_ids
                    .first()
                    .cloned()
                    .unwrap_or_else(|| format!("lot_{}", entry.id));
                ctx.insert("lot".to_string(), lot_title);
                ctx.insert("value".to_string(), format_usd(entry.gross_cents));
                ctx.insert("handle".to_string(), handle);
                let body = self.render_wire_by_channel(
                    "liquidation_wire",
                    "lot_sold",
                    "Liquidation lot {lot} sold for {value} via {handle}.",
                    &ctx,
                );
                let _ = self.push_wire(
                    "liquidation_wire",
                    "lot_sold",
                    &body,
                    &body,
                    "desk_liquidation",
                    vec![entry.sku.clone()],
                    None,
                    Vec::new(),
                    now_ms,
                );
            }
            if !entry.big_print {
                continue;
            }
            let handle = match entry.side {
                Some(OrderSide::Sell) => actor_handle(self, &entry.seller_id),
                _ => actor_handle(self, &entry.buyer_id),
            };
            let mut ctx = BTreeMap::new();
            ctx.insert("handle".to_string(), handle.clone());
            ctx.insert("item".to_string(), item.clone());
            ctx.insert("price".to_string(), format_usd(entry.unit_price_cents));
            ctx.insert("qty".to_string(), entry.qty.to_string());
            let body = self.render_wire_by_channel(
                "market_wire",
                "big_print",
                "BIG PRINT: {qty} {item} at {price} by {handle}.",
                &ctx,
            );
            let _ = self.push_wire(
                "market_wire",
                "big_print",
                &body,
                &body,
                "desk_market",
                vec![entry.sku.clone()],
                None,
                Vec::new(),
                now_ms,
            );
            if big_articles < 3 {
                big_articles += 1;
                let pct = {
                    let reference = self
                        .market
                        .skus
                        .get(&entry.sku)
                        .map_or(entry.unit_price_cents.max(1), |state| {
                            state.reference_price_cents.max(1)
                        });
                    crate::valuation::mul_div_sat(
                        entry.unit_price_cents.saturating_sub(reference),
                        10_000,
                        reference,
                    )
                };
                let headline = format!(
                    "Whale Watch: {handle} printed {qty} {item} at {price} ({pct} vs reference).",
                    qty = entry.qty,
                    price = format_usd(entry.unit_price_cents),
                    pct = format_pct_bps(pct),
                );
                let draft = ArticleDraft {
                    category: "whale_watch".to_string(),
                    channel: "newsroom_headlines".to_string(),
                    section: Some("whale_watch".to_string()),
                    headline,
                    lead: format!(
                        "A BIG PRINT of {} crossed the Global Tape at {} per unit on {}.",
                        format_usd(entry.gross_cents),
                        format_usd(entry.unit_price_cents),
                        self.world_calendar_label(entry.world_time_ms)
                    ),
                    body: format!(
                        "{} x {} changed hands on the {} venue for {}. That is {} relative to the current reference price. The print is visible on the public Global Tape and has already updated the simulated reference.",
                        entry.qty,
                        item,
                        entry.venue.as_str(),
                        format_usd(entry.gross_cents),
                        format_pct_bps(pct)
                    ),
                    author_desk: "desk_market".to_string(),
                    related_skus: vec![entry.sku.clone()],
                    ..ArticleDraft::default()
                };
                let _ = self.insert_news_article(draft, entry.world_time_ms.max(now_ms));
            }
        }
        self.world_events.cursors.last_tape_id = max_id;
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn process_armory_wire(&mut self, now_ms: i64) {
        let armory_initialized = self.progression.armory.initialized;
        let passes = self.progression.armory.total_passes_bought;
        let redeems = self.progression.armory.total_redemptions;
        let spent = self.progression.armory.total_credits_spent;
        let rotation = self.current_armory_rotation_index(now_ms);
        let rotation_view = self.armory_rotation_view();
        if self.world_events.cursors.last_armory_rotation != rotation {
            if self.world_events.cursors.last_armory_rotation != 0 || armory_initialized {
                let mut ctx = BTreeMap::new();
                ctx.insert("n".to_string(), rotation.to_string());
                ctx.insert("theme".to_string(), rotation_view.theme.clone());
                let body = self.render_wire_by_channel(
                    "armory_wire",
                    "armory_rotation",
                    "Rotation #{n} is live: {theme}. Old offers leave at the next cycle.",
                    &ctx,
                );
                let _ = self.push_wire(
                    "armory_wire",
                    "armory_rotation",
                    &body,
                    &body,
                    "desk_armory",
                    Vec::new(),
                    None,
                    Vec::new(),
                    now_ms,
                );
            }
            self.world_events.cursors.last_armory_rotation = rotation;
        }
        let prev_passes = self.world_events.cursors.last_armory_passes;
        let prev_redeems = self.world_events.cursors.last_armory_redemptions;
        let prev_spent = self.world_events.cursors.last_armory_credits_spent;
        if passes != prev_passes {
            let mut ctx = BTreeMap::new();
            ctx.insert("count".to_string(), passes.to_string());
            ctx.insert("n".to_string(), rotation.to_string());
            ctx.insert("theme".to_string(), rotation_view.theme.clone());
            let body = self.render_wire_by_channel(
                "armory_wire",
                "armory_pass",
                "{count} Armory Passes activated since the rotation started.",
                &ctx,
            );
            let _ = self.push_wire(
                "armory_wire",
                "armory_pass",
                &body,
                &body,
                "desk_armory",
                Vec::new(),
                None,
                Vec::new(),
                now_ms,
            );
            self.world_events.cursors.last_armory_passes = passes;
        }
        if redeems != prev_redeems || spent != prev_spent {
            let mut ctx = BTreeMap::new();
            let top_offer = {
                let cached = self.armory_offer_cache.offers_for(self, rotation);
                if let Some(offers) = cached {
                    offers
                        .iter()
                        .max_by_key(|offer| offer.cost_credits)
                        .map(|offer| (offer.sku.clone(), offer.cost_credits))
                } else {
                    let offers = crate::progression::armory::armory_offers(self, rotation);
                    offers
                        .iter()
                        .max_by_key(|offer| offer.cost_credits)
                        .map(|offer| (offer.sku.clone(), offer.cost_credits))
                }
            };
            ctx.insert(
                "item".to_string(),
                top_offer.as_ref().map_or_else(
                    || "an Armory reward".to_string(),
                    |(sku, _)| self.item_display_name(sku),
                ),
            );
            ctx.insert(
                "credits".to_string(),
                top_offer.as_ref().map_or_else(
                    || spent.to_string(),
                    |(_, cost_credits)| cost_credits.to_string(),
                ),
            );
            ctx.insert("count".to_string(), redeems.to_string());
            ctx.insert("theme".to_string(), rotation_view.theme.clone());
            let body = self.render_wire_by_channel(
                "armory_wire",
                "armory_redeem",
                "Top redemption this rotation: {item} at {credits} credits.",
                &ctx,
            );
            let _ = self.push_wire(
                "armory_wire",
                "armory_redeem",
                &body,
                &body,
                "desk_armory",
                Vec::new(),
                None,
                Vec::new(),
                now_ms,
            );
            self.world_events.cursors.last_armory_redemptions = redeems;
            self.world_events.cursors.last_armory_credits_spent = spent;
        }
    }

    pub(super) fn process_mib_wire_events(&mut self, _now_ms: i64) {
        // MIB signals collected by the market tick are consumed for unboxing
        // big pulls that did not pass through the direct container hook.
        let big_pulls: Vec<String> = self
            .mib
            .collected
            .iter()
            .rev()
            .take(64)
            .filter_map(|signal| match signal {
                crate::mib::MibSignal::AttentionSignal {
                    reason,
                    related_id: Some(instance_id),
                    ..
                } if reason == "big_pull" => Some(instance_id.clone()),
                _ => None,
            })
            .collect();
        let mut new_ids = Vec::new();
        for instance_id in big_pulls {
            if self
                .world_events
                .cursors
                .processed_lot_ids
                .iter()
                .any(|id| id == &instance_id)
            {
                continue;
            }
            new_ids.push(instance_id);
        }
        for instance_id in new_ids {
            let Some(instance) = self.inventory.instances.get(&instance_id).cloned() else {
                continue;
            };
            let value = crate::vault::pricing::instance_value_cents(self, &instance);
            let owner = actor_handle(self, &instance.owner_id);
            let item = self.item_display_name(&instance.sku);
            let mut ctx = BTreeMap::new();
            ctx.insert("handle".to_string(), owner.clone());
            ctx.insert("item".to_string(), item.clone());
            ctx.insert("container".to_string(), "a container".to_string());
            ctx.insert("value".to_string(), format_usd(value));
            let voices = self
                .leagues
                .content
                .voices
                .get("unboxing_wire")
                .cloned()
                .unwrap_or_default();
            let fallback = voices.first().map_or_else(
                || "{handle} just pulled {item} from {container}.".to_string(),
                Clone::clone,
            );
            let body = Self::render_placeholders(&fallback, &ctx);
            let _ = self.push_wire(
                "unboxing_wire",
                "container_open",
                &body,
                &body,
                "desk_unboxing",
                vec![instance.sku.clone()],
                None,
                Vec::new(),
                self.world_time_ms,
            );
            self.world_events
                .cursors
                .processed_lot_ids
                .push(instance_id);
            if self.world_events.cursors.processed_lot_ids.len() > 2_000 {
                let overflow = self.world_events.cursors.processed_lot_ids.len() - 2_000;
                self.world_events
                    .cursors
                    .processed_lot_ids
                    .drain(0..overflow);
            }
        }
    }
}
