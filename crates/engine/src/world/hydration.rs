//! Per-subsystem snapshot hydration.
//!
//! Older snapshots may omit newer fields (serde defaults), carry placeholder
//! subsystem state, or have been created against an older catalog/content
//! pack. Hydration is split by subsystem so each step is deterministic,
//! idempotent and preserves existing actor/market state; derived catalog and
//! market seed maps are always rebuilt from the loaded data.
//!
//! 1. [`World::hydrate_rules_from_config`] fills missing snapshot-tuned rules
//!    and rebuilds market seeds from the loaded catalog.
//! 2. [`World::hydrate_catalog_state`] synchronizes the compact catalog index,
//!    display metadata, structural-change detection and difficulty anchors.
//! 3. [`World::hydrate_seeded_venues`] seeds VAULT730, Exchange/Wanted/OTC
//!    venues, Quiet Desk books/indications and lock notifications.
//! 4. [`World::hydrate_progression`] and [`World::hydrate_world_content`]
//!    populate progression, events, predictions, office and league content
//!    from the loaded content pack.
//!
//! [`World::hydrate_loaded_snapshot`] runs the exact legacy load order used by
//! server bootstrap and does not bump the persisted world revision.

use std::sync::Arc;

use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::content::config::{
    ArmoryConfig, BoomsConfig, BotsConfig, CraftingConfig, CreditConfig, GameConfig, LeaguesConfig,
    LotHouseConfig, MarketMakerConfig, PredictionsConfig, PromoConfig, ProvenanceConfig,
    QuietDeskConfig, ValuationConfig, VaultConfig, VenueFeesConfig,
};
use domain::enums::Difficulty;

use crate::error::WorldError;

use super::World;

fn is_legacy_default_promo_config(promos: &PromoConfig) -> bool {
    let defaults = PromoConfig::default();
    promos.max_concurrent == 6
        && promos.max_clearance_concurrent == defaults.max_clearance_concurrent
        && promos.duration_range_ms == [3_600_000, 259_200_000]
        && promos.stock_limit_range == [5, 200]
        && promos.min_discount_bps == 1_000
        && promos.max_discount_bps == defaults.max_discount_bps
        && promos.clearance_discount_bps == 2_500
        && promos.hero_min_active == defaults.hero_min_active
        && promos.hero_target_active == defaults.hero_target_active
        && promos.max_hero_campaigns == defaults.max_hero_campaigns
        && promos.featured_skus_range == defaults.featured_skus_range
        && promos.campaign_duration_range_ms == defaults.campaign_duration_range_ms
        && promos.campaign_restock_unique_target == defaults.campaign_restock_unique_target
        && promos.campaign_restock_stackable_target == defaults.campaign_restock_stackable_target
        && promos.upcoming_campaigns == defaults.upcoming_campaigns
        && promos.promo_overhang_ms == defaults.promo_overhang_ms
}

impl World {
    /// Hydrates a loaded snapshot across all subsystems in the deterministic
    /// legacy-compatible order.
    ///
    /// # Errors
    ///
    /// Returns seed/inventory errors if deterministic hydration seeding fails.
    pub fn hydrate_loaded_snapshot(
        &mut self,
        catalog: &Catalog,
        content: &ContentBundle,
    ) -> Result<(), WorldError> {
        self.hydrate_legacy_market(catalog, &content.config)?;
        self.hydrate_progression(content);
        self.hydrate_world_content(content);
        self.refresh_armory_offer_cache();
        Ok(())
    }

