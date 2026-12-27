//! Hall of Fame / Float Museum read DTOs (`GET /api/hall-of-fame`).
//!
//! Public showcase only: the response never contains wallet balances, net
//! worth, cost basis, orders, notifications or other private profile data.

use serde::Serialize;

use engine::items::stickers::StickerPreview;

use super::AvatarDto;

/// Public owner descriptor attached to a showcase item.
#[derive(Debug, Clone, Serialize)]
pub struct HallOwner {
    /// Public actor class: `profile`, `bot`, or `venue`.
    pub kind: String,
    /// Public display handle/name.
    pub handle: String,
    /// Non-retired profile id for profile owners; `null` for bots and venues.
    pub profile_id: Option<String>,
    /// Avatar initials when the actor exposes one publicly.
    pub avatar_initials: Option<String>,
    /// Avatar color when the actor exposes one publicly.
    pub avatar_color: Option<String>,
    /// Public archetype/role marker (for example `collector_fund`, `trade_desk`).
    pub archetype: Option<String>,
}

/// One public title badge on a collector card.
#[derive(Debug, Clone, Serialize)]
pub struct HallTitle {
    /// Title id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Title kind (`achievement`, `path_title`, …).
    pub kind: String,
}

/// One concrete unique instance in the Float Museum board.
#[derive(Debug, Clone, Serialize)]
pub struct HallFloatEntry {
    /// 1-based board rank.
    pub rank: usize,
    /// Concrete instance id.
    pub instance_id: String,
    /// SKU id.
    pub sku: String,
    /// Full display name.
    pub name: String,
    /// Base item display name.
    pub base_name: String,
    /// Image filename under `/images/`.
    pub image: String,
    /// Category id.
    pub category: String,
    /// Category display name.
    pub category_name: String,
    /// Rarity id.
    pub rarity: String,
    /// Rarity display name.
    pub rarity_name: String,
    /// Rarity `#rrggbb` color.
    pub rarity_color: String,
    /// Global rarity sort tier (higher is rarer).
    pub rarity_tier: i64,
    /// Collection id when applicable.
    pub collection: Option<String>,
    /// Collection display name when applicable.
    pub collection_name: Option<String>,
    /// Wear code.
    pub wear: Option<String>,
    /// Wear display name.
    pub wear_name: Option<String>,
    /// Edition code.
    pub edition: Option<String>,
    /// Actual float in micro-units (`0..=1_000_000`).
    pub float_micro: i64,
    /// Variant minimum float in micro-units.
    pub min_float_micro: i64,
    /// Variant maximum float in micro-units.
    pub max_float_micro: i64,
    /// Normalized position within the variant range in bps (`0` = min float,
    /// `10_000` = max float; lower is better).
    pub float_percentile_bps: i64,
    /// Best rare-float tier key derived from the percentile (`min_float`,
    /// `top_0_01_pct`, `top_0_1_pct`, `top_1_pct`, `top_5_pct`,
    /// `top_10_pct`) when applicable.
    pub float_tier: Option<String>,
    /// Pattern label (phase/tier display label) when present.
    pub pattern_label: Option<String>,
    /// Pattern tier key when present.
    pub pattern_tier: Option<String>,
    /// Number of applied stickers.
    pub sticker_count: usize,
    /// Applied sticker previews ordered by slot (bounded to the slot count).
    pub stickers: Vec<StickerPreview>,
    /// Fair display value of the instance in cents.
    pub display_value_cents: i64,
    /// Deterministic float achievement badges (`min_float`, `top_0_01_pct`,
    /// `top_0_1_pct`, `top_1_pct`, `top_5_pct`, `top_10_pct`).
    pub badges: Vec<String>,
    /// Public owner descriptor (never a retired or unknown actor).
    pub owner: HallOwner,
}

