//! Resolved runtime games catalog and bounded expected-premium memo cache.
//!
//! The domain artifact remains the immutable source; [`GamesCatalog`] stores
//! deterministic id-sorted indexes for runtime lookup, validates the artifact
//! on construction and lazily caches exact closed-form expected premiums for
//! the attached [`CatalogIndex`]. The cache is transient (`#[serde(skip)]` on
//! the world field) and bounded by the attached catalog's SKU count.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, RwLock};

use domain::content::config::CraftingConfig;
use domain::games::{
    BattleMode, ELIGIBLE_GAME_CATEGORIES, GameCaseDef, GameCaseFamily, GameCaseRarity,
    GameCaseTheme, GamesArtifact, PoolType, SeasonDef, SeasonTheme, validate_games_artifact,
};
use serde::{Deserialize, Serialize};

use crate::catalog_index::CatalogIndex;
use crate::error::WorldError;
use crate::games::value::{
    expected_float_premium_bps_exact, expected_intrinsic_value_cents_from_premiums,
    expected_pattern_premium_bps_exact, unique_authored_bounds, world_usable_reference_price_cents,
};
use crate::progression::time::{DAY_MS, day_index};
use crate::world::World;

type PremiumCacheKey = (String, i64, i64, i64);
type PremiumCacheValue = (i128, i128, i128, i128);
type PremiumCache = Arc<RwLock<BTreeMap<PremiumCacheKey, PremiumCacheValue>>>;

/// Hard cap on the cached deterministic Upgrader demand target pool.
pub(crate) const UPGRADER_DEMAND_POOL_LIMIT: usize = 512;

/// One cached static Upgrader demand-target candidate.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct UpgraderDemandCandidate {
    /// Candidate target SKU.
    pub sku: String,
    /// Static catalog seed price used for deterministic stratified sampling.
    pub seed_price_cents: i64,
}

type UpgraderDemandPoolCache = Arc<RwLock<Option<Arc<Vec<UpgraderDemandCandidate>>>>>;

/// Supported case catalog sort keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameCaseSort {
    /// Case rarity tier (`common` through `mythic`).
    #[default]
    Rarity,
    /// Purchase price in cents.
    Price,
    /// Odds family.
    Family,
    /// Display name.
    Name,
    /// Top-tier probability in bps.
    TopChance,
    /// Season order (non-seasonal cases sort before seasonal ones).
    Season,
}

/// Sort direction for case catalog queries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    /// Ascending primary key.
    #[default]
    Asc,
    /// Descending primary key.
    Desc,
}

/// Exact case catalog query contract shared by HTTP query parsing and the
/// engine read model. Keys are `family`, `season` (`season_id` field),
/// `available`, `rarity`, `pool_type`, `event_tag`, `sort` and `order`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GameCaseQuery {
    /// Filter by odds family.
    pub family: Option<GameCaseFamily>,
    /// Filter by season id (HTTP query key `season`).
    #[serde(rename = "season")]
    pub season_id: Option<String>,
    /// Filter by derived availability.
    pub available: Option<bool>,
    /// Filter by case rarity tier.
    pub rarity: Option<GameCaseRarity>,
    /// Filter by pool type.
    pub pool_type: Option<PoolType>,
    /// Filter by exact artifact event tag (`world_event:<kind>` / `boom:<kind>`).
    pub event_tag: Option<String>,
    /// Primary sort key (default rarity).
    pub sort: GameCaseSort,
    /// Sort direction (default ascending).
    pub order: SortOrder,
}

/// Current season calendar view with countdown.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeasonInfoView {
    /// Season cycle index (`season_number % 4`).
    pub season_index: u32,
    /// Zero-based season number (`day_index / 30`).
    pub season_number: u64,
    /// Stable season id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Presentation theme.
    pub theme: SeasonTheme,
    /// Start of the current season window in world time (ms).
    pub started_at_ms: i64,
    /// End of the current season window in world time (ms).
    pub ends_at_ms: i64,
    /// Remaining time in the current season window (ms).
    pub remaining_ms: i64,
    /// Next season id in the artifact cycle.
    pub next_season_id: String,
    /// Current game day index.
    pub day_index: u64,
}

/// Why a game case is currently unavailable for opening.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CaseUnavailableReason {
    /// Seasonal case outside its season window.
    Season,
    /// Event-gated seasonal case without an active matching long-lived event.
    Event,
}

