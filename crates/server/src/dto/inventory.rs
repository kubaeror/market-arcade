//! Inventory list/grouping DTOs (Task 6).

use engine::inventory::{
    AppliedSticker, AutoFileMove, AutoFileRule, DeleteLockerResult, InventorySnapshot,
    LockerSummaryView, MoveInventoryResult, WatchlistToggleResult,
};
use engine::items::provenance::Certificate;
use serde::{Deserialize, Serialize};

/// Unified inventory entry (unique instance or stack) for server-side
/// filtering, sorting and grouping.
#[derive(Debug, Clone, Serialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct InventoryEntryDto {
    /// `instance` or `stack`.
    pub kind: String,
    /// Instance id or stack id.
    pub id: String,
    /// Unique instance id when applicable.
    pub instance_id: Option<String>,
    /// Stack id when applicable.
    pub stack_id: Option<String>,
    /// SKU id.
    pub sku: String,
    /// Base item id.
    pub base_id: String,
    /// Display name.
    pub name: String,
    /// Base item name.
    pub base_name: String,
    /// Image filename.
    pub image: String,
    /// Category id.
    pub category: String,
    /// Category display name.
    pub category_name: String,
    /// Rarity id.
    pub rarity: String,
    /// Rarity display name.
    pub rarity_name: String,
    /// Rarity color.
    pub rarity_color: String,
    /// Collection id.
    pub collection: Option<String>,
    /// Collection display name.
    pub collection_name: Option<String>,
    /// Units represented (1 for an instance, stack quantity for stacks).
    pub qty: u64,
    /// Whether the SKU is a floatless unique variant (suppresses false
    /// `0.0000` floats/range badges/percentiles).
    pub floatless: bool,
    /// Float in micro-units for unique instances (`None` for floatless rows).
    pub float_micro: Option<i64>,
    /// Variant minimum float in micro-units for unique instances.
    pub min_float_micro: Option<i64>,
    /// Variant maximum float in micro-units for unique instances.
    pub max_float_micro: Option<i64>,
    /// Normalized float percentile within variant range in bps.
    pub float_percentile_bps: Option<i64>,
    /// Best rare-float tier key when applicable.
    pub float_tier: Option<String>,
    /// Deterministic rare-float achievement badges.
    pub float_badges: Vec<String>,
    /// Wear code.
    pub wear: Option<String>,
    /// Wear display name.
    pub wear_name: Option<String>,
    /// Edition code.
    pub edition: Option<String>,
    /// Pattern label.
    pub pattern_label: Option<String>,
    /// Pattern tier.
    pub pattern_tier: Option<String>,
    /// Applied stickers (instances only).
    pub stickers: Vec<AppliedSticker>,
    /// Display previews of applied stickers (slot, SKU, name, image).
    pub sticker_previews: Vec<engine::items::stickers::StickerPreview>,
    /// Sticker slots allowed on this SKU (5 for eligible weapon skins; 0 for
    /// knives, gloves, agents, stacks and every other item).
    pub sticker_slots: u8,
    /// Remaining legal sticker slots (`max(0, sticker_slots - used)`).
    pub sticker_slots_free: u8,
    /// Whether the entry is locked now (any active lock, legacy flag).
    pub locked: bool,
    /// Stored lock platform scope (`market`, `non_market`, `both`). `both`
    /// is also the neutral default for unlocked/legacy records; use
    /// `locked_market`/`locked_non_market` or `unlock_at_ms` for active state.
    pub lock_scope: String,
    /// Whether the entry is locked for Market actions now.
    pub locked_market: bool,
    /// Whether the entry is locked for non-Market (Platform 2) actions now.
    pub locked_non_market: bool,
    /// Lock kind.
    pub lock_kind: Option<String>,
    /// Unlock timestamp in game ms.
    pub unlock_at_ms: Option<i64>,
    /// Escrow order id when listed.
    pub escrow_order_id: Option<String>,
    /// Legacy derived status (`available`, `locked`, `listed`). `locked`
    /// means an active lock on any platform (legacy any-lock semantics) and
    /// `status=`/group-by filtering uses this same value. Clients must use
    /// `locked_market`/`locked_non_market` for per-platform actions.
    pub status: String,
    /// Cost basis of this entry in cents.
    pub cost_basis_cents: i64,
    /// Average unit cost in cents.
    pub unit_cost_cents: i64,
    /// Total FVM value of this entry in cents.
    pub value_cents: i64,
    /// Unit FVM value in cents.
    pub unit_value_cents: i64,
    /// Unrealized P&L in cents.
    pub pnl_cents: i64,
    /// Acquisition game time.
    pub acquired_at_ms: i64,
    /// Source label.
    pub source: String,
    /// Locker assignment (`None` = Main Shelf).
    pub locker_id: Option<String>,
    /// Effective locker id for grouping (Main Shelf id resolved).
    pub effective_locker_id: Option<String>,
    /// Catalog tags.
    pub tags: Vec<String>,
    /// Catalog provenance eligibility flag.
    pub provenance_eligible: bool,
    /// Certificate when certified.
    pub certificate: Option<Certificate>,
    /// Provenance premium in bps.
    pub provenance_premium_bps: i64,
    /// Base item type.
    pub item_type: String,
    /// Container kind when applicable.
    pub container_type: Option<String>,
    /// Whether this is an openable container.
    pub is_container: bool,
    /// Matching key SKU for key-required containers.
    pub container_key_sku: Option<String>,
    /// Matching key display name for key-required containers.
    pub container_key_name: Option<String>,
    /// Matching keys currently owned (containers only).
    pub container_keys_owned: Option<u64>,
    /// Opens available right now for containers.
    pub container_opens_available: Option<u64>,
    /// Estimated container opening value in cents.
    pub container_ev_per_open_cents: Option<i64>,
    /// True when the entry was bought from VAULT730 at a promo price and
    /// still carries the capped-buyback promo-purchase marker.
    pub promo_purchase: bool,
    /// Effective Vault buyback quote in cents for this entry (`None` when
    /// Vault is not buying, the entry is non-tradable, or its promo-capped
    /// quote is below the minimum).
    pub buyback_cents: Option<i64>,
    /// Whether the SKU is tradable at player venues (false for keys,
    /// collectibles and souvenir-only stickers; legacy owned items are still
    /// returned in inventory).
    pub tradable: bool,
}