/// One concrete unique instance in the Top Crafts board.
#[derive(Debug, Clone, Serialize)]
pub struct HallCraftEntry {
    /// 1-based board rank.
    pub rank: usize,
    /// Concrete instance id.
    pub instance_id: String,
    /// SKU id.
    pub sku: String,
    /// Full display name.
    pub name: String,
    /// Base item display name.
    pub base_name: String,
    /// Image filename under `/images/`.
    pub image: String,
    /// Category id.
    pub category: String,
    /// Category display name.
    pub category_name: String,
    /// Rarity id.
    pub rarity: String,
    /// Rarity display name.
    pub rarity_name: String,
    /// Rarity `#rrggbb` color.
    pub rarity_color: String,
    /// Wear code.
    pub wear: Option<String>,
    /// Wear display name.
    pub wear_name: Option<String>,
    /// Edition code.
    pub edition: Option<String>,
    /// Whether the SKU is a floatless unique variant.
    pub floatless: bool,
    /// Actual float in micro-units (`None` for floatless instances).
    pub float_micro: Option<i64>,
    /// Pattern label when present.
    pub pattern_label: Option<String>,
    /// Pattern tier key when present.
    pub pattern_tier: Option<String>,
    /// Number of applied stickers.
    pub sticker_count: usize,
    /// Configured sticker slots per instance (`5` on eligible weapon skins,
    /// `0` on knives, gloves and agents).
    pub sticker_slots_total: u8,
    /// True when every allowed slot is filled with the same sticker SKU
    /// (the engine grants a full-set bonus for this shape).
    pub full_set_bonus: bool,
    /// True when at least four stickers are applied (4-sticker combo).
    pub four_sticker_combo: bool,
    /// Sum of current sticker reference values in cents.
    pub sticker_total_value_cents: i64,
    /// Deterministic collector uplift in cents from the engine helper.
    pub sticker_uplift_cents: i64,
    /// Sticker uplift relative to the SKU fair value in bps.
    pub sticker_premium_bps: i64,
    /// Applied sticker previews ordered by slot with names and values.
    pub stickers: Vec<StickerPreview>,
    /// Fair display value of the instance in cents (sticker uplift included).
    pub display_value_cents: i64,
    /// Public owner descriptor.
    pub owner: HallOwner,
}

/// One public collector in the Top Collectors board. Counts and public profile
/// metadata only — never balances, net worth or cost basis.
#[derive(Debug, Clone, Serialize)]
pub struct HallCollectorEntry {
    /// 1-based board rank.
    pub rank: usize,
    /// Profile id.
    pub profile_id: String,
    /// Profile display name/handle.
    pub name: String,
    /// Public avatar.
    pub avatar: AvatarDto,
    /// Difficulty chosen at creation.
    pub difficulty: String,
    /// Deterministic collector score (`distinct_skus + owned_instances +
    /// 10 × completed_collections`).
    pub collector_score: i64,
    /// Number of concrete unique instances owned.
    pub owned_instances: usize,
    /// Number of distinct owned SKUs (instances and stacks).
    pub distinct_skus: usize,
    /// Total owned stackable units.
    pub stack_units: u64,
    /// Collections with at least one owned base item.
    pub started_collections: usize,
    /// Collections fully owned (non-empty collections only).
    pub completed_collections: usize,
    /// Public titles earned by the profile.
    pub titles: Vec<HallTitle>,
    /// Current league division id when the profile joined a league.
    pub division_id: Option<String>,
    /// Current league division display name when available.
    pub division_name: Option<String>,
}

/// Public viewer standing attached only for an authenticated active session.
#[derive(Debug, Clone, Serialize)]
pub struct HallViewer {
    /// Viewer profile id.
    pub profile_id: String,
    /// Viewer display name.
    pub name: String,
    /// Viewer public avatar.
    pub avatar: AvatarDto,
    /// Viewer collector score.
    pub collector_score: i64,
    /// Concrete unique instances owned.
    pub owned_instances: usize,
    /// Distinct owned SKUs.
    pub distinct_skus: usize,
    /// Total owned stackable units.
    pub stack_units: u64,
    /// Completed non-empty collections.
    pub completed_collections: usize,
    /// Overall public collector rank (`null` when the viewer owns nothing).
    pub rank: Option<usize>,
    /// Whether the viewer appears in the returned top-collector board.
    pub listed: bool,
}

/// Aggregate public museum statistics.
#[derive(Debug, Clone, Serialize)]
pub struct HallStats {
    /// Concrete unique instances owned by public actors.
    pub public_instances: usize,
    /// Concrete stack lines owned by public actors.
    pub public_stacks: usize,
    /// Distinct public owners with at least one concrete holding.
    pub public_owners: usize,
    /// Non-retired profiles in the world.
    pub public_profiles: usize,
    /// Ranked collectors with at least one owned SKU.
    pub public_collectors: usize,
    /// Public unique instances carrying at least one applied sticker.
    pub sticker_instances: usize,
    /// Variant-range percentile of the lowest-raw-float public instance, in
    /// bps (secondary context only; `None` when no public bounded floats).
    pub best_float_percentile_bps: Option<i64>,
    /// Lowest raw float across public bounded-float instances, in micros.
    pub best_float_micro: Option<i64>,
    /// Highest public instance display value in cents.
    pub top_value_cents: Option<i64>,
}

/// Response for `GET /api/hall-of-fame`.
#[derive(Debug, Clone, Serialize)]
pub struct HallOfFameResponse {
    /// Float Museum board (bounded by `limit`).
    pub float_museum: Vec<HallFloatEntry>,
    /// Top Crafts board (bounded by `limit`).
    pub top_crafts: Vec<HallCraftEntry>,
    /// Top Collectors board (bounded by `limit`).
    pub top_collectors: Vec<HallCollectorEntry>,
    /// Aggregate public statistics.
    pub stats: HallStats,
    /// Optional active-viewer standing; `null` for anonymous reads.
    pub viewer: Option<HallViewer>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}