/// Derived availability for one game case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaseAvailability {
    /// Whether the case can currently be opened.
    pub available: bool,
    /// Explicit lock reason when unavailable.
    pub reason: Option<CaseUnavailableReason>,
    /// Case's artifact event tag, when any.
    pub event_tag: Option<String>,
}

/// Public case card with reference and live economics and availability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameCaseCard {
    /// Stable case id.
    pub id: String,
    /// Display name.
    pub name: String,
    /// Description.
    pub description: String,
    /// Odds family.
    pub family: GameCaseFamily,
    /// Case rarity tier.
    pub rarity: GameCaseRarity,
    /// Category focus.
    pub pool_type: PoolType,
    /// Season reference for seasonal cases.
    pub season_id: Option<String>,
    /// Long-lived event tag for event-gated seasonal cases.
    pub event_tag: Option<String>,
    /// Fixed price in cents.
    pub price_cents: i64,
    /// Exact top-tier probability sum in bps.
    pub top_chance_bps: i64,
    /// Presentation theme.
    pub theme: GameCaseTheme,
    /// Bounded metadata tags.
    pub tags: Vec<String>,
    /// Derived availability for the current world time/events.
    pub available: bool,
    /// Explicit lock reason when unavailable.
    pub unavailable_reason: Option<CaseUnavailableReason>,
    /// Stored reference expected intrinsic value in cents.
    pub reference_ev_cents: i64,
    /// Stored reference RTP (computed RTP floor) in bps.
    pub reference_rtp_bps: i64,
    /// Live expected intrinsic value in cents at current server prices.
    pub live_ev_cents: i64,
    /// Live RTP floor in bps at current server prices.
    pub live_rtp_bps: i64,
    /// Number of drop-table entries.
    pub drop_count: usize,
    /// Price basis label.
    pub pricing_source: String,
}

/// One drop-table entry view for case detail.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameCaseDropView {
    /// Exact delivered SKU.
    pub sku: String,
    /// Display name resolved from catalog metadata.
    pub name: String,
    /// Catalog image filename.
    pub image: String,
    /// Catalog category id.
    pub category: String,
    /// Catalog rarity id.
    pub rarity: String,
    /// Whether the SKU is stackable.
    pub stackable: bool,
    /// Probability in bps.
    pub probability_bps: i64,
    /// Whether the entry belongs to the top-tier outcome set.
    pub is_top_tier: bool,
    /// Expected intrinsic value in cents at current server reference prices.
    pub expected_intrinsic_value_cents: i64,
    /// Live intrinsic value in cents at current server reference prices.
    pub live_intrinsic_value_cents: i64,
}

/// Full case detail with card economics and explicit drop table.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameCaseDetail {
    /// Case card.
    pub card: GameCaseCard,
    /// Explicit drop table with per-entry values.
    pub drop_table: Vec<GameCaseDropView>,
}

/// Fixed Upgrader rules exposed to clients.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpgraderRulesView {
    /// House edge in bps (500 = 5%).
    pub house_edge_bps: i64,
    /// Maximum win chance in bps (8000 = 80%).
    pub max_chance_bps: i64,
    /// Minimum eligible raw chance in bps (100 = 1%).
    pub min_raw_chance_bps: i64,
    /// Maximum stake units per request.
    pub max_stake_units: u32,
    /// Maximum plan steps.
    pub max_plan_steps: u32,
    /// Advisory target-picker presets.
    pub presets: Vec<String>,
}

impl Default for UpgraderRulesView {
    fn default() -> Self {
        Self {
            house_edge_bps: 500,
            max_chance_bps: 8_000,
            min_raw_chance_bps: 100,
            max_stake_units: 20,
            max_plan_steps: 5,
            presets: vec![
                "×1.5".to_string(),
                "×2".to_string(),
                "×5".to_string(),
                "×10".to_string(),
                "50/50".to_string(),
            ],
        }
    }
}

/// Fixed Case Battle rules exposed to clients.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BattleRulesView {
    /// Supported battle modes.
    pub modes: Vec<BattleMode>,
    /// Minimum cases in the sequence.
    pub min_cases: u32,
    /// Maximum cases in the sequence.
    pub max_cases: u32,
    /// Minimum bot opponents.
    pub min_opponents: u32,
    /// Maximum bot opponents.
    pub max_opponents: u32,
}

impl Default for BattleRulesView {
    fn default() -> Self {
        Self {
            modes: vec![BattleMode::Highest, BattleMode::Underdog],
            min_cases: 1,
            max_cases: 5,
            min_opponents: 1,
            max_opponents: 3,
        }
    }
}

