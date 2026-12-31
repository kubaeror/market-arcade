//! Validation for `data/content/config.json`.

use std::collections::BTreeSet;

use anyhow::{Context, Result, bail};

use crate::content::config::{Config, FeeTier};
use crate::content::{ContentEnvelope, DIFFICULTIES};
use crate::model::Catalog;

use super::common::{check_envelope, check_text, is_safe_id, unique_ids};

/// Validates the config payload against the design anchors and the catalog.
pub(crate) fn validate(catalog: &Catalog, envelope: &ContentEnvelope<Config>) -> Result<()> {
    check_envelope(envelope, "config.json")?;
    let config = &envelope.payload;
    check_text(&config.game, "config.game", 40)?;
    if config.currency != "USD" {
        bail!("config.currency must be USD");
    }
    if config.units.money != "usd_cents"
        || config.units.rates != "bps"
        || config.units.floats != "micro"
        || config.units.duration != "game_ms"
        || config.units.weights != "bps"
    {
        bail!("config.units must declare usd_cents/bps/micro/game_ms/bps");
    }
    check_clock_and_session(config)?;
    check_locks_and_market(config)?;
    check_difficulty(config)?;
    check_vault_and_quiet(config, catalog)?;
    check_promos_and_booms(config)?;
    check_lot_armory_credit_predictions(config, catalog)?;
    check_leagues(config)?;
    check_provenance_lockers(config, catalog)?;
    check_bots_and_risk(config)?;
    check_valuation(config)?;
    check_market_maker(config)?;
    check_crafting(config)?;
    config.credit.interbank.validate()?;
    config.credit.insurance.validate()?;
    config.simulation.validate()?;
    check_cross_section_consistency(config)?;
    for (key, value) in &config.comments {
        if !is_safe_id(key) {
            bail!("config comment key `{key}` is not a safe id");
        }
        check_text(value, "config comment", 400)?;
    }
    Ok(())
}

/// Cross-section checks mirroring `domain::content::config::GameConfig::validate`:
/// the selected trade-hold profile must agree with the purchase lock, and the
/// league season length must agree with the calendar season length.
fn check_cross_section_consistency(config: &Config) -> Result<()> {
    let order_profile = &config.simulation.order_profile;
    if order_profile.trade_hold_profile == "game_30m"
        && order_profile.trade_hold_ms != config.locks.purchase_lock_ms
    {
        bail!(
            "simulation.order_profile.trade_hold_ms must equal locks.purchase_lock_ms for trade_hold_profile `game_30m`"
        );
    }
    if order_profile.trade_hold_profile == "realism_7d"
        && order_profile.realism_trade_hold_ms <= config.locks.purchase_lock_ms
    {
        bail!(
            "simulation.order_profile.realism_trade_hold_ms must exceed locks.purchase_lock_ms for trade_hold_profile `realism_7d`"
        );
    }
    let league_season_days = u64::from(config.leagues.season_weeks.max(1)) * 7;
    if u64::from(config.simulation.calendar.season_days) != league_season_days
        || config.leagues.season_weeks == 0
    {
        bail!("simulation.calendar.season_days must equal leagues.season_weeks * 7");
    }
    Ok(())
}

fn check_clock_and_session(config: &Config) -> Result<()> {
    if config.clock.tick_ms != 300_000 {
        bail!("clock.tick_ms must be 300000 (5 game minutes)");
    }
    if config.clock.speed_presets != [1, 5, 10, 25, 100, 250, 1000] {
        bail!("clock.speed_presets must be [1, 5, 10, 25, 100, 250, 1000]");
    }
    if config.clock.default_speed != 1 || config.clock.offline_catchup_speed != 1 {
        bail!("clock default and offline catch-up speeds must be 1");
    }
    if config.session.heartbeat_seconds != 10 || config.session.inactive_end_seconds != 30 {
        bail!("session heartbeat must be 10 s and inactive end 30 s");
    }
    Ok(())
}