/// One grouped bucket of inventory entries.
#[derive(Debug, Clone, Serialize)]
pub struct InventoryGroupDto {
    /// Stable group key.
    pub key: String,
    /// Display label.
    pub label: String,
    /// Entries in sorted order.
    pub items: Vec<InventoryEntryDto>,
    /// Total units across entries.
    pub total_units: u64,
    /// Total FVM value across entries.
    pub total_value_cents: i64,
    /// Total unrealized P&L across entries.
    pub total_pnl_cents: i64,
}

/// Response for `GET /api/inventory` and `GET /api/inventory/groups`.
#[derive(Debug, Serialize)]
pub struct InventoryResponse {
    /// Flat filtered/sorted entries.
    pub items: Vec<InventoryEntryDto>,
    /// Grouped buckets for the requested `group_by`.
    pub groups: Vec<InventoryGroupDto>,
    /// Total flat entries.
    pub total: usize,
    /// Unique instance count in the flat result.
    pub instance_count: usize,
    /// Stack count in the flat result.
    pub stack_count: usize,
    /// Total units in the flat result.
    pub total_units: u64,
    /// Total FVM value in cents.
    pub total_value_cents: i64,
    /// Total cost basis in cents.
    pub total_cost_basis_cents: i64,
    /// Total unrealized P&L in cents.
    pub total_pnl_cents: i64,
    /// All lockers with counters and FVM (Main Shelf first).
    pub lockers: Vec<LockerSummaryView>,
    /// Main Shelf locker id.
    pub main_locker_id: Option<String>,
    /// Echoed `group_by` key.
    pub group_by: String,
    /// Echoed `sort` key.
    pub sort: String,
    /// Echoed `sort_dir` direction.
    pub sort_dir: String,
    /// Auto-file rules in priority order.
    pub auto_file_rules: Vec<AutoFileRule>,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Snapshot-derived totals used by the /api/me helper.
#[derive(Debug, Clone, Serialize)]
pub struct InventoryTotalsDto {
    /// Total FVM value in cents.
    pub total_value_cents: i64,
    /// Total cost basis in cents.
    pub total_cost_basis_cents: i64,
    /// Total unrealized P&L in cents.
    pub total_pnl_cents: i64,
}

impl From<&InventorySnapshot> for InventoryTotalsDto {
    fn from(snapshot: &InventorySnapshot) -> Self {
        Self {
            total_value_cents: snapshot.total_value_cents,
            total_cost_basis_cents: snapshot.total_cost_basis_cents,
            total_pnl_cents: snapshot.total_pnl_cents,
        }
    }
}

/// Response for locker create/update.
#[derive(Debug, Serialize)]
pub struct LockerMutationResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Created/updated locker.
    pub locker: crate::dto::LockerDto,
    /// All profile lockers after the change.
    pub lockers: Vec<crate::dto::LockerDto>,
    /// Auto-file rules after the change.
    pub auto_file_rules: Vec<AutoFileRule>,
}

