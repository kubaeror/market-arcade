//! Task T45 config-gated index-basket and event-linked derivative instruments.
//!
//! Instruments are fully escrow-backed binary contracts settled in Vault
//! Balance: the issuer locks deterministic collateral, traders buy/sell YES/NO
//! shares through the existing integer CPMM math, fees route to the House
//! Treasury, and settlement pays winning shares from pool cash + collateral
//! and returns any residual to the issuer. Every cash leg uses the existing
//! ledger/accounts so money supply is conserved. The entire module is disabled
//! by default (`simulation.instruments.enabled = false`): creation/trading
//! return [`WorldError::InstrumentDisabled`], state stays empty and snapshots
//! omit the `instruments` field. T57 event/tournament markets can create
//! event-linked contracts and feed deterministic oracle outcomes through
//! [`World::set_instrument_oracle_outcome`].

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use domain::enums::Wallet;
use domain::money::mul_div_half_up;

use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::predictions::OutcomeSide;
use crate::predictions::{buy_quote, micro_to_cents, sell_quote};
use crate::valuation::mul_div_sat;
use crate::world::World;

/// Hard cap on positions retained per instrument.
pub const MAX_INSTRUMENT_POSITIONS: usize = 128;
/// Hard cap on price-history points per instrument.
pub const MAX_INSTRUMENT_PRICE_HISTORY: usize = 64;
/// Hard cap on bounded instrument event/tape entries.
pub const MAX_INSTRUMENT_EVENTS: usize = 256;
/// Hard cap on stored event-kind bytes.
pub const MAX_INSTRUMENT_EVENT_KIND_LEN: usize = 64;

const fn one() -> u64 {
    1
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_i64(value: &i64) -> bool {
    *value == 0
}

/// Kind of config-gated instrument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstrumentKind {
    /// Binary contract on a weighted multi-SKU index basket level.
    IndexBasket,
    /// Binary contract linked to an event kind/oracle outcome.
    EventLinked,
}

impl InstrumentKind {
    /// Stable `snake_case` key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::IndexBasket => "index_basket",
            Self::EventLinked => "event_linked",
        }
    }
}

/// Lifecycle status of an instrument.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InstrumentStatus {
    /// Open for trading until expiry.
    Open,
    /// Settled with a YES/NO outcome.
    Settled,
    /// Voided; cost basis refunded from escrow.
    Void,
}

impl InstrumentStatus {
    /// Stable `snake_case` key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Settled => "settled",
            Self::Void => "void",
        }
    }

    /// Whether the instrument is still tradable/settleable.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Open)
    }
}

/// One weighted leg of an index-basket instrument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentLeg {
    /// Catalog SKU id.
    pub sku: String,
    /// Weight in bps (legs must sum exactly to 10 000).
    pub weight_bps: i64,
}

/// One actor's binary position in an instrument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InstrumentPosition {
    /// YES micro-shares held.
    #[serde(default)]
    pub yes_micro: u64,
    /// NO micro-shares held.
    #[serde(default)]
    pub no_micro: u64,
    /// YES cost basis in cents (excluding fees).
    #[serde(default)]
    pub yes_cost_cents: i64,
    /// NO cost basis in cents (excluding fees).
    #[serde(default)]
    pub no_cost_cents: i64,
    /// Realized `PnL` in cents across sells/settlement.
    #[serde(default)]
    pub realized_pnl_cents: i64,
}

impl InstrumentPosition {
    /// Whether no outcome shares remain.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.yes_micro == 0 && self.no_micro == 0
    }

    /// Total remaining cost basis.
    #[must_use]
    pub fn cost_basis_cents(&self) -> i64 {
        self.yes_cost_cents.saturating_add(self.no_cost_cents)
    }
}

/// One bounded instrument price-history point.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentPricePoint {
    /// Game timestamp.
    pub at_ms: i64,
    /// YES price in cents.
    pub price_yes_cents: i64,
    /// NO price in cents.
    pub price_no_cents: i64,
    /// YES reserve in micro-shares.
    pub yes_reserve_micro: i64,
    /// NO reserve in micro-shares.
    pub no_reserve_micro: i64,
}