fn check_locks_and_market(config: &Config) -> Result<()> {
    if config.locks.purchase_lock_ms != 1_800_000 {
        bail!("locks.purchase_lock_ms must be 1800000 (30 game minutes)");
    }
    if config.locks.reward_lock_ms != 21_600_000 {
        bail!("locks.reward_lock_ms must be 21600000 (6 game hours)");
    }
    if config.market.ladder_min_steps < 2 || config.market.ladder_max_steps > 10 {
        bail!("ladder steps must stay within 2..=10");
    }
    if config.market.big_print_threshold_cents <= 0
        || config.market.tick_candle_history_ticks == 0
        || config.market.recent_trades_limit == 0
        || config.market.tape_history_entries == 0
        || config.market.iceberg_default_tip_bps == 0
        || config.market.iceberg_default_tip_bps >= 10_000
        || config.market.iceberg_min_tip_qty == 0
    {
        bail!("market history/iceberg anchors must be positive and sane");
    }
    Ok(())
}

fn check_valuation(config: &Config) -> Result<()> {
    let reference = &config.valuation.reference;
    if reference.min_price_cents <= 0
        || reference.daily_drift_max_bps < 0
        || reference.daily_mean_reversion_bps < 0
        || reference.tick_mean_reversion_bps < 0
        || reference.shock_max_bps <= 0
    {
        bail!("valuation.reference anchors are invalid");
    }
    let impact = &config.valuation.tape_impact;
    if impact.base_impact_bps <= 0
        || impact.min_impact_cents <= 0
        || impact.max_print_impact_bps <= 0
        || impact.max_size_ratio_bps <= 0
    {
        bail!("valuation.tape_impact anchors must be positive");
    }
    for tier in ["high", "medium", "low"] {
        if impact.size_reference_units.get(tier).copied().unwrap_or(0) <= 0 {
            bail!("valuation.tape_impact.size_reference_units missing `{tier}`");
        }
        if impact
            .vault_buyback_size_reference_units
            .get(tier)
            .copied()
            .unwrap_or(0)
            <= 0
        {
            bail!("valuation.tape_impact.vault_buyback_size_reference_units missing `{tier}`");
        }
        if config
            .valuation
            .fvm
            .liquidity_weights_bps
            .get(tier)
            .copied()
            .unwrap_or(0)
            > 10_000
        {
            bail!("valuation.fvm liquidity weight for `{tier}` exceeds 10000 bps");
        }
    }
    for venue in crate::content::VENUES {
        if !impact.venue_weights_bps.contains_key(venue) {
            bail!("valuation.tape_impact.venue_weights_bps missing `{venue}`");
        }
    }
    if impact.venue_weights_bps.get("quiet").copied().unwrap_or(0) != 0 {
        bail!("quiet venue weight must be zero (no public prints)");
    }
    let fvm = &config.valuation.fvm;
    if fvm.min_cents <= 0
        || fvm.one_sided_quote_weight_bps < 0
        || fvm.max_quote_deviation_bps <= 0
        || fvm.max_tick_move_bps <= 0
        || fvm.vault_weight_bps < 0
        || fvm.attribute_premium_cap_bps < 0
        || fvm.vault_weight_bps
            + fvm
                .liquidity_weights_bps
                .values()
                .copied()
                .max()
                .unwrap_or(0)
            > 10_000
    {
        bail!("valuation.fvm anchors are invalid");
    }
    Ok(())
}

fn check_difficulty(config: &Config) -> Result<()> {
    for difficulty in DIFFICULTIES {
        let profile = config
            .difficulty
            .get(difficulty)
            .with_context(|| format!("missing difficulty profile `{difficulty}`"))?;
        check_text(&profile.name, "difficulty.name", 40)?;
        check_text(&profile.description, "difficulty.description", 160)?;
        if profile.starting_market_cents != profile.starting_vault_cents {
            bail!("{difficulty} starting balances must be equal across wallets");
        }
        validate_fee_tiers(difficulty, &profile.seller_fee_tiers)?;
        if profile.quest_cash_reward_multiplier_micro == 0
            || profile.trust_threshold_multiplier_micro == 0
        {
            bail!("{difficulty} multipliers must be positive");
        }
    }
    let expected_starting: [(&str, i64); 3] = [
        ("casual", 100_000),
        ("standard", 35_000),
        ("hardcore", 10_000),
    ];
    for (difficulty, cents) in expected_starting {
        if config.difficulty[difficulty].starting_market_cents != cents {
            bail!("{difficulty} starting Market balance must be {cents}");
        }
    }
    Ok(())
}

