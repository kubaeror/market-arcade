//! Quest engine: per-profile lifecycle, campaign/contact/weekly/daily/job/
//! Armory/Legacy pools, choices, manual claims and the `The Vault Files`
//! journal.

mod actions;
mod choices;
pub mod eval;
mod filters;
mod lifecycle;
mod loot;
pub mod rewards;
pub mod selection;
mod tick_ops;
mod views;

/// Maximum active daily contracts.
pub const MAX_ACTIVE_DAILY: u8 = 3;
/// Maximum accepted path jobs.
pub const MAX_ACTIVE_JOBS: u8 = 3;

pub use eval::ObjectiveView;
pub use filters::filters_match;
pub use lifecycle::{apply_progress_event, ensure_auto_quests, refresh_live_quests};
pub use loot::mint_loot;
pub use rewards::{CashGrant, LootGrant, RewardSummary, TrustGrant};
pub use selection::QuestSelection;
pub use tick_ops::quest_exists;
pub use views::{ChooseOutcome, ClaimOutcome, FlagView, JournalView, QuestView};