    /// Hydrates market/valuation anchors missing from a legacy snapshot
    /// (for example a Task 4 snapshot whose `market` and `tape` fields were
    /// empty placeholders) using the catalog and current config. Existing
    /// actor/market state is never overwritten; derived catalog/seed maps are
    /// rebuilt.
    ///
    /// # Errors
    ///
    /// Returns seed/inventory errors if deterministic hydration seeding fails.
    pub fn hydrate_legacy_market(
        &mut self,
        catalog: &Catalog,
        config: &GameConfig,
    ) -> Result<(), WorldError> {
        // Capture presence before any venue seeding/backfill can mint new stock
        // through the ledger hooks.
        let ledger_missing = self.supply_ledger.is_empty();
        self.rebuild_market_book_index();
        self.hydrate_rules_from_config(catalog, config);
        let backfill_trade_desk = self.hydrate_catalog_state(catalog, config);
        // Deterministic duplicate-stack consolidation after catalog rebuild.
        self.consolidate_stacks();
        // Deterministic legacy cleanup after the catalog index is rebuilt and
        // before venue seeding so stale non-tradable listings, promos and
        // escrow cannot survive a load (revision-neutral and idempotent).
        let _ = self.sanitize_non_tradable_state();
        // Cleanup may return stack lots; consolidate again before venue
        // seeding so compatible restored lots merge deterministically.
        self.consolidate_stacks();
        self.hydrate_seeded_venues(catalog, backfill_trade_desk)?;
        // Legacy/default snapshots without a persisted ledger rebuild baseline
        // counts from current storage after seeding/backfill. A persisted,
        // non-empty ledger is validated against storage and fails closed on
        // mismatch (no silent drift); T41b wires every remaining flow before
        // mismatch can occur in normal play.
        if ledger_missing {
            self.reconcile_supply_ledger_from_world()?;
        } else {
            self.validate_supply_ledger().map_err(|err| match err {
                WorldError::Snapshot(message) => WorldError::Snapshot(format!(
                    "hydrate supply ledger validation failed: {message}"
                )),
                other => other,
            })?;
        }
        self.hydrate_agent_models();
        self.hydrate_fundamentals();
        self.hydrate_forecasts();
        self.hydrate_instruments()?;
        self.hydrate_agent_realism();
        self.rebuild_agent_indexes();
        self.hydrate_narratives();
        self.hydrate_realism();
        self.hydrate_market_events();
        self.rebuild_liquidity_index();
        self.rebuild_market_book_index();
        Ok(())
    }

    /// Step 1: rebuilds derived market seeds from the loaded catalog and
    /// fills missing config-derived rules without overwriting snapshot-tuned
    /// values.
    fn hydrate_rules_from_config(&mut self, catalog: &Catalog, config: &GameConfig) {
        let derived_market = crate::market::MarketState::from_catalog(catalog);
        self.market.seeds = derived_market.seeds;
        self.market.index_universe = derived_market.index_universe;
        let market = &mut *self.market;
        for (sku, price) in &market.pricebook_references {
            if let Some(seed) = market.seeds.get_mut(sku) {
                seed.seed_price_cents = *price;
            }
        }
        if self.rules.seller_fee_tiers.is_empty() {
            self.rules.seller_fee_tiers = config
                .difficulty
                .iter()
                .map(|(key, profile)| (key.clone(), profile.seller_fee_tiers.clone()))
                .collect();
        }
        if self.rules.market == domain::content::config::MarketConfig::default() {
            self.rules.market = config.market.clone();
        }
        if self.rules.valuation == ValuationConfig::default() {
            self.rules.valuation = config.valuation.clone();
        }
        if self.rules.market_maker == MarketMakerConfig::default() {
            self.rules.market_maker = config.market_maker.clone();
        }
        if self.rules.vault == VaultConfig::default() {
            self.rules.vault = config.vault.clone();
        }
        // Batch P migration: preserve snapshot-tuned rules. Only snapshots
        // still carrying the pre-Batch-P default promos block migrate to the
        // shipped config; booms fill only when the field was missing/default.
        if is_legacy_default_promo_config(&self.rules.promos) {
            self.rules.promos = config.promos.clone();
        }
        if self.rules.booms == BoomsConfig::default() && config.booms != BoomsConfig::default() {
            self.rules.booms = config.booms.clone();
        }
        if self.rules.provenance == ProvenanceConfig::default() {
            self.rules.provenance = config.provenance.clone();
        }
        if self.rules.crafting == CraftingConfig::default() {
            self.rules.crafting = config.crafting.clone();
        }
        if self.rules.fees == VenueFeesConfig::default() {
            self.rules.fees = config.fees.clone();
        }
        if self.rules.quiet_desk == QuietDeskConfig::default() {
            self.rules.quiet_desk = config.quiet_desk.clone();
        }
        if self.rules.lot_house == LotHouseConfig::default() {
            self.rules.lot_house = config.lot_house.clone();
        }
        if self.rules.armory == ArmoryConfig::default() {
            self.rules.armory = config.armory.clone();
        }
        if self.rules.leagues == LeaguesConfig::default() {
            self.rules.leagues = config.leagues.clone();
        }
        if self.rules.bots == BotsConfig::default() {
            self.rules.bots = config.bots.clone();
        }
        if self.rules.simulation == domain::content::config::SimulationConfig::default() {
            self.rules.simulation = config.simulation.clone();
        }
        if self.rules.credit == CreditConfig::default() {
            self.rules.credit = config.credit.clone();
        }
        if self.rules.predictions == PredictionsConfig::default() {
            self.rules.predictions = config.predictions.clone();
        }
    }

