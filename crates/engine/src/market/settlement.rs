//! Fill settlement: fees, escrow, item transfer, tape print, candles, MIB
//! signals and profile notifications.

use domain::enums::{LockKind, TradePlatform, Venue};
use domain::format_usd_cents;

use crate::error::WorldError;
use crate::market::candles::update_candle;
use crate::market::matching::SoldUnits;
use crate::market::state::{OrderSide, RecentTrade};
use crate::market::views::TradeView;
use crate::mib::MibSignal;
use crate::tape::TapePrintInput;
use crate::valuation::{self, PrintImpact};

/// Parameters for settling one public fill between buyer and seller.
#[derive(Debug, Clone)]
pub struct FillParams<'a> {
    /// Buyer profile/actor id.
    pub buyer_id: &'a str,
    /// Seller profile/actor id.
    pub seller_id: &'a str,
    /// SKU id.
    pub sku: &'a str,
    /// Units traded.
    pub qty: u64,
    /// Execution unit price in cents.
    pub unit_price_cents: i64,
    /// Gross notional in cents.
    pub gross_cents: i64,
    /// Aggressor side.
    pub side: OrderSide,
    /// Taker order id.
    pub order_id: Option<&'a str>,
    /// Maker order id.
    pub maker_order_id: Option<&'a str>,
    /// Whether the buyer is the resting maker (escrow already locked).
    pub maker_buy: bool,
    /// Related entity ids stored on the tape entry.
    pub related_ids: Vec<String>,
    /// Real UTC timestamp for ledger/notifications.
    pub now_ms: i64,
    /// Tape venue attribution (`Market` for book fills, `Otc` for RFQ).
    pub venue: Venue,
}

#[derive(Debug, Clone, Copy)]
struct SkuTradeUpdate<'a> {
    sku: &'a str,
    qty: u64,
    unit_price_cents: i64,
    gross_cents: i64,
    side: OrderSide,
    trade_id: u64,
    tape_id: u64,
    buyer_id: &'a str,
    seller_id: &'a str,
    order_id: Option<&'a str>,
    maker_order_id: Option<&'a str>,
    venue: Venue,
}

impl crate::world::World {
    /// Computes `(buyer_fee, seller_fee, maker_rebate)` in integer cents for a
    /// Market fill under the active fee schedule (legacy seller-tier fee when
    /// the advanced fee schedule is inactive). Used by settlement and by
    /// pre-mutation affordability checks.
    #[must_use]
    pub(crate) fn compute_market_fill_fees(
        &self,
        gross_cents: i64,
        taker_side: OrderSide,
        seller_id: &str,
    ) -> (i64, i64, i64) {
        if self.rules.simulation.order_profile.advanced_fees_active() {
            let profile = &self.rules.simulation.order_profile;
            let taker_is_buyer = taker_side == OrderSide::Buy;
            let taker_bps = i64::try_from(profile.taker_fee_bps).unwrap_or(0);
            let maker_bps = i64::try_from(profile.maker_fee_bps).unwrap_or(0);
            let rebate_bps = i64::try_from(profile.maker_rebate_bps).unwrap_or(0);
            let buyer_bps = if taker_is_buyer { taker_bps } else { maker_bps };
            let seller_bps = if taker_is_buyer { maker_bps } else { taker_bps };
            let buyer_fee = domain::money::mul_div_half_up(gross_cents, buyer_bps, 10_000)
                .unwrap_or(0)
                .max(0);
            let seller_fee = domain::money::mul_div_half_up(gross_cents, seller_bps, 10_000)
                .unwrap_or(0)
                .max(0);
            let rebate = domain::money::mul_div_half_up(gross_cents, rebate_bps, 10_000)
                .unwrap_or(0)
                .max(0);
            (buyer_fee, seller_fee, rebate)
        } else {
            (0, self.seller_fee_cents(seller_id, gross_cents), 0)
        }
    }

