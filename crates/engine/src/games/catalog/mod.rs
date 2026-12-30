//! Resolved runtime games catalog and bounded expected-premium memo cache.
//!
//! The domain artifact remains the immutable source; [`GamesCatalog`] stores
//! deterministic id-sorted indexes for runtime lookup, validates the artifact
//! on construction and lazily caches exact closed-form expected premiums for
//! the attached [`CatalogIndex`](crate::catalog_index::CatalogIndex). The cache
//! is transient (`#[serde(skip)]` on the world field) and bounded by the
//! attached catalog's SKU count.

mod artifact;
mod caches;
mod economics;
mod views;

pub use artifact::GamesCatalog;
pub(crate) use artifact::{UPGRADER_DEMAND_POOL_LIMIT, UpgraderDemandCandidate};
pub use views::{
    BattleRulesView, CaseAvailability, CaseUnavailableReason, GameCaseCard, GameCaseDetail,
    GameCaseDropView, GameCaseLiveEconomics, GameCaseQuery, GameCaseSort, GameCasesOverview,
    SeasonInfoView, SortOrder, UpgraderRulesView,
};
