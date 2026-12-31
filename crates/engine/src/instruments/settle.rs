use domain::enums::Wallet;

use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::predictions::micro_to_cents;
use crate::valuation::mul_div_sat;
use crate::world::World;

use super::cpmm::instrument_basket_value_cents;
use super::types::{
    Instrument, InstrumentKind, InstrumentPosition, InstrumentPricePoint, InstrumentResolution,
    InstrumentStatus, MAX_INSTRUMENT_PRICE_HISTORY,
};

impl World {
    /// Computes the deterministic resolution of an instrument at current state.
    #[must_use]
    pub fn resolve_instrument_outcome(&self, instrument: &Instrument) -> InstrumentResolution {
        self.resolve_instrument_outcome_at(instrument, self.world_time_ms)
    }

    /// Computes the deterministic resolution of an instrument as of `as_of_ms`
    /// (public events with start time in `[created_at_ms, as_of_ms]` only).
    #[must_use]
    pub fn resolve_instrument_outcome_at(
        &self,
        instrument: &Instrument,
        as_of_ms: i64,
    ) -> InstrumentResolution {
        match instrument.kind {
            InstrumentKind::IndexBasket => {
                let Some(value) = instrument_basket_value_cents(self, &instrument.legs) else {
                    return InstrumentResolution::Void("missing basket leg price".to_string());
                };
                if value > instrument.strike_cents {
                    InstrumentResolution::Yes
                } else {
                    InstrumentResolution::No
                }
            }
            InstrumentKind::EventLinked => {
                if let Some(outcome) = instrument.oracle_outcome {
                    return if outcome {
                        InstrumentResolution::Yes
                    } else {
                        InstrumentResolution::No
                    };
                }
                if instrument.observed_yes {
                    return InstrumentResolution::Yes;
                }
                let Some(kind) = instrument.event_kind.as_deref() else {
                    return InstrumentResolution::Void("missing event kind".to_string());
                };
                if let Some(outcome) =
                    self.market_event_outcome_for_kind(kind, instrument.created_at_ms, as_of_ms)
                {
                    return if outcome {
                        InstrumentResolution::Yes
                    } else {
                        InstrumentResolution::No
                    };
                }
                let occurred = self.world_events.events.iter().any(|event| {
                    event.kind == kind
                        && event.start_at_ms >= instrument.created_at_ms
                        && event.start_at_ms <= as_of_ms
                }) || self
                    .current_active_event_kinds(as_of_ms)
                    .iter()
                    .any(|active| active == kind);
                if occurred {
                    InstrumentResolution::Yes
                } else {
                    InstrumentResolution::No
                }
            }
        }
    }

    /// Returns and records deterministic oracle observation for event-linked
    /// instruments (`observed_yes` when event active now). T57 hook.
    pub fn observe_instruments(&mut self, now_ms: i64) {
        if self.instruments.instruments.is_empty() {
            return;
        }
        let active = self.current_active_event_kinds(now_ms);
        if active.is_empty() {
            return;
        }
        for instrument in self.instruments.instruments.values_mut() {
            if instrument.status.is_open()
                && instrument.kind == InstrumentKind::EventLinked
                && let Some(kind) = instrument.event_kind.as_deref()
                && active.iter().any(|value| value == kind)
            {
                instrument.observed_yes = true;
            }
        }
    }

    /// Instrument tick hook: observes event-linked contracts and settles any
    /// open instrument whose expiry has been reached. Idempotent per state.
    pub fn on_instruments_tick(&mut self, tick_end_ms: i64) {
        if self.instruments.instruments.is_empty() {
            return;
        }
        self.observe_instruments(tick_end_ms);
        let due: Vec<String> = self
            .instruments
            .instruments
            .values()
            .filter(|instrument| instrument.status.is_open() && tick_end_ms >= instrument.expiry_ms)
            .map(|instrument| instrument.id.clone())
            .collect();
        for id in due {
            let _ = self.settle_instrument(&id, tick_end_ms);
        }
    }

    /// Settles an instrument at expiry (or already-settled idempotently).
    ///
    /// # Errors
    ///
    /// Returns `instrument_not_found` for unknown ids and account/ledger
    /// errors from settlement credit legs.
    pub fn settle_instrument(
        &mut self,
        instrument_id: &str,
        now_ms: i64,
    ) -> Result<Instrument, WorldError> {
        let Some(instrument) = self.instruments.instruments.get(instrument_id).cloned() else {
            return Err(WorldError::InstrumentNotFound(instrument_id.to_string()));
        };
        if !instrument.status.is_open() {
            return Ok(instrument);
        }
        if now_ms < instrument.expiry_ms {
            return Err(WorldError::InstrumentRuleViolation(
                "instrument has not expired yet".to_string(),
            ));
        }
        let resolution = self.resolve_instrument_outcome_at(&instrument, now_ms);
        self.settle_instrument_with_resolution(instrument_id, resolution, now_ms)
    }