fn check_vault_and_quiet(config: &Config, catalog: &Catalog) -> Result<()> {
    if config.vault.intake.k_soft_bps >= config.vault.intake.k_hard_bps {
        bail!("k_soft must be below k_hard");
    }
    if config.vault.pricing.buyback_pressure_per_unit_bps
        > config.vault.pricing.buyback_pressure_max_bps
    {
        bail!("vault.pricing buyback pressure per-unit rate exceeds its cap");
    }
    for category in config.vault.intake.category_caps.keys() {
        check_catalog_category(catalog, category)?;
    }
    if config.vault.intake.states.resume_threshold_bps >= 10_000 {
        bail!("resume_threshold_bps must stay below soft_cap (10000)");
    }
    check_quiet_desk(config)
}

fn check_quiet_desk(config: &Config) -> Result<()> {
    if config.quiet_desk.cut_tiers_bps != [400, 350, 300, 250, 200] {
        bail!("quiet_desk.cut_tiers_bps must be [400, 350, 300, 250, 200]");
    }
    for (label, values) in [
        ("cut_tiers_bps", &config.quiet_desk.cut_tiers_bps),
        (
            "buy_premium_range_bps",
            &config.quiet_desk.buy_premium_range_bps,
        ),
        (
            "sell_discount_range_bps",
            &config.quiet_desk.sell_discount_range_bps,
        ),
    ] {
        if values.iter().any(|value| *value < 0) {
            bail!("quiet_desk.{label} entries must be non-negative");
        }
    }
    for (len, label) in [
        (
            config.quiet_desk.depth.max_units_per_sku_per_day.len(),
            "max_units_per_sku_per_day",
        ),
        (
            config.quiet_desk.depth.max_ticket_float_share_bps.len(),
            "max_ticket_float_share_bps",
        ),
        (
            config
                .quiet_desk
                .exposure
                .trust_increment_reduction_bps
                .len(),
            "trust_increment_reduction_bps",
        ),
        (
            config.quiet_desk.leak.trust_chance_reduction_bps.len(),
            "trust_chance_reduction_bps",
        ),
    ] {
        if len != 5 {
            bail!("quiet_desk.{label} must have exactly 5 trust tiers");
        }
    }
    let exposure = &config.quiet_desk.exposure;
    if exposure.cooling_off_threshold <= exposure.resume_threshold
        || exposure.max < exposure.cooling_off_threshold
    {
        bail!("exposure thresholds must satisfy resume < cooling_off <= max");
    }
    for (label, value) in [
        ("max", exposure.max),
        ("cooling_off_threshold", exposure.cooling_off_threshold),
        ("resume_threshold", exposure.resume_threshold),
        ("decay_per_game_day", exposure.decay_per_game_day),
        (
            "base_increment_per_trade",
            exposure.base_increment_per_trade,
        ),
        (
            "counterparty_risk_increment",
            exposure.counterparty_risk_increment,
        ),
    ] {
        if !(0..=255).contains(&value) {
            bail!("quiet_desk.exposure.{label} must be within 0..=255");
        }
    }
    if exposure
        .trust_increment_reduction_bps
        .iter()
        .any(|value| *value < 0)
    {
        bail!("quiet_desk.exposure.trust_increment_reduction_bps entries must be non-negative");
    }
    let leak = &config.quiet_desk.leak;
    if leak.base_chance_bps < 0 || leak.chance_per_exposure_point_bps < 0 {
        bail!("quiet_desk.leak base chance and per-exposure increment must be non-negative");
    }
    if leak
        .trust_chance_reduction_bps
        .iter()
        .any(|value| *value < 0)
    {
        bail!("quiet_desk.leak.trust_chance_reduction_bps entries must be non-negative");
    }
    Ok(())
}

