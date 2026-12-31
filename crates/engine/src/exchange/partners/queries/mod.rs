//! Partner descriptor queries and available inventory projections.

mod descriptors;
mod inventory;
mod views;

pub(crate) use descriptors::list_partners_for_offers;
pub use descriptors::{list_partners, partner_info};
pub use inventory::partner_inventory;
pub(crate) use inventory::{partner_stack_candidates, partner_stack_offer_values};
pub use views::list_partners_page;

#[cfg(test)]
mod tests;
