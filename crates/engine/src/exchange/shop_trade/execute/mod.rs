//! Atomic Vault Shop trade execution with Vault-only top-up debit, house
//! accounting, stock/promo consumption, received-item acquisition metadata,
//! given-item Retail Book intake, ledger/tape/MIB/progress/notification hooks.

mod commit;
mod plan;
mod validate;

pub(super) use commit::execute_shop_trade_inner;
