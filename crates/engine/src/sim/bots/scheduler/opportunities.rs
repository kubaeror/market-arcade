use crate::market::OrderSide;
use crate::valuation::mul_div_sat;
use crate::wanted::{WantedAd, WantedStatus};
use crate::world::World;

/// Maximum bounded opportunity entries retained per queue.
const OPPORTUNITY_LIMIT: usize = 64;
/// Maximum bounded book-index SKUs inspected while building gap queues.
const BOOK_GAP_SKU_LIMIT: usize = 48;
/// Maximum map entries inspected per opportunity source each tick.
const OPPORTUNITY_MAP_SCAN_LIMIT: usize = 256;
/// Maximum Quiet counterparties inspected per tick.
const QUIET_COUNTERPARTY_LIMIT: usize = 8;
/// Maximum SKU groups inspected per Quiet counterparty per tick.
const QUIET_SKU_SCAN_LIMIT: usize = 4;
/// Maximum inventory ids inspected per Quiet SKU group per tick.
const QUIET_ITEM_SCAN_LIMIT: usize = 4;
/// Maximum Quiet counterparty-item candidates retained per tick.
const QUIET_OPPORTUNITY_LIMIT: usize = 32;

/// Bounded Quiet counterparty item candidate built once per tick from the
/// owner/SKU inventory index instead of scanning global inventories per action.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BotQuietOpportunity {
    pub(crate) counterparty_id: String,
    pub(crate) receive_instance: Option<String>,
    pub(crate) receive_stack: Option<(String, u64)>,
    pub(crate) fvm_cents: i64,
}

/// Bounded per-tick opportunity queues built once and shared by all actions.
#[derive(Debug, Clone, Default)]
pub(crate) struct BotOpportunityQueues {
    pub(crate) hot_skus: Vec<String>,
    pub(crate) gap_skus: Vec<String>,
    pub(crate) exchange_offer_ids: Vec<String>,
    pub(crate) quiet_indication_ids: Vec<String>,
    pub(crate) quiet_counterparty_items: Vec<BotQuietOpportunity>,
    pub(crate) quiet_open_deal_ids: Vec<String>,
    pub(crate) wanted_open_ads: Vec<WantedAd>,
    pub(crate) live_lot_ids: Vec<String>,
    pub(crate) prediction_market_ids: Vec<String>,
    pub(crate) peer_actors: Vec<String>,
}

/// Bounded opportunity-scan visit counters for tick stats/tests.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct BotOpportunityScanStats {
    pub(crate) book_skus_visited: u32,
    pub(crate) entries_scanned: u32,
    pub(crate) quiet_inventory_items_visited: u32,
}

