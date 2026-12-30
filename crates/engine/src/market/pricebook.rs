//! Deterministic offline `PriceBook` reference application.
//!
//! Runtime servers never fetch market data. They load and validate the
//! optional `data/pricebook.json` artifact at bootstrap and hand it to this
//! pure engine mutation at a world boundary. Mapping is keyed by catalog
//! `market_hash_name` plus the catalog phase (version) when present; only
//! `live_listing` entries with `quantity > 0` provide a reference price,
//! using the live median. `suggested_price_cents` is never treated as a live
//! reference. Missing, illiquid or unavailable rows fall back to the
//! existing catalog heuristic/reference. Every resolved row also records a
//! compact deterministic virtual supply tier derived from its quantity, whose
//! effective baseline stock is further capped by reference price and rarity.

use std::collections::BTreeMap;

use domain::pricebook::{
    ALLOWED_VERSIONS, Availability, PriceBook, PriceBookCoverage, PriceBookSource,
    validate_pricebook,
};
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::market::state::SeedInfo;
use crate::vault::supply::{SUPPLY_TIER_COUNT, SUPPLY_TIER_FORMAT_VERSION, SupplyTier};

/// Age after which an applied `PriceBook` artifact is considered stale in
/// deterministic world game time (7 game days at x1). Shared by the
/// indicative Market Maker confidence check and `/api/market-data/status`.
pub const PRICEBOOK_STALE_AFTER_MS: i64 = 7 * 24 * 60 * 60 * 1_000;

/// Parses an applied `PriceBook` `fetched_at` RFC 3339 timestamp to UTC ms.
#[must_use]
pub fn pricebook_fetched_at_ms(fetched_at: &str) -> Option<i64> {
    domain::pricebook::parse_utc_rfc3339_seconds(fetched_at)
        .and_then(|seconds| seconds.checked_mul(1_000))
}

/// Age of a `PriceBook` fetch timestamp at deterministic `world_time_ms`,
/// clamped to zero when the fetch is in the future of that world time.
#[must_use]
pub fn pricebook_age_ms(fetched_at: &str, world_time_ms: i64) -> Option<i64> {
    pricebook_fetched_at_ms(fetched_at)
        .map(|fetched_ms| world_time_ms.saturating_sub(fetched_ms).max(0))
}

/// Whether a `PriceBook` fetch timestamp is stale at deterministic
/// `world_time_ms` (strictly older than [`PRICEBOOK_STALE_AFTER_MS`]).
#[must_use]
pub fn pricebook_is_stale_at(fetched_at: &str, world_time_ms: i64) -> bool {
    pricebook_age_ms(fetched_at, world_time_ms)
        .is_some_and(|age_ms| age_ms > PRICEBOOK_STALE_AFTER_MS)
}

/// Summary of the `PriceBook` application persisted in the world snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedPriceBook {
    /// `PriceBook` artifact schema version.
    pub schema_version: u32,
    /// `PriceBook` artifact format version (`1.0.0`).
    pub pricebook_version: String,
    /// SHA-256 of the loaded `pricebook.json` bytes.
    pub sha256: String,
    /// RFC 3339 UTC fetch timestamp from the artifact.
    pub fetched_at: String,
    /// Source metadata copied from the artifact (no secrets).
    pub source: PriceBookSource,
    /// Coverage counts embedded in the artifact.
    pub coverage: PriceBookCoverage,
    /// Catalog SKUs considered during application.
    pub catalog_skus: u64,
    /// Catalog SKUs carrying a `market_hash_name`.
    pub mapped_skus: u64,
    /// Catalog SKUs whose composite key resolved to an entry.
    pub resolved_entries: u64,
    /// Catalog SKUs whose live median reference was applied.
    pub applied_live: u64,
    /// Explicit fallback reason counts (heuristic/reference retained).
    pub fallback_counts: PriceBookFallbackCounts,
    /// Supply-tier metadata format version (`0` on legacy snapshots that
    /// predate tier mapping; `1` when mapped supply tiers were persisted).
    #[serde(default)]
    pub supply_tier_format: u32,
    /// Catalog SKUs with persisted supply-tier metadata (count of
    /// `MarketState::supply_tiers` entries).
    #[serde(default)]
    pub supply_tier_mapped: u64,
    /// Per-tier persisted SKU counts indexed by tier number `0..=5`.
    #[serde(default)]
    pub supply_tier_counts: [u64; SUPPLY_TIER_COUNT],
}