fn check_promos_and_booms(config: &Config) -> Result<()> {
    let promos = &config.promos;
    if promos.max_concurrent == 0
        || promos.max_clearance_concurrent == 0
        || promos.hero_min_active < 3
        || promos.hero_target_active < promos.hero_min_active
        || promos.max_hero_campaigns < promos.hero_target_active
        || promos.max_hero_campaigns > 6
        || promos.min_discount_bps == 0
        || promos.max_discount_bps < promos.min_discount_bps
        || promos.max_discount_bps >= 10_000
        || promos.clearance_discount_bps < promos.min_discount_bps
        || promos.clearance_discount_bps > promos.max_discount_bps
        || promos.duration_range_ms.len() != 2
        || promos.duration_range_ms[0] == 0
        || promos.duration_range_ms[0] >= promos.duration_range_ms[1]
        || promos.campaign_duration_range_ms.len() != 2
        || promos.campaign_duration_range_ms[0] == 0
        || promos.campaign_duration_range_ms[0] >= promos.campaign_duration_range_ms[1]
        || promos.stock_limit_range.len() != 2
        || promos.stock_limit_range[0] == 0
        || promos.stock_limit_range[0] > promos.stock_limit_range[1]
        || promos.featured_skus_range.len() != 2
        || promos.featured_skus_range[0] == 0
        || promos.featured_skus_range[0] > promos.featured_skus_range[1]
        || promos.campaign_restock_unique_target == 0
        || promos.campaign_restock_stackable_target == 0
        || promos.upcoming_campaigns > 2
        || promos.promo_overhang_ms == 0
    {
        bail!("promos configuration anchors are invalid");
    }
    if promos.max_clearance_concurrent >= promos.max_concurrent {
        bail!("promos.max_clearance_concurrent must leave room for hero campaign promos");
    }
    let min_hero_promos = u32::from(promos.hero_min_active)
        .saturating_mul(u32::try_from(promos.featured_skus_range[0]).unwrap_or(u32::MAX));
    if u32::from(promos.max_concurrent) < min_hero_promos {
        bail!("promos.max_concurrent must cover hero_min_active × featured_skus_range minimum");
    }
    let booms = &config.booms;
    if booms.cadence_ms == 0
        || booms.max_active == 0
        || booms.duration_range_ms.len() != 2
        || booms.duration_range_ms[0] == 0
        || booms.duration_range_ms[0] >= booms.duration_range_ms[1]
        || booms.cooldown_ms == 0
        || booms.bust_chance_bps > 10_000
    {
        bail!("booms configuration anchors are invalid");
    }
    Ok(())
}

