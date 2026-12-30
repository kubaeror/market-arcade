use std::collections::BTreeMap;

use domain::enums::Wallet;

use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::predictions::OutcomeSide;
use crate::predictions::{buy_quote, micro_to_cents, sell_quote};
use crate::valuation::mul_div_sat;
use crate::world::World;

use super::cpmm::{instrument_basket_value_cents, price_yes_cents, sku_price_cents, truncate};
use super::types::{
    Instrument, InstrumentEvent, InstrumentKind, InstrumentLeg, InstrumentPricePoint,
    InstrumentStatus, InstrumentTradePreview, InstrumentTradeRequest, InstrumentTradeResult,
    MAX_INSTRUMENT_EVENT_KIND_LEN, MAX_INSTRUMENT_EVENTS, MAX_INSTRUMENT_POSITIONS,
    MAX_INSTRUMENT_PRICE_HISTORY,
};

impl World {
    fn instrument_config(&self) -> domain::content::config::SimulationInstrumentsConfig {
        self.rules.simulation.instruments.clone()
    }

    fn instrument_fee_cents(gross_cents: i64, fee_bps: i64) -> i64 {
        mul_div_sat(gross_cents.max(0), fee_bps.max(0), 10_000)
    }

    fn instrument_outstanding_shares(instrument: &Instrument, side: OutcomeSide) -> u64 {
        instrument
            .positions
            .values()
            .map(|position| match side {
                OutcomeSide::Yes => position.yes_micro,
                OutcomeSide::No => position.no_micro,
            })
            .fold(0u64, u64::saturating_add)
    }

