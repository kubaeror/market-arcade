//! Exchange partner data types, item side and receive-cap constant.

use domain::enums::{LockKind, LockScope};
use serde::{Deserialize, Serialize};

use super::super::state::PartnerRef;

/// Global cap (bps of FVM) for what any non-profile partner pays when
/// receiving an item from the profile. Kept strictly below the Trade Desk
/// give-side multiplier (9,000 bps) so buying from the desk and selling to
/// another partner can never be a guaranteed riskless profit.
pub const PARTNER_RECEIVE_CAP_BPS: i64 = 8_500;

/// Default bounded Exchange partner page size.
pub const PARTNER_PAGE_DEFAULT_LIMIT: usize = 100;
/// Maximum bounded Exchange partner page size.
pub const PARTNER_PAGE_MAX_LIMIT: usize = 200;
/// Maximum partner inventory rows returned by one detail query.
pub const PARTNER_INVENTORY_MAX_ITEMS: usize = 500;

/// One bounded, stable-cursor Exchange partner page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartnerPage {
    /// Partner entries on this page sorted by priority class then id.
    pub items: Vec<PartnerInfo>,
    /// Total matching partners ignoring the cursor.
    pub total: usize,
    /// Effective page limit.
    pub limit: usize,
    /// Exclusive id cursor for the next page, when more remain.
    #[serde(default)]
    pub next_cursor: Option<String>,
}

/// Direction of an item relative to the partner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartnerItemSide {
    /// Profile gives the item to the partner (partner receives).
    PartnerReceives,
    /// Partner gives the item to the profile (partner gives).
    PartnerGives,
}

/// One item available in a partner book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartnerInventoryItem {
    /// `instance` or `stack`.
    pub kind: String,
    /// Unique instance id when applicable.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Units available.
    pub qty: u64,
    /// Float in micro-units for unique instances.
    #[serde(default)]
    pub float_micro: Option<i64>,
    /// Wear code for unique instances.
    #[serde(default)]
    pub wear: Option<String>,
    /// Edition for unique instances.
    #[serde(default)]
    pub edition: Option<String>,
    /// Pattern tier/label for unique instances.
    #[serde(default)]
    pub pattern_tier: Option<String>,
    /// Number of applied stickers.
    #[serde(default)]
    pub sticker_count: usize,
    /// Sticker slots allowed on this SKU (5 for eligible weapon skins; 0 for
    /// knives, gloves, agents and stacks).
    #[serde(default)]
    pub sticker_slots: u8,
    /// Remaining legal sticker slots.
    #[serde(default)]
    pub sticker_slots_free: u8,
    /// Fair value per unit (instance FVM for unique, SKU FVM for stacks).
    pub fvm_cents: i64,
    /// What the partner values this item at when giving it to the profile.
    pub partner_value_cents: i64,
    /// Display name.
    #[serde(default)]
    pub name: String,
    /// Base item name.
    #[serde(default)]
    pub base_name: String,
    /// Catalog image filename.
    #[serde(default)]
    pub image: String,
    /// Category id.
    #[serde(default)]
    pub category: String,
    /// Category display name.
    #[serde(default)]
    pub category_name: String,
    /// Rarity id.
    #[serde(default)]
    pub rarity: String,
    /// Rarity display name.
    #[serde(default)]
    pub rarity_name: String,
    /// Rarity display color.
    #[serde(default)]
    pub rarity_color: String,
    /// Collection id when applicable.
    #[serde(default)]
    pub collection: Option<String>,
    /// Collection display name when applicable.
    #[serde(default)]
    pub collection_name: Option<String>,
    /// Wear display name for unique instances.
    #[serde(default)]
    pub wear_name: Option<String>,
    /// Applied sticker previews (instances only).
    #[serde(default)]
    pub stickers: Vec<crate::items::stickers::StickerPreview>,
    /// Simulated Steam reference price per unit in cents.
    #[serde(default)]
    pub reference_price_cents: i64,
    /// Discount versus reference in bps (positive = below reference).
    #[serde(default)]
    pub discount_vs_reference_bps: i64,
    /// Stored trade-lock unlock timestamp when present.
    #[serde(default)]
    pub unlock_at_ms: Option<i64>,
    /// Stored lock platform scope (`both` is the neutral default for
    /// unlocked/legacy records).
    #[serde(default)]
    pub lock_scope: LockScope,
    /// Whether the position is currently locked for Market actions.
    #[serde(default)]
    pub locked_market: bool,
    /// Whether the position is currently locked for Platform 2 actions
    /// (partner book filtering excludes NonMarket-locked positions, so this
    /// is false for returned rows).
    #[serde(default)]
    pub locked_non_market: bool,
    /// Stored lock kind when present.
    #[serde(default)]
    pub lock_kind: Option<LockKind>,
}

/// Partner descriptor returned by the partners endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartnerInfo {
    /// Partner descriptor.
    #[serde(flatten)]
    pub partner: PartnerRef,
    /// Display name.
    pub name: String,
    /// Required margin bps.
    pub margin_bps: i64,
    /// Maximum counteroffer shortfall bps.
    pub counter_max_shortfall_bps: i64,
    /// Partner available Vault Balance.
    pub vault_balance_cents: i64,
    /// Number of available inventory positions.
    pub inventory_positions: usize,
}