/// Fallback reason counters from the last `PriceBook` application.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PriceBookFallbackCounts {
    /// Catalog SKUs without a `market_hash_name`.
    pub missing_market_hash_name: u64,
    /// Catalog SKUs whose `(market_hash_name, version)` row is absent.
    pub missing_entry: u64,
    /// Rows classified `suggested_only` (illiquid; suggested price ignored).
    pub suggested_only: u64,
    /// Rows classified `unavailable` (illiquid; no prices).
    pub unavailable: u64,
    /// Live rows without a usable positive median reference.
    pub invalid_reference: u64,
}

impl PriceBookFallbackCounts {
    /// Total fallback rows retained from existing heuristics/references.
    #[must_use]
    pub const fn total(&self) -> u64 {
        self.missing_market_hash_name
            .saturating_add(self.missing_entry)
            .saturating_add(self.suggested_only)
            .saturating_add(self.unavailable)
            .saturating_add(self.invalid_reference)
    }
}

/// Result of [`crate::world::World::apply_pricebook`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PriceBookApplyOutcome {
    /// The `PriceBook` differed from the world's applied version/hash and was
    /// applied, advancing the world revision.
    Applied {
        /// New world revision.
        revision: u64,
        /// Persisted application summary.
        summary: AppliedPriceBook,
    },
    /// The world already carried the same version/hash; nothing changed.
    Unchanged {
        /// Current world revision.
        revision: u64,
        /// Existing application summary.
        summary: AppliedPriceBook,
    },
}

impl PriceBookApplyOutcome {
    /// Whether a mutation was applied.
    #[must_use]
    pub const fn is_applied(&self) -> bool {
        matches!(self, Self::Applied { .. })
    }

    /// Application summary in either case.
    #[must_use]
    pub const fn summary(&self) -> &AppliedPriceBook {
        match self {
            Self::Applied { summary, .. } | Self::Unchanged { summary, .. } => summary,
        }
    }

    /// World revision after the call.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        match self {
            Self::Applied { revision, .. } | Self::Unchanged { revision, .. } => *revision,
        }
    }
}

impl crate::world::World {
    /// Applies a validated offline [`PriceBook`] as an explicit world
    /// mutation at a safe boundary.
    ///
    /// Only live-listing entries (`quantity > 0`) with a live median update
    /// the effective reference (`market.seeds`, persisted
    /// `market.pricebook_references` and any existing `SkuMarketState`
    /// seed/reference/anchor/FVM). Suggested-only and unavailable rows never
    /// contribute a reference price; they fall back to the catalog heuristic
    /// and are counted in [`AppliedPriceBook::fallback_counts`]. Materialized
    /// states for references removed from a previous artifact return to the
    /// heuristic seed/reference while preserving trades/candles/volume.
    ///
    /// Every resolved catalog SKU (including `quantity == 0` rows) also
    /// receives a compact virtual supply tier in
    /// `MarketState::supply_tiers` (with counts in `AppliedPriceBook`);
    /// unmapped/missing rows clear/revert to deterministic fallback.
    ///
    /// Re-applying the same `pricebook_version` + `sha256` is a deterministic
    /// no-op that does not bump the revision.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::Domain`] when the artifact fails full validation,
    /// [`WorldError::PriceBookBusy`] during a tick or any active/deferred
    /// catch-up, or [`WorldError::Snapshot`] when the catalog index has not
    /// been hydrated.
    pub fn apply_pricebook(
        &mut self,
        book: &PriceBook,
        artifact_sha256: &str,
    ) -> Result<PriceBookApplyOutcome, WorldError> {
        if self.tick_in_progress {
            return Err(WorldError::PriceBookBusy(
                "a world tick is currently in progress".to_string(),
            ));
        }
        if self.catchup_in_progress() {
            return Err(WorldError::PriceBookBusy(
                "world catch-up is still in progress".to_string(),
            ));
        }
        let backup = self.clone();
        match self.apply_pricebook_inner(book, artifact_sha256) {
            Ok(outcome) => Ok(outcome),
            Err(err) => {
                *self = backup;
                Err(err)
            }
        }
    }

