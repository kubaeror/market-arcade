//! Task 6 `provenance` config section: eligibility, premium caps and
//! curator certification fee/cap anchors.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// `provenance` section (rare & expensive items only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProvenanceConfig {
    /// Eligible catalog rarity ids.
    #[serde(default = "default_eligible_rarities")]
    pub eligible_rarities: Vec<String>,
    /// Eligible provenance classes (`rare`, `premium`).
    #[serde(default = "default_eligible_classes")]
    pub eligible_classes: Vec<String>,
    /// Minimum FVM in cents for provenance eligibility.
    #[serde(default = "default_5000_i64")]
    pub min_fvm_cents: i64,
    /// Premium caps in bps keyed by kind (`curator_choice`, `masterwork`,
    /// `featured`, `craft_seal`, `total_cap`).
    #[serde(default = "default_premium_caps")]
    pub premium_caps_bps: BTreeMap<String, u64>,
    /// Flat certification fee in cents.
    #[serde(default = "default_500")]
    pub certification_fee_flat_cents: i64,
    /// Percentage certification fee in bps of FVM.
    #[serde(default = "default_150")]
    pub certification_fee_percent_bps: u64,
    /// Minimum percentage certification fee in cents.
    #[serde(default = "default_200")]
    pub certification_fee_min_cents: i64,
    /// Maximum certifications per profile per game day.
    #[serde(default = "default_cert_per_day")]
    pub certifications_per_day: u8,
}

fn default_eligible_rarities() -> Vec<String> {
    [
        "rarity_legendary_weapon",
        "rarity_ancient_weapon",
        "rarity_contraband_weapon",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}
fn default_eligible_classes() -> Vec<String> {
    vec!["rare".to_string(), "premium".to_string()]
}
const fn default_5000_i64() -> i64 {
    5_000
}
fn default_premium_caps() -> BTreeMap<String, u64> {
    BTreeMap::from([
        ("curator_choice".to_string(), 800),
        ("masterwork".to_string(), 1_200),
        ("featured".to_string(), 500),
        ("craft_seal".to_string(), 800),
        ("total_cap".to_string(), 1_500),
    ])
}
const fn default_500() -> i64 {
    500
}
const fn default_150() -> u64 {
    150
}
const fn default_200() -> i64 {
    200
}
const fn default_cert_per_day() -> u8 {
    3
}

impl Default for ProvenanceConfig {
    fn default() -> Self {
        Self {
            eligible_rarities: default_eligible_rarities(),
            eligible_classes: default_eligible_classes(),
            min_fvm_cents: default_5000_i64(),
            premium_caps_bps: default_premium_caps(),
            certification_fee_flat_cents: default_500(),
            certification_fee_percent_bps: default_150(),
            certification_fee_min_cents: default_200(),
            certifications_per_day: default_cert_per_day(),
        }
    }
}
