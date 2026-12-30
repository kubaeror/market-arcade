//! Live per-agent accounting projection (Task T12).
//!
//! [`AgentFinancials`] is computed on demand from canonical wallets, escrow
//! ledgers, inventory marks, credit debt and tracked PnL/fee aggregates. The
//! projection is updated immediately on wallet/inventory settlement mutations
//! via [`World::refresh_agent_accounting`] so leaderboard, rival and public
//! profile views never wait for the periodic 72-tick maintenance pass.

use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use domain::Wallet;

use crate::cow::CowSlotIdentity;
use crate::sim::bots::BotFirm;
use crate::valuation::mul_div_sat;
use crate::world::World;

#[derive(Clone)]
struct DetachedStackLot {
    sku: String,
    qty: u64,
    basis_cents: i64,
}

struct AccountingPartition {
    identity: CowSlotIdentity,
    escrow_extra: HashMap<String, i64>,
    detached_stacks: HashMap<String, Vec<DetachedStackLot>>,
}

/// Transient per-partition cache of venue escrow/detached inventory scans
/// used by [`World::agent_financials`]. Ignored for snapshot/equality/clone
/// semantics; refreshed lazily when a relevant partition changes.
#[derive(Default)]
pub(crate) struct AccountingIndexCache {
    wanted: Option<Arc<AccountingPartition>>,
    lots: Option<Arc<AccountingPartition>>,
    quiet: Option<Arc<AccountingPartition>>,
    rfq: Option<Arc<AccountingPartition>>,
}

struct AccountingIndexView<'a> {
    parts: [&'a AccountingPartition; 4],
}

impl AccountingIndexView<'_> {
    fn escrow_extra(&self, actor_id: &str) -> i64 {
        self.parts.iter().fold(0i64, |total, part| {
            total.saturating_add(part.escrow_extra.get(actor_id).copied().unwrap_or(0))
        })
    }

    fn visit_detached_stacks(&self, actor_id: &str, mut visit: impl FnMut(&DetachedStackLot)) {
        for part in self.parts {
            if let Some(lots) = part.detached_stacks.get(actor_id) {
                for lot in lots {
                    visit(lot);
                }
            }
        }
    }
}

impl Clone for AccountingIndexCache {
    fn clone(&self) -> Self {
        Self {
            wanted: self.wanted.clone(),
            lots: self.lots.clone(),
            quiet: self.quiet.clone(),
            rfq: self.rfq.clone(),
        }
    }
}

impl PartialEq for AccountingIndexCache {
    fn eq(&self, _other: &Self) -> bool {
        true
    }
}

impl Eq for AccountingIndexCache {}

impl fmt::Debug for AccountingIndexCache {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AccountingIndexCache")
    }
}

/// Live per-agent financial projection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AgentFinancials {
    /// Available Market Balance in cents.
    pub market_cents: i64,
    /// Available Vault Balance in cents.
    pub vault_cents: i64,
    /// Cash held in escrow for this account (order escrow, wanted ads, lot
    /// bids; profile escrow balances are included for profiles).
    pub escrowed_cents: i64,
    /// Live FVM value of owned inventory (including collateral, locked items
    /// and detached sell-order stack lots).
    pub inventory_value_cents: i64,
    /// Cost basis of owned inventory (including detached sell-order lots).
    pub cost_basis_cents: i64,
    /// Realized trading `PnL` in cents (`net_worth - external_inflows -
    /// unrealized_pnl`).
    pub realized_pnl_cents: i64,
    /// Unrealized inventory/prediction mark-to-market `PnL` in cents.
    pub unrealized_pnl_cents: i64,
    /// Cumulative fees paid by this account.
    pub fees_cents: i64,
    /// Effective current-week risk budget in cents.
    pub weekly_budget_cents: i64,
    /// Amount of the weekly risk budget already spent in cents.
    pub weekly_spent_cents: i64,
    /// Net worth in cents: wallets + escrow + inventory + predictions - debt.
    pub net_worth_cents: i64,
    /// Cumulative operating costs paid (T14).
    #[serde(default)]
    pub operating_costs_cents: i64,
    /// Cumulative payroll paid (T14).
    #[serde(default)]
    pub payroll_cents: i64,
    /// Cumulative dividends paid (T14).
    #[serde(default)]
    pub dividends_cents: i64,
    /// Cumulative external investor capital contributed (T14).
    #[serde(default)]
    pub investor_contributions_cents: i64,
    /// Cumulative external investor capital bought back (T14).
    #[serde(default)]
    pub investor_buybacks_cents: i64,
}