/// Public games case catalog overview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameCasesOverview {
    /// Whether the games artifact is attached.
    pub available: bool,
    /// Attached artifact games version.
    pub games_version: Option<String>,
    /// Number of loaded cases.
    pub case_count: usize,
    /// Current season view.
    pub current_season: Option<SeasonInfoView>,
    /// Deterministic Case of the Day id.
    pub case_of_day: Option<String>,
    /// Filtered/sorted case cards.
    pub cases: Vec<GameCaseCard>,
    /// Fixed Upgrader rules.
    pub upgrader_rules: UpgraderRulesView,
    /// Fixed Case Battle rules.
    pub battle_rules: BattleRulesView,
}

/// Live and stored reference economics for one game case.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameCaseLiveEconomics {
    /// Live expected intrinsic value in cents at current server prices.
    pub live_ev_cents: i64,
    /// Live RTP floor in bps at current server prices.
    pub live_rtp_bps: i64,
    /// Stored reference expected intrinsic value in cents.
    pub reference_ev_cents: i64,
    /// Stored reference RTP floor in bps.
    pub reference_rtp_bps: i64,
    /// Fixed purchase price in cents.
    pub price_cents: i64,
    /// Price basis label.
    pub pricing_source: String,
}

/// Runtime games catalog built from a validated games artifact.
#[derive(Debug, Clone, Default)]
pub struct GamesCatalog {
    artifact: Option<GamesArtifact>,
    cases: Vec<GameCaseDef>,
    case_index: BTreeMap<String, usize>,
    seasons: Vec<SeasonDef>,
    season_index: BTreeMap<String, usize>,
    catalog: Arc<RwLock<Option<Arc<CatalogIndex>>>>,
    expected_premium_cache: PremiumCache,
    expected_premium_computes: Arc<AtomicU64>,
    upgrader_demand_pool: UpgraderDemandPoolCache,
    upgrader_demand_pool_builds: Arc<AtomicU64>,
    upgrader_demand_catalog_scans: Arc<AtomicU64>,
    upgrader_demand_candidate_checks: Arc<AtomicU64>,
}

impl PartialEq for GamesCatalog {
    fn eq(&self, other: &Self) -> bool {
        self.artifact == other.artifact
            && self.cases == other.cases
            && self.seasons == other.seasons
    }
}

impl Eq for GamesCatalog {}

impl GamesCatalog {
    /// Builds a validated runtime catalog from a games artifact.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Domain`] when the artifact violates domain
    /// validation rules.
    pub fn from_artifact(artifact: GamesArtifact) -> Result<Self, WorldError> {
        validate_games_artifact(&artifact)?;
        let mut cases = artifact.cases.clone();
        cases.sort_by(|left, right| left.id.cmp(&right.id));
        let mut case_index = BTreeMap::new();
        for (index, case) in cases.iter().enumerate() {
            case_index.insert(case.id.clone(), index);
        }
        let seasons = artifact.seasons.clone();
        let mut season_index = BTreeMap::new();
        for (index, season) in seasons.iter().enumerate() {
            season_index.insert(season.id.clone(), index);
        }
        Ok(Self {
            artifact: Some(artifact),
            cases,
            case_index,
            seasons,
            season_index,
            catalog: Arc::new(RwLock::new(None)),
            expected_premium_cache: Arc::new(RwLock::new(BTreeMap::new())),
            expected_premium_computes: Arc::new(AtomicU64::new(0)),
            upgrader_demand_pool: Arc::new(RwLock::new(None)),
            upgrader_demand_pool_builds: Arc::new(AtomicU64::new(0)),
            upgrader_demand_catalog_scans: Arc::new(AtomicU64::new(0)),
            upgrader_demand_candidate_checks: Arc::new(AtomicU64::new(0)),
        })
    }

    /// Empty/unavailable catalog.
    #[must_use]
    pub fn empty() -> Self {
        Self::default()
    }

    /// Whether a validated games artifact is attached.
    #[must_use]
    pub fn is_available(&self) -> bool {
        self.artifact.is_some()
    }

    /// Attached artifact games version.
    #[must_use]
    pub fn version(&self) -> Option<&str> {
        self.artifact
            .as_ref()
            .map(|artifact| artifact.games_version.as_str())
    }

    /// Attached games artifact.
    #[must_use]
    pub fn artifact(&self) -> Option<&GamesArtifact> {
        self.artifact.as_ref()
    }

