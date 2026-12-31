//! Canonical `config.json` schema: authoring payload, runtime view and
//! cross-section validation.
//!
//! Section types live in focused submodules and are re-exported here so
//! existing `content::config::*` imports stay stable.
//!
//! # Canonical model (single source of truth)
//!
//! - [`Config`] is the complete **authoring payload** (everything except the
//!   shared `schema_version`/`content_version`/`generated_at` envelope). The
//!   importer's `gen-content` builder serializes it through
//!   `ContentEnvelope<Config>`; the importer keeps authoring policy, plan
//!   validation and the `comments`/`units` checks.
//! - [`GameConfig`] is the runtime view parsed by `domain::content`
//!   (`ContentBundle::config`). Its top-level field order and serde
//!   attributes are frozen because the snapshot `config_fingerprint` hashes
//!   its serialization; it has no `units`/`comments` and ignores unknown
//!   future top-level sections.
//! - Both views embed the same canonical section types (no duplicate structs
//!   in the importer).
//!
//! # `deny_unknown_fields` and defaults
//!
//! Every canonical shared section struct rejects unknown fields
//! (`#[serde(deny_unknown_fields)]`), matching the importer's historical
//! authoring strictness for nested sections. [`GameConfig`] itself keeps no
//! top-level `deny_unknown_fields` so additive top-level sections remain
//! forward-compatible, while authoring [`Config`] requires every top-level
//! field and rejects unknown keys.
//!
//! Existing field/section serde defaults are kept on the canonical section
//! types for runtime backward compatibility with legacy/partial configs and
//! the domain minimal-config fixtures. Authoring `Config` top-level fields are
//! required (no defaults); nested fields that declare a documented serde
//! default fall back to that default when missing, while required nested
//! fields without a default still reject missing values. The importer still
//! enforces all authoring semantic anchors, ranges, cross-section checks and
//! `comments`/`units` policy.
//!
//! # Credit insurance serialization exception
//!
//! Runtime [`CreditConfig`] keeps
//! `#[serde(default, skip_serializing_if = "InsuranceConfig::is_default")]` so
//! default insurance is omitted from runtime snapshots/fingerprints (contract
//! pinned by `credit_insurance` tests). The authoring [`Config`] always emits
//! `credit.insurance` (even when default), matching the committed
//! `data/content/config.json` and byte-identical `gen-content` output; this is
//! implemented with a `serialize_with` proxy that flattens `CreditConfig`'s
//! fields in declaration order (with insurance shadowed to default so the
//! runtime skip omits it) and appends `insurance` last. Deserialization
//! accepts `insurance` present or absent on both models.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::enums::Difficulty;
use crate::error::DomainError;

#[path = "armory_config.rs"]
mod armory_config;
pub use armory_config::ArmoryConfig;

#[path = "bots_config.rs"]
mod bots_config;
pub use bots_config::{BotsConfig, CapitalTierConfig};

#[path = "difficulty_config.rs"]
mod difficulty_config;
pub use difficulty_config::{DifficultyProfile, FeeTier};

#[path = "leagues_config.rs"]
mod leagues_config;
pub use leagues_config::{LeagueDivisionConfig, LeaguesConfig};

#[path = "valuation_config.rs"]
mod valuation_config;
pub use valuation_config::{
    FvmValuation, MarketConfig, ReferenceValuation, TapeImpactValuation, ValuationConfig,
};

#[path = "market_maker_config.rs"]
mod market_maker_config;
pub use market_maker_config::{MarketMakerConfidencePenalty, MarketMakerConfig};

#[path = "simulation_config/mod.rs"]
mod simulation_config;
pub use simulation_config::{
    CALENDAR_VENUE_IDS, DEFAULT_POPULATION_BANDS, MAX_CALENDAR_MULTIPLIER_BPS,
    MAX_CALENDAR_MULTIPLIER_KEYS, SimulationAgentBusinessConfig, SimulationAgentModelsConfig,
    SimulationCalendarConfig, SimulationConfig, SimulationFundamentalsConfig,
    SimulationGameDemandConfig, SimulationInstrumentsConfig, SimulationLiquidityConfig,
    SimulationMarketEventsConfig, SimulationNewsDiffusionConfig, SimulationOrderProfileConfig,
    SimulationPopulationConfig, SimulationRealismConfig, SimulationRfqConfig,
    SimulationRivalryConfig, SimulationScenarioConfig, SimulationSchedulerConfig,
    SimulationStreamConfig, SimulationTelemetryConfig, SimulationVolatilityConfig,
    TRADE_HOLD_PROFILES, default_population_bands,
};

