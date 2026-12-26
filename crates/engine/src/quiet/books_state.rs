//! Quiet Desk counterparty and indication state types.

use serde::{Deserialize, Serialize};

/// Deterministic counterparty archetypes (design §8.4).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuietArchetype {
    /// Urgent seller/buyer accepting wider terms.
    ImpatientFund,
    /// Collector paying up for rare pieces.
    DiscreetCollector,
    /// Slow accumulator with tighter terms.
    StealthAccumulator,
    /// Quick silent liquidation seeker.
    LiquiditySeeker,
    /// Rebalancing desk with balanced terms.
    RebalancingDesk,
}

impl QuietArchetype {
    /// All archetypes in deterministic order.
    pub const ALL: [Self; 5] = [
        Self::ImpatientFund,
        Self::DiscreetCollector,
        Self::StealthAccumulator,
        Self::LiquiditySeeker,
        Self::RebalancingDesk,
    ];

    /// Canonical key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::ImpatientFund => "impatient_fund",
            Self::DiscreetCollector => "discreet_collector",
            Self::StealthAccumulator => "stealth_accumulator",
            Self::LiquiditySeeker => "liquidity_seeker",
            Self::RebalancingDesk => "rebalancing_desk",
        }
    }

    /// Partner margin bps.
    #[must_use]
    pub const fn margin_bps(self) -> i64 {
        match self {
            Self::ImpatientFund => 0,
            Self::DiscreetCollector | Self::RebalancingDesk => 100,
            Self::StealthAccumulator => 250,
            Self::LiquiditySeeker => 150,
        }
    }

    /// Risk increment points added to exposure.
    #[must_use]
    pub const fn risk_points(self) -> i64 {
        match self {
            Self::ImpatientFund => 2,
            Self::DiscreetCollector | Self::RebalancingDesk => 0,
            Self::StealthAccumulator | Self::LiquiditySeeker => 1,
        }
    }

    /// Default sell-side pct (profile sells) in bps of FVM.
    #[must_use]
    pub const fn default_give_pct_bps(self) -> i64 {
        match self {
            Self::ImpatientFund => 9_800,
            Self::DiscreetCollector => 9_400,
            Self::StealthAccumulator => 8_600,
            Self::LiquiditySeeker => 9_000,
            Self::RebalancingDesk => 9_300,
        }
    }

    /// Default buy-side pct (profile buys) in bps of FVM.
    #[must_use]
    pub const fn default_receive_pct_bps(self) -> i64 {
        match self {
            Self::ImpatientFund => 10_400,
            Self::DiscreetCollector => 11_600,
            Self::StealthAccumulator => 12_000,
            Self::LiquiditySeeker => 10_800,
            Self::RebalancingDesk => 11_000,
        }
    }
}

/// Private counterparty book.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietCounterparty {
    /// Opaque counterparty id (`qc_1`).
    pub id: String,
    /// Anonymous label shown in indications (`Q-A1`).
    pub label: String,
    /// Inventory/cash owner actor id (`quiet_qc_1`).
    pub actor_id: String,
    /// Archetype.
    pub archetype: QuietArchetype,
    /// Finite Vault Balance in cents (mirrors the venue account).
    pub capital_cents: i64,
}

/// Private indication side.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QuietIndicationSide {
    /// Counterparty bids to buy the SKU from the profile.
    Bid,
    /// Counterparty asks to sell the SKU to the profile.
    Ask,
}

impl QuietIndicationSide {
    /// Canonical key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bid => "bid",
            Self::Ask => "ask",
        }
    }
}

/// One private indication (Quiet bid or ask).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietIndication {
    /// Stable indication id (`qind_000001`).
    pub id: String,
    /// Opaque counterparty id.
    pub counterparty_id: String,
    /// Anonymous label.
    pub label: String,
    /// `bid` or `ask`.
    pub side: QuietIndicationSide,
    /// SKU id.
    pub sku: String,
    /// Catalog display name (additive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Whether the SKU is stackable (unique indications consume instances).
    pub stackable: bool,
    /// Original quantity.
    pub qty_total: u64,
    /// Remaining quantity.
    pub qty_remaining: u64,
    /// Price as pct of FVM in bps.
    pub pct_bps: i64,
    /// Creation game time.
    pub created_at_ms: i64,
    /// Expiry game time.
    pub expires_at_ms: i64,
}

/// One item available in a Quiet counterparty's private book (builder view).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietCounterpartyItemView {
    /// `instance` or `stack`.
    pub kind: String,
    /// Unique instance id when applicable.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Catalog display name (additive).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Units available.
    pub qty: u64,
    /// Float in micro-units for unique instances.
    #[serde(default)]
    pub float_micro: Option<i64>,
    /// Whether the SKU is a floatless unique variant (suppress false floats).
    #[serde(default)]
    pub floatless: bool,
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
    /// Fair value per unit in cents.
    pub fvm_cents: i64,
}

/// One Quiet Desk counterparty with its private inventory for the builder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietCounterpartyInventoryView {
    /// Opaque counterparty id (`qc_1`).
    pub id: String,
    /// Anonymous label shown in indications (`Q-A1`).
    pub label: String,
    /// Archetype key.
    pub archetype: QuietArchetype,
    /// Finite Vault Balance in cents.
    pub capital_cents: i64,
    /// Available private inventory positions.
    pub items: Vec<QuietCounterpartyItemView>,
}
