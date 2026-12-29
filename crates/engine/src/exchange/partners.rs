//! Exchange partner abstraction: Trade Desk, contacts, bot partners and
//! local profiles, with deterministic valuation models and finite books.
//!
//! This module is a thin facade over focused submodules: partner data types
//! (`types`), id resolution and display names (`resolve`), model valuation
//! and matching (`valuation`) and partner profile/inventory queries (`queries`).

mod queries;
mod resolve;
mod types;
mod valuation;

pub use queries::{list_partners, list_partners_page, partner_info, partner_inventory};
pub(crate) use queries::{
    list_partners_for_offers, partner_stack_candidates, partner_stack_offer_values,
};
pub use resolve::{partner_name, resolve_partner};
pub use types::{
    PARTNER_INVENTORY_MAX_ITEMS, PARTNER_PAGE_DEFAULT_LIMIT, PARTNER_PAGE_MAX_LIMIT,
    PARTNER_RECEIVE_CAP_BPS, PartnerInfo, PartnerInventoryItem, PartnerItemSide, PartnerPage,
};
pub use valuation::{
    model_multiplier_bps, partner_line_value_cents, partner_line_value_cents_for_owner,
};