#[path = "world_config.rs"]
mod world_config;
pub use world_config::{
    ClockConfig, FeeRules, LockerRules, LockerTemplate, LocksConfig, RiskCapsConfig, SessionConfig,
};

pub use super::agent::{
    AGENT_ARCHETYPES, AGENT_TEMPLATE_PLACEHOLDERS, AgentIdentityConfig, BANNED_IDENTITY_TOKENS,
    MIN_ARCHETYPE_LABELS, MIN_BIO_TEMPLATES, MIN_FIRST_NAME_PARTS, MIN_NAME_PREFIXES,
    MIN_NAME_SUFFIXES, MIN_SECOND_NAME_PARTS, MIN_TAGLINE_TEMPLATES, MIN_TRAIT_VOCABULARY,
};
pub use super::crafting_config::{
    ContainerCraftConfig, CraftingConfig, StickerCraftConfig, TradeUpConfig, UniquePricingConfig,
};
pub use super::provenance_config::ProvenanceConfig;
pub use super::special_config::{
    CreditConfig, InsuranceConfig, InterbankConfig, PredictionsConfig,
};
pub use super::vault_config::{
    BoomsConfig, BuybackStepDownConfig, CategoryCapConfig, HouseTreasuryConfig, InitialStockConfig,
    IntakeQuotaConfig, IntakeStatesConfig, PromoConfig, VaultConfig, VaultIntakeConfig,
    VaultPricingConfig,
};
pub use super::venue_config::{
    LotHouseConfig, QuietDepthConfig, QuietDeskConfig, QuietExposureConfig, QuietLeakConfig,
    VenueFeesConfig,
};

/// Wraps a config-validation message in [`DomainError::InvalidConfig`].
pub(crate) fn invalid_config(message: impl Into<String>) -> DomainError {
    DomainError::InvalidConfig(message.into())
}

/// Checks a two-element `[min, max]` config range with a positive minimum.
///
/// When `strict` is true, `min` must be strictly below `max`; otherwise equal
/// bounds are accepted.
pub(crate) fn is_valid_range<T>(range: &[T], strict: bool) -> bool
where
    T: Copy + PartialOrd + From<u8>,
{
    match range {
        [min, max] if *min > T::from(0) => {
            if strict {
                *min < *max
            } else {
                *min <= *max
            }
        }
        _ => false,
    }
}

/// Declared units for the authoring config document (`units` section).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Units {
    /// Currency/amount unit (`usd_cents`).
    pub money: String,
    /// Rate unit (`bps`).
    pub rates: String,
    /// Float unit (`micro`).
    pub floats: String,
    /// Duration unit (`game_ms`).
    pub duration: String,
    /// Weight unit (`bps`).
    pub weights: String,
}

/// Full authoring `config.json` payload (everything except the shared
/// `schema_version`/`content_version`/`generated_at` envelope).
///
/// Field order is the committed authoring order, so serializing this payload
/// through the shared content envelope reproduces `data/content/config.json`
/// byte-for-byte. See the module docs for the authoring/runtime view split,
/// `deny_unknown_fields`/defaults decision and the `credit.insurance`
/// serialization exception.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub game: String,
    pub currency: String,
    pub units: Units,
    pub clock: ClockConfig,
    pub session: SessionConfig,
    pub locks: LocksConfig,
    pub market: MarketConfig,
    pub difficulty: BTreeMap<String, DifficultyProfile>,
    pub vault: VaultConfig,
    pub promos: PromoConfig,
    pub booms: BoomsConfig,
    pub quiet_desk: QuietDeskConfig,
    pub lot_house: LotHouseConfig,
    pub armory: ArmoryConfig,
    /// Credit anchors with authoring serialization that always includes
    /// `insurance` (runtime [`CreditConfig`] omits default insurance).
    #[serde(serialize_with = "serialize_authoring_credit")]
    pub credit: CreditConfig,
    pub predictions: PredictionsConfig,
    pub leagues: LeaguesConfig,
    pub provenance: ProvenanceConfig,
    pub lockers: LockerRules,
    pub bots: BotsConfig,
    pub fees: VenueFeesConfig,
    pub risk_caps: RiskCapsConfig,
    pub valuation: ValuationConfig,
    pub market_maker: MarketMakerConfig,
    pub crafting: CraftingConfig,
    pub simulation: SimulationConfig,
    pub comments: BTreeMap<String, String>,
}