    /// Number of loaded game cases.
    #[must_use]
    pub fn case_count(&self) -> usize {
        self.cases.len()
    }

    /// Case lookup by stable case id.
    #[must_use]
    pub fn case(&self, case_id: &str) -> Option<&GameCaseDef> {
        self.case_index
            .get(case_id)
            .and_then(|index| self.cases.get(*index))
    }

    /// All cases sorted by stable id.
    #[must_use]
    pub fn cases(&self) -> &[GameCaseDef] {
        &self.cases
    }

    /// Ordered season definitions.
    #[must_use]
    pub fn seasons(&self) -> &[SeasonDef] {
        &self.seasons
    }

    /// Season lookup by stable season id.
    #[must_use]
    pub fn season(&self, season_id: &str) -> Option<&SeasonDef> {
        self.season_index
            .get(season_id)
            .and_then(|index| self.seasons.get(*index))
    }

    /// Binds the world's derived catalog index for cache computation.
    ///
    /// Reattaching the same catalog index preserves the cache; binding a
    /// different catalog clears transient entries so stale metadata is never
    /// reused.
    pub(crate) fn bind_catalog(&self, catalog: Arc<CatalogIndex>) {
        let changed = {
            let mut current = self
                .catalog
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let changed = match current.as_ref() {
                Some(existing) => !Arc::ptr_eq(existing, &catalog),
                None => false,
            };
            *current = Some(catalog);
            changed
        };
        if changed {
            self.expected_premium_cache
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .clear();
            *self
                .upgrader_demand_pool
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
        }
    }

    /// Returns the bounded cached Upgrader demand-target pool for the
    /// attached catalog. Built once via a single catalog pass (counted by
    /// `upgrader_demand_catalog_scans`) and deterministically stratified across
    /// seed-price ranks into at most [`UPGRADER_DEMAND_POOL_LIMIT`] entries.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] when no catalog index is
    /// bound.
    pub(crate) fn upgrader_demand_pool(
        &self,
    ) -> Result<Arc<Vec<UpgraderDemandCandidate>>, WorldError> {
        if let Some(pool) = self
            .upgrader_demand_pool
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .cloned()
        {
            return Ok(pool);
        }
        let catalog = self
            .catalog
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .cloned()
            .ok_or(WorldError::GamesUnavailable)?;
        self.upgrader_demand_catalog_scans
            .fetch_add(1, Ordering::Relaxed);
        let mut all: Vec<(i64, String)> = Vec::new();
        for (sku, meta) in &catalog.skus {
            if !ELIGIBLE_GAME_CATEGORIES.contains(&meta.category.as_str()) {
                continue;
            }
            if !meta.stackable && unique_authored_bounds(meta).is_err() {
                continue;
            }
            all.push((meta.seed_price_cents.max(0), sku.clone()));
        }
        all.sort_by(|left, right| left.0.cmp(&right.0).then_with(|| left.1.cmp(&right.1)));
        let mut pool = Vec::with_capacity(all.len().min(UPGRADER_DEMAND_POOL_LIMIT));
        if all.len() <= UPGRADER_DEMAND_POOL_LIMIT {
            pool.extend(
                all.into_iter()
                    .map(|(seed_price_cents, sku)| UpgraderDemandCandidate {
                        sku,
                        seed_price_cents,
                    }),
            );
        } else {
            let last = all.len() - 1;
            let denom = UPGRADER_DEMAND_POOL_LIMIT - 1;
            for slot in 0..UPGRADER_DEMAND_POOL_LIMIT {
                let index = if slot == 0 {
                    0
                } else if slot == denom {
                    last
                } else {
                    slot.saturating_mul(last) / denom
                };
                if let Some((seed_price_cents, sku)) = all.get(index) {
                    pool.push(UpgraderDemandCandidate {
                        sku: sku.clone(),
                        seed_price_cents: *seed_price_cents,
                    });
                }
            }
        }
        let pool = Arc::new(pool);
        {
            let mut guard = self
                .upgrader_demand_pool
                .write()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(existing) = guard.as_ref() {
                return Ok(existing.clone());
            }
            *guard = Some(pool.clone());
        }
        self.upgrader_demand_pool_builds
            .fetch_add(1, Ordering::Relaxed);
        Ok(pool)
    }

    /// Number of full-catalog scans performed to build demand target pools.
    #[doc(hidden)]
    #[must_use]
    pub fn upgrader_demand_catalog_scans(&self) -> u64 {
        self.upgrader_demand_catalog_scans.load(Ordering::Relaxed)
    }

