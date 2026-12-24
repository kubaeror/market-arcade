//! Collection album read DTOs (`GET /api/collections` and
//! `GET /api/collections/{id}`).

use serde::Serialize;

/// One preview card item shown on a collection album tile.
#[derive(Debug, Clone, Serialize)]
pub struct CollectionPreviewItem {
    /// Base item id.
    pub base_id: String,
    /// Base item display name.
    pub name: String,
    /// Image filename under `/images/`.
    pub image: String,
    /// Category id.
    pub category: String,
    /// Rarity id.
    pub rarity: String,
    /// Rarity display name.
    pub rarity_name: String,
    /// Rarity `#rrggbb` color.
    pub rarity_color: String,
}

/// Category count inside a collection.
#[derive(Debug, Clone, Serialize)]
pub struct CollectionCategoryBreakdown {
    /// Category id.
    pub category: String,
    /// Category display name.
    pub category_name: String,
    /// Number of collection base items in this category.
    pub count: usize,
}

/// Viewer-scoped ownership progress for one collection. Only present when a
/// valid active-session cookie resolved to a non-retired profile.
#[derive(Debug, Clone, Serialize)]
pub struct CollectionProgress {
    /// Distinct base items owned (at least one unit); a multi-collection item
    /// is counted once per collection it belongs to.
    pub owned_distinct: usize,
    /// Total distinct member base items in the collection.
    pub total_distinct: usize,
    /// Owned units across member base items (instances count 1, stacks add
    /// their quantity).
    pub owned_units: u64,
    /// Completion in basis points (`0` for empty collections, `10000` when
    /// every distinct base item is owned).
    pub completion_bps: u32,
    /// True only when the collection has items and every distinct base item is
    /// owned.
    pub completed: bool,
}

/// One item row in a collection detail response.
#[derive(Debug, Clone, Serialize)]
pub struct CollectionItem {
    /// Base item id.
    pub base_id: String,
    /// Base item display name.
    pub name: String,
    /// Base item type (`skin`, `sticker`, `container`, …).
    pub item_type: String,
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
    /// Image filename under `/images/`.
    pub image: String,
    /// Whether the viewer owns at least one unit of this base item.
    pub owned: bool,
    /// Owned units for this base item (`0` when not owned or anonymous).
    pub owned_units: u64,
}

/// One collection album card.
#[derive(Debug, Clone, Serialize)]
pub struct CollectionSummary {
    /// Collection id.
    pub id: String,
    /// Collection display name.
    pub name: String,
    /// Release date (`YYYY-MM-DD`) when known.
    pub release_date: Option<String>,
    /// Number of member base items from full collection membership.
    pub item_count: usize,
    /// Category breakdown over all member base items.
    pub categories: Vec<CollectionCategoryBreakdown>,
    /// Up to four preview items (rarest first, deterministic).
    pub preview_items: Vec<CollectionPreviewItem>,
    /// Viewer progress; `null` for anonymous requests.
    pub progress: Option<CollectionProgress>,
}

/// Aggregate viewer progress across all collections.
#[derive(Debug, Clone, Serialize)]
pub struct CollectionAlbumProgress {
    /// Number of collections with at least one owned base item.
    pub started_count: usize,
    /// Number of collections fully completed (empty collections never count).
    pub completed_count: usize,
    /// Distinct owned collection base items summed across collections
    /// (multi-collection items count once per collection).
    pub owned_distinct: usize,
    /// Distinct collection base items summed across collections.
    pub total_distinct: usize,
    /// Owned units summed across collection memberships.
    pub owned_units: u64,
    /// Overall completion in basis points.
    pub completion_bps: u32,
}

/// Response for `GET /api/collections`.
#[derive(Debug, Clone, Serialize)]
pub struct CollectionsResponse {
    /// All catalog collections.
    pub items: Vec<CollectionSummary>,
    /// Total collection count.
    pub total: usize,
    /// Aggregate viewer progress; `null` for anonymous requests.
    pub viewer_progress: Option<CollectionAlbumProgress>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Response for `GET /api/collections/{id}`.
#[derive(Debug, Clone, Serialize)]
pub struct CollectionDetailResponse {
    /// Collection id.
    pub id: String,
    /// Collection display name.
    pub name: String,
    /// Release date (`YYYY-MM-DD`) when known.
    pub release_date: Option<String>,
    /// Number of member base items from full collection membership.
    pub item_count: usize,
    /// Category breakdown over all member base items.
    pub categories: Vec<CollectionCategoryBreakdown>,
    /// Viewer progress; `null` for anonymous requests.
    pub progress: Option<CollectionProgress>,
    /// Member base items with viewer ownership status.
    pub items: Vec<CollectionItem>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}