/// Serializes the authoring `credit` section with `insurance` always present.
///
/// Flattens [`CreditConfig`] so future field additions cannot drift from the
/// authoring payload, then appends `insurance` last even when it equals the
/// disabled default. The flattened base shadows `insurance` with its default
/// so runtime `skip_serializing_if` omits it from the base and the explicit
/// trailing field is the only `insurance` emitted.
fn serialize_authoring_credit<S>(credit: &CreditConfig, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    #[derive(Serialize)]
    struct AuthoringCredit<'a> {
        #[serde(flatten)]
        base: &'a CreditConfig,
        insurance: &'a InsuranceConfig,
    }

    let mut base = credit.clone();
    base.insurance = InsuranceConfig::default();
    AuthoringCredit {
        base: &base,
        insurance: &credit.insurance,
    }
    .serialize(serializer)
}

/// Top-level `config.json` runtime document (envelope plus Task 4 sections).
///
/// Field order, names, types and serde attributes are frozen because the
/// snapshot `config_fingerprint` hashes its serialization. Unknown top-level
/// sections are ignored for forward compatibility; nested section structs
/// reject unknown fields.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameConfig {
    /// Content schema version; must be `1`.
    pub schema_version: u32,
    /// Semantic content version (for example `1.0.0`).
    pub content_version: String,
    /// RFC 3339 generation timestamp.
    pub generated_at: String,
    /// Game name.
    #[serde(default)]
    pub game: String,
    /// Currency code; always `USD`.
    #[serde(default)]
    pub currency: String,
    /// Clock and speed presets.
    pub clock: ClockConfig,
    /// Session heartbeat and inactivity window.
    pub session: SessionConfig,
    /// Trade lock durations.
    pub locks: LocksConfig,
    /// Per-difficulty starting conditions and multipliers.
    pub difficulty: BTreeMap<String, DifficultyProfile>,
    /// Default locker definitions and limits.
    pub lockers: LockerRules,
    /// Commission rates.
    #[serde(default)]
    pub fees: VenueFeesConfig,
    /// Market order-book anchors (Task 5).
    #[serde(default)]
    pub market: MarketConfig,
    /// Reference price / FVM valuation parameters (Task 5).
    #[serde(default)]
    pub valuation: ValuationConfig,
    /// Deterministic indicative Market Maker anchors (display-only).
    #[serde(default)]
    pub market_maker: MarketMakerConfig,
    /// Risk/limit caps.
    #[serde(default)]
    pub risk_caps: RiskCapsConfig,
    /// VAULT730 pricing, intake and house anchors (Task 6).
    #[serde(default)]
    pub vault: VaultConfig,
    /// Promo defaults (Task 6) and hero campaign anchors (Batch P).
    #[serde(default)]
    pub promos: PromoConfig,
    /// Deterministic category/collection boom scheduler anchors (Batch P).
    #[serde(default)]
    pub booms: BoomsConfig,
    /// Provenance eligibility, premium caps and certification (Task 6).
    #[serde(default)]
    pub provenance: ProvenanceConfig,
    /// Container, trade-up, sticker craft and unique pricing config
    /// (Task 6).
    #[serde(default)]
    pub crafting: CraftingConfig,
    /// Quiet Desk anchors (Task 7).
    #[serde(default)]
    pub quiet_desk: QuietDeskConfig,
    /// Lot House anchors (Task 7).
    #[serde(default)]
    pub lot_house: LotHouseConfig,
    /// Armory Pass, credit and rotation anchors (Task 8).
    #[serde(default)]
    pub armory: ArmoryConfig,
    /// Trader league rules (Task 9).
    #[serde(default)]
    pub leagues: LeaguesConfig,
    /// Bot ecosystem capital tiers and counts (Task 9/11).
    #[serde(default)]
    pub bots: BotsConfig,
    /// Credit / Inventory Lombard anchors (Task 10).
    #[serde(default)]
    pub credit: CreditConfig,
    /// Prediction market anchors (Task 10).
    #[serde(default)]
    pub predictions: PredictionsConfig,
    /// Staged full-simulation configuration contract (T28a; defaults keep the
    /// legacy disabled/staged population until T48/T61).
    #[serde(default)]
    pub simulation: SimulationConfig,
}

