//! Request, preview and result types for sticker crafting and scraping.

use serde::{Deserialize, Serialize};

use crate::inventory::AppliedSticker;

/// One requested sticker stack line (`qty` units of `sku`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerLineRequest {
    /// Stackable sticker SKU.
    pub sku: String,
    /// Number of stickers to apply from this stack.
    pub qty: u64,
}

/// Request body for sticker craft preview/apply.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerCraftRequest {
    /// Sticker stack lines to apply (1–5 total stickers on eligible weapon skins).
    pub stickers: Vec<StickerLineRequest>,
}

/// Display preview of one applied sticker (name/image from the catalog index).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerPreview {
    /// Sticker slot (`0..=4` on eligible weapon skins).
    pub slot: u8,
    /// Sticker SKU id.
    pub sticker_sku: String,
    /// Display name.
    pub name: String,
    /// Catalog image filename.
    pub image: String,
    /// Server-side FVM value of one sticker unit in cents (0 when unknown).
    #[serde(default)]
    pub value_cents: i64,
}

/// One planned applied sticker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerPlanItem {
    /// Empty slot filled.
    pub slot: u8,
    /// Sticker SKU.
    pub sticker_sku: String,
    /// Cost basis attributed to this sticker in cents.
    pub cost_basis_cents: i64,
}

/// Sticker craft preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerCraftPreview {
    /// Instance id.
    pub instance_id: String,
    /// SKU id.
    pub sku: String,
    /// Total sticker slots.
    pub slots_total: u8,
    /// Slots already occupied.
    pub slots_used: u8,
    /// Free slots before crafting.
    pub slots_free: u8,
    /// Total stickers requested.
    pub requested_qty: u64,
    /// Planned slot assignments.
    pub planned: Vec<StickerPlanItem>,
    /// Cost basis consumed from sticker stacks in cents.
    pub sticker_cost_basis_cents: i64,
    /// Instance cost basis before crafting.
    pub current_basis_cents: i64,
    /// Instance cost basis after crafting.
    pub new_basis_cents: i64,
    /// Current instance market value estimate.
    pub current_value_cents: i64,
    /// Estimated value after crafting.
    pub new_value_cents: i64,
    /// Collector uplift in cents relative to base reference.
    pub sticker_uplift_cents: i64,
    /// New sticker premium in bps of base reference.
    pub sticker_premium_bps: i64,
}

/// Sticker craft result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerCraftResult {
    /// Instance id.
    pub instance_id: String,
    /// SKU id.
    pub sku: String,
    /// Newly applied stickers in slot order.
    pub applied: Vec<AppliedSticker>,
    /// Total stickers applied.
    pub applied_qty: u64,
    /// Cost basis consumed from sticker stacks in cents.
    pub sticker_cost_basis_cents: i64,
    /// Updated instance cost basis in cents.
    pub cost_basis_cents: i64,
    /// Updated slots used.
    pub slots_used: u8,
    /// Updated value estimate in cents.
    pub value_cents: i64,
    /// Collector uplift in cents relative to base reference.
    pub sticker_uplift_cents: i64,
    /// Plain English message.
    pub message: String,
}

/// Request body for scraping one applied sticker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerScrapeRequest {
    /// Applied sticker slot to scrape (`0..=4` on eligible weapon skins).
    pub slot: u8,
}

/// Sticker scrape preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerScrapePreview {
    /// Instance id.
    pub instance_id: String,
    /// SKU id.
    pub sku: String,
    /// Slot that would be cleared.
    pub slot: u8,
    /// Sticker SKU that would be destroyed.
    pub sticker_sku: String,
    /// Total sticker slots.
    pub slots_total: u8,
    /// Slots occupied after scraping.
    pub slots_used: u8,
    /// Instance cost basis before scraping (unchanged by scraping).
    pub current_basis_cents: i64,
    /// Instance cost basis after scraping (unchanged by scraping).
    pub new_basis_cents: i64,
    /// Current instance market value estimate.
    pub current_value_cents: i64,
    /// Estimated value after scraping.
    pub new_value_cents: i64,
    /// Collector uplift in cents before scraping.
    pub current_sticker_uplift_cents: i64,
    /// Collector uplift in cents after scraping.
    pub new_sticker_uplift_cents: i64,
}

/// Sticker scrape result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerScrapeResult {
    /// Instance id.
    pub instance_id: String,
    /// SKU id.
    pub sku: String,
    /// Destroyed applied sticker entry that was removed from the slot.
    pub removed: AppliedSticker,
    /// Slots occupied after scraping.
    pub slots_used: u8,
    /// Instance cost basis in cents (unchanged; scraping never refunds value).
    pub cost_basis_cents: i64,
    /// Updated instance value estimate in cents.
    pub value_cents: i64,
    /// Collector uplift in cents after scraping.
    pub sticker_uplift_cents: i64,
    /// Plain English message.
    pub message: String,
}
