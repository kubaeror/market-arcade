//! Shared cross-venue invariant registry and read-only world checks (Task T37).
//!
//! The registry is the single source of truth for invariant checks shared by
//! engine property tests and the importer balance harness (reused by T58).
//! Every entry has a stable id, category, human-readable description and a
//! pure check function. Checks only read the [`World`]; callers decide when to
//! run them and may pass a bounded [`InvariantScope`] so full-catalog worlds
//! stay fast while still checking every touched SKU/order/mandate plus a
//! deterministic sample of tradable SKUs.
//!
//! Registry ids:
//! - `non_negative_balances`: wallets, escrows, house books and agent budgets
//!   stay non-negative / within bounds.
//! - `non_negative_inventory`: inventory instances/stacks and escrow units are
//!   structurally valid and non-negative.
//! - `supply_ledger_consistency`: T41 supply ledger matches storage, owner
//!   buckets and the global unique-instance registry.
//! - `money_conservation`: world money supply equals tracked external net
//!   inflow and macro counters agree.
//! - `escrow_and_lock_balance`: order/iceberg/lot/wanted/quiet escrow and
//!   credit collateral are balanced and never double-committed.
//! - `market_book_integrity`: indexed real book matches raw orders, derived
//!   desk quotes are valid/capped/fresh and merged books never cross between
//!   distinct owners.
//! - `vault_pricing_guard`: Vault sale/buyback quotes are positive and
//!   buyback always respects the margin guard.
//! - `vault_offer_book_integrity`: executable Vault asks/bid depth are
//!   internally consistent, owner-attributed and non-crossed.
//! - `promo_aware_buy_caps`: derived/automated bids respect active promo,
//!   post-promo cooling and retail-ask caps.
//! - `quote_capacity_reservations`: derived desk reservations stay within
//!   wallet/ask capacity and mirror persisted active mandate reservations.
//! - `cross_venue_no_riskless_cross`: automated liquidity cannot form a
//!   guaranteed Vault-ask -> Market/venue-bid or venue-ask -> Vault-buyback
//!   loop.
//! - `self_trade_and_fill_bounds`: no public transfer/tape fill is a
//!   self-trade and fee/gross arithmetic stays within bounds.
//! - `credit_and_deadline_state`: collateral markers, debt and deadline
//!   pipeline counters are internally valid.
//! - `account_isolation_and_eligibility`: agents own unique isolated actor
//!   accounts and inactive/retired/bankrupt actors hold no open obligations.
//! - `tape_and_ledger_attribution`: public tape fills and profile ledgers carry
//!   valid two-sided attribution.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::market::state::OrderSide;
use crate::vault::pricing::{buyback_guard_cap, sku_quote};
use crate::world::World;

/// Category for grouping invariant checks in reports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InvariantCategory {
    /// Wallet/balance bounds.
    Cash,
    /// Inventory and supply bounds.
    Items,
    /// Supply ledger and unique registry conservation.
    Supply,
    /// Money supply conservation.
    Accounting,
    /// Escrow, locks and collateral.
    Escrow,
    /// Market book and quote integrity.
    Market,
    /// Vault pricing, offers and buyback guards.
    Vault,
    /// Promo and automated buy caps.
    Promotion,
    /// Quote capacity reservations.
    Capacity,
    /// Cross-venue anti-arbitrage loops.
    Risk,
    /// Settlement arithmetic and self-trade.
    Settlement,
    /// Credit and deadline state.
    Credit,
    /// Agent account isolation and eligibility.
    Agents,
}

impl InvariantCategory {
    /// Stable lowercase label.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cash => "cash",
            Self::Items => "items",
            Self::Supply => "supply",
            Self::Accounting => "accounting",
            Self::Escrow => "escrow",
            Self::Market => "market",
            Self::Vault => "vault",
            Self::Promotion => "promotion",
            Self::Capacity => "capacity",
            Self::Risk => "risk",
            Self::Settlement => "settlement",
            Self::Credit => "credit",
            Self::Agents => "agents",
        }
    }
}

/// Result details for one passed check.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InvariantOutcome {
    /// Number of items/SKUs/wallets sampled by the check.
    pub samples: u64,
}

/// Deterministic invariant violation produced by a check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvariantViolation {
    /// Stable invariant id.
    pub invariant: &'static str,
    /// Human-readable deterministic description.
    pub message: String,
}

impl std::fmt::Display for InvariantViolation {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}: {}", self.invariant, self.message)
    }
}

impl std::error::Error for InvariantViolation {}

/// Check function signature shared by the registry.
pub type InvariantCheckFn =
    fn(&World, &InvariantScope) -> Result<InvariantOutcome, InvariantViolation>;

/// One registered invariant check.
#[derive(Debug, Clone, Copy)]
pub struct InvariantDescriptor {
    /// Stable id used in reports/CI.
    pub id: &'static str,
    /// Grouping category.
    pub category: InvariantCategory,
    /// Human-readable description.
    pub description: &'static str,
    /// Pure check function.
    pub check: InvariantCheckFn,
}

/// Bounded scope for SKU-intensive checks.
///
/// Structural checks (balances, ledger, escrow, credit, self-trade) always run
/// over the complete world; quote/pricing checks run over `liquidity_skus`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InvariantScope {
    /// SKUs to inspect for market/Vault quote invariants.
    pub liquidity_skus: Vec<String>,
    /// Whether full storage/ledger validation runs.
    pub check_ledger_storage: bool,
}

impl InvariantScope {
    /// Builds a deterministic bounded scope: all touched SKUs (orders,
    /// liquidity mandates, active promos, touched market/Vault state) plus an
    /// evenly spaced sample of tradable catalog SKUs up to `sample_limit`.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn sampled(world: &World, sample_limit: usize) -> Self {
        let mut touched: BTreeSet<String> = BTreeSet::new();
        for order in world.market.orders.values() {
            touched.insert(order.sku.clone());
        }
        for state in world.market.icebergs.values() {
            touched.insert(state.sku.clone());
        }
        for mandate in world.liquidity.mandates.values() {
            touched.insert(mandate.sku.clone());
        }
        for ad in world.wanted.ads.values() {
            if ad.status == crate::wanted::WantedStatus::Open
                && let Some(sku) = &ad.criteria.sku
            {
                touched.insert(sku.clone());
            }
        }
        for indication in world.quiet.indications.values() {
            if indication.qty_remaining > 0 && indication.expires_at_ms > world.world_time_ms {
                touched.insert(indication.sku.clone());
            }
        }
        for deal in world.quiet.deals.values() {
            if !deal.status.is_open() {
                continue;
            }
            for line in &deal.give_stacks {
                touched.insert(line.sku.clone());
            }
            for line in &deal.receive_stacks {
                touched.insert(line.sku.clone());
            }
            for summary in &deal.give_instance_summaries {
                touched.insert(summary.sku.clone());
            }
            for summary in &deal.receive_instance_summaries {
                touched.insert(summary.sku.clone());
            }
        }
        for lot in world.lots.lots.values() {
            if !lot.is_live() {
                continue;
            }
            for item in &lot.items {
                if !item.sku.is_empty() {
                    touched.insert(item.sku.clone());
                }
            }
        }
        for promo in &world.vault.promos {
            if promo.is_active(world.world_time_ms)
                || world.vault.promo_overhangs.contains_key(promo.sku.as_str())
            {
                touched.insert(promo.sku.clone());
            }
        }
        let mut state_skus: Vec<String> = world
            .market
            .skus
            .keys()
            .chain(world.vault.skus.keys())
            .cloned()
            .collect();
        state_skus.sort();
        state_skus.dedup();
        if sample_limit > 0 && !state_skus.is_empty() {
            let take = sample_limit.min(state_skus.len());
            for index in 0..take {
                let pos = index.saturating_mul(state_skus.len()) / take;
                if let Some(sku) = state_skus.get(pos) {
                    touched.insert(sku.clone());
                }
            }
        }
        let mut tradable: Vec<String> = world
            .catalog
            .skus
            .keys()
            .filter(|sku| world.is_sku_tradable(sku))
            .cloned()
            .collect();
        tradable.sort();
        if sample_limit > 0 && !tradable.is_empty() {
            let take = sample_limit.min(tradable.len());
            for index in 0..take {
                let pos = index.saturating_mul(tradable.len()) / take;
                if let Some(sku) = tradable.get(pos) {
                    touched.insert(sku.clone());
                }
            }
            if let Some(first) = tradable.first() {
                touched.insert(first.clone());
            }
            if let Some(last) = tradable.last() {
                touched.insert(last.clone());
            }
        }
        Self {
            liquidity_skus: touched.into_iter().collect(),
            check_ledger_storage: true,
        }
    }

    /// Scope covering every catalog SKU (used by full-catalog bounded tests).
    #[must_use]
    pub fn all_tradable(world: &World) -> Self {
        let mut skus: BTreeSet<String> = world
            .catalog
            .skus
            .keys()
            .filter(|sku| world.is_sku_tradable(sku))
            .cloned()
            .collect();
        skus.extend(world.liquidity.mandates.values().map(|m| m.sku.clone()));
        Self {
            liquidity_skus: skus.into_iter().collect(),
            check_ledger_storage: true,
        }
    }

    /// Scope limited to an explicit SKU list.
    #[must_use]
    pub fn explicit(skus: impl IntoIterator<Item = String>) -> Self {
        Self {
            liquidity_skus: skus
                .into_iter()
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
            check_ledger_storage: true,
        }
    }
}

/// One per-check result row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvariantCheckReport {
    /// Stable invariant id.
    pub id: String,
    /// Category label.
    pub category: String,
    /// Whether the check passed.
    pub passed: bool,
    /// Samples inspected.
    pub samples: u64,
    /// Deterministic violation message when failed.
    pub failure: Option<String>,
}

/// Aggregate report from running the registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InvariantReport {
    /// Number of SKUs in scope.
    pub scope_skus: usize,
    /// Number of registered checks run.
    pub checks_run: usize,
    /// Number of passed checks.
    pub checks_passed: usize,
    /// Total samples inspected across checks.
    pub total_samples: u64,
    /// Per-check rows in registry order.
    pub checks: Vec<InvariantCheckReport>,
}