/// One bounded public instrument trade/settlement event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentEvent {
    /// Monotonic event id.
    pub id: u64,
    /// Game timestamp.
    pub at_ms: i64,
    /// Instrument id.
    pub instrument_id: String,
    /// Actor/counterparty (`house` for settlement events).
    pub actor_id: String,
    /// Event kind (`create`, `trade`, `settle`, `void`).
    pub kind: String,
    /// Outcome side for trades.
    #[serde(default)]
    pub side: Option<OutcomeSide>,
    /// Action (`buy`, `sell`, `settle`, `void`).
    pub action: String,
    /// Notional amount in cents.
    #[serde(default)]
    pub amount_cents: i64,
    /// Fee in cents.
    #[serde(default)]
    pub fee_cents: i64,
    /// Price/outcome display value.
    #[serde(default)]
    pub price_cents: i64,
    /// Short note.
    #[serde(default)]
    pub note: String,
}

/// One escrow-backed derivative instrument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instrument {
    /// Stable id (`inst_000001`).
    pub id: String,
    /// Monotonic serial.
    #[serde(default)]
    pub serial: u64,
    /// Instrument kind.
    pub kind: InstrumentKind,
    /// Issuer/collateral provider actor.
    pub issuer_id: String,
    /// Creation timestamp.
    pub created_at_ms: i64,
    /// Expiry/settlement timestamp.
    pub expiry_ms: i64,
    /// Settlement timestamp when settled/voided.
    #[serde(default)]
    pub settled_at_ms: Option<i64>,
    /// Lifecycle status.
    pub status: InstrumentStatus,
    /// Weighted legs for index baskets (empty for event contracts).
    #[serde(default)]
    pub legs: Vec<InstrumentLeg>,
    /// Strike level in cents for index contracts (reference value if omitted).
    #[serde(default)]
    pub strike_cents: i64,
    /// Reference index value captured at creation.
    #[serde(default)]
    pub reference_index_cents: i64,
    /// Event kind for event-linked contracts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event_kind: Option<String>,
    /// Trading fee in bps.
    pub fee_bps: i64,
    /// YES CPMM reserve in micro-shares.
    pub yes_reserve_micro: i64,
    /// NO CPMM reserve in micro-shares.
    pub no_reserve_micro: i64,
    /// Cash escrowed from buys not yet paid out on sells.
    pub pool_cash_cents: i64,
    /// Collateral escrowed from the issuer at creation.
    pub collateral_cents: i64,
    /// Current YES price in cents.
    pub price_yes_cents: i64,
    /// Last price in cents.
    pub last_price_cents: i64,
    /// Cumulative traded gross volume in cents.
    #[serde(default)]
    pub total_volume_cents: i64,
    /// Cumulative fees in cents.
    #[serde(default)]
    pub total_fees_cents: i64,
    /// Cumulative trade count.
    #[serde(default)]
    pub trade_count: u64,
    /// Auto-observed event flag.
    #[serde(default)]
    pub observed_yes: bool,
    /// Explicit deterministic oracle outcome hook for T57.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oracle_outcome: Option<bool>,
    /// Resolved outcome (`Some(true)` YES, `Some(false)` NO).
    #[serde(default)]
    pub resolved_outcome: Option<bool>,
    /// Resolution detail/void reason.
    #[serde(default)]
    pub resolution_detail: String,
    /// Total settlement payouts in cents.
    #[serde(default)]
    pub total_payout_cents: i64,
    /// Bounded price history.
    #[serde(default)]
    pub price_history: Vec<InstrumentPricePoint>,
    /// Actor positions.
    #[serde(default)]
    pub positions: BTreeMap<String, InstrumentPosition>,
}