    /// Number of demand target pools built for this catalog instance.
    #[doc(hidden)]
    #[must_use]
    pub fn upgrader_demand_pool_builds(&self) -> u64 {
        self.upgrader_demand_pool_builds.load(Ordering::Relaxed)
    }

    /// Current bounded demand target pool length (0 before first build).
    #[doc(hidden)]
    #[must_use]
    pub fn upgrader_demand_pool_len(&self) -> usize {
        self.upgrader_demand_pool
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .map_or(0, |pool| pool.len())
    }

    /// Number of candidate target checks performed by demand planners.
    #[doc(hidden)]
    #[must_use]
    pub fn upgrader_demand_candidate_checks(&self) -> u64 {
        self.upgrader_demand_candidate_checks
            .load(Ordering::Relaxed)
    }

    /// Records one bounded candidate check performed by a demand planner.
    pub(crate) fn note_upgrader_demand_candidate_check(&self) {
        self.upgrader_demand_candidate_checks
            .fetch_add(1, Ordering::Relaxed);
    }

    /// Returns cached exact expected float/pattern premiums in bps as
    /// `(E_float_num, E_float_den, E_pattern_num, E_pattern_den)`.
    ///
    /// Entries are keyed by `(sku, float_premium_max_bps,
    /// pattern_premium_max_bps, total_premium_cap_bps)` and bounded by the
    /// attached catalog SKU count. The cache is transient and never persisted.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] when no catalog index is
    /// attached, and propagates Task 2 valuation errors for unknown SKUs or
    /// vanilla/no-float uniques.
    pub fn cached_expected_premiums_bps_exact(
        &self,
        crafting: &CraftingConfig,
        sku: &str,
    ) -> Result<(i128, i128, i128, i128), WorldError> {
        let (float_cap, pattern_cap, total_cap) = premium_caps(crafting);
        let key = (sku.to_string(), float_cap, pattern_cap, total_cap);
        {
            let cache = self
                .expected_premium_cache
                .read()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(value) = cache.get(&key) {
                return Ok(*value);
            }
        }
        let catalog = self
            .catalog
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_ref()
            .cloned()
            .ok_or(WorldError::GamesUnavailable)?;
        let float = expected_float_premium_bps_exact(&catalog, crafting, sku)?;
        let pattern = expected_pattern_premium_bps_exact(&catalog, crafting, sku)?;
        self.expected_premium_computes
            .fetch_add(1, Ordering::Relaxed);
        let value = (float.0, float.1, pattern.0, pattern.1);
        let max_entries = catalog.skus.len();
        let mut cache = self
            .expected_premium_cache
            .write()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.len() < max_entries && !cache.contains_key(&key) {
            cache.insert(key, value);
        }
        Ok(value)
    }

    /// Number of cached expected-premium entries (diagnostics for bounded
    /// cache tests; the cache is transient and omitted from snapshots).
    #[doc(hidden)]
    #[must_use]
    pub fn expected_premium_cache_len(&self) -> usize {
        self.expected_premium_cache
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }

    /// Number of closed-form expected-premium computations performed by this
    /// shared catalog's bounded cache (diagnostics for cache tests).
    #[doc(hidden)]
    #[must_use]
    pub fn expected_premium_cache_computes(&self) -> u64 {
        self.expected_premium_computes.load(Ordering::Relaxed)
    }

    /// Current 30-game-day season calendar view at `world_time_ms`.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] when no artifact/seasons are
    /// attached.
    pub fn current_season(&self, world_time_ms: i64) -> Result<SeasonInfoView, WorldError> {
        if self.artifact.is_none() || self.seasons.is_empty() {
            return Err(WorldError::GamesUnavailable);
        }
        let day = day_index(world_time_ms);
        let season_number = day / 30;
        let season_count = u64::try_from(self.seasons.len()).unwrap_or(1).max(1);
        let index = season_number % season_count;
        let season = self
            .seasons
            .get(usize::try_from(index).unwrap_or(0))
            .ok_or(WorldError::GamesUnavailable)?;
        let start_day = season_number.saturating_mul(30);
        let started_at_ms = i64::try_from(start_day)
            .unwrap_or(i64::MAX)
            .saturating_mul(DAY_MS);
        let ends_at_ms = started_at_ms.saturating_add(30_i64.saturating_mul(DAY_MS));
        let remaining_ms = ends_at_ms.saturating_sub(world_time_ms).max(0);
        let next_index = (usize::try_from(index).unwrap_or(0) + 1) % self.seasons.len();
        let next_season_id = self
            .seasons
            .get(next_index)
            .map(|season| season.id.clone())
            .ok_or(WorldError::GamesUnavailable)?;
        Ok(SeasonInfoView {
            season_index: u32::try_from(index).unwrap_or(0),
            season_number,
            id: season.id.clone(),
            name: season.name.clone(),
            theme: season.theme.clone(),
            started_at_ms,
            ends_at_ms,
            remaining_ms,
            next_season_id,
            day_index: day,
        })
    }