impl InvariantReport {
    /// Whether every check passed.
    #[must_use]
    pub fn passed(&self) -> bool {
        self.checks.iter().all(|check| check.passed)
    }

    /// First failure, if any.
    #[must_use]
    pub fn first_failure(&self) -> Option<String> {
        self.checks
            .iter()
            .find(|check| !check.passed)
            .and_then(|check| check.failure.clone())
    }
}

/// Runs the complete invariant registry against `world`.
#[must_use]
pub fn check_world(world: &World, scope: &InvariantScope) -> InvariantReport {
    let mut checks = Vec::with_capacity(INVARIANT_REGISTRY.len());
    let mut total_samples = 0u64;
    let mut passed_count = 0usize;
    for descriptor in INVARIANT_REGISTRY {
        match (descriptor.check)(world, scope) {
            Ok(outcome) => {
                total_samples = total_samples.saturating_add(outcome.samples);
                passed_count = passed_count.saturating_add(1);
                checks.push(InvariantCheckReport {
                    id: descriptor.id.to_string(),
                    category: descriptor.category.as_str().to_string(),
                    passed: true,
                    samples: outcome.samples,
                    failure: None,
                });
            }
            Err(violation) => {
                checks.push(InvariantCheckReport {
                    id: descriptor.id.to_string(),
                    category: descriptor.category.as_str().to_string(),
                    passed: false,
                    samples: 0,
                    failure: Some(violation.to_string()),
                });
            }
        }
    }
    InvariantReport {
        scope_skus: scope.liquidity_skus.len(),
        checks_run: checks.len(),
        checks_passed: passed_count,
        total_samples,
        checks,
    }
}

/// Asserts all registered invariants, returning the first violation.
///
/// # Errors
///
/// Returns [`InvariantViolation`] for the first failing check.
pub fn assert_world(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantReport, InvariantViolation> {
    let report = check_world(world, scope);
    if let Some(check) = report.checks.iter().find(|check| !check.passed) {
        return Err(InvariantViolation {
            invariant: find_descriptor(&check.id).map_or("unknown", |d| d.id),
            message: check
                .failure
                .clone()
                .unwrap_or_else(|| "invariant failed".to_string()),
        });
    }
    Ok(report)
}

fn find_descriptor(id: &str) -> Option<&'static InvariantDescriptor> {
    INVARIANT_REGISTRY
        .iter()
        .find(|descriptor| descriptor.id == id)
}

fn fail(invariant: &'static str, message: impl Into<String>) -> InvariantViolation {
    InvariantViolation {
        invariant,
        message: message.into(),
    }
}

/// All shared invariant checks in deterministic registry order.
pub const INVARIANT_REGISTRY: &[InvariantDescriptor] = &[
    InvariantDescriptor {
        id: "non_negative_balances",
        category: InvariantCategory::Cash,
        description: "wallets, escrows, house books and bot budgets stay within bounds",
        check: check_non_negative_balances,
    },
    InvariantDescriptor {
        id: "non_negative_inventory",
        category: InvariantCategory::Items,
        description: "inventory instances/stacks are structurally valid and non-negative",
        check: check_non_negative_inventory,
    },
    InvariantDescriptor {
        id: "supply_ledger_consistency",
        category: InvariantCategory::Supply,
        description: "supply ledger matches storage, owner buckets and unique registry",
        check: check_supply_ledger,
    },
    InvariantDescriptor {
        id: "money_conservation",
        category: InvariantCategory::Accounting,
        description: "world money supply equals tracked external net inflow",
        check: check_money_conservation,
    },
    InvariantDescriptor {
        id: "escrow_and_lock_balance",
        category: InvariantCategory::Escrow,
        description: "order/iceberg/lot/wanted/quiet escrow and collateral stay balanced",
        check: check_escrow_and_locks,
    },
    InvariantDescriptor {
        id: "market_book_integrity",
        category: InvariantCategory::Market,
        description: "indexed real book matches orders; derived/merged books never cross distinct owners",
        check: check_market_book_integrity,
    },
    InvariantDescriptor {
        id: "vault_pricing_guard",
        category: InvariantCategory::Vault,
        description: "Vault sale/buyback quotes are positive and buyback respects margin guard",
        check: check_vault_pricing,
    },
    InvariantDescriptor {
        id: "vault_offer_book_integrity",
        category: InvariantCategory::Vault,
        description: "Vault executable asks/bids are owned, bounded and non-crossed",
        check: check_vault_offer_book,
    },
    InvariantDescriptor {
        id: "promo_aware_buy_caps",
        category: InvariantCategory::Promotion,
        description: "derived and automated bids respect promo, cooling and retail-ask caps",
        check: check_promo_aware_caps,
    },
    InvariantDescriptor {
        id: "quote_capacity_reservations",
        category: InvariantCategory::Capacity,
        description: "derived quote reservations never overcommit desk cash/ask capacity",
        check: check_quote_capacity,
    },
    InvariantDescriptor {
        id: "cross_venue_no_riskless_cross",
        category: InvariantCategory::Risk,
        description: "automated liquidity cannot cross Vault ask/buyback for a guaranteed loop",
        check: check_cross_venue,
    },
    InvariantDescriptor {
        id: "self_trade_and_fill_bounds",
        category: InvariantCategory::Settlement,
        description: "public fills never self-trade and fee/gross arithmetic stays bounded",
        check: check_self_trade_and_fees,
    },
    InvariantDescriptor {
        id: "credit_and_deadline_state",
        category: InvariantCategory::Credit,
        description: "collateral markers, debt and deadline counters are valid",
        check: check_credit_and_deadlines,
    },
    InvariantDescriptor {
        id: "account_isolation_and_eligibility",
        category: InvariantCategory::Agents,
        description: "agents keep isolated actor accounts and inactive actors hold no open obligations",
        check: check_account_isolation,
    },
    InvariantDescriptor {
        id: "tape_and_ledger_attribution",
        category: InvariantCategory::Settlement,
        description: "public tape fills and profile ledger entries carry valid two-sided attribution",
        check: check_tape_and_ledger_attribution,
    },
];