impl GameConfig {
    /// Validates the anchors the world depends on.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] when a required anchor is
    /// missing or inconsistent.
    pub fn validate(&self) -> Result<(), DomainError> {
        if self.schema_version != 1 {
            return Err(invalid_config(format!(
                "unsupported content schema version {}",
                self.schema_version
            )));
        }
        self.clock.validate()?;
        self.session.validate()?;
        self.market.validate()?;
        self.valuation.validate()?;
        self.market_maker.validate()?;
        difficulty_config::validate_profiles(&self.difficulty)?;
        self.vault.validate()?;
        self.provenance.validate()?;
        self.crafting.validate()?;
        self.promos.validate()?;
        self.booms.validate()?;
        self.armory.validate()?;
        self.credit.validate()?;
        self.simulation.validate()?;
        // T38 trade-hold profile consistency: the default `game_30m` profile
        // must match the legacy purchase lock duration; the realism profile
        // must be explicitly longer (validated above).
        let order_profile = &self.simulation.order_profile;
        if order_profile.trade_hold_profile == "game_30m"
            && order_profile.trade_hold_ms != self.locks.purchase_lock_ms
        {
            return Err(invalid_config(
                "simulation.order_profile.trade_hold_ms must equal locks.purchase_lock_ms for trade_hold_profile `game_30m`",
            ));
        }
        if order_profile.trade_hold_profile == "realism_7d"
            && order_profile.realism_trade_hold_ms <= self.locks.purchase_lock_ms
        {
            return Err(invalid_config(
                "simulation.order_profile.realism_trade_hold_ms must exceed locks.purchase_lock_ms for trade_hold_profile `realism_7d`",
            ));
        }
        // T55 league season narrative bounds and calendar seasons share one
        // game-day timeline; keep the configurable season lengths aligned.
        let league_season_days = u64::from(self.leagues.season_weeks.max(1)) * 7;
        if u64::from(self.simulation.calendar.season_days) != league_season_days
            || self.leagues.season_weeks == 0
        {
            return Err(invalid_config(
                "simulation.calendar.season_days must equal leagues.season_weeks * 7",
            ));
        }
        Ok(())
    }