/// Persisted sparse instrument state (omitted while empty).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentsState {
    /// Instruments keyed by id.
    #[serde(default)]
    pub instruments: BTreeMap<String, Instrument>,
    /// Next instrument serial.
    #[serde(default = "one")]
    pub next_serial: u64,
    /// Bounded event log.
    #[serde(default)]
    pub events: Vec<InstrumentEvent>,
    /// Next event id.
    #[serde(default = "one")]
    pub next_event_id: u64,
    /// Cumulative settled instruments.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub settled_count: u64,
    /// Cumulative voided instruments.
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub void_count: u64,
    /// Cumulative gross volume.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub total_volume_cents: i64,
    /// Cumulative fees routed to the house.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub total_fees_cents: i64,
    /// Cumulative payouts to holders.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub total_payouts_cents: i64,
    /// Cumulative residual returned to issuers.
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub total_issuer_refunds_cents: i64,
    /// Cumulative unpaid shortfall (should remain zero under solvency caps).
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub total_unpaid_cents: i64,
}

impl Default for InstrumentsState {
    fn default() -> Self {
        Self {
            instruments: BTreeMap::new(),
            next_serial: 1,
            events: Vec::new(),
            next_event_id: 1,
            settled_count: 0,
            void_count: 0,
            total_volume_cents: 0,
            total_fees_cents: 0,
            total_payouts_cents: 0,
            total_issuer_refunds_cents: 0,
            total_unpaid_cents: 0,
        }
    }
}

impl InstrumentsState {
    /// Whether no instrument state/counters have been recorded.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.instruments.is_empty()
            && self.events.is_empty()
            && self.next_serial <= 1
            && self.next_event_id <= 1
            && self.settled_count == 0
            && self.void_count == 0
            && self.total_volume_cents == 0
            && self.total_fees_cents == 0
            && self.total_payouts_cents == 0
            && self.total_issuer_refunds_cents == 0
            && self.total_unpaid_cents == 0
    }

    fn clamp_caps(&mut self, max_instruments: usize) -> Result<(), WorldError> {
        if self.next_serial == 0 {
            self.next_serial = 1;
        }
        if self.next_event_id == 0 {
            self.next_event_id = 1;
        }
        if self.events.len() > MAX_INSTRUMENT_EVENTS {
            let overflow = self.events.len() - MAX_INSTRUMENT_EVENTS;
            self.events.drain(0..overflow);
        }
        while self.instruments.len() > max_instruments {
            let victim = self
                .instruments
                .iter()
                .filter(|(_, instrument)| !instrument.status.is_open())
                .min_by(|(left_id, left), (right_id, right)| {
                    left.settled_at_ms
                        .unwrap_or(i64::MAX)
                        .cmp(&right.settled_at_ms.unwrap_or(i64::MAX))
                        .then_with(|| left_id.cmp(right_id))
                })
                .map(|(id, _)| id.clone());
            let Some(victim) = victim else {
                return Err(WorldError::Snapshot(format!(
                    "snapshot has {} open instruments exceeding cap {max_instruments}",
                    self.instruments.len()
                )));
            };
            self.instruments.remove(&victim);
        }
        for instrument in self.instruments.values_mut() {
            instrument.price_yes_cents = instrument.price_yes_cents.clamp(0, 100);
            instrument.last_price_cents = instrument.last_price_cents.clamp(0, 100);
            instrument.fee_bps = instrument.fee_bps.clamp(0, 10_000);
            instrument.collateral_cents = instrument.collateral_cents.max(0);
            instrument.pool_cash_cents = instrument.pool_cash_cents.max(0);
            if instrument.price_history.len() > MAX_INSTRUMENT_PRICE_HISTORY {
                let overflow = instrument.price_history.len() - MAX_INSTRUMENT_PRICE_HISTORY;
                instrument.price_history.drain(0..overflow);
            }
            // Hydration only drops empty placeholder positions; any remaining
            // non-empty positions beyond the hard cap fail closed instead of
            // silently deleting escrow liabilities.
            instrument
                .positions
                .retain(|_, position| !position.is_empty());
            if instrument.positions.len() > MAX_INSTRUMENT_POSITIONS {
                return Err(WorldError::Snapshot(format!(
                    "instrument `{}` has {} positions exceeding cap {MAX_INSTRUMENT_POSITIONS}",
                    instrument.id,
                    instrument.positions.len()
                )));
            }
        }
        Ok(())
    }
}