fn check_lot_armory_credit_predictions(config: &Config, catalog: &Catalog) -> Result<()> {
    if config.lot_house.bundle_commission_bps != 300
        || config.lot_house.auction_listing_fee_cents != 200
        || config.lot_house.auction_seller_commission_bps != 500
    {
        bail!("lot house fees must be bundle 300 bps, listing $2, seller 500 bps");
    }
    if config.lot_house.anti_snipe_window_ms != 300_000
        || config.lot_house.anti_snipe_max_extensions != 6
    {
        bail!("anti-snipe must be a 5 minute window with at most 6 extensions");
    }
    if config.armory.pass_price_cents != 999
        || config.armory.credits_per_pass != 40
        || config.armory.xp_per_credit != 100
        || config.armory.max_active_passes != 5
        || config.armory.rotation_weeks != 4
    {
        bail!(
            "armory anchors must be pass $9.99, 40 credits, 100 XP per credit, max 5 passes, 4-week rotation"
        );
    }
    for key in ["trade", "quest", "contract", "opening", "trade_up", "craft"] {
        if config
            .armory
            .xp_event_caps_per_day
            .get(key)
            .copied()
            .unwrap_or(0)
            == 0
        {
            bail!("armory.xp_event_caps_per_day must define a positive `{key}` cap");
        }
    }
    if config.armory.bot_redemption_limit_per_offer == 0
        || config.armory.bot_redemption_limit_per_rotation == 0
    {
        bail!("armory bot redemption quotas must be positive");
    }
    let armory_cost_range = &config.armory.offer_cost_credits_range;
    if armory_cost_range.len() != 2 || armory_cost_range[0] == 0 {
        bail!("armory offer cost range must be [min, max] with positive min");
    }
    if config.armory.offer_cost_credits_range[0] > config.armory.offer_cost_credits_range[1] {
        bail!("armory offer cost range must be ordered");
    }
    let armory_profile_limits = &config.armory.offer_profile_limit_range;
    if armory_profile_limits.len() != 2 || armory_profile_limits[0] == 0 {
        bail!("armory offer profile limit range must be [min, max] with positive min");
    }
    if config.armory.offer_profile_limit_range[0] > config.armory.offer_profile_limit_range[1] {
        bail!("armory offer profile limit range must be ordered");
    }
    if config.armory.offer_min_fvm_cents <= 0
        || config.armory.offer_max_fvm_cents < config.armory.offer_min_fvm_cents
        || config.armory.offer_target_value_per_credit_cents <= 0
        || config.armory.offer_max_ev_bps_per_pass == 0
        || config.armory.offer_max_ev_bps_per_pass > 10_000
        || config.armory.offer_max_profile_redeemable_fvm_cents < config.armory.offer_max_fvm_cents
    {
        bail!("armory offer pricing bounds are invalid");
    }
    if i128::from(config.armory.offer_max_profile_redeemable_fvm_cents)
        < i128::from(config.armory.offer_max_fvm_cents)
            * i128::from(config.armory.offer_profile_limit_range[0])
    {
        bail!("armory profile-redeemable FVM cap below min profile limit × max offer FVM");
    }
    let armory_max_credits = i128::from(config.armory.offer_cost_credits_range[1]);
    let armory_target = i128::from(config.armory.offer_target_value_per_credit_cents);
    if i128::from(config.armory.offer_max_fvm_cents) > armory_max_credits * armory_target {
        bail!("armory offer max FVM exceeds max credits × target value per credit");
    }
    if i128::from(config.armory.credits_per_pass) * armory_target * 10_000
        > i128::from(config.armory.pass_price_cents)
            * i128::from(config.armory.offer_max_ev_bps_per_pass)
    {
        bail!("armory offer EV budget exceeds pass EV multiple");
    }
    if config.credit.max_ltv_bps != 5_000
        || config.credit.margin_call_ltv_bps != 6_500
        || config.credit.liquidation_ltv_bps != 8_000
        || config.credit.grace_period_ms != 21_600_000
    {
        bail!("credit anchors must be LTV 50/65/80% with a 6 h grace period");
    }
    for category in config.credit.haircut_bps.keys() {
        check_catalog_category(catalog, category)?;
    }
    if config.predictions.fee_bps != 100
        || config.predictions.void_payout_cents != 50
        || config.predictions.price_min_cents != 1
        || config.predictions.price_max_cents != 99
    {
        bail!("prediction anchors must be 100 bps fee, 50c void, 1..99c prices");
    }
    Ok(())
}

fn check_leagues(config: &Config) -> Result<()> {
    let division_ids: Vec<&str> = config
        .leagues
        .divisions
        .iter()
        .map(|division| division.id.as_str())
        .collect();
    let mut seen = unique_ids(division_ids, "league division")?;
    if seen.len() != 6 {
        bail!("config must define exactly six league divisions");
    }
    for expected in [
        "bronze",
        "silver",
        "gold",
        "platinum",
        "diamond",
        "vault_elite",
    ] {
        if !seen.remove(expected) {
            bail!("missing league division `{expected}`");
        }
    }
    let mut orders = BTreeSet::new();
    for division in &config.leagues.divisions {
        if division.order == 0 || !orders.insert(division.order) {
            bail!("league division `{}` has invalid order", division.id);
        }
        if division.order > 255 {
            bail!("league division `{}` order must be <= 255", division.id);
        }
        if !is_safe_id(&division.id) {
            bail!("league division id `{}` is not safe", division.id);
        }
    }
    if config
        .leagues
        .cohort_size_range
        .iter()
        .any(|value| *value > 255)
    {
        bail!("leagues.cohort_size_range entries must be <= 255");
    }
    if config.leagues.inactivity_action_threshold > 255 {
        bail!("leagues.inactivity_action_threshold must be <= 255");
    }
    Ok(())
}

