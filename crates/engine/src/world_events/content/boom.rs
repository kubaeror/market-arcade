//! Category/collection boom and bust template type.

use serde::{Deserialize, Serialize};

/// Category/collection boom or bust template parsed from `events.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoomEventTemplate {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub target_mode: String,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub collections: Vec<String>,
    #[serde(default)]
    pub duration_range_ms: Vec<i64>,
    #[serde(default)]
    pub cooldown_ms: i64,
    #[serde(default)]
    pub weight_bps: i64,
    #[serde(default)]
    pub favored_regimes: Vec<String>,
    #[serde(default)]
    pub channels: Vec<String>,
    #[serde(default)]
    pub reference_rise_bps: i64,
    #[serde(default)]
    pub demand_rise_bps: i64,
    #[serde(default)]
    pub attention_bps: i64,
    #[serde(default)]
    pub supply_wave_qty: u64,
    #[serde(default)]
    pub promo_campaign_kinds: Vec<String>,
    #[serde(default)]
    pub is_bust: bool,
}