    #[allow(clippy::too_many_lines)]
    fn transfer_sold_units(
        &mut self,
        params: &FillParams<'_>,
        sold_units: SoldUnits,
        unlock_at_ms: i64,
    ) -> Result<(), WorldError> {
        match sold_units {
            SoldUnits::Instances(ids) => {
                for id in ids {
                    let old_owner = self
                        .inventory
                        .instances
                        .get(&id)
                        .map(|instance| instance.owner_id.clone());
                    if let Some(old_owner) = old_owner.as_deref()
                        && old_owner != params.buyer_id
                    {
                        self.record_supply_transfer(
                            params.sku,
                            1,
                            old_owner,
                            params.buyer_id,
                            Some(&id),
                        )?;
                    }
                    let instance = self.inventory.instances.get_mut(&id).ok_or_else(|| {
                        WorldError::InsufficientItems {
                            sku: params.sku.to_string(),
                            requested: 1,
                            available: 0,
                        }
                    })?;
                    instance.owner_id = params.buyer_id.to_string();
                    instance.escrow_order_id = None;
                    instance.acquired_at_ms = self.world_time_ms;
                    instance.apply_trade_lock(
                        Some(unlock_at_ms),
                        Some(LockKind::Purchase),
                        TradePlatform::Market.acquisition_lock_scope(),
                    );
                    instance.cost_basis_cents = params.unit_price_cents;
                    instance.preserve_origin_before_transfer();
                    instance.source = "market".to_string();
                    if let Some(old_owner) = old_owner {
                        self.inventory.on_instance_owner_changed(&id, &old_owner);
                    }
                }
            }
            SoldUnits::Lots(lots) => {
                let total_lots: u64 = lots.iter().map(|lot| lot.qty).sum();
                if total_lots != params.qty {
                    return Err(WorldError::InsufficientItems {
                        sku: params.sku.to_string(),
                        requested: params.qty,
                        available: total_lots,
                    });
                }
                let origin = lots
                    .first()
                    .map(|lot| lot.origin_source.as_str())
                    .filter(|origin| !origin.is_empty())
                    .unwrap_or("market")
                    .to_string();
                // Escrowed stack units were already minted and remain live
                // while in the order escrow; a fill transfers their ownership
                // bucket instead of minting new supply. Preserve the permanent
                // promo-purchase taint so a promo unit resold through Market can
                // never be flipped back to Vault buyback for a riskless profit.
                self.record_supply_transfer(
                    params.sku,
                    params.qty,
                    params.seller_id,
                    params.buyer_id,
                    None,
                )?;
                let mut groups: Vec<(bool, Vec<crate::inventory::StackLot>)> = Vec::new();
                for lot in lots {
                    if let Some((_, group)) = groups
                        .iter_mut()
                        .find(|(promo, _)| *promo == lot.promo_purchase)
                    {
                        group.push(lot);
                    } else {
                        groups.push((lot.promo_purchase, vec![lot]));
                    }
                }
                let total_qty = params.qty.max(1);
                let mut allocated_basis = 0_i64;
                for (index, (promo_purchase, group)) in groups.iter().enumerate() {
                    let group_qty: u64 = group.iter().map(|lot| lot.qty).sum();
                    if group_qty == 0 {
                        continue;
                    }
                    let basis = if index + 1 == groups.len() {
                        params.gross_cents.saturating_sub(allocated_basis)
                    } else {
                        let share = crate::valuation::mul_div_sat(
                            params.gross_cents,
                            i64::try_from(group_qty).unwrap_or(i64::MAX),
                            i64::try_from(total_qty).unwrap_or(i64::MAX),
                        );
                        allocated_basis = allocated_basis.saturating_add(share);
                        share
                    };
                    self.construct_stack_with_metadata(crate::inventory::StackMintSpec {
                        owner_id: params.buyer_id.to_string(),
                        sku: params.sku.to_string(),
                        qty: group_qty,
                        cost_basis_total_cents: basis,
                        source: "market".to_string(),
                        origin_source: origin.clone(),
                        unlock_at_ms: Some(unlock_at_ms),
                        lock_kind: Some(LockKind::Purchase),
                        lock_scope: TradePlatform::Market.acquisition_lock_scope(),
                        promo_purchase: *promo_purchase,
                        ..crate::inventory::StackMintSpec::default()
                    })?;
                }
            }
        }
        Ok(())
    }

