//! Request, preview and result types for sticker crafting.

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
    /// Sticker stack lines to apply (1–4 total stickers).
    pub stickers: Vec<StickerLineRequest>,
}

/// Display preview of one applied sticker (name/image from the catalog index).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StickerPreview {
    /// Sticker slot (`0..=3`).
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