    /// Voids an open instrument before/at expiry, refunding remaining cost
    /// basis from escrow and returning residuals to the issuer.
    ///
    /// # Errors
    ///
    /// Returns `instrument_not_found`, `instrument_disabled` or ledger errors.
    pub fn void_instrument(
        &mut self,
        instrument_id: &str,
        reason: &str,
        now_ms: i64,
    ) -> Result<Instrument, WorldError> {
        let Some(instrument) = self.instruments.instruments.get(instrument_id).cloned() else {
            return Err(WorldError::InstrumentNotFound(instrument_id.to_string()));
        };
        if !instrument.status.is_open() {
            return Ok(instrument);
        }
        let detail = if reason.trim().is_empty() {
            "Instrument voided".to_string()
        } else {
            format!("Void: {}", reason.trim())
        };
        self.settle_instrument_with_resolution(
            instrument_id,
            InstrumentResolution::Void(detail),
            now_ms,
        )
    }

    #[allow(clippy::too_many_lines)]
    fn settle_instrument_with_resolution(
        &mut self,
        instrument_id: &str,
        resolution: InstrumentResolution,
        now_ms: i64,
    ) -> Result<Instrument, WorldError> {
        let instrument = self
            .instruments
            .instruments
            .get(instrument_id)
            .cloned()
            .ok_or_else(|| WorldError::InstrumentNotFound(instrument_id.to_string()))?;
        if !instrument.status.is_open() {
            return Ok(instrument);
        }
        let (status, outcome, detail) = match resolution {
            InstrumentResolution::Yes => (
                InstrumentStatus::Settled,
                Some(true),
                "Resolved YES".to_string(),
            ),
            InstrumentResolution::No => (
                InstrumentStatus::Settled,
                Some(false),
                "Resolved NO".to_string(),
            ),
            InstrumentResolution::Void(reason) => (InstrumentStatus::Void, None, reason),
        };
        let mut required: Vec<(String, InstrumentPosition, i64)> = Vec::new();
        let mut total_required = 0i64;
        for (actor_id, position) in &instrument.positions {
            if position.is_empty() {
                continue;
            }
            let raw_payout = match outcome {
                Some(true) => micro_to_cents(position.yes_micro, 100),
                Some(false) => micro_to_cents(position.no_micro, 100),
                None => position.cost_basis_cents().max(0),
            };
            total_required = total_required.saturating_add(raw_payout);
            required.push((actor_id.clone(), position.clone(), raw_payout));
        }
        let available = instrument
            .pool_cash_cents
            .max(0)
            .saturating_add(instrument.collateral_cents.max(0));
        let shortfall = total_required > available && total_required > 0;
        let mut allocations: Vec<(String, InstrumentPosition, i64, i64)> = required
            .into_iter()
            .map(|(actor_id, position, raw_payout)| {
                let payout = if shortfall {
                    mul_div_sat(raw_payout, available, total_required)
                } else {
                    raw_payout
                };
                (actor_id, position, raw_payout, payout)
            })
            .collect();
        let mut total_payout = allocations
            .iter()
            .fold(0i64, |sum, (_, _, _, payout)| sum.saturating_add(*payout));
        if shortfall && total_payout < available {
            // Distribute shortfall rounding dust deterministically to positive
            // holders instead of returning it to the defaulting issuer.
            let mut dust = available.saturating_sub(total_payout);
            while dust > 0 {
                let before = dust;
                for (_, _, raw_payout, payout) in &mut allocations {
                    if dust == 0 {
                        break;
                    }
                    if *raw_payout > 0 {
                        *payout = payout.saturating_add(1);
                        total_payout = total_payout.saturating_add(1);
                        dust -= 1;
                    }
                }
                if dust == before {
                    break;
                }
            }
            if dust > 0
                && let Some((_, _, _, payout)) =
                    allocations.iter_mut().find(|(_, _, raw, _)| *raw > 0)
            {
                *payout = payout.saturating_add(dust);
                total_payout = total_payout.saturating_add(dust);
            }
        }
        let mut actor_updates = Vec::new();
        let issuer_exists = self.venue_account_exists(&instrument.issuer_id, Wallet::Vault);
        let issuer_recipient = if issuer_exists {
            instrument.issuer_id.clone()
        } else {
            crate::vault::state::HOUSE_TREASURY_ACTOR.to_string()
        };
        for (actor_id, position, _raw_payout, payout) in allocations {
            let basis = position.cost_basis_cents();
            let realized = payout.saturating_sub(basis);
            if payout > 0 {
                let recipient = if self.venue_account_exists(&actor_id, Wallet::Vault) {
                    actor_id.clone()
                } else if issuer_exists {
                    instrument.issuer_id.clone()
                } else {
                    crate::vault::state::HOUSE_TREASURY_ACTOR.to_string()
                };
                let note = if recipient == actor_id {
                    format!("Instrument {} payout", status.as_str())
                } else {
                    format!("Instrument {} holder payout fallback", status.as_str())
                };
                self.credit_venue_wallet(
                    &recipient,
                    Wallet::Vault,
                    payout,
                    LedgerKind::InstrumentSettlement,
                    Some(instrument_id.to_string()),
                    &note,
                    now_ms,
                );
            }
            let after = InstrumentPosition {
                yes_micro: 0,
                no_micro: 0,
                yes_cost_cents: 0,
                no_cost_cents: 0,
                realized_pnl_cents: position.realized_pnl_cents.saturating_add(realized),
            };
            actor_updates.push((actor_id, after));
        }
        let residual = if shortfall {
            0
        } else {
            available.saturating_sub(total_payout).max(0)
        };
        if residual > 0 {
            self.credit_venue_wallet(
                &issuer_recipient,
                Wallet::Vault,
                residual,
                LedgerKind::InstrumentSettlement,
                Some(instrument_id.to_string()),
                &format!(
                    "Instrument {} residual returned ({})",
                    status.as_str(),
                    domain::format_usd_cents(residual)
                ),
                now_ms,
            );
        }
        let unpaid = total_required.saturating_sub(total_payout).max(0);
        let resolved_price = match outcome {
            Some(true) => 100,
            Some(false) => 0,
            None => 50,
        };
        if let Some(stored) = self.instruments.instruments.get_mut(instrument_id) {
            stored.status = status;
            stored.resolved_outcome = outcome;
            stored.settled_at_ms = Some(now_ms);
            stored.resolution_detail.clone_from(&detail);
            stored.total_payout_cents = stored.total_payout_cents.saturating_add(total_payout);
            stored.pool_cash_cents = 0;
            stored.collateral_cents = 0;
            stored.last_price_cents = resolved_price;
            stored.price_yes_cents = resolved_price.clamp(1, 99);
            for (actor_id, position) in actor_updates {
                if position.is_empty() {
                    stored.positions.remove(&actor_id);
                } else {
                    stored.positions.insert(actor_id, position);
                }
            }
            stored.price_history.push(InstrumentPricePoint {
                at_ms: now_ms,
                price_yes_cents: stored.price_yes_cents,
                price_no_cents: (100 - stored.price_yes_cents).clamp(1, 99),
                yes_reserve_micro: stored.yes_reserve_micro,
                no_reserve_micro: stored.no_reserve_micro,
            });
            if stored.price_history.len() > MAX_INSTRUMENT_PRICE_HISTORY {
                let overflow = stored.price_history.len() - MAX_INSTRUMENT_PRICE_HISTORY;
                stored.price_history.drain(0..overflow);
            }
        }
        if status == InstrumentStatus::Void {
            self.instruments.void_count = self.instruments.void_count.saturating_add(1);
        } else {
            self.instruments.settled_count = self.instruments.settled_count.saturating_add(1);
        }
        self.instruments.total_payouts_cents = self
            .instruments
            .total_payouts_cents
            .saturating_add(total_payout);
        self.instruments.total_issuer_refunds_cents = self
            .instruments
            .total_issuer_refunds_cents
            .saturating_add(residual);
        self.instruments.total_unpaid_cents =
            self.instruments.total_unpaid_cents.saturating_add(unpaid);
        let _ = self.next_instrument_event(
            now_ms,
            instrument_id,
            "house",
            "settle",
            None,
            status.as_str(),
            total_payout,
            0,
            resolved_price,
            detail,
        );
        self.revision = self.revision.saturating_add(1);
        self.instruments
            .instruments
            .get(instrument_id)
            .cloned()
            .ok_or_else(|| WorldError::InstrumentNotFound(instrument_id.to_string()))
    }

    /// Read helper: mark-to-market value of an actor's open instrument
    /// positions in cents.
    #[must_use]
    pub fn instrument_position_value_cents(&self, actor_id: &str) -> i64 {
        let mut total = 0i64;
        for instrument in self.instruments.instruments.values() {
            if !instrument.status.is_open() {
                continue;
            }
            let Some(position) = instrument.positions.get(actor_id) else {
                continue;
            };
            let yes_price = instrument.price_yes_cents.max(0);
            let no_price = (100 - yes_price).max(0);
            total = total.saturating_add(
                micro_to_cents(position.yes_micro, yes_price)
                    .saturating_add(micro_to_cents(position.no_micro, no_price)),
            );
        }
        total
    }

    /// Hydrates/clamps instrument state. Disabled configs preserve non-empty
    /// escrow-backed state (clamped) so money supply/conservation is not
    /// destroyed; only empty defaults remain omitted, and new creation/trading
    /// stays blocked while existing contracts may settle/void.
    pub(crate) fn hydrate_instruments(&mut self) -> Result<(), WorldError> {
        let cfg = self.rules.simulation.instruments.clone();
        self.instruments
            .clamp_caps(usize::try_from(cfg.max_instruments).unwrap_or(usize::MAX))
    }
}