    /// Settles one public fill: cash, fee, item transfer, purchase locks,
    /// Global Tape print, candles/stats, valuation impact, MIB signals and
    /// profile notifications. Returns the public trade view.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InsufficientFunds`] or
    /// [`WorldError::InsufficientItems`] when a buyer/seller cannot settle.
    pub fn settle_fill(
        &mut self,
        params: &FillParams<'_>,
        sold_units: SoldUnits,
    ) -> Result<TradeView, WorldError> {
        let trade = self.settle_fill_deferred(params, sold_units)?;
        self.refresh_agent_accounting_if_bot(params.buyer_id);
        self.refresh_agent_accounting_if_bot(params.seller_id);
        Ok(trade)
    }

    /// Same as [`Self::settle_fill`] but defers bot accounting refreshes so a
    /// batch of fills can refresh each unique counterparty once.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn settle_fill_deferred(
        &mut self,
        params: &FillParams<'_>,
        sold_units: SoldUnits,
    ) -> Result<TradeView, WorldError> {
        let advanced = self.rules.simulation.order_profile.advanced_fees_active();
        let (buyer_fee_cents, seller_fee_cents, maker_rebate_cents) =
            self.compute_market_fill_fees(params.gross_cents, params.side, params.seller_id);
        if buyer_fee_cents > 0 {
            let needed = if params.maker_buy {
                0
            } else {
                params.gross_cents
            };
            let required = needed.saturating_add(buyer_fee_cents);
            let available = self.owner_available_cash(params.buyer_id);
            if available < required {
                return Err(WorldError::InsufficientFunds {
                    required_cents: required,
                    available_cents: available,
                });
            }
        }
        let fee_cents = seller_fee_cents;
        let order_ref = params.order_id.map(str::to_string);
        if params.maker_buy {
            self.consume_maker_buy_escrow(params.buyer_id, params.gross_cents);
            crate::economy::credit_existing_account_deferred(
                self,
                params.seller_id,
                domain::enums::Wallet::Market,
                params.gross_cents,
                crate::ledger::LedgerKind::MarketSettlement,
                order_ref.clone(),
                "Market sell fill",
                params.now_ms,
            )?;
        } else {
            crate::economy::post_transfer_deferred(
                self,
                params.buyer_id,
                params.seller_id,
                domain::enums::Wallet::Market,
                params.gross_cents,
                crate::ledger::LedgerKind::MarketSettlement,
                order_ref.clone(),
                "Market fill",
                params.now_ms,
            )?;
        }
        if seller_fee_cents > 0 {
            crate::economy::post_fee_to_house_deferred(
                self,
                params.seller_id,
                domain::enums::Wallet::Market,
                seller_fee_cents,
                order_ref.clone(),
                "Market seller fee",
                params.now_ms,
            )?;
        }
        if buyer_fee_cents > 0 {
            crate::economy::post_fee_to_house_deferred(
                self,
                params.buyer_id,
                domain::enums::Wallet::Market,
                buyer_fee_cents,
                order_ref.clone(),
                "Market buyer fee",
                params.now_ms,
            )?;
        }
        if advanced && maker_rebate_cents > 0 {
            let maker_id = if params.side == OrderSide::Buy {
                params.seller_id
            } else {
                params.buyer_id
            };
            crate::economy::post_transfer_cross_deferred(
                self,
                crate::vault::state::HOUSE_TREASURY_ACTOR,
                domain::enums::Wallet::Vault,
                maker_id,
                domain::enums::Wallet::Market,
                maker_rebate_cents,
                crate::ledger::LedgerKind::Fee,
                order_ref,
                "Market maker rebate",
                params.now_ms,
            )?;
            self.house_record_rebate(maker_rebate_cents);
        }
        let unlock_at_ms = self.purchase_unlock_at_ms();
        let sold_basis_cents = match &sold_units {
            SoldUnits::Instances(ids) => ids
                .iter()
                .filter_map(|id| self.inventory.instances.get(id))
                .map(|instance| instance.cost_basis_cents)
                .fold(0i64, i64::saturating_add),
            SoldUnits::Lots(lots) => lots
                .iter()
                .map(|lot| lot.cost_basis_cents)
                .fold(0i64, i64::saturating_add),
        };
        let mut sold_sources: Vec<String> = Vec::new();
        match &sold_units {
            SoldUnits::Instances(ids) => {
                for id in ids {
                    if let Some(instance) = self.inventory.instances.get(id) {
                        let source = instance.effective_origin_source().to_string();
                        if !source.is_empty() && !sold_sources.contains(&source) {
                            sold_sources.push(source);
                        }
                    }
                }
            }
            SoldUnits::Lots(lots) => {
                for lot in lots {
                    let source = if lot.origin_source.is_empty() {
                        "market".to_string()
                    } else {
                        lot.origin_source.clone()
                    };
                    if !sold_sources.contains(&source) {
                        sold_sources.push(source);
                    }
                }
            }
        }
        if sold_sources.is_empty() {
            sold_sources.push("market".to_string());
        }
        self.transfer_sold_units(params, sold_units, unlock_at_ms)?;
        let trade_id = self.market.next_trade_serial;
        self.market.next_trade_serial = self.market.next_trade_serial.saturating_add(1);
        let entry = self.record_tape_print(TapePrintInput {
            sku: params.sku.to_string(),
            qty: params.qty,
            unit_price_cents: params.unit_price_cents,
            gross_cents: params.gross_cents,
            venue: params.venue,
            buyer_id: params.buyer_id.to_string(),
            seller_id: params.seller_id.to_string(),
            side: Some(params.side),
            trade_id: Some(trade_id),
            order_id: params.order_id.map(str::to_string),
            maker_order_id: params.maker_order_id.map(str::to_string),
            related_ids: params.related_ids.clone(),
            fee_cents,
        });
        self.update_sku_after_print(&SkuTradeUpdate {
            sku: params.sku,
            qty: params.qty,
            unit_price_cents: params.unit_price_cents,
            gross_cents: params.gross_cents,
            side: params.side,
            trade_id,
            tape_id: entry.id,
            buyer_id: params.buyer_id,
            seller_id: params.seller_id,
            order_id: params.order_id,
            maker_order_id: params.maker_order_id,
            venue: entry.venue,
        })?;
        self.emit_fill_signals(&entry, params, fee_cents, trade_id);
        self.notify_fill_profiles(params, &entry, fee_cents, params.now_ms);
        self.record_fill_progress(params, &entry, fee_cents, sold_basis_cents, &sold_sources);
        Ok(TradeView {
            tape_id: entry.id,
            trade_id,
            world_time_ms: entry.world_time_ms,
            sku: entry.sku,
            qty: entry.qty,
            unit_price_cents: entry.unit_price_cents,
            gross_cents: entry.gross_cents,
            fee_cents,
            buyer_id: entry.buyer_id,
            buyer_label: entry.buyer_label,
            seller_id: entry.seller_id,
            seller_label: entry.seller_label,
            side: params.side,
            order_id: entry.order_id,
            maker_order_id: entry.maker_order_id,
            big_print: entry.big_print,
            unlock_at_ms,
            buyer_fee_cents,
            seller_fee_cents,
            maker_rebate_cents,
        })
    }

    #[allow(clippy::too_many_lines)]
    fn record_fill_progress(
        &mut self,
        params: &FillParams<'_>,
        entry: &crate::tape::TapeEntry,
        fee_cents: i64,
        sold_basis_cents: i64,
        sold_sources: &[String],
    ) {
        use crate::progression::events::ProgressEvent;
        use domain::enums::ObjectiveKind;
        let realized = params
            .gross_cents
            .saturating_sub(fee_cents)
            .saturating_sub(sold_basis_cents);
        for actor in [params.buyer_id, params.seller_id] {
            if self.profile(actor).is_none() {
                continue;
            }
            let mut trade = ProgressEvent::new(ObjectiveKind::TradeCount, 1);
            trade.sku = Some(params.sku.to_string());
            trade.venue = Some("market".to_string());
            trade.source = Some("market".to_string());
            trade.at_ms = Some(params.now_ms);
            self.record_progress_event(actor, trade);
            let mut volume = ProgressEvent::new(ObjectiveKind::TradeVolume, 1);
            volume.sku = Some(params.sku.to_string());
            volume.venue = Some("market".to_string());
            volume.source = Some("market".to_string());
            volume.value_cents = params.gross_cents;
            volume.at_ms = Some(params.now_ms);
            self.record_progress_event(actor, volume);
            if actor == params.seller_id {
                let mut profit = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
                profit.sku = Some(params.sku.to_string());
                profit.venue = Some("market".to_string());
                profit.source = sold_sources.first().cloned();
                profit.sources = sold_sources.to_vec();
                profit.realized_cents = realized;
                profit.at_ms = Some(params.now_ms);
                self.record_progress_event(actor, profit);
            }
            let _ = crate::progression::armory::earn_profile_xp(
                self,
                actor,
                "trade",
                crate::progression::armory::XP_MARKET_FILL,
                params.now_ms,
            );
        }
        let _ = entry;
    }

    fn emit_fill_signals(
        &mut self,
        entry: &crate::tape::TapeEntry,
        params: &FillParams<'_>,
        fee_cents: i64,
        trade_id: u64,
    ) {
        self.emit_mib(MibSignal::TapePrint {
            entry_id: entry.id,
            trade_id: Some(trade_id),
            sku: entry.sku.clone(),
            qty: entry.qty,
            unit_price_cents: entry.unit_price_cents,
            gross_cents: entry.gross_cents,
            venue: entry.venue,
            buyer_id: entry.buyer_id.clone(),
            seller_id: entry.seller_id.clone(),
            side: entry.side,
            big_print: entry.big_print,
            fee_cents,
            related_order_id: entry.order_id.clone(),
            related_maker_order_id: entry.maker_order_id.clone(),
        });
        if entry.big_print {
            self.emit_mib(MibSignal::AttentionSignal {
                sku: Some(entry.sku.clone()),
                score_bps: 7_500,
                reason: "big_print".to_string(),
                related_id: Some(entry.id.to_string()),
            });
        }
        self.emit_mib(MibSignal::SupplyChange {
            sku: entry.sku.clone(),
            delta_qty: -i64::try_from(entry.qty).unwrap_or(i64::MAX),
            source: "market_fill".to_string(),
            related_id: Some(trade_id.to_string()),
        });
        self.emit_mib(MibSignal::DemandSignal {
            sku: Some(entry.sku.clone()),
            qty: entry.qty,
            gross_cents: entry.gross_cents,
            side: Some(params.side),
            source: "market".to_string(),
            strength_bps: i64::from(entry.big_print) * 5_000,
        });
    }

    fn notify_fill_profiles(
        &mut self,
        params: &FillParams<'_>,
        entry: &crate::tape::TapeEntry,
        fee_cents: i64,
        now_ms: i64,
    ) {
        let world_time_ms = self.world_time_ms;
        let item_name = self.player_item_name(params.sku);
        let text = format!(
            "Traded {} x {} at {} (order {}).",
            params.qty,
            item_name,
            format_usd_cents(params.unit_price_cents),
            params.order_id.unwrap_or("-")
        );
        if let Some(profile) = self.profile_mut(params.buyer_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "market_fill",
                "Purchase filled",
                &format!(
                    "Bought {} x {} at {}.",
                    entry.qty,
                    item_name,
                    format_usd_cents(entry.unit_price_cents)
                ),
            );
            profile.push_journal(now_ms, world_time_ms, "market_trade", &text);
        }
        if let Some(profile) = self.profile_mut(params.seller_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "market_fill",
                "Sale filled",
                &format!(
                    "Sold {} x {} at {} (fee {}).",
                    entry.qty,
                    item_name,
                    format_usd_cents(entry.unit_price_cents),
                    format_usd_cents(fee_cents)
                ),
            );
            profile.push_journal(now_ms, world_time_ms, "market_trade", &text);
        }
    }

    fn update_sku_after_print(&mut self, update: &SkuTradeUpdate<'_>) -> Result<(), WorldError> {
        self.update_sku_trade_stats(update)?;
        self.refresh_fvm_after_trade(update.sku)
    }

    fn update_sku_trade_stats(&mut self, update: &SkuTradeUpdate<'_>) -> Result<(), WorldError> {
        let valuation_config = self.rules.valuation.clone();
        let tick_ms = self.rules.tick_ms.max(1);
        let world_time_ms = self.world_time_ms;
        let tick_index = u64::try_from(world_time_ms.div_euclid(tick_ms)).unwrap_or(0);
        let day_ticks = (86_400_000i64 / tick_ms).max(1);
        let day_index =
            u64::try_from(world_time_ms.div_euclid(tick_ms.saturating_mul(day_ticks))).unwrap_or(0);
        let candle_limit = usize::try_from(self.rules.market.tick_candle_history_ticks)
            .unwrap_or(500)
            .max(1);
        let recent_limit = usize::try_from(self.rules.market.recent_trades_limit)
            .unwrap_or(100)
            .max(1);
        let seed = self.market.require_seed(update.sku)?.clone();
        let state = self
            .market
            .ensure_state_with_boom_protection(update.sku, &self.world_events.active_booms)?;
        state.last_dynamics_tick = tick_index;
        state.last_price_cents = Some(update.unit_price_cents);
        state.last_trade_time_ms = Some(world_time_ms);
        state.volume_qty = state.volume_qty.saturating_add(update.qty);
        state.volume_gross_cents = state.volume_gross_cents.saturating_add(update.gross_cents);
        let tick_start_ms =
            i64::try_from(tick_index.saturating_mul(u64::try_from(tick_ms).unwrap_or(300_000)))
                .unwrap_or(i64::MAX);
        update_candle(
            &mut state.candles,
            tick_index,
            tick_start_ms,
            update.unit_price_cents,
            update.qty,
            update.gross_cents,
            candle_limit,
        );
        let day_ms = tick_ms.saturating_mul(day_ticks);
        let day_start_ms =
            i64::try_from(day_index.saturating_mul(u64::try_from(day_ms).unwrap_or(86_400_000)))
                .unwrap_or(i64::MAX);
        update_candle(
            &mut state.daily_candles,
            day_index,
            day_start_ms,
            update.unit_price_cents,
            update.qty,
            update.gross_cents,
            32,
        );
        state.recent_trades.push(RecentTrade {
            trade_id: update.trade_id,
            tape_id: update.tape_id,
            world_time_ms,
            unit_price_cents: update.unit_price_cents,
            qty: update.qty,
            gross_cents: update.gross_cents,
            buyer_id: update.buyer_id.to_string(),
            seller_id: update.seller_id.to_string(),
            side: update.side,
            order_id: update.order_id.map(str::to_string),
            maker_order_id: update.maker_order_id.map(str::to_string),
        });
        if state.recent_trades.len() > recent_limit {
            let overflow = state.recent_trades.len() - recent_limit;
            state.recent_trades.drain(0..overflow);
        }
        valuation::apply_tape_print(
            state,
            &seed.liquidity_tier,
            &PrintImpact {
                venue: update.venue,
                side: update.side,
                unit_price_cents: update.unit_price_cents,
                gross_cents: update.gross_cents,
            },
            &valuation_config,
        );
        if state.fvm_update_tick != tick_index || state.fvm_tick_start_cents <= 0 {
            state.fvm_update_tick = tick_index;
            state.fvm_tick_start_cents = state.fvm_cents.max(1);
        }
        if state.seed_price_cents <= 0 {
            state.seed_price_cents = seed.seed_price_cents.max(1);
        }
        Ok(())
    }

    fn refresh_fvm_after_trade(&mut self, sku: &str) -> Result<(), WorldError> {
        let valuation_config = self.rules.valuation.clone();
        let Some(seed) = self.market.seeds.get(sku).cloned() else {
            return Err(WorldError::InvalidSku(sku.to_string()));
        };
        let Some((reference, vault_quote)) = self
            .market
            .skus
            .get(sku)
            .map(|state| (state.reference_price_cents, state.vault_quote_cents))
        else {
            return Ok(());
        };
        let (best_bid, best_ask) = valuation::top_of_book(&self.market, sku, None);
        let target = valuation::fvm_target(
            reference,
            &seed.liquidity_tier,
            best_bid,
            best_ask,
            vault_quote,
            &valuation_config,
        );
        if let Some(state) = self.market.skus.get_mut(sku) {
            let _ = valuation::update_fvm_target(state, target.target_cents, &valuation_config);
        }
        Ok(())
    }
}
