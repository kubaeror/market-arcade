//! Deterministic hero campaign creation: template selection, SKU/collection
//! choice, discount/duration rolls, promo slot cap enforcement and records.

mod create;
mod prune;
mod select;
#[cfg(test)]
mod tests;

use select::missing_required_valid_collection;

#[cfg(test)]
use crate::world_events::content::PromoCampaignTemplate;