/// Response for locker delete.
#[derive(Debug, Serialize)]
pub struct LockerDeleteResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Deletion result.
    #[serde(flatten)]
    pub result: DeleteLockerResult,
    /// Remaining lockers.
    pub lockers: Vec<crate::dto::LockerDto>,
    /// Rules after disabling deleted targets.
    pub auto_file_rules: Vec<AutoFileRule>,
}

/// Response for moving items between lockers.
#[derive(Debug, Serialize)]
pub struct MoveInventoryResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Move result.
    #[serde(flatten)]
    pub result: MoveInventoryResult,
}

/// Response for auto-file rules list/mutations.
#[derive(Debug, Serialize)]
pub struct RulesResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Rule list in priority order.
    pub rules: Vec<AutoFileRule>,
    /// Total rule count.
    pub total: usize,
    /// Single rule returned by create/update/delete when applicable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<AutoFileRule>,
}

/// Response for `apply_rules_now` preview/execute.
#[derive(Debug, Serialize)]
pub struct ApplyRulesResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Whether this was a dry-run preview.
    pub dry_run: bool,
    /// Planned/applied moves.
    pub moves: Vec<AutoFileMove>,
    /// Instances moved/applied.
    pub moved_instances: usize,
    /// Stacks moved/applied.
    pub moved_stacks: usize,
}

/// Request body for `POST /api/watchlist/alerts`.
#[derive(Debug, Deserialize)]
pub struct PriceAlertRequest {
    /// Target SKU id.
    pub sku: String,
    /// Alert when price rises to at least this cents value.
    #[serde(default)]
    pub above_cents: Option<i64>,
    /// Alert when price falls to at most this cents value.
    #[serde(default)]
    pub below_cents: Option<i64>,
}

/// Response for price alert reads/mutations.
#[derive(Debug, Serialize)]
pub struct PriceAlertResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Current alert rules sorted by SKU.
    pub items: Vec<engine::profile::PriceAlert>,
    /// Total alert rules.
    pub total: usize,
    /// Set/removed rule, when triggered by a mutation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alert: Option<engine::profile::PriceAlert>,
    /// Whether a rule was removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<bool>,
}

/// Response for watchlist reads/toggles.
#[derive(Debug, Serialize)]
pub struct WatchlistResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Watched SKUs (sorted).
    pub items: Vec<String>,
    /// Total watched SKUs.
    pub total: usize,
    /// Toggle result when triggered by a mutation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toggle: Option<WatchlistToggleResult>,
}