    /// Step 2: synchronizes the compact catalog index, display metadata and
    /// per-difficulty anchors with the loaded catalog/config. Returns whether
    /// a safe Trade Desk structural backfill is needed.
    fn hydrate_catalog_state(&mut self, catalog: &Catalog, config: &GameConfig) -> bool {
        // Derived catalog metadata is never persisted; snapshots decode with an
        // empty index and every load rebuilds it unconditionally from the
        // loaded catalog. Existing market state, prices and inventory are
        // preserved.
        //
        // Only structural catalog changes (SKU/base ID sets) trigger a Trade
        // Desk backfill. Metadata-only edits detected via the full fingerprint
        // must not re-seed stock or re-mint sold showcase uniques. Snapshots
        // without a structural signature (legacy metadata or metadata-less)
        // take the safe stackable-only backfill path instead of full reseeding.
        let current_structure = super::snapshot::catalog_structure_fingerprint(catalog);
        let backfill_trade_desk = match self
            .snapshot_meta
            .as_ref()
            .map(|meta| meta.catalog_structure_fingerprint.as_str())
        {
            Some(stored) if !stored.is_empty() => stored != current_structure,
            _ => true,
        };
        self.catalog = Arc::new(crate::catalog_index::CatalogIndex::from_catalog(catalog));
        // Keep the snapshot's semantic catalog version/schema in sync with the
        // loaded catalog even when only metadata/version changed (same SKU set).
        self.catalog_version.clone_from(&catalog.catalog_version);
        self.catalog_schema_version = catalog.schema_version;
        Arc::make_mut(&mut self.catalog).backfill_display_metadata(catalog);
        for difficulty in Difficulty::ALL {
            if let (Some(anchors), Ok(profile)) = (
                self.rules.difficulties.get_mut(difficulty.as_str()),
                config.difficulty_profile(difficulty),
            ) {
                if anchors.vault_base_markup_bps == 0 {
                    anchors.vault_base_markup_bps =
                        i64::try_from(profile.vault_base_markup_bps).unwrap_or(1_600);
                }
                if anchors.vault_base_buyback_margin_bps == 0 {
                    anchors.vault_base_buyback_margin_bps =
                        i64::try_from(profile.vault_base_buyback_margin_bps).unwrap_or(1_800);
                }
                if anchors.promo_discount_range_bps.is_empty() {
                    anchors.promo_discount_range_bps = profile
                        .promo_discount_range_bps
                        .iter()
                        .map(|value| i64::try_from(*value).unwrap_or(1_000))
                        .collect();
                }
                if anchors.promo_stock_multiplier_micro == 0 {
                    anchors.promo_stock_multiplier_micro =
                        i64::try_from(profile.promo_stock_multiplier_micro).unwrap_or(1_000_000);
                }
                if anchors.intake_capacity_multiplier_micro == 0 {
                    anchors.intake_capacity_multiplier_micro =
                        i64::try_from(profile.intake_capacity_multiplier_micro)
                            .unwrap_or(1_000_000);
                }
                if anchors.event_frequency_multiplier_micro == 0 {
                    anchors.event_frequency_multiplier_micro =
                        i64::try_from(profile.event_frequency_multiplier_micro)
                            .unwrap_or(1_000_000);
                }
            }
        }
        backfill_trade_desk
    }

    /// Step 3: deterministic venue seeding and derived book backfills.
    fn hydrate_seeded_venues(
        &mut self,
        catalog: &Catalog,
        backfill_trade_desk: bool,
    ) -> Result<(), WorldError> {
        if !self.vault.seeded {
            crate::vault::seed::seed_initial_vault(self, catalog)?;
        }
        self.hydrate_virtual_sold_units();
        crate::exchange::seed::seed_secondary_venues(self)?;
        if backfill_trade_desk {
            crate::exchange::seed::backfill_trade_desk_assortment(self)?;
        } else {
            crate::exchange::seed::ensure_trade_desk_assortment(self)?;
        }
        crate::exchange::seed::ensure_partner_bot_assortment(self)?;
        self.seed_expired_trade_lock_notifications();
        self.ensure_quiet_books();
        self.ensure_quiet_indications();
        self.hydrate_market_maker()?;
        Ok(())
    }
}
