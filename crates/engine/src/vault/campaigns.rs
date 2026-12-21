//! CS.MONEY-style hero promotion campaigns: view types, read models, deals
//! sections and deterministic generator/rotation helpers.

mod deals;
mod generate;
mod rotate;
mod stock;
mod types;
mod views;

pub use types::{
    CampaignCtaView, CampaignDiscountView, CampaignFilterView, CampaignHeadlineView,
    CampaignItemView, CampaignSummaryView, DealSectionView, PromoCampaignView,
};

/// Maximum stored campaign records (active + upcoming + bounded history).
pub const MAX_CAMPAIGN_RECORDS: usize = 64;
