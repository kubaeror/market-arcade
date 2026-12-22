//! Storefront hero promo campaign template.

use serde::{Deserialize, Serialize};

/// Storefront hero campaign template parsed from `events.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PromoCampaignTemplate {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub subtitle: String,
    #[serde(default)]
    pub eyebrow: String,
    #[serde(default)]
    pub badge: String,
    #[serde(default)]
    pub cta_label: String,
    #[serde(default)]
    pub categories: Vec<String>,
    #[serde(default)]
    pub collections: Vec<String>,
    #[serde(default)]
    pub min_price_cents: Option<i64>,
    #[serde(default)]
    pub max_price_cents: Option<i64>,
    #[serde(default)]
    pub discount_range_bps: Vec<u64>,
    #[serde(default)]
    pub duration_range_ms: Vec<u64>,
    #[serde(default)]
    pub featured_skus_range: Vec<u64>,
    #[serde(default)]
    pub weight_bps: u64,
    #[serde(default)]
    pub theme: String,
    #[serde(default)]
    pub accent: String,
    #[serde(default)]
    pub gradient: String,
    #[serde(default)]
    pub banner_art: String,
    #[serde(default)]
    pub boom_kinds: Vec<String>,
    #[serde(default)]
    pub sort: String,
}
