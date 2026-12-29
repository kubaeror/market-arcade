//! Shared economy helpers: atomic account-to-account cash transfers,
//! conservation-friendly house fee routing, explicit external-sector funding,
//! money-supply metrics and live per-agent accounting.

pub mod accounts;
pub mod business;
pub mod metrics;
pub mod transfers;
pub mod treasury;

pub use accounts::{AgentFinancials, agent_risk_budget, refresh_agent_accounting};
pub use business::{BusinessState, EXTERNAL_INVESTOR_PREFIX, OwnershipShare};
pub use metrics::{MoneyByWallet, MoneySupplySnapshot, money_supply};
pub use transfers::{
    credit_existing_account, post_fee_to_house, post_transfer, post_transfer_cross,
    public_actor_label, transfer_notes,
};
pub(crate) use transfers::{
    credit_existing_account_deferred, post_fee_to_house_deferred, post_transfer_cross_deferred,
    post_transfer_deferred,
};
pub use treasury::{
    EXTERNAL_SECTOR_ACTOR, EconomyState, ExternalFundingKind, ensure_funded_venue_seed_account,
    fund_external_contribution, fund_external_contribution_with_ledger,
    fund_external_credit_issuance, house_collect_fee, open_venue_account, remit_to_external,
    remit_to_external_with_ledger, repay_external_credit_principal,
};