fn check_provenance_lockers(config: &Config, catalog: &Catalog) -> Result<()> {
    for rarity in &config.provenance.eligible_rarities {
        if !catalog.rarities.iter().any(|r| r.id == *rarity) {
            bail!("provenance rarity `{rarity}` does not exist in the catalog");
        }
    }
    if config.provenance.min_fvm_cents <= 0 {
        bail!("provenance.min_fvm_cents must be positive");
    }
    if config.lockers.default_lockers.len() < 4 || config.lockers.max_lockers > 12 {
        bail!("lockers must default to at least 4 and cap at 12");
    }
    if config.lockers.max_lockers > 255 {
        bail!("lockers.max_lockers must be <= 255");
    }
    if config.lockers.max_auto_file_rules > 255 {
        bail!("lockers.max_auto_file_rules must be <= 255");
    }
    if config
        .lockers
        .default_auto_file_rules
        .iter()
        .any(|rule| !rule.is_string())
    {
        bail!("lockers.default_auto_file_rules entries must be strings");
    }
    for locker in &config.lockers.default_lockers {
        check_text(&locker.name, "locker name", 40)?;
    }
    Ok(())
}

fn check_bots_and_risk(config: &Config) -> Result<()> {
    for (difficulty, counts) in &config.bots.counts {
        if !DIFFICULTIES.contains(&difficulty.as_str()) {
            bail!("bots.counts has unknown difficulty `{difficulty}`");
        }
        if counts.len() != 7 {
            bail!("bots.counts.{difficulty} must cover all seven archetypes");
        }
    }
    for tier in &config.bots.capital_tiers {
        if tier.min_cents >= tier.max_cents {
            bail!("capital tier {} has an empty range", tier.tier);
        }
    }
    if config.risk_caps.max_position_share_of_float_bps > 10_000 {
        bail!("max_position_share_of_float_bps cannot exceed 10000");
    }
    if config.risk_caps.max_basket_legs != config.market.ladder_max_steps {
        bail!("max_basket_legs and ladder_max_steps must agree");
    }
    Ok(())
}

fn validate_fee_tiers(difficulty: &str, tiers: &[FeeTier]) -> Result<()> {
    if tiers.is_empty() {
        bail!("{difficulty} must define at least one seller fee tier");
    }
    let mut saw_unbounded = false;
    for tier in tiers {
        if tier.rate_bps == 0 || tier.rate_bps > 10_000 {
            bail!("{difficulty} fee tier rate out of range: {}", tier.rate_bps);
        }
        if let Some(bound) = tier.below_gross_cents {
            if bound <= 0 {
                bail!("{difficulty} fee tier bound must be positive");
            }
        } else if saw_unbounded {
            bail!("{difficulty} has more than one unbounded fee tier");
        } else {
            saw_unbounded = true;
        }
    }
    if !saw_unbounded {
        bail!("{difficulty} must end with an unbounded fee tier");
    }
    match difficulty {
        "casual" => {
            if tiers.len() != 1 || tiers[0].rate_bps != 300 {
                bail!("casual seller fee must be a single 3% tier");
            }
        }
        "standard" => {
            if tiers.len() != 2
                || tiers[0].below_gross_cents != Some(100_000)
                || tiers[0].rate_bps != 500
                || tiers[1].rate_bps != 300
            {
                bail!("standard seller fees must be 5% below $1,000 and 3% above");
            }
        }
        "hardcore" => {
            if tiers.len() != 2
                || tiers[0].below_gross_cents != Some(100_000)
                || tiers[0].rate_bps != 700
                || tiers[1].rate_bps != 400
            {
                bail!("hardcore seller fees must be 7% below $1,000 and 4% above");
            }
        }
        _ => bail!("unknown difficulty `{difficulty}`"),
    }
    Ok(())
}

fn check_catalog_category(catalog: &Catalog, category: &str) -> Result<()> {
    if !catalog.categories.iter().any(|c| c.id == *category) {
        bail!("config references missing catalog category `{category}`");
    }
    Ok(())
}