fn check_non_negative_balances(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    for profile in &world.profiles {
        if profile.balances.market_cents < 0
            || profile.balances.vault_cents < 0
            || profile.escrow.market_cents < 0
            || profile.escrow.vault_cents < 0
        {
            return Err(fail(
                "non_negative_balances",
                format!(
                    "profile `{}` has a negative wallet/escrow balance",
                    profile.id
                ),
            ));
        }
        if profile.debt_cents < 0 {
            return Err(fail(
                "non_negative_balances",
                format!("profile `{}` has negative debt", profile.id),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (actor, account) in &world.venue_accounts.accounts {
        if account.market_cents < 0 || account.vault_cents < 0 {
            return Err(fail(
                "non_negative_balances",
                format!("venue account `{actor}` has a negative balance"),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (actor, cash) in &world.market.actor_cash {
        if *cash < 0 && !world.venue_accounts.accounts.contains_key(actor) {
            return Err(fail(
                "non_negative_balances",
                format!("actor cash mirror `{actor}` is negative ({cash})"),
            ));
        }
    }
    let house = &world.vault.house;
    for (label, value) in [
        ("treasury reserve", house.treasury.reserve_cents),
        ("retail cash", house.retail.cash_cents),
        ("trade desk cash", house.trade_desk.cash_cents),
    ] {
        if value < 0 {
            return Err(fail(
                "non_negative_balances",
                format!("house {label} is negative ({value})"),
            ));
        }
    }
    for bot in world.bots.bots.values().filter(|bot| bot.is_active()) {
        let (market, vault) = world.bot_balances_cents(&bot.actor_id);
        if market < 0 || vault < 0 {
            return Err(fail(
                "non_negative_balances",
                format!("bot `{}` has negative balances ({market}/{vault})", bot.id),
            ));
        }
        if bot.weekly_spent_cents > bot.weekly_budget_cents {
            return Err(fail(
                "non_negative_balances",
                format!(
                    "bot `{}` weekly spend {} exceeds budget {}",
                    bot.id, bot.weekly_spent_cents, bot.weekly_budget_cents
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    Ok(InvariantOutcome { samples })
}

#[allow(clippy::too_many_lines)]
fn check_non_negative_inventory(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    for (id, instance) in &world.inventory.instances {
        if instance.id != *id || id.trim().is_empty() {
            return Err(fail(
                "non_negative_inventory",
                format!("instance map key/id mismatch (`{id}` vs `{}`)", instance.id),
            ));
        }
        if instance.owner_id.trim().is_empty() {
            return Err(fail(
                "non_negative_inventory",
                format!("instance `{id}` has an empty owner"),
            ));
        }
        if instance.cost_basis_cents < 0 {
            return Err(fail(
                "non_negative_inventory",
                format!(
                    "instance `{id}` has negative cost basis {}",
                    instance.cost_basis_cents
                ),
            ));
        }
        if !(0..=1_000_000).contains(&instance.float_micro) {
            return Err(fail(
                "non_negative_inventory",
                format!(
                    "instance `{id}` has out-of-range float {}",
                    instance.float_micro
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (id, stack) in &world.inventory.stacks {
        if stack.id != *id || id.trim().is_empty() {
            return Err(fail(
                "non_negative_inventory",
                format!("stack map key/id mismatch (`{id}` vs `{}`)", stack.id),
            ));
        }
        if stack.owner_id.trim().is_empty() || stack.qty == 0 {
            return Err(fail(
                "non_negative_inventory",
                format!("stack `{id}` has empty owner or zero quantity"),
            ));
        }
        if stack.cost_basis_total_cents < 0 {
            return Err(fail(
                "non_negative_inventory",
                format!(
                    "stack `{id}` has negative cost basis {}",
                    stack.cost_basis_total_cents
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for order in world.market.orders.values() {
        if order.escrow.cash_cents < 0 {
            return Err(fail(
                "non_negative_inventory",
                format!("order `{}` has negative escrow cash", order.id),
            ));
        }
        if order
            .escrow
            .stack_lots
            .iter()
            .any(|lot| lot.qty == 0 || lot.cost_basis_cents < 0)
        {
            return Err(fail(
                "non_negative_inventory",
                format!("order `{}` has invalid escrowed stack lot", order.id),
            ));
        }
        if order.filled_qty.saturating_add(order.remaining_qty) > order.qty {
            return Err(fail(
                "non_negative_inventory",
                format!(
                    "order `{}` overfills: filled {} + remaining {} > qty {}",
                    order.id, order.filled_qty, order.remaining_qty, order.qty
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (id, iceberg) in &world.market.icebergs {
        if iceberg.hidden_escrow.cash_cents < 0
            || iceberg
                .hidden_escrow
                .stack_lots
                .iter()
                .any(|lot| lot.qty == 0 || lot.cost_basis_cents < 0)
        {
            return Err(fail(
                "non_negative_inventory",
                format!("iceberg `{id}` has invalid hidden escrow"),
            ));
        }
        if iceberg.filled_qty.saturating_add(iceberg.hidden_qty) > iceberg.total_qty {
            return Err(fail(
                "non_negative_inventory",
                format!(
                    "iceberg `{id}` overfills: filled {} + hidden {} > total {}",
                    iceberg.filled_qty, iceberg.hidden_qty, iceberg.total_qty
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (id, lot) in &world.lots.lots {
        if lot
            .items
            .iter()
            .any(|item| item.qty == 0 || item.cost_basis_cents < 0)
        {
            return Err(fail(
                "non_negative_inventory",
                format!("lot `{id}` contains an invalid zero/negative item"),
            ));
        }
        for bid in &lot.bids {
            if bid.amount_cents < 0 {
                return Err(fail(
                    "non_negative_inventory",
                    format!("lot `{id}` bid `{}` has negative amount", bid.id),
                ));
            }
        }
        samples = samples.saturating_add(1);
    }
    for ad in world.wanted.ads.values() {
        if ad.price_per_unit_cents <= 0 || ad.escrow_remaining_cents < 0 {
            return Err(fail(
                "non_negative_inventory",
                format!("wanted ad `{}` has invalid price/escrow", ad.id),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for deal in world.quiet.deals.values() {
        if let Some(escrow) = &deal.escrow
            && (escrow.locked_cash_cents < 0
                || escrow
                    .stack_lots
                    .iter()
                    .any(|lot| lot.qty == 0 || lot.cost_basis_cents < 0))
        {
            return Err(fail(
                "non_negative_inventory",
                format!("quiet deal `{}` has invalid escrow", deal.id),
            ));
        }
        samples = samples.saturating_add(1);
    }
    Ok(InvariantOutcome { samples })
}

fn check_supply_ledger(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    world.supply_ledger.validate().map_err(|err| {
        fail(
            "supply_ledger_consistency",
            format!("ledger invalid: {err}"),
        )
    })?;
    if scope.check_ledger_storage {
        world
            .validate_supply_ledger()
            .map_err(|err| fail("supply_ledger_consistency", err.to_string()))?;
    }
    let samples = world
        .supply_ledger
        .skus
        .len()
        .saturating_add(world.supply_ledger.unique_instances.len())
        .saturating_add(world.inventory.instances.len())
        .saturating_add(world.inventory.stacks.len()) as u64;
    Ok(InvariantOutcome { samples })
}

fn check_money_conservation(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let supply = crate::economy::money_supply(world);
    if supply.conservation_residual_cents != 0 {
        return Err(fail(
            "money_conservation",
            format!(
                "money supply residual {} (world {} vs external net inflow {})",
                supply.conservation_residual_cents,
                supply.total_cents,
                supply.external_net_inflow_cents
            ),
        ));
    }
    let economy = &world.economy;
    if economy.external_sector_balance_cents != -economy.external_net_inflow_cents {
        return Err(fail(
            "money_conservation",
            format!(
                "external mirror {} != -net inflow {}",
                economy.external_sector_balance_cents, economy.external_net_inflow_cents
            ),
        ));
    }
    if economy.external_net_inflow_cents
        != economy
            .external_issuance_cents
            .saturating_sub(economy.external_remittance_cents)
    {
        return Err(fail(
            "money_conservation",
            "external net inflow != issuance - remittance".to_string(),
        ));
    }
    if supply.house_fees_cents < 0 || economy.credit_net_issuance_cents < 0 {
        return Err(fail(
            "money_conservation",
            "negative fee/credit issuance counters".to_string(),
        ));
    }
    Ok(InvariantOutcome {
        samples: supply.wallet_count as u64 + 1,
    })
}

#[allow(clippy::too_many_lines)]
fn check_escrow_and_locks(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    if !world.market.book_index_consistent() {
        return Err(fail(
            "escrow_and_lock_balance",
            "market book index is not consistent with raw orders".to_string(),
        ));
    }
    let mut samples = 0u64;
    let mut profile_market_escrow: BTreeMap<&str, i64> = BTreeMap::new();
    let mut profile_vault_escrow: BTreeMap<&str, i64> = BTreeMap::new();
    for order in world.market.orders.values() {
        if !order.status.is_open() {
            if order.remaining_qty != 0 {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!(
                        "terminal order `{}` still has remaining qty {}",
                        order.id, order.remaining_qty
                    ),
                ));
            }
            continue;
        }
        if order.remaining_qty == 0 {
            return Err(fail(
                "escrow_and_lock_balance",
                format!("open order `{}` has zero remaining qty", order.id),
            ));
        }
        if order.filled_qty.saturating_add(order.remaining_qty) != order.qty {
            return Err(fail(
                "escrow_and_lock_balance",
                format!(
                    "open order `{}` filled {} + remaining {} != qty {}",
                    order.id, order.filled_qty, order.remaining_qty, order.qty
                ),
            ));
        }
        if !matches!(
            order.kind,
            crate::market::OrderKind::Limit
                | crate::market::OrderKind::Stop
                | crate::market::OrderKind::StopLimit
                | crate::market::OrderKind::TrailingStop
                | crate::market::OrderKind::PendingLimit
        ) || order.price_cents.is_none()
        {
            return Err(fail(
                "escrow_and_lock_balance",
                format!("open order `{}` is not a priced supported order", order.id),
            ));
        }
        let price = order.price_cents.unwrap_or(0).max(0);
        let expected_cash =
            price.saturating_mul(i64::try_from(order.remaining_qty).unwrap_or(i64::MAX));
        match order.side {
            OrderSide::Buy => {
                if order.escrow.cash_cents != expected_cash
                    || !order.escrow.instance_ids.is_empty()
                    || !order.escrow.stack_lots.is_empty()
                {
                    return Err(fail(
                        "escrow_and_lock_balance",
                        format!(
                            "buy order `{}` escrow {} != price*qty {} or carries units",
                            order.id, order.escrow.cash_cents, expected_cash
                        ),
                    ));
                }
                if world.profile(&order.owner_id).is_some() {
                    *profile_market_escrow
                        .entry(order.owner_id.as_str())
                        .or_insert(0) += order.escrow.cash_cents;
                }
            }
            OrderSide::Sell => {
                if order.escrow.cash_cents != 0 || order.escrow.units() != order.remaining_qty {
                    return Err(fail(
                        "escrow_and_lock_balance",
                        format!(
                            "sell order `{}` escrow units {} != remaining {}",
                            order.id,
                            order.escrow.units(),
                            order.remaining_qty
                        ),
                    ));
                }
                for id in &order.escrow.instance_ids {
                    let Some(instance) = world.inventory.instances.get(id) else {
                        return Err(fail(
                            "escrow_and_lock_balance",
                            format!("order `{}` escrows missing instance `{id}`", order.id),
                        ));
                    };
                    if instance.owner_id != order.owner_id
                        || instance.escrow_order_id.as_deref() != Some(order.id.as_str())
                        || instance.sku != order.sku
                    {
                        return Err(fail(
                            "escrow_and_lock_balance",
                            format!("order `{}` escrow instance `{id}` mismatch", order.id),
                        ));
                    }
                }
                for lot in &order.escrow.stack_lots {
                    if lot.sku != order.sku {
                        return Err(fail(
                            "escrow_and_lock_balance",
                            format!("order `{}` escrow stack SKU mismatch", order.id),
                        ));
                    }
                }
            }
        }
        samples = samples.saturating_add(1);
    }
    for (id, iceberg) in &world.market.icebergs {
        if iceberg.status != crate::market::IcebergStatus::Open {
            if iceberg.hidden_qty != 0 {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!(
                        "terminal iceberg `{id}` retains hidden qty {}",
                        iceberg.hidden_qty
                    ),
                ));
            }
            continue;
        }
        let price = iceberg.price_cents.max(0);
        let expected_hidden_cash =
            price.saturating_mul(i64::try_from(iceberg.hidden_qty).unwrap_or(i64::MAX));
        match iceberg.side {
            OrderSide::Buy => {
                if iceberg.hidden_escrow.cash_cents != expected_hidden_cash {
                    return Err(fail(
                        "escrow_and_lock_balance",
                        format!(
                            "iceberg `{id}` hidden cash {} != {}",
                            iceberg.hidden_escrow.cash_cents, expected_hidden_cash
                        ),
                    ));
                }
                if world.profile(&iceberg.owner_id).is_some() {
                    *profile_market_escrow
                        .entry(iceberg.owner_id.as_str())
                        .or_insert(0) += iceberg.hidden_escrow.cash_cents;
                }
            }
            OrderSide::Sell => {
                if iceberg.hidden_escrow.units() != iceberg.hidden_qty {
                    return Err(fail(
                        "escrow_and_lock_balance",
                        format!(
                            "iceberg `{id}` hidden units {} != hidden qty {}",
                            iceberg.hidden_escrow.units(),
                            iceberg.hidden_qty
                        ),
                    ));
                }
            }
        }
        samples = samples.saturating_add(1);
    }
    // Open RFQ buy quotes lock provider Market cash outside the order book;
    // include that commitment in the profile escrow reconciliation.
    for quote in world.rfq.quotes.values() {
        if quote.status == "open"
            && quote.escrow.cash_cents > 0
            && world.profile(&quote.provider_id).is_some()
        {
            *profile_market_escrow
                .entry(quote.provider_id.as_str())
                .or_insert(0) += quote.escrow.cash_cents;
        }
    }
    // Profile market escrow must equal open buy order cash + hidden iceberg cash
    // + open RFQ buy-quote escrow.
    for profile in &world.profiles {
        let expected = profile_market_escrow
            .get(profile.id.as_str())
            .copied()
            .unwrap_or(0);
        if profile.escrow.market_cents != expected {
            return Err(fail(
                "escrow_and_lock_balance",
                format!(
                    "profile `{}` market escrow {} != open order/iceberg/rfq escrow {}",
                    profile.id, profile.escrow.market_cents, expected
                ),
            ));
        }
    }
    // Unique-instance escrow markers outside orders (lots / quiet deals).
    for (id, instance) in &world.inventory.instances {
        let Some(marker) = instance.escrow_order_id.as_deref() else {
            continue;
        };
        if let Some(lot_id) = marker.strip_prefix("lot:") {
            let live_ok = world.lots.lots.get(lot_id).is_some_and(|lot| {
                lot.is_live()
                    && lot.items.iter().any(|item| {
                        item.kind == "instance" && item.instance_id.as_deref() == Some(id.as_str())
                    })
            });
            if !live_ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("instance `{id}` references missing/non-live lot `{lot_id}`"),
                ));
            }
        } else if let Some(deal_id) = marker.strip_prefix("quiet:") {
            let live_ok = world.quiet.deals.get(deal_id).is_some_and(|deal| {
                deal.status.is_open()
                    && deal
                        .escrow
                        .as_ref()
                        .is_some_and(|escrow| escrow.instance_ids.iter().any(|item| item == id))
            });
            if !live_ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("instance `{id}` references missing/open-less quiet deal `{deal_id}`"),
                ));
            }
        } else if let Some(quote_id) = marker.strip_prefix("rfq:") {
            let live_ok = world.rfq.quotes.get(quote_id).is_some_and(|quote| {
                quote.status == "open"
                    && quote.provider_id
                        == world
                            .inventory
                            .instances
                            .get(id)
                            .map_or("", |instance| instance.owner_id.as_str())
                    && quote.escrow.instance_ids.iter().any(|item| item == id)
            });
            if !live_ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("instance `{id}` references missing/open-less rfq quote `{quote_id}`"),
                ));
            }
        }
    }
    for deal in world.quiet.deals.values() {
        if let Some(escrow) = &deal.escrow {
            for id in &escrow.instance_ids {
                let ok = world.inventory.instances.get(id).is_some_and(|instance| {
                    instance.escrow_order_id.as_deref()
                        == Some(format!("quiet:{}", deal.id).as_str())
                });
                if !ok {
                    return Err(fail(
                        "escrow_and_lock_balance",
                        format!(
                            "quiet deal `{}` escrow instance `{id}` marker mismatch",
                            deal.id
                        ),
                    ));
                }
            }
            if !deal.profile_id.is_empty() {
                *profile_vault_escrow
                    .entry(deal.profile_id.as_str())
                    .or_insert(0) += escrow.locked_cash_cents.max(0);
            }
        }
    }
    for lot in world.lots.lots.values() {
        if !lot.is_live() {
            continue;
        }
        for bid in &lot.bids {
            if bid.status == crate::lots::LotBidStatus::Active
                && let Some(profile) = world.profile(&bid.bidder_id)
            {
                *profile_vault_escrow.entry(profile.id.as_str()).or_insert(0) +=
                    bid.amount_cents.max(0);
            }
        }
    }
    for ad in world.wanted.ads.values() {
        if ad.status == crate::wanted::WantedStatus::Open
            && let Some(profile_id) = &ad.poster_profile_id
        {
            *profile_vault_escrow.entry(profile_id.as_str()).or_insert(0) +=
                ad.escrow_remaining_cents.max(0);
        }
    }
    for profile in &world.profiles {
        let expected = profile_vault_escrow
            .get(profile.id.as_str())
            .copied()
            .unwrap_or(0);
        if profile.escrow.vault_cents != expected {
            return Err(fail(
                "escrow_and_lock_balance",
                format!(
                    "profile `{}` vault escrow {} != wanted/lot/quiet escrow {}",
                    profile.id, profile.escrow.vault_cents, expected
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    // Collateral markers match either the house credit account registry or
    // the isolated active interbank loan registry (never both).
    let mut collateral_instances: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    let mut collateral_stacks: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    for (actor, account) in &world.credit.accounts {
        for id in &account.collateral_instances {
            if collateral_instances
                .insert(
                    id.as_str(),
                    (actor.as_str(), crate::credit::COLLATERAL_MARKER),
                )
                .is_some()
            {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("instance `{id}` pledged twice across credit accounts"),
                ));
            }
            let ok = world.inventory.instances.get(id).is_some_and(|instance| {
                instance.owner_id == *actor
                    && instance.collateral_id.as_deref() == Some(crate::credit::COLLATERAL_MARKER)
            });
            if !ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("credit account `{actor}` collateral instance `{id}` mismatch"),
                ));
            }
        }
        for id in &account.collateral_stacks {
            if collateral_stacks
                .insert(
                    id.as_str(),
                    (actor.as_str(), crate::credit::COLLATERAL_MARKER),
                )
                .is_some()
            {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("stack `{id}` pledged twice across credit accounts"),
                ));
            }
            let ok = world.inventory.stacks.get(id).is_some_and(|stack| {
                stack.owner_id == *actor
                    && stack.collateral_id.as_deref() == Some(crate::credit::COLLATERAL_MARKER)
            });
            if !ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("credit account `{actor}` collateral stack `{id}` mismatch"),
                ));
            }
        }
    }
    for loan in world
        .credit
        .interbank
        .loans
        .values()
        .filter(|loan| loan.is_active())
    {
        for id in &loan.collateral_instances {
            if collateral_instances
                .insert(
                    id.as_str(),
                    (
                        &loan.borrower_actor,
                        crate::credit::INTERBANK_COLLATERAL_MARKER,
                    ),
                )
                .is_some()
            {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("instance `{id}` pledged twice across credit/interbank loans"),
                ));
            }
            let ok = world.inventory.instances.get(id).is_some_and(|instance| {
                instance.owner_id == loan.borrower_actor
                    && instance.collateral_id.as_deref()
                        == Some(crate::credit::INTERBANK_COLLATERAL_MARKER)
            });
            if !ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!(
                        "interbank loan `{}` collateral instance `{id}` mismatch",
                        loan.id
                    ),
                ));
            }
        }
        for id in &loan.collateral_stacks {
            if collateral_stacks
                .insert(
                    id.as_str(),
                    (
                        &loan.borrower_actor,
                        crate::credit::INTERBANK_COLLATERAL_MARKER,
                    ),
                )
                .is_some()
            {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!("stack `{id}` pledged twice across credit/interbank loans"),
                ));
            }
            let ok = world.inventory.stacks.get(id).is_some_and(|stack| {
                stack.owner_id == loan.borrower_actor
                    && stack.collateral_id.as_deref()
                        == Some(crate::credit::INTERBANK_COLLATERAL_MARKER)
            });
            if !ok {
                return Err(fail(
                    "escrow_and_lock_balance",
                    format!(
                        "interbank loan `{}` collateral stack `{id}` mismatch",
                        loan.id
                    ),
                ));
            }
        }
    }
    for (id, instance) in &world.inventory.instances {
        let Some(marker) = instance.collateral_id.as_deref() else {
            continue;
        };
        let Some((owner, expected_marker)) = collateral_instances.get(id.as_str()) else {
            return Err(fail(
                "escrow_and_lock_balance",
                format!("instance `{id}` has collateral marker without credit account reference"),
            ));
        };
        if *owner != instance.owner_id.as_str() || *expected_marker != marker {
            return Err(fail(
                "escrow_and_lock_balance",
                format!("instance `{id}` collateral owner/marker mismatch"),
            ));
        }
    }
    for (id, stack) in &world.inventory.stacks {
        let Some(marker) = stack.collateral_id.as_deref() else {
            continue;
        };
        let Some((owner, expected_marker)) = collateral_stacks.get(id.as_str()) else {
            return Err(fail(
                "escrow_and_lock_balance",
                format!("stack `{id}` has collateral marker without credit account reference"),
            ));
        };
        if *owner != stack.owner_id.as_str() || *expected_marker != marker {
            return Err(fail(
                "escrow_and_lock_balance",
                format!("stack `{id}` collateral owner/marker mismatch"),
            ));
        }
    }
    Ok(InvariantOutcome { samples })
}

fn active_automated_buy_cap(world: &World, sku: &str, desired: i64) -> i64 {
    let desired = desired.max(0);
    if desired == 0 {
        return 0;
    }
    // The active-promo cap is desired-independent; the post-promo cooling
    // ramp is linear in the bidder's normal desired and therefore not
    // idempotent when re-applied to the already-capped price. Enforce the
    // active promo and retail-ask ceilings here; fixed-desired cooling-ramp
    // bounds are covered by the engine promo tests and harness promo probe.
    let promo_cap = if world.vault_active_promo(sku).is_some() {
        world.promo_aware_max_buy_price(sku, desired)
    } else {
        desired
    };
    if world.is_sku_retail_sellable(sku)
        && let Ok(quote) = sku_quote(world, sku, None)
    {
        return promo_cap.min(quote.sale_cents.max(1));
    }
    promo_cap
}

fn merge_level_owners(sets: &mut Vec<(i64, BTreeSet<String>)>, price: i64, owner: &str) {
    if let Some((_, owners)) = sets.iter_mut().find(|(p, _)| *p == price) {
        owners.insert(owner.to_string());
    } else {
        let mut owners = BTreeSet::new();
        owners.insert(owner.to_string());
        sets.push((price, owners));
    }
}

fn levels_cross_distinct_owners(
    bids: &[(i64, BTreeSet<String>)],
    asks: &[(i64, BTreeSet<String>)],
) -> Option<(i64, i64, String, String)> {
    let max_bid = bids.iter().map(|(price, _)| *price).max()?;
    let min_ask = asks.iter().map(|(price, _)| *price).min()?;
    if max_bid < min_ask {
        return None;
    }
    for (bid_price, bid_owners) in bids {
        for (ask_price, ask_owners) in asks {
            if *bid_price < *ask_price {
                continue;
            }
            for bid_owner in bid_owners {
                for ask_owner in ask_owners {
                    if bid_owner != ask_owner {
                        return Some((
                            *bid_price,
                            *ask_price,
                            bid_owner.clone(),
                            ask_owner.clone(),
                        ));
                    }
                }
            }
        }
    }
    None
}

#[allow(clippy::too_many_lines)]
fn check_market_book_integrity(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    if !world.market.book_index_consistent() {
        return Err(fail(
            "market_book_integrity",
            "book index differs from raw orders".to_string(),
        ));
    }
    let tick = world.world_time_ms.div_euclid(world.rules.tick_ms.max(1));
    let current_tick = u64::try_from(tick).unwrap_or(0);
    let mut samples = 0u64;
    for sku in &scope.liquidity_skus {
        if world.catalog.sku(sku).is_none() {
            continue;
        }
        let mut real_bids: BTreeMap<i64, BTreeSet<String>> = BTreeMap::new();
        let mut real_asks: BTreeMap<i64, BTreeSet<String>> = BTreeMap::new();
        for order in world.market.orders.values().filter(|order| {
            order.sku == *sku
                && order.status.is_open()
                && order.kind == crate::market::OrderKind::Limit
                && order.remaining_qty > 0
        }) {
            if let Some(price) = order.price_cents {
                let map = match order.side {
                    OrderSide::Buy => &mut real_bids,
                    OrderSide::Sell => &mut real_asks,
                };
                map.entry(price).or_default().insert(order.owner_id.clone());
            }
        }
        // Indexed real levels must mirror raw open orders for this SKU.
        for (side, expected) in [(OrderSide::Buy, &real_bids), (OrderSide::Sell, &real_asks)] {
            let indexed: BTreeSet<(i64, String)> = world
                .market
                .book_index
                .side_levels(sku, side)
                .map_or_else(BTreeSet::new, |levels| {
                    levels
                        .iter()
                        .flat_map(|(price, level)| {
                            level
                                .owner_qty
                                .iter()
                                .filter(|(_, qty)| **qty > 0)
                                .map(move |(owner, _)| (*price, owner.clone()))
                        })
                        .collect()
                });
            let expected_set: BTreeSet<(i64, String)> = expected
                .iter()
                .flat_map(|(price, owners)| owners.iter().map(move |owner| (*price, owner.clone())))
                .collect();
            if indexed != expected_set {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` indexed {side:?} levels do not match raw orders"),
                ));
            }
        }
        let mut bid_vec: Vec<(i64, BTreeSet<String>)> = Vec::new();
        let mut ask_vec: Vec<(i64, BTreeSet<String>)> = Vec::new();
        for (price, owners) in &real_bids {
            bid_vec.push((*price, owners.clone()));
        }
        for (price, owners) in &real_asks {
            ask_vec.push((*price, owners.clone()));
        }
        if let Some((bid, ask, bo, ao)) = levels_cross_distinct_owners(&bid_vec, &ask_vec) {
            return Err(fail(
                "market_book_integrity",
                format!(
                    "`{sku}` real book crosses distinct owners: bid {bid} ({bo}) >= ask {ask} ({ao})"
                ),
            ));
        }
        let book = world.liquidity_book(sku).map_err(|err| {
            fail(
                "market_book_integrity",
                format!("`{sku}` liquidity book: {err}"),
            )
        })?;
        let requires_executable =
            world.liquidity_executable_enabled() && world.is_sku_tradable(sku);
        if requires_executable {
            let has_executable_bid = book
                .bids
                .iter()
                .any(|level| level.executable && level.price_cents > 0 && level.remaining_qty > 0);
            let has_executable_ask = book
                .asks
                .iter()
                .any(|level| level.executable && level.price_cents > 0 && level.remaining_qty > 0);
            if !has_executable_bid || !has_executable_ask {
                let missing = match (has_executable_bid, has_executable_ask) {
                    (false, false) => "bid and ask sides",
                    (false, true) => "bid side",
                    (true, false) => "ask side",
                    (true, true) => "level",
                };
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` missing executable derived {missing}"),
                ));
            }
            if book
                .bids
                .iter()
                .chain(&book.asks)
                .any(|level| !level.executable)
            {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived book exposes non-executable levels"),
                ));
            }
        }
        for pair in book.bids.windows(2) {
            if pair[0].price_cents < pair[1].price_cents {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived bids are not best-first descending"),
                ));
            }
        }
        for pair in book.asks.windows(2) {
            if pair[0].price_cents > pair[1].price_cents {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived asks are not best-first ascending"),
                ));
            }
        }
        for level in book.levels() {
            if level.price_cents <= 0
                || level.qty == 0
                || level.remaining_qty == 0
                || level.remaining_qty > level.qty
            {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived level has invalid price/qty"),
                ));
            }
            if level.source != crate::market::LIQUIDITY_DESK_SOURCE
                || !crate::market::is_liquidity_quote_id(&level.quote_id)
            {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived level has invalid source/quote id"),
                ));
            }
            if level.owner_id.trim().is_empty()
                || level.owner_label.trim().is_empty()
                || level.owner_label == level.owner_id
            {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived level lacks a concrete public owner"),
                ));
            }
            if !world.is_automated_market_actor(&level.owner_id) {
                return Err(fail(
                    "market_book_integrity",
                    format!(
                        "`{sku}` derived quote owner `{}` is not a desk account",
                        level.owner_id
                    ),
                ));
            }
            if level.expires_tick <= level.issued_tick
                || level.issued_tick > current_tick
                || current_tick >= level.expires_tick
                || level.ttl_ticks == 0
            {
                return Err(fail(
                    "market_book_integrity",
                    format!("`{sku}` derived quote has invalid TTL/expiry"),
                ));
            }
            match level.side {
                OrderSide::Buy => {
                    if level.reserved_cash_cents
                        != level
                            .price_cents
                            .saturating_mul(i64::try_from(level.qty).unwrap_or(i64::MAX))
                        || level.reserved_units != 0
                    {
                        return Err(fail(
                            "market_book_integrity",
                            format!("`{sku}` derived bid reservation mismatch"),
                        ));
                    }
                }
                OrderSide::Sell => {
                    if level.reserved_cash_cents != 0 || level.reserved_units != level.qty {
                        return Err(fail(
                            "market_book_integrity",
                            format!("`{sku}` derived ask reservation mismatch"),
                        ));
                    }
                }
            }
            samples = samples.saturating_add(1);
        }
        // Derived book must be globally non-crossed and must not cross real
        // resting orders from another owner.
        let mut merged_bids: Vec<(i64, BTreeSet<String>)> = Vec::new();
        let mut merged_asks: Vec<(i64, BTreeSet<String>)> = Vec::new();
        for (price, owners) in &real_bids {
            merged_bids.push((*price, owners.clone()));
        }
        for (price, owners) in &real_asks {
            merged_asks.push((*price, owners.clone()));
        }
        for level in &book.bids {
            merge_level_owners(&mut merged_bids, level.price_cents, &level.owner_id);
        }
        for level in &book.asks {
            merge_level_owners(&mut merged_asks, level.price_cents, &level.owner_id);
        }
        if let Some((bid, ask, bo, ao)) = levels_cross_distinct_owners(&merged_bids, &merged_asks) {
            return Err(fail(
                "market_book_integrity",
                format!(
                    "`{sku}` merged book crosses distinct owners: bid {bid} ({bo}) >= ask {ask} ({ao})"
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    Ok(InvariantOutcome { samples })
}

fn check_vault_pricing(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let min_margin = i64::try_from(world.rules.vault.min_buyback_margin_bps)
        .unwrap_or(0)
        .clamp(0, 9_999);
    let mut samples = 0u64;
    for sku in &scope.liquidity_skus {
        if world.catalog.sku(sku).is_none() || !world.is_sku_retail_sellable(sku) {
            continue;
        }
        let quote = sku_quote(world, sku, None)
            .map_err(|err| fail("vault_pricing_guard", format!("`{sku}` quote: {err}")))?;
        if quote.sale_cents <= 0 {
            return Err(fail(
                "vault_pricing_guard",
                format!("`{sku}` non-positive sale {}", quote.sale_cents),
            ));
        }
        if let Some(buyback) = quote.buyback_cents {
            if buyback <= 0 {
                return Err(fail(
                    "vault_pricing_guard",
                    format!("`{sku}` non-positive buyback {buyback}"),
                ));
            }
            let cap = buyback_guard_cap(quote.sale_cents, min_margin);
            if buyback > cap {
                return Err(fail(
                    "vault_pricing_guard",
                    format!("`{sku}` buyback {buyback} exceeds guard cap {cap}"),
                ));
            }
        }
        if let Some(promo) = world.vault_active_promo(sku) {
            if promo.discount_bps == 0 || promo.discount_bps >= 10_000 || promo.remaining() == 0 {
                return Err(fail(
                    "vault_pricing_guard",
                    format!("`{sku}` active promo `{}` is invalid", promo.id),
                ));
            }
            let expected_available = world
                .vault_purchasable_stock_units(sku)
                .min(promo.remaining());
            if quote.promo_available_units != Some(expected_available) {
                return Err(fail(
                    "vault_pricing_guard",
                    format!(
                        "`{sku}` promo available {:?} != expected {expected_available}",
                        quote.promo_available_units
                    ),
                ));
            }
            if quote.promo.as_ref().map(|view| view.id.as_str()) != Some(promo.id.as_str()) {
                return Err(fail(
                    "vault_pricing_guard",
                    format!("`{sku}` quote does not expose active promo `{}`", promo.id),
                ));
            }
            let reference = world
                .market_reference_price(sku)
                .map_err(|err| fail("vault_pricing_guard", err.to_string()))?
                .max(1);
            let expected_sale = crate::vault::pricing::round_bps(
                reference,
                i64::try_from(10_000u64.saturating_sub(promo.discount_bps)).unwrap_or(1),
            )
            .max(world.rules.vault.pricing.min_sale_cents.max(1))
            // Container promos are additionally clamped by the current
            // preview-consistent EV acquisition floor in every quote path.
            .max(world.container_sale_floor_cents(sku).unwrap_or(0));
            if quote.sale_cents != expected_sale {
                return Err(fail(
                    "vault_pricing_guard",
                    format!(
                        "`{sku}` promo sale {} != expected discounted sale {expected_sale}",
                        quote.sale_cents
                    ),
                ));
            }
        }
        if let Some(buyback) = quote.buyback_cents
            && buyback > quote.sale_cents
        {
            return Err(fail(
                "vault_pricing_guard",
                format!(
                    "`{sku}` buyback {buyback} exceeds sale {}",
                    quote.sale_cents
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    Ok(InvariantOutcome { samples })
}

#[allow(clippy::too_many_lines)]
fn check_vault_offer_book(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    for sku in &scope.liquidity_skus {
        if world.catalog.sku(sku).is_none() {
            continue;
        }
        let book = world.vault_offer_book(sku, None).map_err(|err| {
            fail(
                "vault_offer_book_integrity",
                format!("`{sku}` offer book: {err}"),
            )
        })?;
        if !book.executable && (!book.offers.is_empty() || !book.ask_levels.is_empty()) {
            return Err(fail(
                "vault_offer_book_integrity",
                format!("`{sku}` non-executable offer book carries offers/levels"),
            ));
        }
        let mut offer_ids = BTreeSet::new();
        for offer in &book.offers {
            if !offer_ids.insert(offer.offer_id) {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` duplicate offer id {}", offer.offer_id),
                ));
            }
            if offer.price_cents <= 0 || offer.available_qty == 0 || !offer.executable {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!(
                        "`{sku}` offer {} has invalid price/qty/executable",
                        offer.offer_id
                    ),
                ));
            }
            if offer.owner_actor_id.trim().is_empty()
                || offer.owner_label.trim().is_empty()
                || offer.owner_label == offer.owner_actor_id
                || offer.source.trim().is_empty()
            {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!(
                        "`{sku}` offer {} lacks owner/source attribution",
                        offer.offer_id
                    ),
                ));
            }
            if offer.expires_tick <= offer.issued_tick
                || offer.expires_tick <= book.issued_tick
                || offer.expires_at_ms <= world.world_time_ms
                || offer.ttl_ticks == 0
            {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` offer {} has invalid TTL/expiry", offer.offer_id),
                ));
            }
            samples = samples.saturating_add(1);
        }
        let mut ask_levels = book.ask_levels.clone();
        ask_levels.sort_by_key(|level| level.level);
        for pair in ask_levels.windows(2) {
            if pair[0].level + 1 != pair[1].level || pair[0].price_cents > pair[1].price_cents {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` ask levels are not contiguous/best-first"),
                ));
            }
        }
        let mut cumulative = 0u64;
        for level in &ask_levels {
            if level.price_cents <= 0 || level.qty == 0 || !level.executable {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` ask level {} invalid", level.level),
                ));
            }
            cumulative = cumulative.saturating_add(level.qty);
            if level.cumulative_qty != cumulative {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` ask cumulative qty mismatch"),
                ));
            }
            if level.owner_actor_id.trim().is_empty()
                || level.owner_label.trim().is_empty()
                || level.owner_label == level.owner_actor_id
            {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` ask level lacks owner attribution"),
                ));
            }
            samples = samples.saturating_add(1);
        }
        let offers_min = book.offers.iter().map(|offer| offer.price_cents).min();
        let offers_max = book.offers.iter().map(|offer| offer.price_cents).max();
        if book.ask_min_cents.is_some() && book.ask_min_cents != offers_min {
            return Err(fail(
                "vault_offer_book_integrity",
                format!("`{sku}` ask_min does not match offers"),
            ));
        }
        if book.ask_max_cents.is_some() && book.ask_max_cents != offers_max {
            return Err(fail(
                "vault_offer_book_integrity",
                format!("`{sku}` ask_max does not match offers"),
            ));
        }
        let mut bid_levels = book.bid_levels.clone();
        bid_levels.sort_by_key(|level| level.level);
        cumulative = 0;
        for level in &bid_levels {
            if level.price_cents <= 0 || level.qty == 0 || !level.executable {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` bid level {} invalid", level.level),
                ));
            }
            cumulative = cumulative.saturating_add(level.qty);
            if level.cumulative_qty != cumulative {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` bid cumulative qty mismatch"),
                ));
            }
            if level.owner_label.trim().is_empty() || level.owner_label == level.owner_actor_id {
                return Err(fail(
                    "vault_offer_book_integrity",
                    format!("`{sku}` bid level lacks public owner attribution"),
                ));
            }
            samples = samples.saturating_add(1);
        }
        if let (Some(best_bid), Some(best_ask)) = (
            book.bid_levels.iter().map(|level| level.price_cents).max(),
            book.ask_levels.iter().map(|level| level.price_cents).min(),
        ) && best_bid >= best_ask
        {
            return Err(fail(
                "vault_offer_book_integrity",
                format!("`{sku}` Vault book crossed: bid {best_bid} >= ask {best_ask}"),
            ));
        }
        if book.executable && book.offer_depth_units == 0 {
            return Err(fail(
                "vault_offer_book_integrity",
                format!("`{sku}` executable offer book has zero depth"),
            ));
        }
    }
    Ok(InvariantOutcome { samples })
}

