//! Bootstrap, world status and profile detail DTOs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use domain::catalog::{CatalogCounts, Category};
use domain::content::ContentCounts;
use domain::enums::Difficulty;

use super::{AvatarDto, SessionInfo};

/// One seller-fee tier in the public config subset.
#[derive(Debug, Clone, Serialize)]
pub struct FeeTierInfo {
    /// Gross bound in cents (exclusive); `null` means unbounded.
    pub below_gross_cents: Option<i64>,
    /// Fee rate in basis points.
    pub rate_bps: u64,
}

/// Difficulty card shown in the profile picker.
#[derive(Debug, Clone, Serialize)]
pub struct DifficultyInfo {
    /// Stable key (`casual`, `standard`, `hardcore`).
    pub id: Difficulty,
    /// Display name.
    pub name: String,
    /// Short description.
    pub description: String,
    /// Starting Market Balance in cents.
    pub starting_market_cents: i64,
    /// Starting Vault Balance in cents.
    pub starting_vault_cents: i64,
    /// Seller-fee tiers.
    pub seller_fee_tiers: Vec<FeeTierInfo>,
    /// VAULT730 listing markup in bps.
    pub vault_base_markup_bps: u64,
    /// VAULT730 buyback margin in bps.
    pub vault_base_buyback_margin_bps: u64,
}

/// Public clock/session anchors.
#[derive(Debug, Clone, Serialize)]
pub struct ClockInfo {
    /// Tick length in game milliseconds.
    pub tick_ms: u64,
    /// Allowed online speed presets.
    pub speed_presets: Vec<u64>,
    /// Offline catch-up speed (always 1).
    pub offline_catchup_speed: u64,
    /// Heartbeat interval in real seconds.
    pub heartbeat_seconds: u64,
    /// Inactivity window in real seconds.
    pub inactive_end_seconds: u64,
}

/// Availability and metadata for the optional games artifact.
#[derive(Debug, Clone, Serialize)]
pub struct GamesAvailabilityDto {
    /// Whether a validated games artifact is loaded.
    pub available: bool,
    /// Attached artifact games version when available.
    pub version: Option<String>,
    /// Number of loaded game cases (`0` when unavailable).
    pub case_count: usize,
    /// Number of loaded seasons (`0` when unavailable).
    pub season_count: usize,
}

/// Response for `GET /api/bootstrap`.
#[derive(Debug, Serialize)]
pub struct BootstrapResponse {
    /// Catalog semantic version.
    pub catalog_version: String,
    /// Content semantic version.
    pub content_version: String,
    /// Catalog entity counts.
    pub catalog_counts: CatalogCounts,
    /// Content entity counts.
    pub content_counts: ContentCounts,
    /// Navigation categories in display order.
    pub categories: Vec<Category>,
    /// Difficulty cards.
    pub difficulties: Vec<DifficultyInfo>,
    /// Clock/session anchors.
    pub clock: ClockInfo,
    /// Active session summary, if any.
    pub active_session: Option<SessionInfo>,
    /// Real UTC server time in milliseconds.
    pub server_time_ms: i64,
    /// Campaign/promo/boom shell summary (Batch P).
    pub campaign_summary: engine::vault::CampaignSummaryView,
    /// Optional games artifact availability and counts.
    pub games: GamesAvailabilityDto,
}

/// Last offline catch-up record.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct CatchupDto {
    /// Real milliseconds elapsed.
    pub elapsed_real_ms: i64,
    /// Game milliseconds advanced at x1.
    pub game_ms: i64,
    /// Ticks crossed.
    pub ticks: u64,
    /// Real UTC timestamp when catch-up completed.
    pub completed_at_ms: i64,
    /// World time after catch-up.
    pub world_time_ms: i64,
}

/// Chunked offline catch-up progress embedded in status.
#[derive(Debug, Clone, Serialize)]
pub struct CatchupProgressDto {
    pub profile_id: String,
    pub total_ticks: u64,
    pub processed_ticks: u64,
    pub progress_bps: i64,
    pub world_time_ms: i64,
    pub target_world_time_ms: i64,
    pub elapsed_real_ms: i64,
    pub game_ms: i64,
    pub start_real_ms: i64,
    pub target_real_ms: i64,
}