    /// Derived availability for `case` at the world's current time/events.
    #[must_use]
    pub fn case_availability(&self, world: &World, case: &GameCaseDef) -> CaseAvailability {
        if let Some(season_id) = &case.season_id {
            let season_available = self
                .current_season(world.world_time_ms)
                .is_ok_and(|season| season.id == *season_id);
            if !season_available {
                return CaseAvailability {
                    available: false,
                    reason: Some(CaseUnavailableReason::Season),
                    event_tag: case.event_tag.clone(),
                };
            }
        }
        if let Some(tag) = &case.event_tag {
            let active = if let Some(kind) = tag.strip_prefix("world_event:") {
                !kind.is_empty()
                    && world
                        .world_events
                        .has_active_kind(kind, world.world_time_ms)
            } else if let Some(kind) = tag.strip_prefix("boom:") {
                !kind.is_empty()
                    && world
                        .active_boom_kinds_at(world.world_time_ms)
                        .iter()
                        .any(|active| active == kind)
            } else {
                false
            };
            if !active {
                return CaseAvailability {
                    available: false,
                    reason: Some(CaseUnavailableReason::Event),
                    event_tag: case.event_tag.clone(),
                };
            }
        }
        CaseAvailability {
            available: true,
            reason: None,
            event_tag: case.event_tag.clone(),
        }
    }

    /// Deterministic presentation-only Case of the Day id, stable across
    /// event changes within the same game day.
    #[must_use]
    pub fn case_of_day(&self, world: &World) -> Option<String> {
        if !self.is_available() {
            return None;
        }
        let season = self.current_season(world.world_time_ms).ok()?;
        let candidates: Vec<&GameCaseDef> = self
            .cases
            .iter()
            .filter(|case| {
                case.event_tag.is_none()
                    && (case.season_id.is_none()
                        || case.season_id.as_deref() == Some(season.id.as_str()))
            })
            .collect();
        if candidates.is_empty() {
            return None;
        }
        let len = u64::try_from(candidates.len()).unwrap_or(1).max(1);
        let index = usize::try_from(day_index(world.world_time_ms) % len).unwrap_or(0);
        candidates.get(index).map(|case| case.id.clone())
    }

    fn expected_live_sku_value_cents(&self, world: &World, sku: &str) -> Result<i64, WorldError> {
        let reference =
            world_usable_reference_price_cents(world, sku).ok_or(WorldError::GamesUnavailable)?;
        let meta = world
            .catalog
            .sku(sku)
            .ok_or_else(|| WorldError::InvalidSku(sku.to_string()))?;
        if meta.stackable {
            return Ok(reference);
        }
        let (float_num, float_den, pattern_num, pattern_den) =
            self.cached_expected_premiums_bps_exact(&world.rules.crafting, sku)?;
        expected_intrinsic_value_cents_from_premiums(
            &world.rules.crafting,
            reference,
            (float_num, float_den),
            (pattern_num, pattern_den),
        )
    }

    fn live_drop_values(&self, world: &World, case: &GameCaseDef) -> Result<Vec<i64>, WorldError> {
        let mut values = Vec::with_capacity(case.drop_table.len());
        for entry in &case.drop_table {
            values.push(self.expected_live_sku_value_cents(world, &entry.sku)?);
        }
        Ok(values)
    }

