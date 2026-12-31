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

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::world::World;

mod checks;

use checks::{
    check_account_isolation, check_credit_and_deadlines, check_cross_venue, check_escrow_and_locks,
    check_market_book_integrity, check_money_conservation, check_non_negative_balances,
    check_non_negative_inventory, check_promo_aware_caps, check_quote_capacity,
    check_self_trade_and_fees, check_supply_ledger, check_tape_and_ledger_attribution,
    check_vault_offer_book, check_vault_pricing,
};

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

pub(super) fn fail(invariant: &'static str, message: impl Into<String>) -> InvariantViolation {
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