/// Trade request for one instrument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct InstrumentTradeRequest {
    /// Target instrument id.
    pub instrument_id: String,
    /// `yes` or `no`.
    pub side: String,
    /// `buy` or `sell`.
    pub action: String,
    /// Buy spend into the pool in cents (fee added on top).
    #[serde(default)]
    pub amount_cents: Option<i64>,
    /// Sell quantity in micro-shares.
    #[serde(default)]
    pub shares_micro: Option<u64>,
    /// Sell the whole held position.
    #[serde(default)]
    pub sell_all: bool,
}

/// Instrument trade preview/result fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentTradePreview {
    /// Instrument id.
    pub instrument_id: String,
    /// Outcome side.
    pub side: OutcomeSide,
    /// Action (`buy`/`sell`).
    pub action: String,
    /// Buy amount in cents (`0` for sells).
    pub amount_cents: i64,
    /// Shares bought/sold in micro-shares.
    pub shares_micro: u64,
    /// Average execution price scaled like prediction preview (0 when n/a).
    pub avg_price_cents: i64,
    /// Fee in cents.
    pub fee_cents: i64,
    /// Total debit (amount + fee) for buys.
    pub total_debit_cents: i64,
    /// Net credit for sells.
    pub net_credit_cents: i64,
    /// New YES price after trade.
    pub new_price_yes_cents: i64,
    /// Maximum payout in cents.
    pub max_payout_cents: i64,
    /// Balance after in cents.
    pub balance_after_cents: i64,
    /// Position cost after in cents.
    pub position_cost_after_cents: i64,
    /// Per-actor position cap in cents.
    pub cap_cents: i64,
}

/// Executed instrument trade result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstrumentTradeResult {
    /// Preview with post-trade values.
    pub preview: InstrumentTradePreview,
    /// Bounded event record.
    pub event: InstrumentEvent,
    /// Realized `PnL` in cents.
    pub realized_pnl_cents: i64,
    /// Position after trade.
    pub position: InstrumentPosition,
    /// Balance after trade in cents.
    pub balance_cents: i64,
    /// Instrument after trade.
    pub instrument: Instrument,
}

/// Deterministic instrument resolution result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstrumentResolution {
    /// Resolves YES.
    Yes,
    /// Resolves NO.
    No,
    /// Voids with a reason (cost basis refunded from escrow).
    Void(String),
}

fn price_yes_cents(yes_reserve: i64, no_reserve: i64, min_cents: i64, max_cents: i64) -> i64 {
    let total = yes_reserve.max(1).saturating_add(no_reserve.max(1));
    let raw = mul_div_half_up(no_reserve.max(0), 100, total).unwrap_or(50);
    raw.clamp(min_cents.max(1), max_cents.max(min_cents.max(1)))
}

fn truncate(value: &mut String, max_len: usize) {
    if value.len() <= max_len {
        return;
    }
    let mut end = max_len;
    while end > 0 && !value.is_char_boundary(end) {
        end -= 1;
    }
    value.truncate(end);
}

fn sku_price_cents(world: &World, sku: &str) -> Option<i64> {
    if let Some(state) = world.market.skus.get(sku)
        && state.reference_price_cents > 0
    {
        return Some(state.reference_price_cents);
    }
    if let Some(seed) = world.market.seed(sku)
        && seed.seed_price_cents > 0
    {
        return Some(seed.seed_price_cents);
    }
    world
        .catalog
        .sku(sku)
        .map(|meta| meta.seed_price_cents)
        .filter(|price| *price > 0)
}

/// Weighted index-basket value in cents (legs sum to 10 000 bps).
#[must_use]
pub fn instrument_basket_value_cents(world: &World, legs: &[InstrumentLeg]) -> Option<i64> {
    if legs.is_empty() {
        return None;
    }
    let mut sum: i128 = 0;
    let mut weights: i128 = 0;
    for leg in legs {
        let price = i128::from(sku_price_cents(world, &leg.sku)?);
        let weight = i128::from(leg.weight_bps.max(0));
        if weight <= 0 {
            return None;
        }
        sum += price * weight;
        weights += weight;
    }
    if weights <= 0 {
        return None;
    }
    let value = sum / weights;
    i64::try_from(value.max(1)).ok()
}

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
    fn next_instrument_event(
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
