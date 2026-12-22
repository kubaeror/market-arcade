//! World configuration types and initialization from catalog/content/config.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use domain::DomainError;
use domain::catalog::Catalog;
use domain::content::ContentBundle;
use domain::content::config::{
    ArmoryConfig, BoomsConfig, BotsConfig, CraftingConfig, CreditConfig, DifficultyProfile,
    FeeTier, GameConfig, LeaguesConfig, LockerRules, LotHouseConfig, MarketConfig,
    PredictionsConfig, PromoConfig, ProvenanceConfig, QuietDeskConfig, ValuationConfig,
    VaultConfig, VenueFeesConfig,
};
use domain::enums::Difficulty;
use domain::rng::RngState;

use crate::catalog_index::CatalogIndex;
use crate::contacts::build_contact_definitions;
use crate::error::WorldError;
use crate::exchange::{ExchangeState, OtcState};
use crate::inventory::InventoryState;
use crate::lots::LotsState;
use crate::market::MarketState;
use crate::mib::MibState;
use crate::quiet::QuietState;
use crate::subsystems::{
    BotsState, CreditState, LeaguesState, OfficeState, PredictionsState, ProgressionState,
    VaultState, WorldEventsState,
};
use crate::tape::TapeState;
use crate::venues::VenueAccountsState;
use crate::wanted::WantedState;

use super::{DEFAULT_MAX_PROFILES, WORLD_SCHEMA_VERSION, World};

/// Snapshot of the config anchors the world needs at runtime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldRules {
    /// Tick length in game milliseconds.
    pub tick_ms: i64,
    /// Allowed online speed multipliers.
    pub speed_presets: Vec<u64>,
    /// Speed used when a session starts.
    pub default_speed: u64,
    /// Offline catch-up speed (always 1).
    pub offline_catchup_speed: u64,
    /// Expected heartbeat interval in real seconds.
    pub heartbeat_seconds: u64,
    /// Inactivity window before a session is ended, in real seconds.
    pub inactive_end_seconds: u64,
    /// Purchase lock duration in game milliseconds.
    pub purchase_lock_ms: u64,
    /// Reward/container/trade-up/armory lock duration in game milliseconds.
    pub reward_lock_ms: u64,
    /// Offer expiry duration in game milliseconds.
    pub offer_expiry_ms: u64,
    /// Default trade lock multiplier in bps.
    pub trade_lock_multiplier_default_bps: u64,
    /// Maximum number of non-retired profiles.
    pub max_profiles: usize,
    /// Per-difficulty anchors keyed by difficulty name.
    pub difficulties: BTreeMap<String, DifficultyAnchors>,
    /// Default locker templates and limits.
    pub lockers: LockerRules,
    /// Seller fee tiers per difficulty key.
    #[serde(default)]
    pub seller_fee_tiers: BTreeMap<String, Vec<FeeTier>>,
    /// Market book/tape/candle anchors.
    #[serde(default)]
    pub market: MarketConfig,
    /// Valuation (reference/FVM/tape impact) parameters.
    #[serde(default)]
    pub valuation: ValuationConfig,
    /// Maximum units per single order.
    #[serde(default = "default_max_order_units")]
    pub max_order_units: u64,
    /// Maximum legs in one basket.
    #[serde(default = "default_max_basket_legs")]
    pub max_basket_legs: u8,
    /// Maximum pending open orders per owner.
    #[serde(default = "default_max_pending_orders")]
    pub max_pending_orders: u64,
    /// VAULT730 pricing/intake/house anchors.
    #[serde(default)]
    pub vault: VaultConfig,
    /// Promo defaults and hero campaign anchors.
    #[serde(default)]
    pub promos: PromoConfig,
    /// Deterministic category/collection boom scheduler anchors.
    #[serde(default)]
    pub booms: BoomsConfig,
    /// Provenance eligibility and certification rules.
    #[serde(default)]
    pub provenance: ProvenanceConfig,
    /// Container/trade-up/sticker/unique-pricing config.
    #[serde(default)]
    pub crafting: CraftingConfig,
    /// Secondary-venue fees (Exchange/Wanted/OTC).
    #[serde(default)]
    pub fees: VenueFeesConfig,
    /// Quiet Desk anchors.
    #[serde(default)]
    pub quiet_desk: QuietDeskConfig,
    /// Lot House anchors.
    #[serde(default)]
    pub lot_house: LotHouseConfig,
    /// Armory Pass, credit and rotation anchors.
    #[serde(default)]
    pub armory: ArmoryConfig,
    /// Trader league rules.
    #[serde(default)]
    pub leagues: LeaguesConfig,
    /// Bot ecosystem capital tiers and counts.
    #[serde(default)]
    pub bots: BotsConfig,
    /// Credit / Inventory Lombard anchors (Task 10).
    #[serde(default)]
    pub credit: CreditConfig,
    /// Prediction market anchors (Task 10).
    #[serde(default)]
    pub predictions: PredictionsConfig,
}