/// Transient per-pass memo of SKU FVM values shared by maintenance accounting
/// refreshes. Values are valid for one maintenance pass and cleared whenever a
/// step mutates valuation inputs.
#[derive(Default)]
pub(crate) struct AccountingValuationMemo {
    sku_fvm: std::cell::RefCell<HashMap<String, i64>>,
}

impl AccountingValuationMemo {
    fn sku_fvm_cents(&self, world: &World, sku: &str) -> i64 {
        if let Some(value) = self.sku_fvm.borrow().get(sku).copied() {
            return value;
        }
        let value = world.sku_fvm_cents(sku);
        self.sku_fvm.borrow_mut().insert(sku.to_string(), value);
        value
    }

    pub(crate) fn clear(&self) {
        self.sku_fvm.borrow_mut().clear();
    }
}

fn stack_value_cents(
    world: &World,
    sku: &str,
    valuation_memo: Option<&AccountingValuationMemo>,
) -> i64 {
    match valuation_memo {
        Some(memo) => memo.sku_fvm_cents(world, sku).max(1),
        None => crate::vault::stack_unit_value_cents(world, sku).max(1),
    }
}

fn instance_value_cents(world: &World, instance: &crate::inventory::ItemInstance) -> i64 {
    crate::vault::pricing::instance_cashout_value_cents(world, instance).max(1)
}

fn prediction_totals(world: &World, actor_id: &str) -> (i64, i64) {
    let mut value = 0i64;
    let mut basis = 0i64;
    for market in world.predictions.markets.values() {
        let Some(position) = market.positions.get(actor_id) else {
            continue;
        };
        basis = basis
            .saturating_add(position.yes_cost_cents.max(0))
            .saturating_add(position.no_cost_cents.max(0));
        if matches!(
            market.status,
            crate::predictions::PredictionMarketStatus::Open
                | crate::predictions::PredictionMarketStatus::Closed
        ) {
            value =
                value.saturating_add(crate::predictions::position_value_cents(market, position));
        }
    }
    (value, basis)
}

