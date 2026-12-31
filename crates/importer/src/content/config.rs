//! `data/content/config.json` — global rules and economy anchors.
//!
//! The canonical full authoring schema lives in `domain::content::config`
//! ([`domain::content::config::Config`] plus the shared section types). The
//! importer keeps only authoring policy: the deterministic literals in
//! [`config_build`] and the authoring validation (including the `comments` and
//! `units` contract) in `validate::config`.
//!
//! The old importer-facing type names remain as re-export aliases so existing
//! builders/validators/tests keep compiling while referring to the single
//! canonical domain schema. Every alias resolves to the same type as its
//! `domain::content::config::*` counterpart.
//!
//! All values are integers (cents, basis points, micro-units, game
//! milliseconds). Named sections and an optional top-level `comments` map
//! document each block; the engine reads only the typed fields.

use std::collections::BTreeMap;

pub use domain::content::config::{
    ArmoryConfig as ArmoryRules, BoomsConfig as BoomsRules, BotsConfig as BotRules,
    BuybackStepDownConfig as BuybackStepDown, CapitalTierConfig as CapitalTier,
    CategoryCapConfig as CategoryCap, ClockConfig as Clock, Config,
    ContainerCraftConfig as ContainerCraftRules, CraftingConfig as CraftingRules,
    CreditConfig as CreditRules, DifficultyProfile, FeeTier, FvmValuation as FvmRules,
    HouseTreasuryConfig as HouseTreasury, InitialStockConfig as InitialStock, InsuranceConfig,
    IntakeQuotaConfig as IntakeQuota, IntakeStatesConfig as IntakeStates, InterbankConfig,
    LeagueDivisionConfig, LeaguesConfig as LeagueRules, LockerRules, LockerTemplate as LockerDef,
    LocksConfig as Locks, LotHouseConfig as LotHouseRules, MarketConfig as MarketRules,
    MarketMakerConfidencePenalty as MarketMakerConfidencePenaltyRules,
    MarketMakerConfig as MarketMakerRules, PredictionsConfig as PredictionRules,
    PromoConfig as PromoDefaults, ProvenanceConfig as ProvenanceRules,
    QuietDepthConfig as QuietDepth, QuietDeskConfig as QuietDeskRules,
    QuietExposureConfig as ExposureRules, QuietLeakConfig as LeakRules,
    ReferenceValuation as ReferenceValuationRules, RiskCapsConfig as RiskCaps,
    SessionConfig as Session, SimulationConfig, StickerCraftConfig as StickerCraftRules,
    TapeImpactValuation as TapeImpactRules, TradeUpConfig as TradeUpRules,
    UniquePricingConfig as UniquePricingRules, Units, ValuationConfig as ValuationRules,
    VaultConfig as VaultRules, VaultIntakeConfig as VaultIntake,
    VaultPricingConfig as VaultPricing, VenueFeesConfig as FeeRules,
};

mod config_build;
pub use config_build::{build, to_json};