const fn default_max_order_units() -> u64 {
    1_000
}
const fn default_max_basket_legs() -> u8 {
    10
}
const fn default_max_pending_orders() -> u64 {
    200
}

/// Starting balances and multipliers for one difficulty.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DifficultyAnchors {
    /// Starting Market Balance in cents.
    pub starting_market_cents: i64,
    /// Starting Vault Balance in cents.
    pub starting_vault_cents: i64,
    /// Trust threshold multiplier in micro-units.
    pub trust_multiplier_micro: i64,
    /// Quest cash reward multiplier in micro-units.
    pub quest_cash_reward_multiplier_micro: i64,
    /// VAULT730 listing markup over Steam reference in bps.
    #[serde(default = "default_vault_markup")]
    pub vault_base_markup_bps: i64,
    /// VAULT730 buyback margin in bps.
    #[serde(default = "default_vault_margin")]
    pub vault_base_buyback_margin_bps: i64,
    /// Inclusive promo discount range in bps.
    #[serde(default)]
    pub promo_discount_range_bps: Vec<i64>,
    /// Promo stock multiplier in micro-units.
    #[serde(default = "default_one_micro")]
    pub promo_stock_multiplier_micro: i64,
    /// Intake capacity multiplier in micro-units.
    #[serde(default = "default_one_micro")]
    pub intake_capacity_multiplier_micro: i64,
    /// Event frequency multiplier in micro-units.
    #[serde(default = "default_one_micro")]
    pub event_frequency_multiplier_micro: i64,
}

const fn default_vault_markup() -> i64 {
    0
}
const fn default_vault_margin() -> i64 {
    0
}
const fn default_one_micro() -> i64 {
    1_000_000
}

impl DifficultyAnchors {
    fn from_profile(profile: &DifficultyProfile) -> Result<Self, DomainError> {
        let convert = |value: u64, label: &str| {
            i64::try_from(value)
                .map_err(|_| DomainError::InvalidConfig(format!("{label} overflows i64")))
        };
        let mut promo_discount_range_bps =
            Vec::with_capacity(profile.promo_discount_range_bps.len());
        for value in &profile.promo_discount_range_bps {
            promo_discount_range_bps.push(convert(*value, "promo_discount_range_bps")?);
        }
        Ok(Self {
            starting_market_cents: profile.starting_market_cents,
            starting_vault_cents: profile.starting_vault_cents,
            trust_multiplier_micro: convert(
                profile.trust_threshold_multiplier_micro,
                "trust_threshold_multiplier_micro",
            )?,
            quest_cash_reward_multiplier_micro: convert(
                profile.quest_cash_reward_multiplier_micro,
                "quest_cash_reward_multiplier_micro",
            )?,
            vault_base_markup_bps: convert(profile.vault_base_markup_bps, "vault_base_markup_bps")?,
            vault_base_buyback_margin_bps: convert(
                profile.vault_base_buyback_margin_bps,
                "vault_base_buyback_margin_bps",
            )?,
            promo_discount_range_bps,
            promo_stock_multiplier_micro: convert(
                profile.promo_stock_multiplier_micro,
                "promo_stock_multiplier_micro",
            )?,
            intake_capacity_multiplier_micro: convert(
                profile.intake_capacity_multiplier_micro,
                "intake_capacity_multiplier_micro",
            )?,
            event_frequency_multiplier_micro: convert(
                profile.event_frequency_multiplier_micro,
                "event_frequency_multiplier_micro",
            )?,
        })
    }
}