/// Response for `GET /api/world/status`.
#[derive(Debug, Serialize)]
pub struct WorldStatusResponse {
    /// Virtual world time in milliseconds.
    pub world_time_ms: i64,
    /// Monotonic world revision.
    pub revision: u64,
    /// Real UTC server time in milliseconds.
    pub server_time_ms: i64,
    /// Active session summary, if any.
    pub active_session: Option<SessionInfo>,
    /// Active profile id, if any.
    pub active_profile_id: Option<String>,
    /// Active profile name, if any.
    pub active_profile_name: Option<String>,
    /// Current world speed (1 when idle).
    pub speed: u64,
    /// Real UTC timestamp when the last session ended.
    pub session_ended_at_ms: Option<i64>,
    /// Placeholder catch-up flag.
    pub catching_up: bool,
    /// Total ticks processed since world creation.
    pub ticks_processed: u64,
    /// Catalog semantic version at world creation/reset.
    pub catalog_version: String,
    /// Content semantic version at world creation/reset.
    pub content_version: String,
    /// Most recent offline catch-up record.
    pub last_catchup: Option<CatchupDto>,
    /// Current game week index.
    pub week_index: u64,
    /// Current game day index.
    pub day_index: u64,
    /// Active world/flash/macro event kinds (R10).
    pub active_event_kinds: Vec<String>,
    /// Active category/collection boom kinds (Batch P).
    pub active_boom_kinds: Vec<String>,
    /// Active boom state views (Batch P).
    pub active_booms: Vec<engine::world_events::BoomView>,
    /// Active flash/macro/boom event instances.
    pub active_events: Vec<engine::world_events::WorldEvent>,
    /// Campaign/promo/boom shell summary (Batch P).
    pub campaign_summary: engine::vault::CampaignSummaryView,
    /// Active macro policy modifiers.
    pub macro_state: engine::world_events::MacroState,
    /// Active macro modifiers as a flat numeric map.
    pub macro_modifiers: std::collections::BTreeMap<String, i64>,
    /// Chunked catch-up progress while `catching_up` is true.
    pub catchup_progress: Option<CatchupProgressDto>,
    /// Current regime label.
    pub regime: String,
    /// Current regime probabilities in bps.
    pub regime_probabilities_bps: std::collections::BTreeMap<String, i64>,
    /// Current V730 index summary.
    pub index_summary: engine::world_events::state::IndexSummary,
}

/// Wallet balances in cents.
#[derive(Debug, Clone, Copy, Serialize)]
pub struct BalancesDto {
    /// Market Balance in cents.
    pub market_cents: i64,
    /// Vault Balance in cents.
    pub vault_cents: i64,
}

/// Locker summary row.
#[derive(Debug, Clone, Serialize)]
pub struct LockerDto {
    /// Stable locker id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Icon key.
    pub icon: String,
    /// `#rrggbb` accent color.
    pub color: String,
}

/// Lock durations active for the profile.
#[derive(Debug, Clone, Serialize)]
pub struct LockRulesDto {
    /// Purchase lock in game milliseconds.
    pub purchase_lock_ms: u64,
    /// Reward/container/trade-up/armory lock in game milliseconds.
    pub reward_lock_ms: u64,
    /// Offer expiry in game milliseconds.
    pub offer_expiry_ms: u64,
    /// Default trade lock multiplier in bps.
    pub trade_lock_multiplier_default_bps: u64,
}

/// Contact trust state summary.
#[derive(Debug, Clone, Serialize)]
pub struct ContactTrustDto {
    /// Accumulated trust XP.
    pub xp: i64,
    /// Current trust level (1–5).
    pub level: u8,
    /// Whether the contact is unlocked.
    pub unlocked: bool,
}

/// Recent notification row.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct NotificationDto {
    /// Notification id.
    pub id: u64,
    /// Real UTC timestamp in milliseconds.
    pub at_ms: i64,
    /// World time in milliseconds.
    pub world_time_ms: i64,
    /// Notification kind.
    pub kind: String,
    /// Short title.
    pub title: String,
    /// Body text.
    pub message: String,
    /// Read flag.
    pub read: bool,
    /// Real UTC timestamp when marked read, if any.
    pub read_at_ms: Option<i64>,
    /// Optional lock platform scope for `trade_lock_expired` notifications
    /// (`market`, `non_market`, `both`); omitted for other kinds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lock_scope: Option<String>,
}

