//! Per-domain invariant check implementations shared through the registry.
//!
//! Each submodule holds read-only checks over the [`World`](crate::world::World)
//! grouped by the domain state they validate. The registry, public types and
//! entry points live in the parent `invariants` module.

mod agents;
mod credit;
mod funds_inventory;
mod market;
mod risk;
mod vault;

pub(super) use agents::check_account_isolation;
pub(super) use credit::check_credit_and_deadlines;
pub(super) use funds_inventory::{
    check_money_conservation, check_non_negative_balances, check_non_negative_inventory,
    check_supply_ledger,
};
pub(super) use market::{
    check_escrow_and_locks, check_market_book_integrity, check_self_trade_and_fees,
    check_tape_and_ledger_attribution,
};
pub(super) use risk::check_cross_venue;
pub(super) use vault::{
    check_promo_aware_caps, check_quote_capacity, check_vault_offer_book, check_vault_pricing,
};
