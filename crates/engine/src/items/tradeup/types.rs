//! Trade-Up request, preview and result data types.

use serde::{Deserialize, Serialize};

/// Request body for trade-up preview/execute.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeUpRequest {
    /// Unique instance ids used as contract inputs.
    pub instance_ids: Vec<String>,
}

/// Collection share row in a trade-up preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollectionShare {
    /// Collection id (`None` when the input skin has no collection).
    pub collection: Option<String>,
    /// Input instance count from this collection.
    pub inputs: u64,
    /// Probability in bps (sums to 10 000 across collections).
    pub probability_bps: i64,
    /// Number of eligible output base skins in this collection.
    pub eligible_outputs: usize,
}

/// One possible output shown in a trade-up preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PossibleOutput {
    /// Output base item id.
    pub base_id: String,
    /// Output base name.
    pub name: String,
    /// Resolved output SKU id.
    pub sku: String,
    /// Output rarity id.
    pub rarity: String,
    /// Output wear code derived from the mapped float.
    pub wear: String,
    /// Output edition (`normal` or `stattrak`).
    pub edition: String,
    /// Mapped float in micro-units for this outcome.
    pub float_micro: i64,
    /// Probability in bps (exact integer partition of collection shares).
    pub probability_bps: i64,
    /// Estimated FVM value in cents.
    pub estimated_value_cents: i64,
}

/// Trade-up preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeUpPreview {
    /// Input instance ids in request order.
    pub instance_ids: Vec<String>,
    /// Input SKU ids.
    pub input_skus: Vec<String>,
    /// Shared input rarity id.
    pub rarity: String,
    /// Contract kind (`standard` or `covert`).
    pub contract_kind: String,
    /// Output rarity id.
    pub output_rarity: String,
    /// Output edition.
    pub edition: String,
    /// Whether the contract is `StatTrak`.
    pub stat_trak: bool,
    /// Required input count.
    pub required_inputs: u64,
    /// Sum of input cost bases in cents.
    pub input_cost_basis_cents: i64,
    /// Average normalized input float in micro-units (0..=1 000 000).
    pub normalized_float_avg_micro: i64,
    /// Effective lock duration in milliseconds.
    pub lock_ms: i64,
    /// Collection probabilities.
    pub collections: Vec<CollectionShare>,
    /// Possible output outcomes with exact probability bps.
    pub possible_outputs: Vec<PossibleOutput>,
    /// Estimated contract EV in cents.
    pub ev_cents: i64,
}

/// Executed trade-up result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TradeUpResult {
    /// Consumed instance ids.
    pub consumed_instance_ids: Vec<String>,
    /// Winning collection id.
    pub collection: Option<String>,
    /// New output instance id.
    pub output_instance_id: String,
    /// New output SKU id.
    pub output_sku: String,
    /// Output base item id.
    pub output_base_id: String,
    /// Output rarity id.
    pub output_rarity: String,
    /// Output float in micro-units.
    pub float_micro: i64,
    /// Output wear code.
    pub wear: String,
    /// Output edition.
    pub edition: String,
    /// Output pattern seed.
    pub pattern_seed: u32,
    /// Output pattern label.
    pub pattern_label: Option<String>,
    /// Output cost basis in cents (sum of input bases).
    pub cost_basis_cents: i64,
    /// Estimated output value in cents.
    pub estimated_value_cents: i64,
    /// Output unlock timestamp.
    pub lock_until_ms: i64,
    /// Average normalized input float used for mapping.
    pub normalized_float_avg_micro: i64,
    /// Human-readable English message.
    pub message: String,
}