#[allow(clippy::too_many_lines)]
fn inventory_totals(
    world: &World,
    actor_id: &str,
    accounting_index: Option<&AccountingIndexView<'_>>,
    valuation_memo: Option<&AccountingValuationMemo>,
) -> (i64, i64) {
    let mut value = 0i64;
    let mut basis = 0i64;
    {
        let mut add_instance = |instance: &crate::inventory::ItemInstance| {
            value = value.saturating_add(instance_value_cents(world, instance));
            basis = basis.saturating_add(instance.cost_basis_cents.max(0));
        };
        if let Some(ids) = world.indexed_owned_instance_ids(actor_id) {
            for id in ids {
                if let Some(instance) = world.inventory.instances.get(id) {
                    add_instance(instance);
                }
            }
        } else {
            for instance in world.inventory.instances.values() {
                if instance.owner_id == actor_id {
                    add_instance(instance);
                }
            }
        }
    }
    {
        let mut add_stack = |stack: &crate::inventory::ItemStack| {
            if stack.qty == 0 {
                return;
            }
            let qty = i64::try_from(stack.qty).unwrap_or(i64::MAX);
            value = value.saturating_add(
                stack_value_cents(world, &stack.sku, valuation_memo).saturating_mul(qty),
            );
            basis = basis.saturating_add(stack.cost_basis_total_cents.max(0));
        };
        if let Some(ids) = world.indexed_owned_stack_ids(actor_id) {
            for id in ids {
                if let Some(stack) = world.inventory.stacks.get(id) {
                    add_stack(stack);
                }
            }
        } else {
            for stack in world.inventory.stacks.values() {
                if stack.owner_id == actor_id {
                    add_stack(stack);
                }
            }
        }
    }
    // Detached stack lots held in open Market orders / iceberg hidden reserves.
    {
        for order_id in world.market.book_index.all_ids_for_owner(actor_id) {
            let Some(order) = world.market.orders.get(order_id) else {
                continue;
            };
            for lot in &order.escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                let qty = i64::try_from(lot.qty).unwrap_or(i64::MAX);
                value = value.saturating_add(
                    stack_value_cents(world, &lot.sku, valuation_memo).saturating_mul(qty),
                );
                basis = basis.saturating_add(lot.cost_basis_cents.max(0));
            }
        }
    }
    {
        for iceberg in world.market.icebergs.values() {
            if iceberg.owner_id != actor_id || iceberg.status != crate::market::IcebergStatus::Open
            {
                continue;
            }
            for lot in &iceberg.hidden_escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                let qty = i64::try_from(lot.qty).unwrap_or(i64::MAX);
                value = value.saturating_add(
                    stack_value_cents(world, &lot.sku, valuation_memo).saturating_mul(qty),
                );
                basis = basis.saturating_add(lot.cost_basis_cents.max(0));
            }
        }
    }
    // Detached stack positions in live lots / Quiet Desk escrow. The cached
    // index avoids rescanning both global maps on every accounting refresh.
    if let Some(index) = accounting_index {
        index.visit_detached_stacks(actor_id, |lot| {
            let qty = i64::try_from(lot.qty).unwrap_or(i64::MAX);
            value = value.saturating_add(
                stack_value_cents(world, &lot.sku, valuation_memo).saturating_mul(qty),
            );
            basis = basis.saturating_add(lot.basis_cents.max(0));
        });
    } else {
        // Detached stack positions in live lots owned by the actor. Unique
        // instances remain in `inventory.instances` with an escrow marker and
        // are already counted above; only `kind == "stack"` lots are detached.
        for lot in world.lots.lots.values() {
            if lot.owner_id != actor_id || !lot.is_live() {
                continue;
            }
            for item in &lot.items {
                if item.kind != "stack" || item.qty == 0 {
                    continue;
                }
                let qty = i64::try_from(item.qty).unwrap_or(i64::MAX);
                value = value.saturating_add(
                    stack_value_cents(world, &item.sku, valuation_memo).saturating_mul(qty),
                );
                basis = basis.saturating_add(item.cost_basis_cents.max(0));
            }
        }
        // Detached stack lots in open Quiet Desk deals for this actor. Escrowed
        // unique instances remain in `inventory.instances` (owned + escrow marker)
        // and are already counted above.
        for deal in world.quiet.deals.values() {
            if deal.profile_id != actor_id {
                continue;
            }
            let Some(escrow) = &deal.escrow else {
                continue;
            };
            for lot in &escrow.stack_lots {
                if lot.qty == 0 {
                    continue;
                }
                let qty = i64::try_from(lot.qty).unwrap_or(i64::MAX);
                value = value.saturating_add(
                    stack_value_cents(world, &lot.sku, valuation_memo).saturating_mul(qty),
                );
                basis = basis.saturating_add(lot.cost_basis_cents.max(0));
            }
        }
    }
    (value, basis)
}

fn escrow_cash_cents(
    world: &World,
    actor_id: &str,
    is_profile: bool,
    accounting_index: Option<&AccountingIndexView<'_>>,
) -> i64 {
    if is_profile {
        return world.profile(actor_id).map_or(0, |profile| {
            profile
                .escrow
                .market_cents
                .saturating_add(profile.escrow.vault_cents)
        });
    }
    let mut escrow = world.market.book_index.owner_escrow_cash_cents(actor_id);
    for iceberg in world.market.icebergs.values() {
        if iceberg.owner_id == actor_id
            && iceberg.status == crate::market::IcebergStatus::Open
            && iceberg.hidden_escrow.cash_cents > 0
        {
            escrow = escrow.saturating_add(iceberg.hidden_escrow.cash_cents);
        }
    }
    if let Some(index) = accounting_index {
        return escrow.saturating_add(index.escrow_extra(actor_id));
    }
    for ad in world.wanted.ads.values() {
        if ad.poster_profile_id.is_none() && ad.poster_id == actor_id {
            escrow = escrow.saturating_add(ad.escrow_remaining_cents.max(0));
        }
    }
    for lot in world.lots.lots.values() {
        for bid in &lot.bids {
            if bid.status == crate::lots::LotBidStatus::Active && bid.bidder_id == actor_id {
                escrow = escrow.saturating_add(bid.amount_cents.max(0));
            }
        }
    }
    for deal in world.quiet.deals.values() {
        if deal.profile_id == actor_id
            && let Some(quiet_escrow) = &deal.escrow
        {
            escrow = escrow.saturating_add(quiet_escrow.locked_cash_cents.max(0));
        }
    }
    for quote in world.rfq.quotes.values() {
        if quote.status == "open" && quote.provider_id == actor_id {
            escrow = escrow.saturating_add(quote.escrow.cash_cents.max(0));
        }
    }
    escrow
}