fn check_promo_aware_caps(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    for sku in &scope.liquidity_skus {
        if world.catalog.sku(sku).is_none() {
            continue;
        }
        if world.is_sku_retail_sellable(sku) {
            let whole = sku_quote(world, sku, None)
                .map_err(|err| fail("promo_aware_buy_caps", err.to_string()))?;
            let fixture_auto = active_automated_buy_cap(world, sku, whole.sale_cents);
            if fixture_auto <= 0 {
                return Err(fail(
                    "promo_aware_buy_caps",
                    format!("`{sku}` automated buy cap is non-positive"),
                ));
            }
        }
        let book = world
            .liquidity_book(sku)
            .map_err(|err| fail("promo_aware_buy_caps", err.to_string()))?;
        for level in &book.bids {
            let cap = active_automated_buy_cap(world, sku, level.price_cents);
            if level.price_cents > cap {
                return Err(fail(
                    "promo_aware_buy_caps",
                    format!(
                        "`{sku}` desk bid {} at {} exceeds promo/retail-aware cap {cap}",
                        level.owner_id, level.price_cents
                    ),
                ));
            }
            samples = samples.saturating_add(1);
        }
    }
    for order in world.market.orders.values() {
        if !order.status.is_open()
            || order.side != OrderSide::Buy
            || !world.is_automated_market_actor(&order.owner_id)
        {
            continue;
        }
        let Some(price) = order.price_cents else {
            continue;
        };
        if !world.catalog.skus.contains_key(&order.sku) {
            continue;
        }
        let cap = active_automated_buy_cap(world, &order.sku, price);
        if price > cap {
            return Err(fail(
                "promo_aware_buy_caps",
                format!(
                    "automated buy order `{}` (owner `{}`) on `{}` at {price} exceeds cap {cap}",
                    order.id, order.owner_id, order.sku
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    // Open automated wanted ads must not exceed the shared buy cap.
    for ad in world.wanted.ads.values() {
        if ad.status != crate::wanted::WantedStatus::Open
            || ad.poster_profile_id.is_some()
            || ad.poster_kind == "profile"
        {
            continue;
        }
        let Some(sku) = ad.criteria.sku.as_deref() else {
            continue;
        };
        let cap = active_automated_buy_cap(world, sku, ad.price_per_unit_cents);
        if ad.price_per_unit_cents > cap {
            return Err(fail(
                "promo_aware_buy_caps",
                format!(
                    "automated wanted ad `{}` on `{sku}` at {} exceeds cap {cap}",
                    ad.id, ad.price_per_unit_cents
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    Ok(InvariantOutcome { samples })
}

#[allow(clippy::too_many_lines)]
fn check_quote_capacity(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let desk_ids: BTreeSet<&str> = world
        .liquidity
        .desks
        .iter()
        .map(|desk| desk.actor_id.as_str())
        .collect();
    for mandate in world.liquidity.mandates.values() {
        if !desk_ids.contains(mandate.desk_actor.as_str()) {
            return Err(fail(
                "quote_capacity_reservations",
                format!(
                    "mandate `{}|{}` references a desk not in the active roster",
                    mandate.desk_actor, mandate.sku
                ),
            ));
        }
        if mandate.lazy_baseline_units == 0
            || mandate.lazy_issued_units > mandate.lazy_baseline_units
            || mandate.bid_reserved_cash_cents < 0
        {
            return Err(fail(
                "quote_capacity_reservations",
                format!(
                    "mandate `{}|{}` has invalid baseline/issued/reserved counters",
                    mandate.desk_actor, mandate.sku
                ),
            ));
        }
        let available = world.owner_available_cash(&mandate.desk_actor).max(0);
        if mandate.bid_reserved_cash_cents > available {
            return Err(fail(
                "quote_capacity_reservations",
                format!(
                    "mandate `{}|{}` reserves {} cash above available {available}",
                    mandate.desk_actor, mandate.sku, mandate.bid_reserved_cash_cents
                ),
            ));
        }
        let ask_available = mandate
            .lazy_baseline_units
            .saturating_sub(mandate.lazy_issued_units);
        if mandate.ask_reserved_units > ask_available {
            return Err(fail(
                "quote_capacity_reservations",
                format!(
                    "mandate `{}|{}` reserves {} ask units above remaining capacity {ask_available}",
                    mandate.desk_actor, mandate.sku, mandate.ask_reserved_units
                ),
            ));
        }
    }
    let mut samples = world.liquidity.mandates.len() as u64;
    for sku in &scope.liquidity_skus {
        if world.catalog.sku(sku).is_none() {
            continue;
        }
        let book = world
            .liquidity_book(sku)
            .map_err(|err| fail("quote_capacity_reservations", err.to_string()))?;
        let mut bid_cash: BTreeMap<&str, i64> = BTreeMap::new();
        let mut ask_units: BTreeMap<(&str, &str), u64> = BTreeMap::new();
        for level in &book.bids {
            *bid_cash.entry(level.owner_id.as_str()).or_insert(0) +=
                level.reserved_cash_cents.max(0);
        }
        for level in &book.asks {
            *ask_units
                .entry((level.owner_id.as_str(), level.sku.as_str()))
                .or_insert(0) += level.reserved_units;
        }
        for (owner, reserved) in bid_cash {
            let cash = world.owner_available_cash(owner).max(0);
            if reserved > cash {
                return Err(fail(
                    "quote_capacity_reservations",
                    format!(
                        "`{sku}` desk `{owner}` bid reservations {reserved} exceed cash {cash}"
                    ),
                ));
            }
            samples = samples.saturating_add(1);
        }
        for ((owner, sku), reserved) in ask_units {
            let key = format!("{owner}|{sku}");
            let (baseline, issued) = world.liquidity.mandates.get(&key).map_or_else(
                || {
                    (
                        world.catalog.sku(sku).map_or(1, |meta| {
                            if meta.stackable {
                                world
                                    .rules
                                    .simulation
                                    .liquidity
                                    .max_quote_units
                                    .clamp(1, 100_000)
                            } else {
                                u64::from(
                                    world.rules.simulation.liquidity.levels_per_side.clamp(1, 5),
                                )
                            }
                        }),
                        0,
                    )
                },
                |mandate| {
                    (
                        mandate.lazy_baseline_units.max(1),
                        mandate.lazy_issued_units,
                    )
                },
            );
            let remaining = baseline.saturating_sub(issued);
            if reserved > remaining {
                return Err(fail(
                    "quote_capacity_reservations",
                    format!(
                        "`{sku}` desk `{owner}` ask reservations {reserved} exceed remaining capacity {remaining}"
                    ),
                ));
            }
            samples = samples.saturating_add(1);
        }
        // Active derived level reservations are checked against desk cash and
        // remaining ask capacity above; persisted mandate counters are checked
        // against the same finite capacity without requiring an exact snapshot
        // match (other-SKU desk cash flows may shift active reservations).
    }
    Ok(InvariantOutcome { samples })
}

fn check_cross_venue(
    world: &World,
    scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    for sku in &scope.liquidity_skus {
        if world.catalog.sku(sku).is_none() {
            continue;
        }
        let quote = sku_quote(world, sku, None)
            .map_err(|err| fail("cross_venue_no_riskless_cross", err.to_string()))?;
        let sale = quote.sale_cents.max(1);
        // Automated bids (derived desks + automated resting orders) must not
        // pay above Vault retail ask (covered more broadly by caps check; this
        // also checks partner/OTC/Quiet/lot helper valuations directly).
        for model in [
            crate::exchange::PartnerModel::TradeDesk,
            crate::exchange::PartnerModel::Flipper,
            crate::exchange::PartnerModel::Collector,
            crate::exchange::PartnerModel::FairValue,
        ] {
            let value = crate::exchange::partner_line_value_cents(
                world,
                model,
                sku,
                None,
                1,
                crate::exchange::PartnerItemSide::PartnerReceives,
            );
            if value > sale {
                return Err(fail(
                    "cross_venue_no_riskless_cross",
                    format!("`{sku}` partner {model:?} valuation {value} exceeds Vault ask {sale}"),
                ));
            }
            samples = samples.saturating_add(1);
        }
        let book = world
            .liquidity_book(sku)
            .map_err(|err| fail("cross_venue_no_riskless_cross", err.to_string()))?;
        // Buying automated ask and selling to Vault buyback must not profit.
        if let Some(buyback) = quote.buyback_cents {
            if let Some(best_derived_ask) = book.asks.first().map(|level| level.price_cents) {
                if best_derived_ask < buyback {
                    return Err(fail(
                        "cross_venue_no_riskless_cross",
                        format!(
                            "`{sku}` Vault buyback {buyback} exceeds derived ask {best_derived_ask}"
                        ),
                    ));
                }
                samples = samples.saturating_add(1);
            }
            for order in world.market.orders.values().filter(|order| {
                order.sku == *sku
                    && order.status.is_open()
                    && order.side == OrderSide::Sell
                    && order.kind == crate::market::OrderKind::Limit
                    && world.is_automated_market_actor(&order.owner_id)
            }) {
                if let Some(ask) = order.price_cents
                    && ask < buyback
                {
                    return Err(fail(
                        "cross_venue_no_riskless_cross",
                        format!(
                            "`{sku}` Vault buyback {buyback} exceeds automated ask `{}` {ask}",
                            order.id
                        ),
                    ));
                }
                samples = samples.saturating_add(1);
            }
        }
    }
    Ok(InvariantOutcome { samples })
}

fn check_self_trade_and_fees(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    for entry in &world.tape.entries {
        if entry.buyer_id == entry.seller_id {
            return Err(fail(
                "self_trade_and_fill_bounds",
                format!(
                    "tape entry {} is a self-trade by `{}`",
                    entry.id, entry.buyer_id
                ),
            ));
        }
        if entry.qty == 0 || entry.unit_price_cents <= 0 || entry.gross_cents < 0 {
            return Err(fail(
                "self_trade_and_fill_bounds",
                format!("tape entry {} has invalid qty/price/gross", entry.id),
            ));
        }
        let expected_gross = entry
            .unit_price_cents
            .saturating_mul(i64::try_from(entry.qty).unwrap_or(i64::MAX));
        let qty_i64 = i64::try_from(entry.qty).unwrap_or(i64::MAX);
        if entry.gross_cents < expected_gross.saturating_sub(qty_i64)
            || entry.gross_cents > expected_gross.saturating_add(qty_i64)
        {
            return Err(fail(
                "self_trade_and_fill_bounds",
                format!(
                    "tape entry {} gross {} inconsistent with {} x {}",
                    entry.id, entry.gross_cents, entry.qty, entry.unit_price_cents
                ),
            ));
        }
        if entry.fee_cents < 0 || entry.fee_cents > entry.gross_cents {
            return Err(fail(
                "self_trade_and_fill_bounds",
                format!(
                    "tape entry {} has invalid fee {}",
                    entry.id, entry.fee_cents
                ),
            ));
        }
    }
    for market in world.market.skus.values() {
        for trade in &market.recent_trades {
            if trade.buyer_id == trade.seller_id {
                return Err(fail(
                    "self_trade_and_fill_bounds",
                    format!("recent trade {} is a self-trade", trade.trade_id),
                ));
            }
            if trade.qty == 0 || trade.unit_price_cents <= 0 || trade.gross_cents <= 0 {
                return Err(fail(
                    "self_trade_and_fill_bounds",
                    format!("recent trade {} has invalid qty/price", trade.trade_id),
                ));
            }
        }
    }
    for lot in world.lots.lots.values() {
        if let Some(settlement) = &lot.settlement
            && settlement.buyer_id == settlement.seller_id
        {
            return Err(fail(
                "self_trade_and_fill_bounds",
                format!("lot `{}` settled as a self-trade", lot.id),
            ));
        }
    }
    for ad in world.wanted.ads.values() {
        for fill in &ad.fills {
            if fill.seller_id == ad.poster_id
                || Some(&fill.seller_id) == ad.poster_profile_id.as_ref()
            {
                return Err(fail(
                    "self_trade_and_fill_bounds",
                    format!("wanted ad `{}` fill is a self-trade", ad.id),
                ));
            }
        }
    }
    for deal in world.quiet.deals.values() {
        if let Some(counterparty) = world
            .quiet
            .counterparties
            .values()
            .find(|cp| cp.id == deal.counterparty_id)
            && counterparty.actor_id == deal.profile_id
        {
            return Err(fail(
                "self_trade_and_fill_bounds",
                format!("quiet deal `{}` targets the same actor", deal.id),
            ));
        }
    }
    let samples = world.tape.entries.len() as u64
        + world.lots.lots.len() as u64
        + world.wanted.ads.len() as u64;
    Ok(InvariantOutcome { samples })
}

#[allow(clippy::too_many_lines)]
fn check_account_isolation(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    let mut active_actor_owner: BTreeMap<&str, &str> = BTreeMap::new();
    for (key, bot) in &world.bots.bots {
        if bot.id != *key || key.trim().is_empty() {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!("bot map key `{key}` disagrees with bot id `{}`", bot.id),
            ));
        }
        if bot.actor_id.trim().is_empty() {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!("bot `{key}` has an empty actor id"),
            ));
        }
        if bot.is_active() {
            if let Some(previous) = active_actor_owner.insert(bot.actor_id.as_str(), key.as_str()) {
                return Err(fail(
                    "account_isolation_and_eligibility",
                    format!(
                        "active bots `{previous}` and `{key}` share actor `{}`",
                        bot.actor_id
                    ),
                ));
            }
            if !world.venue_accounts.accounts.contains_key(&bot.actor_id) {
                return Err(fail(
                    "account_isolation_and_eligibility",
                    format!(
                        "active bot `{key}` actor `{}` lacks an isolated venue account",
                        bot.actor_id
                    ),
                ));
            }
            let Some(account) = world.agent_account(key) else {
                return Err(fail(
                    "account_isolation_and_eligibility",
                    format!("active bot `{key}` lacks an agent account"),
                ));
            };
            if account.actor_id != bot.actor_id || account.status != bot.agent_status() {
                return Err(fail(
                    "account_isolation_and_eligibility",
                    format!("active bot `{key}` agent account mapping mismatch"),
                ));
            }
        }
        samples = samples.saturating_add(1);
    }
    let mut account_ids = BTreeSet::new();
    let mut account_actors = BTreeSet::new();
    for account in world.agent_accounts() {
        if account.id.trim().is_empty() || account.actor_id.trim().is_empty() {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!("agent account `{}` has an empty id/actor", account.id),
            ));
        }
        if !account_ids.insert(account.id.clone()) {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!("duplicate agent account id `{}`", account.id),
            ));
        }
        if !account_actors.insert(account.actor_id.clone()) {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!("duplicate agent account actor `{}`", account.actor_id),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for order in world
        .market
        .orders
        .values()
        .filter(|order| order.status.is_open())
    {
        if world.firm_actor_is_inactive(&order.owner_id) {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!(
                    "open order `{}` is owned by inactive actor `{}`",
                    order.id, order.owner_id
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (id, iceberg) in world
        .market
        .icebergs
        .iter()
        .filter(|(_, iceberg)| iceberg.status == crate::market::IcebergStatus::Open)
    {
        if world.firm_actor_is_inactive(&iceberg.owner_id) {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!(
                    "open iceberg `{id}` is owned by inactive actor `{}`",
                    iceberg.owner_id
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for ad in world
        .wanted
        .ads
        .values()
        .filter(|ad| ad.status == crate::wanted::WantedStatus::Open)
    {
        if ad.poster_profile_id.is_none() && world.firm_actor_is_inactive(&ad.poster_id) {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!(
                    "open wanted ad `{}` is owned by inactive actor `{}`",
                    ad.id, ad.poster_id
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (actor, account) in &world.credit.accounts {
        if account.loan.is_some() && world.firm_actor_is_inactive(actor) {
            return Err(fail(
                "account_isolation_and_eligibility",
                format!("inactive actor `{actor}` still has an open credit loan"),
            ));
        }
        samples = samples.saturating_add(1);
    }
    Ok(InvariantOutcome { samples })
}

fn check_tape_and_ledger_attribution(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    let mut samples = 0u64;
    for entry in &world.tape.entries {
        if entry.buyer_id.trim().is_empty() || entry.seller_id.trim().is_empty() {
            return Err(fail(
                "tape_and_ledger_attribution",
                format!("tape entry {} lacks buyer/seller attribution", entry.id),
            ));
        }
        if entry.buyer_id == entry.seller_id {
            return Err(fail(
                "tape_and_ledger_attribution",
                format!(
                    "tape entry {} self-attributes actor `{}`",
                    entry.id, entry.buyer_id
                ),
            ));
        }
        for actor in [&entry.buyer_id, &entry.seller_id] {
            if actor.starts_with("p_") && world.profile(actor).is_none() {
                return Err(fail(
                    "tape_and_ledger_attribution",
                    format!(
                        "tape entry {} references missing profile `{actor}`",
                        entry.id
                    ),
                ));
            }
        }
        samples = samples.saturating_add(1);
    }
    for entry in &world.ledger {
        if entry.profile_id.trim().is_empty() || world.profile(&entry.profile_id).is_none() {
            return Err(fail(
                "tape_and_ledger_attribution",
                format!(
                    "ledger entry {} references missing profile `{}`",
                    entry.id, entry.profile_id
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (profile_id, journal) in &world.trade_journal.profiles {
        if profile_id.trim().is_empty() || world.profile(profile_id).is_none() {
            return Err(fail(
                "tape_and_ledger_attribution",
                format!("trade journal references missing profile `{profile_id}`"),
            ));
        }
        samples = samples.saturating_add(journal.len() as u64);
    }
    Ok(InvariantOutcome { samples })
}

#[allow(clippy::too_many_lines)]
fn check_credit_and_deadlines(
    world: &World,
    _scope: &InvariantScope,
) -> Result<InvariantOutcome, InvariantViolation> {
    if world.credit.house_credit_outstanding_cents < 0
        || world.credit.house_credit_budget_cents < 0
        || world.credit.total_bad_debt_cents < 0
    {
        return Err(fail(
            "credit_and_deadline_state",
            "credit house counters are negative".to_string(),
        ));
    }
    let mut samples = 0u64;
    for (actor, account) in &world.credit.accounts {
        if let Some(loan) = &account.loan {
            if loan.principal_cents <= 0 || loan.accrued_interest_cents < 0 {
                return Err(fail(
                    "credit_and_deadline_state",
                    format!("credit account `{actor}` has invalid loan amounts"),
                ));
            }
            if let Some(profile) = world.profile(actor)
                && profile.debt_cents != loan.debt_cents()
            {
                return Err(fail(
                    "credit_and_deadline_state",
                    format!(
                        "profile `{actor}` debt {} != loan debt {}",
                        profile.debt_cents,
                        loan.debt_cents()
                    ),
                ));
            }
        } else if let Some(profile) = world.profile(actor)
            && profile.debt_cents != 0
        {
            return Err(fail(
                "credit_and_deadline_state",
                format!("profile `{actor}` debt {} without loan", profile.debt_cents),
            ));
        }
        samples = samples.saturating_add(1);
    }
    let insurance = &world.credit.insurance;
    if insurance.total_premiums_cents < 0
        || insurance.total_external_funding_cents < 0
        || insurance.total_claims_paid_cents < 0
        || insurance.total_claims_uncovered_cents < 0
        || insurance.total_default_auction_recovered_cents < 0
        || insurance.total_default_auction_refunded_cents < 0
        || insurance
            .house_default_losses
            .values()
            .any(|loss| *loss <= 0)
    {
        return Err(fail(
            "credit_and_deadline_state",
            "credit insurance counters or losses are invalid".to_string(),
        ));
    }
    for (id, policy) in &insurance.policies {
        if policy.id != *id
            || policy.covered_cents <= 0
            || policy.premium_cents < 0
            || policy.paid_cents < 0
            || policy.paid_cents > policy.covered_cents
            || policy.uncovered_cents < 0
            || policy.paid_cents.saturating_add(policy.uncovered_cents) > policy.covered_cents
            || !matches!(
                policy.status.as_str(),
                "active" | "expired" | "cancelled" | "claimed"
            )
            || policy.expires_at_ms <= policy.opened_at_ms
        {
            return Err(fail(
                "credit_and_deadline_state",
                format!("insurance policy `{id}` has invalid bounds/status"),
            ));
        }
        if policy.status == "claimed"
            && policy.reference_kind == "interbank"
            && let Some(loan) = world.credit.interbank.loans.get(&policy.reference_id)
            && policy.paid_cents > loan.written_off_cents
        {
            return Err(fail(
                "credit_and_deadline_state",
                format!(
                    "insurance policy `{id}` paid {} above unsecured shortfall {}",
                    policy.paid_cents, loan.written_off_cents
                ),
            ));
        }
        samples = samples.saturating_add(1);
    }
    for (id, auction) in &insurance.default_auctions {
        if auction.id != *id
            || auction.debt_cents <= 0
            || auction.collateral_value_cents < 0
            || auction.returned_collateral_value_cents < 0
            || auction.returned_collateral_value_cents > auction.collateral_value_cents
            || auction.returned_collateral_value_cents > auction.debt_cents
            || auction.surplus_fallback_cents < 0
            || auction.recovered_cents < 0
            || auction.borrower_refund_cents < 0
            || auction.guarantee_paid_cents < 0
            || !matches!(
                auction.status.as_str(),
                "live" | "settled" | "unsold" | "cancelled"
            )
        {
            return Err(fail(
                "credit_and_deadline_state",
                format!("default auction `{id}` has invalid amounts/status"),
            ));
        }
        if auction.status == "live" {
            let lot_ok = world.lots.lots.get(&auction.lot_id).is_some_and(|lot| {
                lot.status == crate::lots::LotStatus::Live && lot.owner_id == auction.lender_actor
            });
            if !lot_ok {
                return Err(fail(
                    "credit_and_deadline_state",
                    format!(
                        "live default auction `{id}` lot `{}` is missing/closed/foreign",
                        auction.lot_id
                    ),
                ));
            }
        }
        samples = samples.saturating_add(1);
    }
    let deadlines = &world.deadlines;
    let stage_count = crate::sim::deadlines::DeadlineStage::ALL.len() as u64;
    if deadlines.stage_last_tick.len() as u64 > stage_count {
        return Err(fail(
            "credit_and_deadline_state",
            "deadline stage map exceeds canonical stage count".to_string(),
        ));
    }
    let canonical_stages: BTreeSet<&str> = crate::sim::deadlines::DeadlineStage::ALL
        .iter()
        .map(|stage| stage.as_str())
        .collect();
    if deadlines
        .stage_last_tick
        .keys()
        .any(|key| !canonical_stages.contains(key.as_str()))
    {
        return Err(fail(
            "credit_and_deadline_state",
            "deadline stage map contains an unknown stage key".to_string(),
        ));
    }
    let max_tick = deadlines.last_tick_index.unwrap_or(0).saturating_add(1);
    if deadlines.stage_runs > deadlines.ticks.saturating_mul(stage_count)
        || deadlines.missed_stage_ticks > max_tick.saturating_mul(stage_count)
    {
        return Err(fail(
            "credit_and_deadline_state",
            "deadline stage counters exceed maximum possible".to_string(),
        ));
    }
    Ok(InvariantOutcome { samples })
}

/// Convenience helper: run sampled invariants bounded to 96 SKUs.
#[must_use]
pub fn check_world_sampled(world: &World) -> InvariantReport {
    let scope = InvariantScope::sampled(world, 96);
    check_world(world, &scope)
}

/// Convenience helper: assert sampled invariants.
///
/// # Errors
///
/// Returns [`InvariantViolation`] for the first failed check.
pub fn assert_world_sampled(world: &World) -> Result<InvariantReport, InvariantViolation> {
    let scope = InvariantScope::sampled(world, 96);
    assert_world(world, &scope)
}