    fn economics_from_values(
        case: &GameCaseDef,
        values: &[i64],
    ) -> Result<GameCaseLiveEconomics, WorldError> {
        if case.price_cents <= 0 {
            return Err(WorldError::InvalidGameRequest(
                "case price must be positive".to_string(),
            ));
        }
        let mut weighted: i128 = 0;
        for (entry, value) in case.drop_table.iter().zip(values) {
            weighted = weighted
                .checked_add(i128::from(entry.probability_bps) * i128::from(*value))
                .ok_or_else(|| {
                    WorldError::InvalidGameRequest("live case EV overflow".to_string())
                })?;
        }
        let live_ev_cents = i64::try_from(weighted / 10_000)
            .map_err(|_| WorldError::InvalidGameRequest("live case EV overflow".to_string()))?;
        let live_rtp_bps = i64::try_from(
            i128::from(live_ev_cents)
                .checked_mul(10_000)
                .ok_or_else(|| {
                    WorldError::InvalidGameRequest("live case RTP overflow".to_string())
                })?
                / i128::from(case.price_cents),
        )
        .map_err(|_| WorldError::InvalidGameRequest("live case RTP overflow".to_string()))?;
        Ok(GameCaseLiveEconomics {
            live_ev_cents,
            live_rtp_bps,
            reference_ev_cents: case.reference_ev_cents,
            reference_rtp_bps: case.computed_rtp_bps,
            price_cents: case.price_cents,
            pricing_source: case.price_basis.clone(),
        })
    }

    /// Live EV/RTP and stored reference economics for `case` at current server
    /// reference prices.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] when any drop SKU lacks a
    /// positive usable world reference price, and valuation errors for invalid
    /// catalog metadata.
    pub fn live_case_economics(
        &self,
        world: &World,
        case: &GameCaseDef,
    ) -> Result<GameCaseLiveEconomics, WorldError> {
        let values = self.live_drop_values(world, case)?;
        Self::economics_from_values(case, &values)
    }

    fn card_from_parts(
        case: &GameCaseDef,
        availability: &CaseAvailability,
        economics: GameCaseLiveEconomics,
    ) -> GameCaseCard {
        GameCaseCard {
            id: case.id.clone(),
            name: case.name.clone(),
            description: case.description.clone(),
            family: case.family,
            rarity: case.rarity,
            pool_type: case.pool_type,
            season_id: case.season_id.clone(),
            event_tag: case.event_tag.clone(),
            price_cents: case.price_cents,
            top_chance_bps: case.top_chance_bps,
            theme: case.theme.clone(),
            tags: case.tags.clone(),
            available: availability.available,
            unavailable_reason: availability.reason,
            reference_ev_cents: economics.reference_ev_cents,
            reference_rtp_bps: economics.reference_rtp_bps,
            live_ev_cents: economics.live_ev_cents,
            live_rtp_bps: economics.live_rtp_bps,
            drop_count: case.drop_table.len(),
            pricing_source: economics.pricing_source,
        }
    }

    /// Builds a case card with availability and live economics.
    ///
    /// # Errors
    ///
    /// Propagates [`Self::live_case_economics`] errors.
    pub fn case_card(&self, world: &World, case: &GameCaseDef) -> Result<GameCaseCard, WorldError> {
        let availability = self.case_availability(world, case);
        let economics = self.live_case_economics(world, case)?;
        Ok(Self::card_from_parts(case, &availability, economics))
    }

    /// Builds full case detail with explicit drop-table values and labels.
    ///
    /// # Errors
    ///
    /// Propagates [`Self::live_case_economics`] errors.
    pub fn case_detail(
        &self,
        world: &World,
        case: &GameCaseDef,
    ) -> Result<GameCaseDetail, WorldError> {
        let availability = self.case_availability(world, case);
        let values = self.live_drop_values(world, case)?;
        let economics = Self::economics_from_values(case, &values)?;
        let card = Self::card_from_parts(case, &availability, economics);
        let mut drop_table = Vec::with_capacity(case.drop_table.len());
        for (entry, value) in case.drop_table.iter().zip(values) {
            let meta = world
                .catalog
                .sku(&entry.sku)
                .ok_or_else(|| WorldError::InvalidSku(entry.sku.clone()))?;
            let name = if meta.display_name.trim().is_empty() {
                world
                    .catalog
                    .base(&meta.base_id)
                    .map_or_default(|base| base.name.clone())
            } else {
                meta.display_name.clone()
            };
            drop_table.push(GameCaseDropView {
                sku: entry.sku.clone(),
                name,
                image: meta.image.clone(),
                category: meta.category.clone(),
                rarity: meta.rarity.clone(),
                stackable: meta.stackable,
                probability_bps: entry.probability_bps,
                is_top_tier: entry.is_top_tier,
                expected_intrinsic_value_cents: value,
                live_intrinsic_value_cents: value,
            });
        }
        Ok(GameCaseDetail { card, drop_table })
    }

    fn season_sort_rank(&self, season_id: Option<&str>) -> u32 {
        season_id
            .and_then(|id| self.season(id))
            .map_or(0, |season| season.order)
    }