fn credit_debt_cents(world: &World, actor_id: &str) -> i64 {
    world
        .credit
        .accounts
        .get(actor_id)
        .and_then(|account| account.loan.as_ref())
        .map_or(0, |loan| {
            loan.debt_cents()
                .saturating_add(World::credit_pending_interest(loan, world.world_time_ms))
        })
}

fn base_weekly_risk_bps(risk_profile: &str) -> i64 {
    match risk_profile {
        "conservative" => 200,
        "aggressive" => 500,
        _ => 300,
    }
}

impl World {
    fn accounting_index(&self) -> Option<AccountingIndexView<'_>> {
        let wanted = self.accounting_index_cache.wanted.as_deref()?;
        let lots = self.accounting_index_cache.lots.as_deref()?;
        let quiet = self.accounting_index_cache.quiet.as_deref()?;
        let rfq = self.accounting_index_cache.rfq.as_deref()?;
        if wanted.identity == self.wanted_cache_identity()
            && lots.identity == self.lots.identity()
            && quiet.identity == self.quiet.identity()
            && rfq.identity == self.rfq.identity()
        {
            Some(AccountingIndexView {
                parts: [wanted, lots, quiet, rfq],
            })
        } else {
            None
        }
    }

    #[allow(clippy::too_many_lines)]
    fn ensure_accounting_index_cache(&mut self) {
        let wanted_id = self.wanted_cache_identity();
        if self
            .accounting_index_cache
            .wanted
            .as_deref()
            .is_none_or(|part| part.identity != wanted_id)
        {
            let mut escrow_extra: HashMap<String, i64> = HashMap::new();
            let wanted_lower = self
                .venue_expiry_cursors
                .wanted_ads
                .as_deref()
                .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
            for (_, ad) in self
                .wanted
                .ads
                .range::<str, _>((wanted_lower, std::ops::Bound::Unbounded))
            {
                if ad.poster_profile_id.is_none() && ad.status == crate::wanted::WantedStatus::Open
                {
                    let amount = ad.escrow_remaining_cents.max(0);
                    if amount > 0 {
                        if let Some(entry) = escrow_extra.get_mut(&ad.poster_id) {
                            *entry = entry.saturating_add(amount);
                        } else {
                            escrow_extra.insert(ad.poster_id.clone(), amount);
                        }
                    }
                }
            }
            self.accounting_index_cache.wanted = Some(Arc::new(AccountingPartition {
                identity: wanted_id,
                escrow_extra,
                detached_stacks: HashMap::new(),
            }));
        }
        let lots_id = self.lots.identity();
        if self
            .accounting_index_cache
            .lots
            .as_deref()
            .is_none_or(|part| part.identity != lots_id)
        {
            let mut escrow_extra: HashMap<String, i64> = HashMap::new();
            let mut detached_stacks: HashMap<String, Vec<DetachedStackLot>> = HashMap::new();
            let lots_lower = self
                .venue_expiry_cursors
                .lots_live
                .as_deref()
                .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
            for (_, lot) in self
                .lots
                .lots
                .range::<str, _>((lots_lower, std::ops::Bound::Unbounded))
            {
                for bid in &lot.bids {
                    if bid.status == crate::lots::LotBidStatus::Active {
                        let amount = bid.amount_cents.max(0);
                        if amount > 0 {
                            if let Some(entry) = escrow_extra.get_mut(&bid.bidder_id) {
                                *entry = entry.saturating_add(amount);
                            } else {
                                escrow_extra.insert(bid.bidder_id.clone(), amount);
                            }
                        }
                    }
                }
                if lot.is_live() {
                    for item in &lot.items {
                        if item.kind == "stack" && item.qty > 0 {
                            let detached =
                                if let Some(detached) = detached_stacks.get_mut(&lot.owner_id) {
                                    detached
                                } else {
                                    detached_stacks.entry(lot.owner_id.clone()).or_default()
                                };
                            detached.push(DetachedStackLot {
                                sku: item.sku.clone(),
                                qty: item.qty,
                                basis_cents: item.cost_basis_cents.max(0),
                            });
                        }
                    }
                }
            }
            self.accounting_index_cache.lots = Some(Arc::new(AccountingPartition {
                identity: lots_id,
                escrow_extra,
                detached_stacks,
            }));
        }
        let quiet_id = self.quiet.identity();
        if self
            .accounting_index_cache
            .quiet
            .as_deref()
            .is_none_or(|part| part.identity != quiet_id)
        {
            let mut escrow_extra: HashMap<String, i64> = HashMap::new();
            let mut detached_stacks: HashMap<String, Vec<DetachedStackLot>> = HashMap::new();
            let quiet_lower = self
                .venue_expiry_cursors
                .quiet_deals
                .as_deref()
                .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
            for (_, deal) in self
                .quiet
                .deals
                .range::<str, _>((quiet_lower, std::ops::Bound::Unbounded))
            {
                let Some(escrow) = &deal.escrow else {
                    continue;
                };
                let locked = escrow.locked_cash_cents.max(0);
                if locked > 0 {
                    if let Some(entry) = escrow_extra.get_mut(&deal.profile_id) {
                        *entry = entry.saturating_add(locked);
                    } else {
                        escrow_extra.insert(deal.profile_id.clone(), locked);
                    }
                }
                for lot in &escrow.stack_lots {
                    if lot.qty > 0 {
                        let detached =
                            if let Some(detached) = detached_stacks.get_mut(&deal.profile_id) {
                                detached
                            } else {
                                detached_stacks.entry(deal.profile_id.clone()).or_default()
                            };
                        detached.push(DetachedStackLot {
                            sku: lot.sku.clone(),
                            qty: lot.qty,
                            basis_cents: lot.cost_basis_cents.max(0),
                        });
                    }
                }
            }
            self.accounting_index_cache.quiet = Some(Arc::new(AccountingPartition {
                identity: quiet_id,
                escrow_extra,
                detached_stacks,
            }));
        }
        let rfq_id = self.rfq.identity();
        if self
            .accounting_index_cache
            .rfq
            .as_deref()
            .is_none_or(|part| part.identity != rfq_id)
        {
            let mut escrow_extra: HashMap<String, i64> = HashMap::new();
            for quote in self.rfq.quotes.values() {
                if quote.status == "open" {
                    let amount = quote.escrow.cash_cents.max(0);
                    if amount > 0 {
                        let entry = escrow_extra.entry(quote.provider_id.clone()).or_insert(0);
                        *entry = entry.saturating_add(amount);
                    }
                }
            }
            self.accounting_index_cache.rfq = Some(Arc::new(AccountingPartition {
                identity: rfq_id,
                escrow_extra,
                detached_stacks: HashMap::new(),
            }));
        }
    }

    /// Live [`AgentFinancials`] projection for a profile, bot or venue actor.
    /// Returns `None` for unknown actors.
    #[must_use]
    pub fn agent_financials(&self, actor_id: &str) -> Option<AgentFinancials> {
        self.agent_financials_with_valuation_memo(actor_id, None)
    }

    fn agent_financials_with_valuation_memo(
        &self,
        actor_id: &str,
        valuation_memo: Option<&AccountingValuationMemo>,
    ) -> Option<AgentFinancials> {
        let profile = self.profile(actor_id);
        let is_profile = profile.is_some();
        if !is_profile && !self.venue_accounts.accounts.contains_key(actor_id) {
            return None;
        }
        let (market_cents, vault_cents) = if let Some(profile) = profile {
            (profile.balances.market_cents, profile.balances.vault_cents)
        } else {
            (
                self.venue_balance(actor_id, Wallet::Market),
                self.venue_balance(actor_id, Wallet::Vault),
            )
        };
        let accounting_index = self.accounting_index();
        let escrowed_cents =
            escrow_cash_cents(self, actor_id, is_profile, accounting_index.as_ref());
        let (inventory_value_cents, cost_basis_cents) =
            inventory_totals(self, actor_id, accounting_index.as_ref(), valuation_memo);
        let (prediction_value_cents, prediction_cost_cents) = prediction_totals(self, actor_id);
        let house_debt_cents = if let Some(profile) = profile {
            profile.debt_cents.max(0)
        } else {
            credit_debt_cents(self, actor_id)
        };
        let debt_cents =
            house_debt_cents.saturating_add(self.interbank_active_debt_cents(actor_id).max(0));
        let bot = self
            .firm_id_for_actor_alias_ref(actor_id)
            .and_then(|firm_id| self.bots.bots.get(firm_id))
            .or_else(|| self.bot_firm_for_actor(actor_id));
        let (external_inflow_cents, fees_cents, weekly_budget_cents, weekly_spent_cents) =
            if let Some(bot) = bot {
                (
                    bot.external_inflow_cents,
                    bot.fees_cents,
                    bot.weekly_budget_cents,
                    bot.weekly_spent_cents,
                )
            } else if let Some(profile) = profile {
                (profile.external_inflow_cents, profile.fees_cents, 0, 0)
            } else {
                (0, 0, 0, 0)
            };
        let unrealized_pnl_cents = inventory_value_cents
            .saturating_add(prediction_value_cents)
            .saturating_sub(cost_basis_cents)
            .saturating_sub(prediction_cost_cents);
        let net_worth_cents = [
            market_cents,
            vault_cents,
            escrowed_cents,
            inventory_value_cents,
            prediction_value_cents,
            debt_cents.saturating_neg(),
        ]
        .into_iter()
        .fold(0i64, i64::saturating_add);
        let realized_pnl_cents = net_worth_cents
            .saturating_sub(external_inflow_cents)
            .saturating_sub(unrealized_pnl_cents);
        let business = &self.economy.business;
        let (
            operating_costs_cents,
            payroll_cents,
            dividends_cents,
            investor_contributions_cents,
            investor_buybacks_cents,
        ) = (
            business.operating_cost_cents(actor_id),
            business.payroll_cents(actor_id),
            business.dividend_cents(actor_id),
            business.investor_contribution_cents(actor_id),
            business.investor_buyback_cents(actor_id),
        );
        Some(AgentFinancials {
            market_cents,
            vault_cents,
            escrowed_cents,
            inventory_value_cents,
            cost_basis_cents,
            realized_pnl_cents,
            unrealized_pnl_cents,
            fees_cents,
            weekly_budget_cents,
            weekly_spent_cents,
            net_worth_cents,
            operating_costs_cents,
            payroll_cents,
            dividends_cents,
            investor_contributions_cents,
            investor_buybacks_cents,
        })
    }

    /// Live risk-limited weekly budget for one agent firm. Derived from live
    /// equity, liquid cash, risk profile and drawdown throttle; never a fixed
    /// registration-only cap.
    #[must_use]
    pub fn agent_risk_budget(&self, firm: &BotFirm) -> i64 {
        let Some(fin) = self.agent_financials(&firm.actor_id) else {
            return 0;
        };
        Self::agent_risk_budget_from_financials(
            &fin,
            &firm.risk_profile,
            firm.high_water_net_worth_cents,
        )
    }

    fn agent_risk_budget_from_financials(
        fin: &AgentFinancials,
        risk_profile: &str,
        previous_high_water_net_worth_cents: i64,
    ) -> i64 {
        let equity = fin.net_worth_cents.max(0);
        if equity <= 0 {
            return 0;
        }
        let risk_bps = base_weekly_risk_bps(risk_profile);
        let mut budget =
            i64::try_from(i128::from(equity) * i128::from(risk_bps.max(0)) / 10_000i128)
                .unwrap_or(i64::MAX)
                .max(0);
        let high_water = previous_high_water_net_worth_cents.max(equity).max(1);
        let drawdown_bps =
            mul_div_sat(high_water.saturating_sub(equity).max(0), 10_000, high_water)
                .clamp(0, 100_000);
        if drawdown_bps >= 5_000 {
            budget /= 4;
        } else if drawdown_bps >= 2_500 {
            budget /= 2;
        }
        let liquid = fin
            .market_cents
            .saturating_add(fin.vault_cents)
            .saturating_add(fin.escrowed_cents)
            .max(0);
        budget = budget.min(liquid);
        if budget < 1_000 {
            budget = budget.max(1_000.min(equity).min(liquid));
        }
        budget.max(0)
    }

    /// Recomputes and persists live accounting aggregates for a bot actor and
    /// immediately updates its public leaderboard/rival snapshots.
    #[must_use]
    pub fn refresh_agent_accounting(&mut self, actor_id: &str) -> Option<AgentFinancials> {
        self.refresh_agent_accounting_with_valuation_memo(actor_id, None)
    }

    /// Maintenance-pass variant reusing one SKU valuation memo across actors.
    pub(crate) fn refresh_agent_accounting_with_valuation_memo(
        &mut self,
        actor_id: &str,
        valuation_memo: Option<&AccountingValuationMemo>,
    ) -> Option<AgentFinancials> {
        self.ensure_accounting_index_cache();
        let Some(firm_id) = self
            .firm_id_for_actor_alias_ref(actor_id)
            .filter(|firm_id| self.bots.bots.contains_key(*firm_id))
            .map(str::to_string)
            .or_else(|| self.bot_firm_id_for_actor(actor_id))
        else {
            return self.agent_financials_with_valuation_memo(actor_id, valuation_memo);
        };
        let Some(firm) = self.bots.bots.get(&firm_id) else {
            return self.agent_financials_with_valuation_memo(actor_id, valuation_memo);
        };
        let manual_override = firm.weekly_budget_overridden;
        let stored_weekly_budget = firm.weekly_budget_cents;
        let weekly_spent = firm.weekly_spent_cents;
        let previous_high_water = firm.high_water_net_worth_cents;
        let external_inflow_cents = firm.external_inflow_cents;
        let fees_cents = firm.fees_cents;
        let mut fin = self.agent_financials_with_valuation_memo(actor_id, valuation_memo)?;
        let computed_budget =
            Self::agent_risk_budget_from_financials(&fin, &firm.risk_profile, previous_high_water);
        // Explicit override flag only: never infer a manual override from
        // comparing stored budget vs computed (the spend floor can differ).
        let effective_budget = if manual_override {
            stored_weekly_budget
        } else {
            computed_budget
        }
        .max(weekly_spent);
        fin.weekly_budget_cents = effective_budget;
        fin.fees_cents = fees_cents;
        fin.weekly_spent_cents = weekly_spent;
        let high_water = previous_high_water.max(fin.net_worth_cents);
        let drawdown_bps = if high_water > 0 {
            mul_div_sat(
                high_water.saturating_sub(fin.net_worth_cents).max(0),
                10_000,
                high_water,
            )
            .clamp(0, 100_000)
        } else {
            0
        };
        if let Some(bot) = self.bots.bots.get_mut(&firm_id) {
            bot.realized_pnl_cents = fin.realized_pnl_cents;
            bot.last_net_worth_cents = fin.net_worth_cents;
            bot.last_unrealized_pnl_cents = fin.unrealized_pnl_cents;
            bot.weekly_budget_cents = effective_budget;
            bot.computed_weekly_budget_cents = computed_budget;
            bot.high_water_net_worth_cents = high_water;
            bot.weekly_budget_overridden = manual_override;
        }
        let now_ms = self.world_time_ms;
        let liquidation_value = fin.net_worth_cents.max(0);
        self.update_league_bot_snapshot(
            &firm_id,
            fin.net_worth_cents,
            external_inflow_cents,
            liquidation_value,
            drawdown_bps,
            now_ms,
        );
        let debt_cents = credit_debt_cents(self, actor_id);
        let cash_cents = fin.market_cents.saturating_add(fin.vault_cents).max(0);
        self.update_rival_capital_observation(
            &firm_id,
            fin.net_worth_cents,
            cash_cents,
            debt_cents,
            effective_budget,
            "agent_accounting",
            now_ms,
        );
        Some(fin)
    }

    /// Refreshes accounting only when the given actor is a registered bot.
    /// Refreshes accounting only when the given actor is a registered bot.
    pub(crate) fn refresh_agent_accounting_if_bot(&mut self, actor_id: &str) {
        if self
            .firm_id_for_actor_alias_ref(actor_id)
            .is_some_and(|firm_id| self.bots.bots.contains_key(firm_id))
            || self.is_registered_bot_actor(actor_id)
        {
            let _ = self.refresh_agent_accounting(actor_id);
        }
    }

    /// Updates persisted fee counters for a profile or bot actor without
    /// refreshing the derived accounting projection.
    pub(crate) fn record_fee_paid_without_refresh(&mut self, actor_id: &str, amount_cents: i64) {
        if amount_cents <= 0 {
            return;
        }
        if let Some(profile) = self.profile_mut(actor_id) {
            profile.fees_cents = profile.fees_cents.saturating_add(amount_cents);
        }
        let bot_id = self
            .firm_id_for_actor_alias_ref(actor_id)
            .filter(|firm_id| self.bots.bots.contains_key(*firm_id))
            .map(str::to_string)
            .or_else(|| self.bot_firm_id_for_actor(actor_id));
        if let Some(bot_id) = bot_id
            && let Some(bot) = self.bots.bots.get_mut(&bot_id)
        {
            bot.fees_cents = bot.fees_cents.saturating_add(amount_cents);
        }
    }

    /// Records a fee paid by a profile or bot actor and refreshes public agent
    /// accounting immediately.
    pub(crate) fn record_fee_paid(&mut self, actor_id: &str, amount_cents: i64) {
        if amount_cents <= 0 {
            return;
        }
        self.record_fee_paid_without_refresh(actor_id, amount_cents);
        if self
            .firm_id_for_actor_alias_ref(actor_id)
            .is_some_and(|firm_id| self.bots.bots.contains_key(firm_id))
            || self.is_registered_bot_actor(actor_id)
        {
            let _ = self.refresh_agent_accounting(actor_id);
        }
    }
}