fn check_market_maker(config: &Config) -> Result<()> {
    let mm = &config.market_maker;
    if !(1..=5).contains(&mm.indicative_levels) {
        bail!("market_maker.indicative_levels must be between 1 and 5");
    }
    for tier in ["high", "medium", "low"] {
        match mm.base_spread_bps.get(tier).copied() {
            Some(spread) if (1..=5_000).contains(&spread) => {}
            _ => bail!("market_maker.base_spread_bps.{tier} must be within 1..=5000"),
        }
    }
    if mm.supply_tier_spread_bps.len() != 6 {
        bail!("market_maker.supply_tier_spread_bps must have 6 entries (tiers 0..=5)");
    }
    if mm
        .supply_tier_spread_bps
        .iter()
        .any(|penalty| *penalty > 5_000)
    {
        bail!("market_maker.supply_tier_spread_bps entries must be <= 5000");
    }
    let penalty = &mm.confidence_penalty_bps;
    if penalty.live > 5_000 || penalty.heuristic > 5_000 || penalty.stale > 5_000 {
        bail!("market_maker.confidence_penalty_bps entries must be <= 5000");
    }
    if mm.volatility_spread_bps > 5_000
        || mm.inventory_skew_max_bps > 5_000
        || mm.level_step_bps == 0
        || mm.level_step_bps > 5_000
    {
        bail!("market_maker volatility/skew/step anchors are invalid");
    }
    if mm.level_qty_weights_bps.len() != usize::from(mm.indicative_levels) {
        bail!("market_maker.level_qty_weights_bps length must equal indicative_levels");
    }
    if mm
        .level_qty_weights_bps
        .iter()
        .any(|weight| *weight == 0 || *weight > 10_000)
    {
        bail!("market_maker.level_qty_weights_bps entries must be within 1..=10000");
    }
    if mm.min_spread_bps == 0 || mm.max_spread_bps < mm.min_spread_bps || mm.max_spread_bps > 10_000
    {
        bail!("market_maker spread bounds must satisfy 1 <= min <= max <= 10000");
    }
    if !(1..=128).contains(&mm.max_active_skus) {
        bail!("market_maker.max_active_skus must be between 1 and 128");
    }
    if !(1..=5).contains(&mm.levels_per_side) {
        bail!("market_maker.levels_per_side must be between 1 and 5");
    }
    if !(1..=100).contains(&mm.unique_units_per_side) {
        bail!("market_maker.unique_units_per_side must be between 1 and 100");
    }
    if !(1..=1_000).contains(&mm.stack_units) {
        bail!("market_maker.stack_units must be between 1 and 1000");
    }
    if mm.requote_interval_ticks == 0 || mm.requote_interval_ticks > 1_000 {
        bail!("market_maker.requote_interval_ticks must be between 1 and 1000");
    }
    if mm.quote_ttl_ticks == 0 || mm.quote_ttl_ticks > 10_000 {
        bail!("market_maker.quote_ttl_ticks must be between 1 and 10000");
    }
    if mm.capital_cents <= 0 || mm.min_reserve_cents < 0 || mm.min_reserve_cents >= mm.capital_cents
    {
        bail!("market_maker capital/reserve must satisfy 0 <= min_reserve < capital");
    }
    if mm.max_inventory_value_cents <= 0 || mm.category_exposure_cents <= 0 {
        bail!("market_maker inventory/category exposure caps must be positive");
    }
    if mm.max_drawdown_bps == 0 || mm.max_drawdown_bps > 10_000 {
        bail!("market_maker.max_drawdown_bps must be within 1..=10000");
    }
    Ok(())
}

fn check_crafting(config: &Config) -> Result<()> {
    let crafting = &config.crafting;
    if crafting.containers.max_bulk_open == 0 || crafting.containers.big_pull_threshold_cents <= 0 {
        bail!("crafting.containers anchors must be positive");
    }
    if !(1_000..=5_000).contains(&crafting.containers.ev_house_edge_bps) {
        bail!("crafting.containers.ev_house_edge_bps must be between 1000 and 5000 bps");
    }
    if crafting.trade_up.standard_inputs != 10 || crafting.trade_up.covert_inputs != 5 {
        bail!("trade-up inputs must be 10 standard and 5 covert");
    }
    if crafting.stickers.max_slots != 5
        || crafting.stickers.apply_rate_bps == 0
        || crafting.stickers.apply_rate_bps >= 10_000
        || crafting.stickers.uplift_cap_bps >= 10_000
    {
        bail!(
            "sticker craft config must use 5 slots, apply_rate < 10000 and uplift cap < 10000 bps"
        );
    }
    if crafting.unique_pricing.total_premium_cap_bps >= 10_000
        || crafting.unique_pricing.float_premium_max_bps
            > crafting.unique_pricing.total_premium_cap_bps
        || crafting.unique_pricing.pattern_premium_max_bps
            > crafting.unique_pricing.total_premium_cap_bps
    {
        bail!("unique pricing premium caps are invalid");
    }
    Ok(())
}