    fn push_instrument_event(&mut self, event: InstrumentEvent) {
        self.instruments.events.push(event);
        if self.instruments.events.len() > MAX_INSTRUMENT_EVENTS {
            let overflow = self.instruments.events.len() - MAX_INSTRUMENT_EVENTS;
            self.instruments.events.drain(0..overflow);
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn next_instrument_event(
        &mut self,
        at_ms: i64,
        instrument_id: &str,
        actor_id: &str,
        kind: &str,
        side: Option<OutcomeSide>,
        action: &str,
        amount_cents: i64,
        fee_cents: i64,
        price_cents: i64,
        note: String,
    ) -> InstrumentEvent {
        let id = self.instruments.next_event_id;
        self.instruments.next_event_id = id.saturating_add(1);
        let event = InstrumentEvent {
            id,
            at_ms,
            instrument_id: instrument_id.to_string(),
            actor_id: actor_id.to_string(),
            kind: kind.to_string(),
            side,
            action: action.to_string(),
            amount_cents,
            fee_cents,
            price_cents,
            note,
        };
        self.push_instrument_event(event.clone());
        event
    }

    fn ensure_instruments_enabled(&self) -> Result<(), WorldError> {
        if self.rules.simulation.instruments.enabled {
            Ok(())
        } else {
            Err(WorldError::InstrumentDisabled)
        }
    }

    fn validate_instrument_core(
        &self,
        issuer_id: &str,
        collateral_cents: i64,
        expiry_ms: i64,
        now_ms: i64,
    ) -> Result<(), WorldError> {
        self.ensure_instruments_enabled()?;
        let cfg = self.instrument_config();
        if !self.venue_account_exists(issuer_id, Wallet::Vault) {
            return Err(WorldError::ProfileNotFound);
        }
        if self.instruments.instruments.len() >= cfg.max_instruments as usize {
            return Err(WorldError::InstrumentCapExceeded(
                "instrument count cap reached".to_string(),
            ));
        }
        if expiry_ms <= now_ms {
            return Err(WorldError::InstrumentRuleViolation(
                "expiry must be in the future".to_string(),
            ));
        }
        if collateral_cents <= 0
            || collateral_cents > cfg.max_payout_cents
            || collateral_cents > cfg.max_pool_cents
        {
            return Err(WorldError::InstrumentRuleViolation(
                "collateral must be positive and within configured caps".to_string(),
            ));
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn new_instrument_shell(
        &self,
        kind: InstrumentKind,
        issuer_id: &str,
        created_at_ms: i64,
        expiry_ms: i64,
        legs: Vec<InstrumentLeg>,
        strike_cents: i64,
        reference_index_cents: i64,
        event_kind: Option<String>,
        collateral_cents: i64,
    ) -> Instrument {
        let cfg = self.instrument_config();
        let serial = self.instruments.next_serial;
        let id = format!("inst_{serial:06}");
        let fee_bps = i64::try_from(cfg.fee_bps).unwrap_or(100);
        let reserve = cfg.max_payout_cents.saturating_mul(10_000).max(1_000_000);
        let min_price = i64::from(cfg.price_min_cents.max(1));
        let max_price = i64::from(cfg.price_max_cents.max(cfg.price_min_cents.max(1)));
        let initial_price = price_yes_cents(reserve, reserve, min_price, max_price);
        Instrument {
            id: id.clone(),
            serial,
            kind,
            issuer_id: issuer_id.to_string(),
            created_at_ms,
            expiry_ms,
            settled_at_ms: None,
            status: InstrumentStatus::Open,
            legs,
            strike_cents,
            reference_index_cents,
            event_kind,
            fee_bps,
            yes_reserve_micro: reserve,
            no_reserve_micro: reserve,
            pool_cash_cents: 0,
            collateral_cents,
            price_yes_cents: initial_price,
            last_price_cents: initial_price,
            total_volume_cents: 0,
            total_fees_cents: 0,
            trade_count: 0,
            observed_yes: false,
            oracle_outcome: None,
            resolved_outcome: None,
            resolution_detail: String::new(),
            total_payout_cents: 0,
            price_history: vec![InstrumentPricePoint {
                at_ms: created_at_ms,
                price_yes_cents: initial_price,
                price_no_cents: 100 - initial_price,
                yes_reserve_micro: reserve,
                no_reserve_micro: reserve,
            }],
            positions: BTreeMap::new(),
        }
    }

    fn record_instrument_creation(
        &mut self,
        instrument: &Instrument,
        collateral_cents: i64,
        now_ms: i64,
    ) -> Result<Instrument, WorldError> {
        let id = instrument.id.clone();
        let issuer = instrument.issuer_id.clone();
        self.debit_venue_wallet(
            &issuer,
            Wallet::Vault,
            collateral_cents,
            LedgerKind::InstrumentEscrow,
            Some(id.clone()),
            &format!(
                "Instrument collateral escrow ({})",
                domain::format_usd_cents(collateral_cents)
            ),
            now_ms,
        )?;
        let serial = instrument.serial;
        self.instruments
            .instruments
            .insert(id.clone(), instrument.clone());
        self.instruments.next_serial = serial.saturating_add(1);
        let _ = self.next_instrument_event(
            now_ms,
            &id,
            &issuer,
            "create",
            None,
            "create",
            collateral_cents,
            0,
            instrument.price_yes_cents,
            format!(
                "{} created; collateral {}",
                instrument.kind.as_str(),
                domain::format_usd_cents(collateral_cents)
            ),
        );
        self.revision = self.revision.saturating_add(1);
        self.instruments
            .instruments
            .get(&id)
            .cloned()
            .ok_or(WorldError::InstrumentNotFound(id))
    }

    /// Creates an escrowed index-basket binary contract. `legs` must name
    /// tradable catalog SKUs with positive weights summing to 10 000 bps.
    /// `threshold_cents` defaults to the reference basket value at creation.
    ///
    /// # Errors
    ///
    /// Returns `instrument_disabled`, profile/cap/validation errors or
    /// insufficient-funds when the issuer cannot escrow collateral.
    #[allow(clippy::too_many_arguments)]
    pub fn create_index_instrument(
        &mut self,
        issuer_id: &str,
        legs: Vec<InstrumentLeg>,
        threshold_cents: Option<i64>,
        collateral_cents: i64,
        expiry_ms: i64,
        now_ms: i64,
    ) -> Result<Instrument, WorldError> {
        let issuer_id = issuer_id.trim();
        self.validate_instrument_core(issuer_id, collateral_cents, expiry_ms, now_ms)?;
        let cfg = self.instrument_config();
        if legs.is_empty() || legs.len() > usize::from(cfg.max_basket_legs) {
            return Err(WorldError::InstrumentRuleViolation(
                "basket leg count is invalid".to_string(),
            ));
        }
        let mut seen = std::collections::BTreeSet::new();
        let mut weight_sum = 0i64;
        for leg in &legs {
            if leg.sku.trim().is_empty()
                || leg.weight_bps <= 0
                || !seen.insert(leg.sku.clone())
                || self.catalog.sku(&leg.sku).is_none()
                || !self.is_sku_tradable(&leg.sku)
                || sku_price_cents(self, &leg.sku).is_none()
            {
                return Err(WorldError::InstrumentRuleViolation(
                    "basket leg is invalid or not tradable".to_string(),
                ));
            }
            weight_sum = weight_sum.saturating_add(leg.weight_bps);
        }
        if weight_sum != 10_000 {
            return Err(WorldError::InstrumentRuleViolation(
                "basket weights must sum to 10000 bps".to_string(),
            ));
        }
        let reference = instrument_basket_value_cents(self, &legs).ok_or_else(|| {
            WorldError::InstrumentRuleViolation("basket reference value is unavailable".to_string())
        })?;
        let strike = threshold_cents.unwrap_or(reference);
        if strike < 0 {
            return Err(WorldError::InstrumentRuleViolation(
                "strike must be non-negative".to_string(),
            ));
        }
        let instrument = self.new_instrument_shell(
            InstrumentKind::IndexBasket,
            issuer_id,
            now_ms,
            expiry_ms,
            legs,
            strike,
            reference,
            None,
            collateral_cents,
        );
        self.record_instrument_creation(&instrument, collateral_cents, now_ms)
    }

    /// Creates an escrowed event-linked binary contract resolved at expiry by
    /// event occurrence or explicit deterministic oracle hook.
    ///
    /// # Errors
    ///
    /// Returns `instrument_disabled`, profile/cap/validation errors or
    /// insufficient-funds when the issuer cannot escrow collateral.
    pub fn create_event_instrument(
        &mut self,
        issuer_id: &str,
        event_kind: &str,
        collateral_cents: i64,
        expiry_ms: i64,
        now_ms: i64,
    ) -> Result<Instrument, WorldError> {
        let issuer_id = issuer_id.trim();
        self.validate_instrument_core(issuer_id, collateral_cents, expiry_ms, now_ms)?;
        let mut cleaned = event_kind.trim().to_string();
        if cleaned.is_empty() || cleaned.len() > MAX_INSTRUMENT_EVENT_KIND_LEN {
            return Err(WorldError::InstrumentRuleViolation(
                "event_kind must be non-empty and bounded".to_string(),
            ));
        }
        if !cleaned
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
        {
            return Err(WorldError::InstrumentRuleViolation(
                "event_kind contains invalid characters".to_string(),
            ));
        }
        truncate(&mut cleaned, MAX_INSTRUMENT_EVENT_KIND_LEN);
        let instrument = self.new_instrument_shell(
            InstrumentKind::EventLinked,
            issuer_id,
            now_ms,
            expiry_ms,
            Vec::new(),
            0,
            0,
            Some(cleaned),
            collateral_cents,
        );
        self.record_instrument_creation(&instrument, collateral_cents, now_ms)
    }

    /// Explicit deterministic oracle hook for event-linked contracts (used by
    /// T57 event markets/tests). `None` clears the explicit override.
    ///
    /// # Errors
    ///
    /// Returns `instrument_not_found` or `invalid_instrument` when already
    /// settled.
    pub fn set_instrument_oracle_outcome(
        &mut self,
        instrument_id: &str,
        outcome: Option<bool>,
    ) -> Result<(), WorldError> {
        let instrument = self
            .instruments
            .instruments
            .get_mut(instrument_id)
            .ok_or_else(|| WorldError::InstrumentNotFound(instrument_id.to_string()))?;
        if !instrument.status.is_open() {
            return Err(WorldError::InstrumentRuleViolation(
                "instrument is already settled".to_string(),
            ));
        }
        instrument.oracle_outcome = outcome;
        if outcome == Some(true) {
            instrument.observed_yes = true;
        }
        self.revision = self.revision.saturating_add(1);
        Ok(())
    }

    /// Previews an instrument trade at the current world time.
    ///
    /// # Errors
    ///
    /// Returns instrument/market/cap/funds errors.
    pub fn preview_instrument_trade(
        &self,
        actor_id: &str,
        request: &InstrumentTradeRequest,
    ) -> Result<InstrumentTradePreview, WorldError> {
        self.preview_instrument_trade_at(actor_id, request, self.world_time_ms)
    }

    /// Previews an instrument trade at an explicit effective time.
    ///
    /// # Errors
    ///
    /// Returns instrument/market/cap/funds errors.
    #[allow(clippy::too_many_lines)]
    pub fn preview_instrument_trade_at(
        &self,
        actor_id: &str,
        request: &InstrumentTradeRequest,
        now_ms: i64,
    ) -> Result<InstrumentTradePreview, WorldError> {
        self.ensure_instruments_enabled()?;
        if actor_id.trim().is_empty() {
            return Err(WorldError::ProfileNotFound);
        }
        if !self.venue_account_exists(actor_id, Wallet::Vault) {
            return Err(WorldError::ProfileNotFound);
        }
        let effective_now = self.world_time_ms.max(now_ms);
        let instrument = self
            .instruments
            .instruments
            .get(&request.instrument_id)
            .ok_or_else(|| WorldError::InstrumentNotFound(request.instrument_id.clone()))?;
        if !instrument.status.is_open() || effective_now >= instrument.expiry_ms {
            return Err(WorldError::MarketClosed);
        }
        let side = OutcomeSide::parse(&request.side)
            .ok_or_else(|| WorldError::InvalidPrediction("side must be yes or no".to_string()))?;
        let action = request.action.trim().to_ascii_lowercase();
        if action != "buy" && action != "sell" {
            return Err(WorldError::InvalidPrediction(
                "action must be buy or sell".to_string(),
            ));
        }
        let cfg = self.instrument_config();
        let position = instrument
            .positions
            .get(actor_id)
            .cloned()
            .unwrap_or_default();
        let cap = cfg.max_position_cents.max(1);
        let balance = self.venue_balance(actor_id, Wallet::Vault);
        let price_min = i64::from(cfg.price_min_cents.max(1));
        let price_max = i64::from(cfg.price_max_cents.max(cfg.price_min_cents.max(1)));
        if action == "buy" {
            let amount = request.amount_cents.unwrap_or(0);
            if amount <= 0 {
                return Err(WorldError::InvalidPrediction(
                    "amount_cents must be positive".to_string(),
                ));
            }
            let fee = Self::instrument_fee_cents(amount, instrument.fee_bps);
            let total = amount.saturating_add(fee);
            let cost_after = position.cost_basis_cents().saturating_add(amount);
            if cost_after > cap {
                return Err(WorldError::InstrumentCapExceeded(format!(
                    "position cap is {}",
                    domain::format_usd_cents(cap)
                )));
            }
            if balance < total {
                return Err(WorldError::InsufficientFunds {
                    required_cents: total,
                    available_cents: balance,
                });
            }
            let (shares, new_yes, new_no) = buy_quote(
                instrument.yes_reserve_micro,
                instrument.no_reserve_micro,
                side,
                amount,
            );
            if shares == 0 {
                return Err(WorldError::InvalidPrediction(
                    "amount too small to mint shares".to_string(),
                ));
            }
            let pool_after = instrument.pool_cash_cents.saturating_add(amount);
            if pool_after.saturating_add(instrument.collateral_cents) > cfg.max_pool_cents {
                return Err(WorldError::InstrumentCapExceeded(
                    "instrument pool cap reached".to_string(),
                ));
            }
            if !instrument.positions.contains_key(actor_id)
                && instrument.positions.len() >= MAX_INSTRUMENT_POSITIONS
            {
                return Err(WorldError::InstrumentCapExceeded(
                    "instrument position count cap reached".to_string(),
                ));
            }
            let cap_shares = u64::try_from(cfg.max_payout_cents.max(1))
                .unwrap_or(u64::MAX)
                .saturating_mul(10_000);
            let outstanding_side =
                Self::instrument_outstanding_shares(instrument, side).saturating_add(shares);
            if outstanding_side > cap_shares {
                return Err(WorldError::InstrumentCapExceeded(
                    "instrument payout cap reached".to_string(),
                ));
            }
            let yes_out = Self::instrument_outstanding_shares(instrument, OutcomeSide::Yes)
                .saturating_add(if side == OutcomeSide::Yes { shares } else { 0 });
            let no_out = Self::instrument_outstanding_shares(instrument, OutcomeSide::No)
                .saturating_add(if side == OutcomeSide::No { shares } else { 0 });
            let yes_payout = micro_to_cents(yes_out, 100);
            let no_payout = micro_to_cents(no_out, 100);
            let existing_cost: i64 = instrument.positions.values().fold(0i64, |sum, position| {
                sum.saturating_add(position.cost_basis_cents())
            });
            let void_cost = existing_cost.saturating_add(amount);
            let max_liability = yes_payout.max(no_payout).max(void_cost);
            let backing = instrument
                .pool_cash_cents
                .saturating_add(amount)
                .saturating_add(instrument.collateral_cents);
            if max_liability > backing {
                return Err(WorldError::InstrumentCapExceeded(
                    "instrument solvency limit reached".to_string(),
                ));
            }
            let new_price = price_yes_cents(new_yes, new_no, price_min, price_max);
            let avg_price = if shares > 0 {
                amount
                    .saturating_mul(1_000_000)
                    .checked_div(i64::try_from(shares).unwrap_or(1).max(1))
                    .unwrap_or(0)
            } else {
                0
            };
            let max_payout = micro_to_cents(shares, 100);
            Ok(InstrumentTradePreview {
                instrument_id: instrument.id.clone(),
                side,
                action,
                amount_cents: amount,
                shares_micro: shares,
                avg_price_cents: avg_price,
                fee_cents: fee,
                total_debit_cents: total,
                net_credit_cents: 0,
                new_price_yes_cents: new_price,
                max_payout_cents: max_payout,
                balance_after_cents: balance.saturating_sub(total),
                position_cost_after_cents: cost_after,
                cap_cents: cap,
            })
        } else {
            let held = match side {
                OutcomeSide::Yes => position.yes_micro,
                OutcomeSide::No => position.no_micro,
            };
            let shares = if request.sell_all {
                held
            } else {
                request.shares_micro.unwrap_or(0)
            };
            if shares == 0 || shares > held {
                return Err(WorldError::InsufficientShares {
                    requested: shares,
                    available: held,
                });
            }
            let Some((gross_raw, _retired, new_yes, new_no)) = sell_quote(
                instrument.yes_reserve_micro,
                instrument.no_reserve_micro,
                side,
                shares,
            ) else {
                return Err(WorldError::InvalidPrediction(
                    "sell cannot be quoted".to_string(),
                ));
            };
            let gross = gross_raw.min(instrument.pool_cash_cents).max(0);
            let fee = Self::instrument_fee_cents(gross, instrument.fee_bps);
            let net = gross.saturating_sub(fee);
            let total_cost = match side {
                OutcomeSide::Yes => position.yes_cost_cents,
                OutcomeSide::No => position.no_cost_cents,
            };
            let basis_removed = mul_div_sat(
                total_cost,
                i64::try_from(shares).unwrap_or(i64::MAX),
                i64::try_from(held).unwrap_or(1),
            );
            let cost_after = position
                .cost_basis_cents()
                .saturating_sub(basis_removed)
                .max(0);
            let new_price = price_yes_cents(new_yes, new_no, price_min, price_max);
            Ok(InstrumentTradePreview {
                instrument_id: instrument.id.clone(),
                side,
                action,
                amount_cents: 0,
                shares_micro: shares,
                avg_price_cents: if shares > 0 {
                    gross
                        .saturating_mul(1_000_000)
                        .checked_div(i64::try_from(shares).unwrap_or(1).max(1))
                        .unwrap_or(0)
                        .max(0)
                } else {
                    0
                },
                fee_cents: fee,
                total_debit_cents: 0,
                net_credit_cents: net,
                new_price_yes_cents: new_price,
                max_payout_cents: 0,
                balance_after_cents: balance.saturating_add(net),
                position_cost_after_cents: cost_after,
                cap_cents: cap,
            })
        }
    }

    /// Executes an instrument trade at the current world time.
    ///
    /// # Errors
    ///
    /// Returns the same structured errors as preview execution.
    #[allow(clippy::too_many_lines)]
    pub fn execute_instrument_trade(
        &mut self,
        actor_id: &str,
        request: &InstrumentTradeRequest,
        now_ms: i64,
    ) -> Result<InstrumentTradeResult, WorldError> {
        self.ensure_instruments_enabled()?;
        let preview = self.preview_instrument_trade_at(actor_id, request, now_ms)?;
        let instrument_id = preview.instrument_id.clone();
        let instrument = self
            .instruments
            .instruments
            .get(&instrument_id)
            .cloned()
            .ok_or_else(|| WorldError::InstrumentNotFound(instrument_id.clone()))?;
        let old_price = instrument.price_yes_cents;
        let mut position = instrument
            .positions
            .get(actor_id)
            .cloned()
            .unwrap_or_default();
        let mut realized = 0i64;
        let new_yes;
        let new_no;
        let pool_delta;
        let mut tape_action = preview.action.clone();
        if preview.action == "buy" {
            let amount = preview.amount_cents;
            let fee = preview.fee_cents;
            self.debit_venue_wallet(
                actor_id,
                Wallet::Vault,
                preview.total_debit_cents,
                LedgerKind::InstrumentTrade,
                Some(instrument_id.clone()),
                "Instrument trade buy",
                now_ms,
            )?;
            if fee > 0 {
                crate::economy::house_collect_fee(
                    self,
                    fee,
                    Some(instrument_id.clone()),
                    "Instrument trading fee",
                    now_ms,
                )?;
                self.record_fee_paid(actor_id, fee);
            }
            let (shares, y, n) = buy_quote(
                instrument.yes_reserve_micro,
                instrument.no_reserve_micro,
                preview.side,
                amount,
            );
            new_yes = y;
            new_no = n;
            pool_delta = amount;
            match preview.side {
                OutcomeSide::Yes => {
                    position.yes_micro = position.yes_micro.saturating_add(shares);
                    position.yes_cost_cents = position.yes_cost_cents.saturating_add(amount);
                }
                OutcomeSide::No => {
                    position.no_micro = position.no_micro.saturating_add(shares);
                    position.no_cost_cents = position.no_cost_cents.saturating_add(amount);
                }
            }
        } else {
            let held = match preview.side {
                OutcomeSide::Yes => position.yes_micro,
                OutcomeSide::No => position.no_micro,
            };
            let shares = preview.shares_micro;
            let Some((gross_raw, _retired, y, n)) = sell_quote(
                instrument.yes_reserve_micro,
                instrument.no_reserve_micro,
                preview.side,
                shares,
            ) else {
                return Err(WorldError::InvalidPrediction(
                    "sell cannot be quoted".to_string(),
                ));
            };
            let gross = gross_raw.min(instrument.pool_cash_cents).max(0);
            let fee = Self::instrument_fee_cents(gross, instrument.fee_bps);
            let net = gross.saturating_sub(fee);
            let total_cost = match preview.side {
                OutcomeSide::Yes => position.yes_cost_cents,
                OutcomeSide::No => position.no_cost_cents,
            };
            let basis_removed = mul_div_sat(
                total_cost,
                i64::try_from(shares).unwrap_or(i64::MAX),
                i64::try_from(held).unwrap_or(1),
            );
            if net > 0 {
                self.credit_venue_wallet(
                    actor_id,
                    Wallet::Vault,
                    net,
                    LedgerKind::InstrumentTrade,
                    Some(instrument_id.clone()),
                    "Instrument trade sell",
                    now_ms,
                );
            }
            if fee > 0 {
                crate::economy::house_collect_fee(
                    self,
                    fee,
                    Some(instrument_id.clone()),
                    "Instrument trading fee",
                    now_ms,
                )?;
                self.record_fee_paid(actor_id, fee);
            }
            realized = net.saturating_sub(basis_removed);
            match preview.side {
                OutcomeSide::Yes => {
                    position.yes_micro = position.yes_micro.saturating_sub(shares);
                    position.yes_cost_cents = position.yes_cost_cents.saturating_sub(basis_removed);
                }
                OutcomeSide::No => {
                    position.no_micro = position.no_micro.saturating_sub(shares);
                    position.no_cost_cents = position.no_cost_cents.saturating_sub(basis_removed);
                }
            }
            position.realized_pnl_cents = position.realized_pnl_cents.saturating_add(realized);
            new_yes = y;
            new_no = n;
            pool_delta = -gross;
            tape_action = "sell".to_string();
        }
        let fee_collected = preview.fee_cents;
        let cfg = self.instrument_config();
        let price_min = i64::from(cfg.price_min_cents.max(1));
        let price_max = i64::from(cfg.price_max_cents.max(cfg.price_min_cents.max(1)));
        let price_after = price_yes_cents(new_yes, new_no, price_min, price_max);
        let event_id = self.instruments.next_event_id;
        self.instruments.next_event_id = event_id.saturating_add(1);
        let event = InstrumentEvent {
            id: event_id,
            at_ms: now_ms,
            instrument_id: instrument_id.clone(),
            actor_id: actor_id.to_string(),
            kind: "trade".to_string(),
            side: Some(preview.side),
            action: tape_action,
            amount_cents: if preview.action == "buy" {
                preview.amount_cents
            } else {
                preview.net_credit_cents
            },
            fee_cents: fee_collected,
            price_cents: price_after,
            note: format!(
                "{} {} at {}¢ (YES {}¢ -> {}¢)",
                preview.action,
                preview.side.as_str(),
                old_price,
                old_price,
                price_after
            ),
        };
        self.push_instrument_event(event.clone());
        let stored_position = if position.is_empty() {
            None
        } else {
            Some(position.clone())
        };
        {
            let stored = self
                .instruments
                .instruments
                .get_mut(&instrument_id)
                .ok_or_else(|| WorldError::InstrumentNotFound(instrument_id.clone()))?;
            stored.yes_reserve_micro = new_yes;
            stored.no_reserve_micro = new_no;
            stored.pool_cash_cents = stored.pool_cash_cents.saturating_add(pool_delta).max(0);
            stored.price_yes_cents = price_after;
            stored.last_price_cents = price_after;
            stored.trade_count = stored.trade_count.saturating_add(1);
            stored.total_volume_cents =
                stored
                    .total_volume_cents
                    .saturating_add(if preview.action == "buy" {
                        preview.amount_cents
                    } else {
                        preview.net_credit_cents
                    });
            stored.total_fees_cents = stored.total_fees_cents.saturating_add(fee_collected);
            stored.price_history.push(InstrumentPricePoint {
                at_ms: now_ms,
                price_yes_cents: price_after,
                price_no_cents: (100 - price_after).clamp(price_min, price_max),
                yes_reserve_micro: new_yes,
                no_reserve_micro: new_no,
            });
            if stored.price_history.len() > MAX_INSTRUMENT_PRICE_HISTORY {
                let overflow = stored.price_history.len() - MAX_INSTRUMENT_PRICE_HISTORY;
                stored.price_history.drain(0..overflow);
            }
            if let Some(position) = stored_position {
                stored.positions.insert(actor_id.to_string(), position);
            } else {
                stored.positions.remove(actor_id);
            }
        }
        self.instruments.total_volume_cents =
            self.instruments
                .total_volume_cents
                .saturating_add(if preview.action == "buy" {
                    preview.amount_cents
                } else {
                    preview.net_credit_cents
                });
        self.instruments.total_fees_cents = self
            .instruments
            .total_fees_cents
            .saturating_add(fee_collected);
        self.record_instrument_realized(actor_id, &instrument_id, realized, now_ms);
        self.revision = self.revision.saturating_add(1);
        let balance = self.venue_balance(actor_id, Wallet::Vault);
        let mut result_preview = preview;
        result_preview.balance_after_cents = balance;
        result_preview.new_price_yes_cents = price_after;
        result_preview.position_cost_after_cents = position.cost_basis_cents();
        let instrument_after = self
            .instruments
            .instruments
            .get(&instrument_id)
            .cloned()
            .ok_or(WorldError::InstrumentNotFound(instrument_id))?;
        Ok(InstrumentTradeResult {
            preview: result_preview,
            event,
            realized_pnl_cents: realized,
            position,
            balance_cents: balance,
            instrument: instrument_after,
        })
    }

    fn record_instrument_realized(
        &mut self,
        actor_id: &str,
        instrument_id: &str,
        realized: i64,
        now_ms: i64,
    ) {
        if realized == 0 || self.profile(actor_id).is_none() {
            return;
        }
        let mut event = crate::progression::events::ProgressEvent::new(
            domain::enums::ObjectiveKind::RealizedProfit,
            1,
        );
        event.venue = Some("instrument".to_string());
        event.source = Some("instrument".to_string());
        event.realized_cents = realized;
        event.value_cents = realized.abs();
        event.at_ms = Some(now_ms);
        let _ = instrument_id;
        self.record_progress_event(actor_id, event);
    }
}