/// Free-function wrapper matching the projected helper name.
#[must_use]
pub fn refresh_agent_accounting(world: &mut World, actor_id: &str) -> Option<AgentFinancials> {
    world.refresh_agent_accounting(actor_id)
}

/// Free-function helper for the live agent risk budget.
#[must_use]
pub fn agent_risk_budget(world: &World, firm: &BotFirm) -> i64 {
    world.agent_risk_budget(firm)
}

#[cfg(test)]
mod tests {
    use domain::enums::Difficulty;

    use super::*;
    use crate::world::initialize_new_world;

    const T0: i64 = 1_700_006_400_000;

    fn test_world() -> World {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        initialize_new_world(&catalog, &content, &config, 730, T0).expect("world")
    }

    #[test]
    fn inventory_totals_match_indexed_and_full_scan_paths() {
        let mut world = test_world();
        let alice = world
            .create_profile("Alice", Difficulty::Standard, None, T0)
            .expect("profile")
            .id;
        let unique = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| !meta.stackable && world.is_sku_tradable(sku))
            .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
            .map(|(sku, _)| sku.clone())
            .expect("tradable unique sku");
        let meta = world.catalog.sku(&unique).cloned().expect("meta");
        world
            .mint_instance(
                &alice,
                &unique,
                100_000,
                meta.wear.clone(),
                meta.edition.clone(),
                1_000,
                "test",
                None,
                None,
            )
            .expect("mint unique");
        let stack = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| meta.stackable && world.is_sku_tradable(sku))
            .min_by_key(|(sku, meta)| (meta.seed_price_cents, (*sku).clone()))
            .map(|(sku, _)| sku.clone())
            .expect("tradable stack sku");
        world
            .mint_stack(&alice, &stack, 3, 3_000, "test", None, None)
            .expect("mint stack");

        assert!(world.inventory.owner_index.is_some());
        let instance = world
            .inventory
            .instances
            .values()
            .find(|instance| instance.owner_id == alice)
            .expect("minted unique instance");
        let stack = world
            .inventory
            .stacks
            .values()
            .find(|stack| stack.owner_id == alice)
            .expect("minted stack");
        let expected_value = instance_value_cents(&world, instance).saturating_add(
            stack_value_cents(&world, &stack.sku, None)
                .saturating_mul(i64::try_from(stack.qty).expect("stack qty")),
        );
        let indexed = inventory_totals(&world, &alice, None, None);
        assert_eq!(indexed, (expected_value, 4_000));

        world.inventory.clear_owner_index_for_test();
        let scanned = inventory_totals(&world, &alice, None, None);
        assert_eq!(
            indexed, scanned,
            "indexed and full-scan inventory totals must match"
        );
    }

    #[test]
    fn maintenance_valuation_memo_matches_uncached_refresh() {
        let mut base = test_world();
        base.ensure_bots_initialized(T0);
        let actors: Vec<String> = base
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active())
            .take(12)
            .map(|bot| bot.actor_id.clone())
            .collect();
        assert!(!actors.is_empty(), "expected active bots");
        let mut memo_world = base.clone();
        let mut plain_world = base.clone();
        let memo = AccountingValuationMemo::default();
        for actor in &actors {
            let memo_fin =
                memo_world.refresh_agent_accounting_with_valuation_memo(actor, Some(&memo));
            let plain_fin = plain_world.refresh_agent_accounting(actor);
            assert_eq!(memo_fin, plain_fin, "accounting divergence for {actor}");
        }
        assert_eq!(
            memo_world, plain_world,
            "memoized and uncached refreshes must produce identical worlds"
        );

        // Clearing the memo after a valuation-input mutation restores fresh
        // SKU values while an uncleared memo keeps its pass-local value.
        let sku = base
            .catalog
            .skus
            .keys()
            .next()
            .cloned()
            .expect("catalog sku");
        let before = memo.sku_fvm_cents(&memo_world, &sku);
        let next_units = memo_world
            .supply_ledger
            .sku_supply(&sku)
            .map_or(0, |supply| supply.lazy_house_issued_units)
            .saturating_add(123);
        memo_world
            .supply_ledger
            .make_mut()
            .skus
            .entry(sku.clone())
            .or_default()
            .lazy_house_issued_units = next_units;
        assert_eq!(memo.sku_fvm_cents(&memo_world, &sku), before);
        memo.clear();
        assert_eq!(
            memo.sku_fvm_cents(&memo_world, &sku),
            memo_world.sku_fvm_cents(&sku)
        );
    }
}
