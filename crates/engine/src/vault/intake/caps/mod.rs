//! Intake caps, category status aggregation and target-stock helpers.

mod baseline;
mod queries;
mod scale;
mod status;

#[allow(unused_imports)]
pub(crate) use baseline::VaultVirtualSkuBaseline;
pub(crate) use baseline::{VaultVirtualBaseline, cached_vault_virtual_baseline};
pub(super) use status::compute_category_statuses;

#[cfg(test)]
use crate::vault::virtual_stock::intake_state_for_target;
#[cfg(test)]
use scale::{
    CURATED_CATALOG_BASELINE_SKUS, CURATED_CATEGORY_BASELINE_SKUS, VIRTUAL_SHARE_HOUSE_BPS_CEILING,
    effective_virtual_category_cap, reference_price_scale_bps, scale_i64_ratio, scale_u64_ratio,
};
#[cfg(test)]
use status::{CapAcc, adjust_virtual_touched_sku};

#[cfg(test)]
mod tests;