    /// Full filtered/sorted cases overview with availability and live EV/RTP.
    ///
    /// # Errors
    ///
    /// Propagates [`Self::current_season`] and [`Self::live_case_economics`]
    /// errors.
    pub fn overview(
        &self,
        world: &World,
        query: &GameCaseQuery,
    ) -> Result<GameCasesOverview, WorldError> {
        let current_season = Some(self.current_season(world.world_time_ms)?);
        let case_of_day = self.case_of_day(world);
        let mut cards = Vec::with_capacity(self.cases.len());
        for case in &self.cases {
            cards.push(self.case_card(world, case)?);
        }
        cards.retain(|card| {
            query.family.is_none_or(|family| card.family == family)
                && query
                    .season_id
                    .as_deref()
                    .is_none_or(|season| card.season_id.as_deref() == Some(season))
                && query
                    .available
                    .is_none_or(|available| card.available == available)
                && query.rarity.is_none_or(|rarity| card.rarity == rarity)
                && query
                    .pool_type
                    .is_none_or(|pool_type| card.pool_type == pool_type)
                && query
                    .event_tag
                    .as_deref()
                    .is_none_or(|tag| card.event_tag.as_deref() == Some(tag))
        });
        cards.sort_by(|left, right| {
            let primary = match query.sort {
                GameCaseSort::Rarity => left.rarity.cmp(&right.rarity),
                GameCaseSort::Price => left.price_cents.cmp(&right.price_cents),
                GameCaseSort::Family => left.family.cmp(&right.family),
                GameCaseSort::Name => left.name.cmp(&right.name),
                GameCaseSort::TopChance => left.top_chance_bps.cmp(&right.top_chance_bps),
                GameCaseSort::Season => self
                    .season_sort_rank(left.season_id.as_deref())
                    .cmp(&self.season_sort_rank(right.season_id.as_deref())),
            };
            let ordered = match query.order {
                SortOrder::Asc => primary,
                SortOrder::Desc => primary.reverse(),
            };
            ordered.then_with(|| left.id.cmp(&right.id))
        });
        Ok(GameCasesOverview {
            available: self.is_available(),
            games_version: self.version().map(str::to_string),
            case_count: self.case_count(),
            current_season,
            case_of_day,
            cases: cards,
            upgrader_rules: UpgraderRulesView::default(),
            battle_rules: BattleRulesView::default(),
        })
    }
}

fn premium_caps(crafting: &CraftingConfig) -> (i64, i64, i64) {
    let float = i64::try_from(crafting.unique_pricing.float_premium_max_bps)
        .unwrap_or(1_000)
        .max(0);
    let pattern = i64::try_from(crafting.unique_pricing.pattern_premium_max_bps)
        .unwrap_or(2_000)
        .max(0);
    let total = i64::try_from(crafting.unique_pricing.total_premium_cap_bps)
        .unwrap_or(8_000)
        .max(0);
    (float, pattern, total)
}

impl World {
    /// Attaches a validated games artifact as the runtime catalog.
    ///
    /// Does not bump the world revision or touch persisted games state.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Domain`] when the artifact fails validation.
    pub fn attach_games_catalog(&mut self, artifact: GamesArtifact) -> Result<(), WorldError> {
        let catalog = GamesCatalog::from_artifact(artifact)?;
        let index = self.catalog.clone();
        catalog.bind_catalog(index);
        self.games_catalog = Arc::new(catalog);
        Ok(())
    }

    /// Attaches an already-built validated shared catalog Arc idempotently.
    ///
    /// Used on bootstrap/operator/admin reset reattachment; does not bump the
    /// world revision or touch persisted games state.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Domain`] if the attached artifact is invalid.
    pub fn attach_games_catalog_arc(
        &mut self,
        catalog: Arc<GamesCatalog>,
    ) -> Result<(), WorldError> {
        if let Some(artifact) = catalog.artifact() {
            validate_games_artifact(artifact)?;
        }
        let index = self.catalog.clone();
        catalog.bind_catalog(index);
        self.games_catalog = catalog;
        Ok(())
    }

    /// Whether the games runtime catalog is available.
    #[must_use]
    pub fn games_available(&self) -> bool {
        self.games_catalog.is_available()
    }

    /// Attached games artifact, if any.
    #[must_use]
    pub fn games_artifact(&self) -> Option<&GamesArtifact> {
        self.games_catalog.artifact()
    }
}
