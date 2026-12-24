//! Resolved runtime games catalog and bounded expected-premium memo cache.
//!
//! The domain artifact remains the immutable source; [`GamesCatalog`] stores
//! deterministic id-sorted indexes for runtime lookup, validates the artifact
//! on construction and lazily caches exact closed-form expected premiums for
//! the attached [`CatalogIndex`]. The cache is transient (`#[serde(skip)]` on
//! the world field) and bounded by the attached catalog's SKU count.

use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use domain::content::config::CraftingConfig;
use domain::games::{GameCaseDef, GamesArtifact, SeasonDef, validate_games_artifact};

use crate::catalog_index::CatalogIndex;
use crate::error::WorldError;
use crate::games::value::{expected_float_premium_bps_exact, expected_pattern_premium_bps_exact};
use crate::world::World;

type PremiumCacheKey = (String, i64, i64, i64);
type PremiumCacheValue = (i128, i128, i128, i128);
type PremiumCache = Arc<RwLock<BTreeMap<PremiumCacheKey, PremiumCacheValue>>>;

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
        }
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