    /// Returns the profile for `difficulty`, falling back to a validation
    /// error if the config was loaded without calling [`Self::validate`].
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::InvalidConfig`] when the key is absent.
    pub fn difficulty_profile(
        &self,
        difficulty: Difficulty,
    ) -> Result<&DifficultyProfile, DomainError> {
        self.difficulty
            .get(difficulty.as_str())
            .ok_or_else(|| invalid_config(format!("difficulty `{difficulty}` missing from config")))
    }

    /// Allowed online speeds.
    #[must_use]
    pub fn speed_presets(&self) -> &[u64] {
        &self.clock.speed_presets
    }

    /// Whether `speed` is an allowed preset.
    #[must_use]
    pub fn is_allowed_speed(&self, speed: u64) -> bool {
        self.clock.speed_presets.contains(&speed)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::{
        ArmoryConfig, BoomsConfig, BotsConfig, ClockConfig, CraftingConfig, CreditConfig,
        GameConfig, LeaguesConfig, MarketConfig, PromoConfig, ProvenanceConfig, RiskCapsConfig,
        SessionConfig, SimulationConfig, ValuationConfig,
    };
    use crate::error::DomainError;

    fn difficulty_json(name: &str) -> Value {
        json!({
            "name": name,
            "description": "Test difficulty",
            "starting_market_cents": 100_000,
            "starting_vault_cents": 100_000,
            "seller_fee_tiers": [{"below_gross_cents": null, "rate_bps": 300}],
            "vault_base_markup_bps": 1_000,
            "vault_base_buyback_margin_bps": 1_200,
            "bot_activity_multiplier_micro": 1_000_000,
            "volatility_multiplier_micro": 1_000_000,
            "event_frequency_multiplier_micro": 1_000_000,
            "promo_discount_range_bps": [3_000, 5_000],
            "promo_stock_multiplier_micro": 1_500_000,
            "quest_cash_reward_multiplier_micro": 1_250_000,
            "trust_threshold_multiplier_micro": 1_000_000,
            "intake_capacity_multiplier_micro": 1_000_000
        })
    }

    fn minimal_config() -> GameConfig {
        let value = json!({
            "schema_version": 1,
            "content_version": "test",
            "generated_at": "2026-01-01T00:00:00Z",
            "clock": {"tick_ms": 300_000, "speed_presets": [1, 5]},
            "session": {"heartbeat_seconds": 10, "inactive_end_seconds": 30},
            "locks": {
                "purchase_lock_ms": 1_800_000,
                "reward_lock_ms": 21_600_000,
                "offer_expiry_ms": 43_200_000,
                "trade_lock_multiplier_default_bps": 10_000
            },
            "difficulty": {
                "casual": difficulty_json("Casual"),
                "standard": difficulty_json("Standard"),
                "hardcore": difficulty_json("Hardcore")
            },
            "lockers": {
                "default_lockers": [],
                "max_lockers": 8,
                "max_auto_file_rules": 4
            },
            "vault": {
                "min_buyback_margin_bps": 300,
                "pricing": {},
                "intake": {
                    "k_soft_bps": 13_000,
                    "k_hard_bps": 20_000,
                    "states": {"resume_threshold_bps": 8_000}
                },
                "house": {}
            }
        });
        serde_json::from_value(value).expect("minimal config")
    }

    fn assert_invalid(config: &GameConfig, expected: &str) {
        assert_eq!(
            config.validate().expect_err("config should be invalid"),
            DomainError::InvalidConfig(expected.to_string())
        );
    }

    #[test]
    fn minimal_config_uses_section_defaults_and_validates() {
        let config = minimal_config();
        assert!(config.validate().is_ok());
        assert_eq!(config.clock.offline_catchup_speed, 1);
        assert_eq!(
            config.session,
            SessionConfig {
                heartbeat_seconds: 10,
                inactive_end_seconds: 30,
            }
        );
        assert_eq!(config.market, MarketConfig::default());
        assert_eq!(config.valuation, ValuationConfig::default());
        assert_eq!(
            config.market_maker,
            crate::content::config::MarketMakerConfig::default()
        );
        assert_eq!(config.risk_caps, RiskCapsConfig::default());
        assert_eq!(config.vault.min_buyback_margin_bps, 300);
        assert_eq!(config.vault.intake.k_soft_bps, 13_000);
        assert_eq!(config.promos, PromoConfig::default());
        assert_eq!(config.booms, BoomsConfig::default());
        assert_eq!(config.provenance, ProvenanceConfig::default());
        assert_eq!(config.crafting, CraftingConfig::default());
        assert_eq!(config.armory, ArmoryConfig::default());
        assert_eq!(config.leagues, LeaguesConfig::default());
        assert_eq!(config.bots, BotsConfig::default());
        assert_eq!(config.simulation, SimulationConfig::default());
        assert_eq!(
            config.clock,
            ClockConfig {
                tick_ms: 300_000,
                speed_presets: vec![1, 5],
                default_speed: 1,
                offline_catchup_speed: 1,
            }
        );
    }

    #[test]
    fn validate_reports_first_failure_in_original_section_order() {
        let mut config = minimal_config();
        config.schema_version = 2;
        config.clock.tick_ms = 0;
        config.session.heartbeat_seconds = 0;
        config.market.tick_candle_history_ticks = 0;
        config.valuation.reference.min_price_cents = 0;
        config.market_maker.indicative_levels = 0;
        config
            .difficulty
            .get_mut("casual")
            .expect("casual profile")
            .starting_market_cents = -1;
        config.vault.intake.k_soft_bps = 30_000;
        config.provenance.min_fvm_cents = 0;
        config.crafting.containers.max_bulk_open = 0;
        config.promos.max_concurrent = 0;
        config.booms.cadence_ms = 0;
        config.armory.pass_price_cents = 0;

        assert_invalid(&config, "unsupported content schema version 2");
        config.schema_version = 1;
        assert_invalid(&config, "clock.tick_ms must be positive");
        config.clock.tick_ms = 300_000;
        assert_invalid(&config, "session.heartbeat_seconds must be positive");
        config.session.heartbeat_seconds = 10;
        assert_invalid(&config, "invalid market configuration anchors");
        config.market.tick_candle_history_ticks = 500;
        assert_invalid(&config, "valuation minimum prices must be positive");
        config.valuation.reference.min_price_cents = 1;
        assert_invalid(
            &config,
            "market_maker.indicative_levels must be between 1 and 5",
        );
        config.market_maker.indicative_levels = 3;
        assert_invalid(
            &config,
            "difficulty `casual` has negative starting balances",
        );
        config
            .difficulty
            .get_mut("casual")
            .expect("casual profile")
            .starting_market_cents = 100_000;
        assert_invalid(&config, "vault intake k_soft_bps must be below k_hard_bps");
        config.vault.intake.k_soft_bps = 13_000;
        assert_invalid(&config, "invalid Task 6 provenance/crafting anchors");
        config.provenance.min_fvm_cents = 5_000;
        assert_invalid(&config, "invalid Task 6 provenance/crafting anchors");
        config.crafting.containers.max_bulk_open = 500;
        assert_invalid(&config, "invalid promo/campaign configuration anchors");
        config.promos.max_concurrent = 32;
        assert_invalid(&config, "invalid booms configuration anchors");
        config.booms.cadence_ms = 21_600_000;
        assert_invalid(&config, "invalid armory configuration anchors");
        config.armory.pass_price_cents = 999;
        assert!(config.validate().is_ok());
        config.simulation.liquidity.min_desks_per_sku = 1;
        assert_invalid(
            &config,
            "simulation.liquidity.min_desks_per_sku must be at least 2 and <= desk_shards",
        );
    }

    #[test]
    fn authoring_credit_serializes_insurance_last_without_drift_or_duplication() {
        #[derive(serde::Serialize)]
        struct CreditHolder<'a> {
            #[serde(serialize_with = "super::serialize_authoring_credit")]
            credit: &'a CreditConfig,
        }

        let assert_authoring_shape = |credit: &CreditConfig| {
            let json = serde_json::to_string(&CreditHolder { credit })
                .expect("serialize authoring credit");
            let insurance =
                serde_json::to_string(&credit.insurance).expect("serialize credit insurance");
            let mut suffix = format!("\"insurance\":{insurance}");
            suffix.push('}');
            suffix.push('}');
            assert!(
                json.ends_with(&suffix),
                "insurance must be the final authoring field: {json}"
            );
            assert_eq!(
                json.matches("\"insurance\"").count(),
                1,
                "insurance must appear exactly once: {json}"
            );
            let value: Value = serde_json::from_str(&json).expect("parse authoring credit");
            let parsed: CreditConfig =
                serde_json::from_value(value["credit"].clone()).expect("roundtrip credit");
            assert_eq!(&parsed, credit);
        };

        let default_credit = CreditConfig::default();
        assert_authoring_shape(&default_credit);
        let runtime_default =
            serde_json::to_string(&default_credit).expect("serialize runtime default credit");
        assert!(
            !runtime_default.contains("\"insurance\""),
            "runtime default credit must omit insurance: {runtime_default}"
        );

        let non_default = CreditConfig {
            max_ltv_bps: 4_900,
            insurance: super::InsuranceConfig {
                enabled: true,
                min_coverage_cents: 2_000,
                ..Default::default()
            },
            ..Default::default()
        };
        assert_authoring_shape(&non_default);
        let runtime_non_default =
            serde_json::to_string(&non_default).expect("serialize runtime credit");
        assert!(
            runtime_non_default.contains("\"insurance\""),
            "runtime non-default insurance must stay serialized: {runtime_non_default}"
        );
    }
}