/// Recent journal row.
#[derive(Debug, Clone, Serialize)]
pub struct JournalDto {
    /// Journal entry id.
    pub id: u64,
    /// Real UTC timestamp in milliseconds.
    pub at_ms: i64,
    /// World time in milliseconds.
    pub world_time_ms: i64,
    /// Entry kind.
    pub kind: String,
    /// Plain-text message.
    pub text: String,
}

/// Response for `GET /api/me`.
#[derive(Debug, Serialize)]
pub struct MeResponse {
    /// Profile id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Avatar.
    pub avatar: AvatarDto,
    /// Difficulty.
    pub difficulty: Difficulty,
    /// Real UTC creation timestamp in milliseconds.
    pub created_at_ms: i64,
    /// Real UTC timestamp of the last session start/end.
    pub last_played_at_ms: Option<i64>,
    /// Retired marker (always `false` for an active session).
    pub retired: bool,
    /// Available wallet balances.
    pub balances: BalancesDto,
    /// Funds held in escrow.
    pub escrow: BalancesDto,
    /// Basic net worth.
    pub net_worth_cents: i64,
    /// Cumulative external inflows.
    pub external_inflow_cents: i64,
    /// Inventory FVM value.
    pub inventory_fvm_cents: i64,
    /// Inventory cost basis in cents.
    pub inventory_cost_basis_cents: i64,
    /// Unrealized inventory P&L in cents (FVM − cost basis).
    pub unrealized_pnl_cents: i64,
    /// Lifetime realized P&L in cents.
    pub realized_profit_cents: i64,
    /// Outstanding debt.
    pub debt_cents: i64,
    /// UI/notification settings.
    pub settings: BTreeMap<String, Value>,
    /// World/story flags.
    pub flags: Vec<String>,
    /// Earned title ids.
    pub titles: Vec<String>,
    /// Earned achievement ids.
    pub achievements: Vec<String>,
    /// Owned lockers (lock summary).
    pub lockers: Vec<LockerDto>,
    /// Auto-file rules (placeholder for Task 6).
    pub auto_file_rules: Vec<engine::inventory::AutoFileRule>,
    /// Active lock rules.
    pub lock_rules: LockRulesDto,
    /// Contact trust state keyed by contact id.
    pub contacts: BTreeMap<String, ContactTrustDto>,
    /// Consecutive game-day check-in streak.
    pub login_streak_days: u32,
    /// Best consecutive check-in streak achieved.
    pub best_login_streak_days: u32,
    /// Last game day index with a recorded check-in.
    pub last_login_day: Option<u64>,
    /// User-set watchlist price alert targets.
    pub price_alerts: Vec<engine::profile::PriceAlert>,
    /// Most recent notifications (up to 20).
    pub recent_notifications: Vec<NotificationDto>,
    /// Most recent journal entries (up to 20).
    pub recent_journal: Vec<JournalDto>,
}

/// Request body for `POST /api/me/notifications/read`.
#[derive(Debug, Deserialize)]
pub struct MarkNotificationsReadRequest {
    /// Notification ids to mark read (ignored when `all` is true).
    #[serde(default)]
    pub ids: Vec<u64>,
    /// Mark every current notification read.
    #[serde(default)]
    pub all: bool,
}

/// Response for `GET /api/me/notifications`.
#[derive(Debug, Serialize)]
pub struct NotificationsResponse {
    /// Notification rows newest first.
    pub items: Vec<NotificationDto>,
    /// Total notifications matching filters (ignoring the cursor).
    pub total: usize,
    /// Effective page limit.
    pub limit: usize,
    /// Opaque cursor for the next older page, when more remain.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
    /// Unread notifications for the active profile.
    pub unread_count: usize,
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
}

/// Response for notification mark-read routes.
#[derive(Debug, Serialize)]
pub struct MarkNotificationsReadResponse {
    /// World revision after the mutation.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Number of notifications newly marked read.
    pub marked_read: u64,
    /// Remaining unread notifications for the profile.
    pub unread_count: usize,
}