/// Active play session metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActiveSession {
    /// Session id (`s_000001_…`).
    pub id: String,
    /// Profile playing the session.
    pub profile_id: String,
    /// Real UTC start timestamp in milliseconds.
    pub started_at_ms: i64,
    /// Real UTC timestamp of the last heartbeat.
    pub last_heartbeat_ms: i64,
    /// Current online speed multiplier.
    pub speed: u64,
    /// Catch-up placeholder flag (Task 11 fills real catch-up).
    #[serde(default)]
    pub catching_up: bool,
    /// Profile actions recorded during this session.
    #[serde(default)]
    pub action_count: u64,
    /// Last recorded action kind for session diagnostics.
    #[serde(default)]
    pub last_action_kind: Option<String>,
}

/// Summary returned by [`World::advance_online_to`] and friends.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TickSummary {
    /// Number of tick boundaries crossed.
    pub ticks: u64,
    /// Game milliseconds advanced.
    pub game_ms: i64,
    /// World revision after the advance.
    pub revision: u64,
    /// World time after the advance.
    pub world_time_ms: i64,
}

/// Offline catch-up summary returned on session select.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatchupSummary {
    /// Real milliseconds elapsed since the previous clock anchor.
    pub elapsed_real_ms: i64,
    /// Game milliseconds advanced at x1.
    pub game_ms: i64,
    /// Tick boundaries crossed during catch-up.
    pub ticks: u64,
    /// World time after catch-up.
    pub world_time_ms: i64,
}

/// Record of the last offline catch-up stored in the snapshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatchupRecord {
    /// Real milliseconds that had elapsed.
    pub elapsed_real_ms: i64,
    /// Game milliseconds advanced at x1.
    pub game_ms: i64,
    /// Ticks crossed.
    pub ticks: u64,
    /// Real UTC timestamp when the catch-up completed.
    pub completed_at_ms: i64,
    /// World time after catch-up.
    pub world_time_ms: i64,
}

/// Result of selecting a profile session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionStart {
    /// Newly created active session.
    pub session: ActiveSession,
    /// Offline catch-up performed before the session started.
    pub offline: CatchupSummary,
}

/// Result of ending a session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionEnded {
    /// Ended session id.
    pub session_id: String,
    /// Profile that was playing.
    pub profile_id: String,
}