    /// Boot-only `PriceBook` application invoked by server bootstrap after
    /// snapshot hydration and validation and **before** restart-recovery
    /// ticks start.
    ///
    /// This bypasses only the `catchup_in_progress()` busy guard so a changed
    /// artifact is installed before any recovered tick runs; results stay
    /// independent of `startup_catchup_max_ticks` and deferred chunking.
    /// Runtime callers must use [`Self::apply_pricebook`].
    ///
    /// # Errors
    ///
    /// Same validation/catalog errors as [`Self::apply_pricebook`] plus
    /// [`WorldError::PriceBookBusy`] when called inside a tick batch.
    pub fn apply_pricebook_at_boot(
        &mut self,
        book: &PriceBook,
        artifact_sha256: &str,
    ) -> Result<PriceBookApplyOutcome, WorldError> {
        if self.tick_in_progress {
            return Err(WorldError::PriceBookBusy(
                "a world tick is currently in progress".to_string(),
            ));
        }
        let backup = self.clone();
        match self.apply_pricebook_inner(book, artifact_sha256) {
            Ok(outcome) => Ok(outcome),
            Err(err) => {
                *self = backup;
                Err(err)
            }
        }
    }

    #[allow(clippy::too_many_lines)]
    fn apply_pricebook_inner(
        &mut self,
        book: &PriceBook,
        artifact_sha256: &str,
    ) -> Result<PriceBookApplyOutcome, WorldError> {
        if artifact_sha256.trim().is_empty() {
            return Err(WorldError::Domain(domain::DomainError::Validation(
                "pricebook artifact hash must not be empty".to_string(),
            )));
        }
        validate_pricebook(book)?;
        if let Some(existing) = &*self.applied_pricebook
            && existing.pricebook_version == book.pricebook_version
            && existing.sha256 == artifact_sha256
            && existing.supply_tier_format == SUPPLY_TIER_FORMAT_VERSION
        {
            return Ok(PriceBookApplyOutcome::Unchanged {
                revision: self.revision,
                summary: existing.clone(),
            });
        }
        if self.catalog.skus.is_empty() {
            return Err(WorldError::Snapshot(
                "pricebook cannot be applied before the catalog index is hydrated".to_string(),
            ));
        }

        let mut references: BTreeMap<String, i64> = BTreeMap::new();
        let mut supply_tiers: BTreeMap<String, SupplyTier> = BTreeMap::new();
        let mut supply_tier_counts = [0_u64; SUPPLY_TIER_COUNT];
        let mut fallback = PriceBookFallbackCounts::default();
        let mut mapped_skus = 0_u64;
        let mut resolved_entries = 0_u64;
        for (sku, meta) in &self.catalog.skus {
            let Some(market_hash_name) = meta.market_hash_name.as_deref() else {
                fallback.missing_market_hash_name =
                    fallback.missing_market_hash_name.saturating_add(1);
                continue;
            };
            mapped_skus = mapped_skus.saturating_add(1);
            let version = meta
                .phase
                .as_deref()
                .filter(|phase| ALLOWED_VERSIONS.contains(phase));
            let Some(entry) = book.entry(market_hash_name, version) else {
                fallback.missing_entry = fallback.missing_entry.saturating_add(1);
                continue;
            };
            resolved_entries = resolved_entries.saturating_add(1);
            let supply_tier = SupplyTier::from_quantity(entry.quantity);
            supply_tiers.insert(sku.clone(), supply_tier);
            let tier_index = usize::from(supply_tier.number());
            if let Some(count) = supply_tier_counts.get_mut(tier_index) {
                *count = count.saturating_add(1);
            }
            match entry.availability {
                Availability::LiveListing => {
                    if entry.quantity > 0
                        && let Some(median) = entry.median_price_cents
                        && (1..=domain::pricebook::MAX_PRICE_CENTS).contains(&median)
                    {
                        references.insert(sku.clone(), median);
                    } else {
                        fallback.invalid_reference = fallback.invalid_reference.saturating_add(1);
                    }
                }
                Availability::SuggestedOnly => {
                    fallback.suggested_only = fallback.suggested_only.saturating_add(1);
                }
                Availability::Unavailable => {
                    fallback.unavailable = fallback.unavailable.saturating_add(1);
                }
            }
        }

        let previous_references = self.market.pricebook_references.clone();
        // Effective reference prices before this artifact is installed, needed
        // to derive old price-aware virtual baselines during reconciliation.
        let old_effective_references: BTreeMap<String, i64> = self
            .market
            .seeds
            .iter()
            .map(|(sku, seed)| (sku.clone(), seed.seed_price_cents.max(1)))
            .collect();

        // Reset derived seeds to catalog heuristics, then overlay applied
        // live references. This keeps hydration/bootstrap idempotent and
        // reverts rows that are no longer live in the new artifact.
        for (sku, meta) in &self.catalog.skus {
            let seed = self
                .market
                .seeds
                .entry(sku.clone())
                .or_insert_with(|| SeedInfo {
                    seed_price_cents: meta.seed_price_cents,
                    liquidity_tier: meta.liquidity_tier.clone(),
                    stackable: meta.stackable,
                    provenance_eligible: meta.provenance_eligible,
                });
            seed.seed_price_cents = meta.seed_price_cents;
        }
        for (sku, price) in &references {
            if let Some(seed) = self.market.seeds.get_mut(sku) {
                seed.seed_price_cents = *price;
            }
        }
        // Previously live references that are no longer live in the new
        // artifact must also leave any materialized SkuMarketState; otherwise
        // quotes would keep preferring the stale reference over the heuristic.
        for sku in previous_references
            .keys()
            .filter(|sku| !references.contains_key(*sku))
        {
            let fallback_seed = self
                .market
                .seeds
                .get(sku)
                .map_or(1, |seed| seed.seed_price_cents.max(1));
            if let Some(state) = self.market.skus.get_mut(sku) {
                state.seed_price_cents = fallback_seed;
                state.reference_price_cents = fallback_seed;
                state.reference_anchor_cents = fallback_seed;
                state.fvm_cents = fallback_seed;
                state.fvm_tick_start_cents = fallback_seed;
            }
        }
        for (sku, price) in &references {
            if let Some(state) = self.market.skus.get_mut(sku) {
                state.seed_price_cents = *price;
                state.reference_price_cents = *price;
                state.reference_anchor_cents = *price;
                state.fvm_cents = *price;
                state.fvm_tick_start_cents = *price;
            }
        }
        self.market.pricebook_references = references;
        let old_supply_tiers =
            std::mem::replace(&mut self.market.supply_tiers, supply_tiers.into());
        self.catalog.invalidate_vault_virtual_baseline();
        if self.vault_virtual_stock_enabled() {
            // Virtual stock/target derivation changed with the tier map;
            // reconcile stock overrides/sold slots, resync materialized
            // targets/intake states and recompute aggregate category states
            // deterministically so quotes and guards immediately reflect the
            // applied artifact.
            self.reconcile_virtual_supply_after_pricebook_apply(
                &old_supply_tiers,
                &old_effective_references,
            )?;
            let statuses = self.vault_all_category_statuses();
            self.vault.category_states = statuses
                .into_iter()
                .map(|(category, status)| (category, status.state))
                .collect();
        }

        let summary = AppliedPriceBook {
            schema_version: book.schema_version,
            pricebook_version: book.pricebook_version.clone(),
            sha256: artifact_sha256.to_string(),
            fetched_at: book.fetched_at.clone(),
            source: book.source.clone(),
            coverage: book.coverage,
            catalog_skus: u64::try_from(self.catalog.skus.len()).unwrap_or(u64::MAX),
            mapped_skus,
            resolved_entries,
            applied_live: u64::try_from(self.market.pricebook_references.len()).unwrap_or(u64::MAX),
            fallback_counts: fallback,
            supply_tier_format: SUPPLY_TIER_FORMAT_VERSION,
            supply_tier_mapped: u64::try_from(self.market.supply_tiers.len()).unwrap_or(u64::MAX),
            supply_tier_counts,
        };
        self.applied_pricebook.replace(Some(summary.clone()));
        self.on_market_maker_pricebook_applied();
        self.refresh_armory_offer_cache();
        self.revision = self.revision.saturating_add(1);
        Ok(PriceBookApplyOutcome::Applied {
            revision: self.revision,
            summary,
        })
    }
}