impl World {
    /// Builds bounded opportunity queues once per tick from the persistent
    /// scheduler index and indexed venue/book views (no full agent scan).
    #[allow(clippy::too_many_lines)]
    pub(crate) fn bot_opportunities(
        &self,
        _tick_index: u64,
    ) -> (BotOpportunityQueues, BotOpportunityScanStats) {
        let mut queues = BotOpportunityQueues::default();
        let now = self.world_time_ms;
        queues.hot_skus = self.bot_hot_skus(24);
        let mut scan = BotOpportunityScanStats::default();
        // Spread/volume gap queue from the indexed T34 book (bounded prefix).
        let mut gaps: Vec<(i64, String)> = Vec::new();
        for sku in self.market.book_index.indexed_skus() {
            if usize::try_from(scan.book_skus_visited).unwrap_or(usize::MAX) >= BOOK_GAP_SKU_LIMIT {
                break;
            }
            scan.book_skus_visited = scan.book_skus_visited.saturating_add(1);
            if sku.is_empty() || !self.is_sku_tradable(sku) {
                continue;
            }
            let Some((bid, _)) = self.market.book_index.best_level(sku, OrderSide::Buy) else {
                continue;
            };
            let Some((ask, _)) = self.market.book_index.best_level(sku, OrderSide::Sell) else {
                continue;
            };
            if bid <= 0 || ask <= bid {
                continue;
            }
            let mid = i64::midpoint(bid, ask);
            if mid <= 0 {
                continue;
            }
            let spread_bps = mul_div_sat(ask.saturating_sub(bid), 10_000, mid);
            if spread_bps >= 350 {
                gaps.push((spread_bps, sku.clone()));
            }
        }
        gaps.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        gaps.truncate(8);
        queues.gap_skus = gaps.into_iter().map(|(_, sku)| sku).collect();

        // Bounded Quiet counterparty item candidates from the owner/SKU index.
        if let Some(index) = self.inventory.visible_owner_index() {
            let mut quiet_candidates: Vec<(i64, String, String, BotQuietOpportunity)> = Vec::new();
            for counterparty in self
                .quiet
                .counterparties
                .values()
                .take(QUIET_COUNTERPARTY_LIMIT)
            {
                let owner = &counterparty.actor_id;
                if let Some(by_sku) = index.stacks.get(owner) {
                    for (sku, ids) in by_sku.iter().take(QUIET_SKU_SCAN_LIMIT) {
                        if !self.is_sku_tradable(sku) {
                            continue;
                        }
                        for id in ids.iter().take(QUIET_ITEM_SCAN_LIMIT) {
                            scan.quiet_inventory_items_visited =
                                scan.quiet_inventory_items_visited.saturating_add(1);
                            let Some(stack) = self.inventory.stacks.get(id) else {
                                continue;
                            };
                            if stack.owner_id != *owner
                                || stack.qty == 0
                                || stack.is_locked_for(now, domain::enums::TradePlatform::NonMarket)
                                || stack.is_collateral()
                            {
                                continue;
                            }
                            let fvm = self.venue_unit_fvm_cents(sku, None);
                            if fvm <= 0 {
                                continue;
                            }
                            quiet_candidates.push((
                                fvm,
                                counterparty.id.clone(),
                                format!("stack:{sku}:{id}"),
                                BotQuietOpportunity {
                                    counterparty_id: counterparty.id.clone(),
                                    receive_instance: None,
                                    receive_stack: Some((sku.clone(), 1)),
                                    fvm_cents: fvm,
                                },
                            ));
                        }
                    }
                }
                if let Some(by_sku) = index.instances.get(owner) {
                    for (sku, ids) in by_sku.iter().take(QUIET_SKU_SCAN_LIMIT) {
                        if !self.is_sku_tradable(sku) {
                            continue;
                        }
                        for id in ids.iter().take(QUIET_ITEM_SCAN_LIMIT) {
                            scan.quiet_inventory_items_visited =
                                scan.quiet_inventory_items_visited.saturating_add(1);
                            let Some(instance) = self.inventory.instances.get(id) else {
                                continue;
                            };
                            if instance.owner_id != *owner
                                || instance.is_escrowed()
                                || instance.is_collateral()
                                || instance
                                    .is_locked_for(now, domain::enums::TradePlatform::NonMarket)
                            {
                                continue;
                            }
                            let fvm = self.venue_unit_fvm_cents(sku, Some(id));
                            if fvm <= 0 {
                                continue;
                            }
                            quiet_candidates.push((
                                fvm,
                                counterparty.id.clone(),
                                format!("instance:{sku}:{id}"),
                                BotQuietOpportunity {
                                    counterparty_id: counterparty.id.clone(),
                                    receive_instance: Some(id.clone()),
                                    receive_stack: None,
                                    fvm_cents: fvm,
                                },
                            ));
                        }
                    }
                }
            }
            quiet_candidates.sort_by(|a, b| {
                a.0.cmp(&b.0)
                    .then_with(|| a.1.cmp(&b.1))
                    .then_with(|| a.2.cmp(&b.2))
            });
            quiet_candidates.truncate(QUIET_OPPORTUNITY_LIMIT);
            queues.quiet_counterparty_items = quiet_candidates
                .into_iter()
                .map(|(_, _, _, item)| item)
                .collect();
        }

        for offer in self
            .exchange
            .offers
            .values()
            .rev()
            .take(OPPORTUNITY_MAP_SCAN_LIMIT)
        {
            scan.entries_scanned = scan.entries_scanned.saturating_add(1);
            if queues.exchange_offer_ids.len() >= OPPORTUNITY_LIMIT {
                break;
            }
            if offer.status.is_open() && offer.expires_at_ms > now {
                queues.exchange_offer_ids.push(offer.id.clone());
            }
        }
        for indication in self
            .quiet
            .indications
            .values()
            .rev()
            .take(OPPORTUNITY_MAP_SCAN_LIMIT)
        {
            scan.entries_scanned = scan.entries_scanned.saturating_add(1);
            if queues.quiet_indication_ids.len() >= OPPORTUNITY_LIMIT / 2 {
                break;
            }
            if indication.qty_remaining > 0 && indication.expires_at_ms > now {
                queues.quiet_indication_ids.push(indication.id.clone());
            }
        }
        for deal in self
            .quiet
            .deals
            .values()
            .rev()
            .take(OPPORTUNITY_MAP_SCAN_LIMIT)
        {
            scan.entries_scanned = scan.entries_scanned.saturating_add(1);
            if queues.quiet_open_deal_ids.len() >= OPPORTUNITY_LIMIT / 2 {
                break;
            }
            if deal.status.is_open() && deal.expires_at_ms > now {
                queues.quiet_open_deal_ids.push(deal.id.clone());
            }
        }
        for ad in self
            .wanted
            .ads
            .values()
            .rev()
            .take(OPPORTUNITY_MAP_SCAN_LIMIT)
        {
            scan.entries_scanned = scan.entries_scanned.saturating_add(1);
            if queues.wanted_open_ads.len() >= OPPORTUNITY_LIMIT {
                break;
            }
            if ad.status == WantedStatus::Open && ad.expires_at_ms > now {
                queues.wanted_open_ads.push(ad.clone());
            }
        }
        for lot in self
            .lots
            .lots
            .values()
            .rev()
            .take(OPPORTUNITY_MAP_SCAN_LIMIT)
        {
            scan.entries_scanned = scan.entries_scanned.saturating_add(1);
            if queues.live_lot_ids.len() >= OPPORTUNITY_LIMIT {
                break;
            }
            if lot.status == crate::lots::LotStatus::Live && lot.end_at_ms > now {
                queues.live_lot_ids.push(lot.id.clone());
            }
        }
        for market in self
            .predictions
            .markets
            .values()
            .take(OPPORTUNITY_MAP_SCAN_LIMIT)
        {
            scan.entries_scanned = scan.entries_scanned.saturating_add(1);
            if queues.prediction_market_ids.len() >= OPPORTUNITY_LIMIT / 2 {
                break;
            }
            if market.status == crate::predictions::PredictionMarketStatus::Open
                && now < market.close_at_ms
            {
                queues.prediction_market_ids.push(market.id.clone());
            }
        }
        // Deterministic cross-archetype peer sample from the persistent index.
        let archetypes: Vec<&String> = self.bots.scheduler.active_by_archetype.keys().collect();
        let mut offset = 0usize;
        let mut peer_steps = 0usize;
        while queues.peer_actors.len() < OPPORTUNITY_LIMIT
            && !archetypes.is_empty()
            && peer_steps < OPPORTUNITY_MAP_SCAN_LIMIT
        {
            let mut added = false;
            for archetype in &archetypes {
                if peer_steps >= OPPORTUNITY_MAP_SCAN_LIMIT {
                    break;
                }
                peer_steps = peer_steps.saturating_add(1);
                scan.entries_scanned = scan.entries_scanned.saturating_add(1);
                let Some(queue) = self.bots.scheduler.active_by_archetype.get(*archetype) else {
                    continue;
                };
                if let Some(slot) = queue.get(offset)
                    && let Some(bot) = self.bots.bots.get(&slot.firm_id)
                {
                    queues.peer_actors.push(bot.actor_id.clone());
                    added = true;
                }
            }
            if !added {
                break;
            }
            offset = offset.saturating_add(1);
            if offset > OPPORTUNITY_LIMIT {
                break;
            }
        }
        (queues, scan)
    }
}