/// Builds a brand-new world from the catalog, content pack and config.
///
/// # Errors
///
/// Returns [`WorldError`] when the config is invalid or the content pack is
/// missing one of the twelve contacts.
#[allow(clippy::too_many_lines)]
pub fn initialize_new_world(
    catalog: &Catalog,
    content: &ContentBundle,
    config: &GameConfig,
    seed: u64,
    now_ms: i64,
) -> Result<World, WorldError> {
    config.validate()?;
    let tick_ms = i64::try_from(config.clock.tick_ms)
        .ok()
        .filter(|tick| *tick > 0)
        .ok_or_else(|| WorldError::Domain(DomainError::InvalidConfig("invalid tick_ms".into())))?;
    let mut difficulties = BTreeMap::new();
    for difficulty in Difficulty::ALL {
        let profile = config.difficulty_profile(difficulty)?;
        difficulties.insert(
            difficulty.as_str().to_string(),
            DifficultyAnchors::from_profile(profile)?,
        );
    }
    let default_speed = if config
        .clock
        .speed_presets
        .contains(&config.clock.default_speed)
    {
        config.clock.default_speed
    } else {
        1
    };
    let seller_fee_tiers = config
        .difficulty
        .iter()
        .map(|(key, profile)| (key.clone(), profile.seller_fee_tiers.clone()))
        .collect();
    let rules = WorldRules {
        tick_ms,
        speed_presets: config.clock.speed_presets.clone(),
        default_speed,
        offline_catchup_speed: config.clock.offline_catchup_speed,
        heartbeat_seconds: config.session.heartbeat_seconds,
        inactive_end_seconds: config.session.inactive_end_seconds,
        purchase_lock_ms: config.locks.purchase_lock_ms,
        reward_lock_ms: config.locks.reward_lock_ms,
        offer_expiry_ms: config.locks.offer_expiry_ms,
        trade_lock_multiplier_default_bps: config.locks.trade_lock_multiplier_default_bps,
        max_profiles: DEFAULT_MAX_PROFILES,
        difficulties,
        lockers: config.lockers.clone(),
        seller_fee_tiers,
        market: config.market.clone(),
        valuation: config.valuation.clone(),
        max_order_units: config.risk_caps.max_order_units.max(1),
        max_basket_legs: config.risk_caps.max_basket_legs.max(1),
        max_pending_orders: config.risk_caps.max_pending_orders.max(1),
        vault: config.vault.clone(),
        promos: config.promos.clone(),
        booms: config.booms.clone(),
        provenance: config.provenance.clone(),
        crafting: config.crafting.clone(),
        fees: config.fees.clone(),
        quiet_desk: config.quiet_desk.clone(),
        lot_house: config.lot_house.clone(),
        armory: config.armory.clone(),
        leagues: config.leagues.clone(),
        bots: config.bots.clone(),
        credit: config.credit.clone(),
        predictions: config.predictions.clone(),
    };
    let contacts = build_contact_definitions(content)?;
    let catalog_index = CatalogIndex::from_catalog(catalog);
    let mut world = World {
        schema_version: WORLD_SCHEMA_VERSION,
        revision: 1,
        seed,
        rng: RngState::new(seed),
        created_at_ms: now_ms,
        world_time_ms: now_ms,
        last_clock_real_ms: now_ms,
        rules,
        catalog_version: catalog.catalog_version.clone(),
        catalog_schema_version: catalog.schema_version,
        content_version: content.content_version.clone(),
        profiles: Vec::new(),
        next_profile_serial: 1,
        next_session_serial: 1,
        active_session: None,
        speed: 1,
        session_ended_at_ms: None,
        last_catchup: None,
        ledger: Vec::new(),
        next_ledger_id: 1,
        codes: BTreeMap::new(),
        contacts,
        ticks_processed: 0,
        bots: BotsState::default(),
        market: MarketState::from_catalog(catalog),
        vault: VaultState::default(),
        tape: TapeState::default(),
        inventory: InventoryState::default(),
        mib: MibState::default(),
        active_trade_lock_multiplier_bps: None,
        exchange: ExchangeState::default(),
        otc: OtcState::default(),
        wanted: WantedState::default(),
        quiet: QuietState::default(),
        lots: LotsState::default(),
        venue_accounts: VenueAccountsState::default(),
        progression: ProgressionState::default(),
        world_events: WorldEventsState::default(),
        leagues: LeaguesState::default(),
        predictions: PredictionsState::default(),
        credit: CreditState::default(),
        office: OfficeState::default(),
        trade_journal: crate::trade_journal::TradeJournalState::default(),
        idempotency: crate::idempotency::IdempotencyState::default(),
        offline_reports: BTreeMap::new(),
        catchup_progress: None,
        last_watchlist_tick: None,
        trade_lock_notified: std::collections::BTreeSet::new(),
        catalog: Arc::new(catalog_index),
        suppress_progression_mib: false,
        seed_only: false,
    };
    crate::vault::seed::seed_initial_vault(&mut world, catalog)?;
    crate::exchange::seed_secondary_venues(&mut world)?;
    crate::exchange::seed::ensure_partner_bot_assortment(&mut world)?;
    world.ensure_quiet_books();
    world.ensure_quiet_indications();
    world.hydrate_progression(content);
    world.hydrate_world_content(content);
    Ok(world)
}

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
    /// Hydrates market/valuation anchors missing from a legacy snapshot
    /// (for example a Task 4 snapshot whose `market` and `tape` fields were
    /// empty placeholders) using the catalog and current config. Existing
    /// state is never overwritten.
    /// # Errors
    ///
    /// Returns seed/inventory errors if deterministic hydration seeding fails.
    #[allow(clippy::too_many_lines)]
    pub fn hydrate_legacy_market(
        &mut self,
        catalog: &Catalog,
        config: &GameConfig,
    ) -> Result<(), crate::error::WorldError> {
        if self.market.seeds.is_empty() {
            self.market.seeds = MarketState::from_catalog(catalog).seeds;
        }
        if self.rules.seller_fee_tiers.is_empty() {
            self.rules.seller_fee_tiers = config
                .difficulty
                .iter()
                .map(|(key, profile)| (key.clone(), profile.seller_fee_tiers.clone()))
                .collect();
        }
        if self.rules.market == MarketConfig::default() {
            self.rules.market = config.market.clone();
        }
        if self.rules.valuation == ValuationConfig::default() {
            self.rules.valuation = config.valuation.clone();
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
        if self.rules.credit == CreditConfig::default() {
            self.rules.credit = config.credit.clone();
        }
        if self.rules.predictions == PredictionsConfig::default() {
            self.rules.predictions = config.predictions.clone();
        }
        // Snapshots persist the compact CatalogIndex. When the server's catalog
        // has grown (e.g. the expanded 4,108-SKU catalog), rebuild the derived
        // index and add missing market seeds so legacy worlds can read/quote new
        // SKUs instead of returning `sku_not_found`. Existing market state and
        // prices are preserved; the content-keyed Trade Desk backfill below
        // adds missing positions while keeping existing unique showcases.
        let catalog_changed = self.catalog.skus.len() != catalog.skus.len()
            || self.catalog.bases.len() != catalog.base_items.len()
            || catalog
                .skus
                .iter()
                .any(|sku| !self.catalog.skus.contains_key(&sku.id))
            || catalog
                .base_items
                .iter()
                .any(|base| !self.catalog.bases.contains_key(&base.id));
        if catalog_changed || self.catalog.skus.is_empty() {
            self.catalog = Arc::new(CatalogIndex::from_catalog(catalog));
            self.catalog_version.clone_from(&catalog.catalog_version);
            let seed_meta = MarketState::from_catalog(catalog).seeds;
            for (sku, seed) in seed_meta {
                self.market.seeds.entry(sku).or_insert(seed);
            }
            self.venue_accounts.trade_desk_assortment_seeded = false;
        }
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
        if !self.vault.seeded {
            crate::vault::seed::seed_initial_vault(self, catalog)?;
        }
        crate::exchange::seed::seed_secondary_venues(self)?;
        crate::exchange::seed::ensure_trade_desk_assortment(self)?;
        crate::exchange::seed::ensure_partner_bot_assortment(self)?;
        self.seed_expired_trade_lock_notifications();
        self.ensure_quiet_books();
        self.ensure_quiet_indications();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::DifficultyAnchors;
    use domain::DomainError;
    use domain::content::config::DifficultyProfile;

    fn profile_with(huge_trust: bool) -> DifficultyProfile {
        DifficultyProfile {
            name: "Test".to_string(),
            description: "Test".to_string(),
            starting_market_cents: 1_000,
            starting_vault_cents: 1_000,
            seller_fee_tiers: Vec::new(),
            vault_base_markup_bps: 1_600,
            vault_base_buyback_margin_bps: 1_800,
            bot_activity_multiplier_micro: 1_000_000,
            volatility_multiplier_micro: 1_000_000,
            event_frequency_multiplier_micro: 1_000_000,
            promo_discount_range_bps: vec![1_500, 4_500],
            promo_stock_multiplier_micro: 1_000_000,
            quest_cash_reward_multiplier_micro: 1_000_000,
            trust_threshold_multiplier_micro: if huge_trust { u64::MAX } else { 1_000_000 },
            intake_capacity_multiplier_micro: 1_000_000,
        }
    }

    #[test]
    fn difficulty_anchor_conversion_reports_overflow() {
        let anchors = DifficultyAnchors::from_profile(&profile_with(false)).expect("anchors");
        assert_eq!(anchors.trust_multiplier_micro, 1_000_000);
        let err = DifficultyAnchors::from_profile(&profile_with(true)).unwrap_err();
        assert!(matches!(err, DomainError::InvalidConfig(_)));
    }
}
