//! Deterministic population band targets and enabled-population seeding
//! (Task T28).
//!
//! Staged default ruling: committed `data/content/config.json` keeps
//! `simulation.population.enabled = false` until T48/T61 enable and verify the
//! 1,000-active default after scale work. When enabled, fresh world
//! initialization seeds the canonical 8 archetype bands without requiring an
//! active player profile or session.
//!
//! Founder/analyst counting rule:
//! - Every curated `firms.json` founder firm and every existing analyst persona
//!   is always preserved with its exact id, display name, canonical actor id,
//!   isolated account and capital tier.
//! - Analyst personas are treated as founder analysts counted against the
//!   `analyst` band.
//! - When `include_founders = true` (default and committed default), founders
//!   count toward their archetype band: generated agents per archetype =
//!   `max(band - founder_count, 0)`. Founders exceeding a band are all kept
//!   (documented overflow) and no generated agents fill that archetype.
//! - When `include_founders = false`, founders are still preserved and the
//!   full band count is generated in addition to them.

#![allow(clippy::wildcard_imports)]

use std::collections::{BTreeMap, BTreeSet};

use domain::content::agent::AGENT_ARCHETYPES;
use domain::content::config::SimulationPopulationConfig;
use domain::error::DomainError;

use super::super::identity::generate_agent_identity;
use super::*;

/// Deterministic active band targets for the canonical 8 archetypes.
///
/// `stress = true` scales each band by `stress_multiplier_bps` (default
/// 20,000 = 2x, exact total 2,000 for default bands) using deterministic
/// cumulative integer rounding so the scaled total is exact. Validation is
/// delegated to the existing T28a [`SimulationPopulationConfig::validate`];
/// invalid configs panic in this convenience helper, use
/// [`try_population_targets`] for a checked result.
///
/// # Panics
///
/// Panics when `config` fails T28a validation.
#[must_use]
pub fn population_targets(
    config: &SimulationPopulationConfig,
    stress: bool,
) -> BTreeMap<String, usize> {
    try_population_targets(config, stress).expect("invalid simulation.population configuration")
}

/// Checked variant of [`population_targets`] that validates T28a bounds and
/// canonical archetype keys before projecting targets.
///
/// # Errors
///
/// Returns [`DomainError::InvalidConfig`] when the population configuration
/// fails T28a validation (unknown/missing archetypes, empty enabled bands,
/// band/stress totals above `max_active`, invalid lifecycle caps).
pub fn try_population_targets(
    config: &SimulationPopulationConfig,
    stress: bool,
) -> Result<BTreeMap<String, usize>, DomainError> {
    config.validate()?;
    let mut targets = BTreeMap::new();
    if stress {
        let factor = u64::from(config.stress_multiplier_bps);
        let mut cumulative_base = 0_u64;
        let mut cumulative_target = 0_u64;
        for archetype in AGENT_ARCHETYPES {
            let count = config.bands.get(archetype).copied().unwrap_or(0);
            cumulative_base = cumulative_base.saturating_add(u64::from(count));
            let next_target = cumulative_base
                .saturating_mul(factor)
                .checked_div(10_000)
                .unwrap_or(0);
            let band = next_target.saturating_sub(cumulative_target);
            cumulative_target = next_target;
            targets.insert(
                archetype.to_string(),
                usize::try_from(band).unwrap_or(usize::MAX),
            );
        }
    } else {
        for archetype in AGENT_ARCHETYPES {
            let count = config.bands.get(archetype).copied().unwrap_or(0);
            targets.insert(
                archetype.to_string(),
                usize::try_from(count).unwrap_or(usize::MAX),
            );
        }
    }
    Ok(targets)
}

impl World {
    /// Active (status `active`) agent counts keyed by archetype, including all
    /// canonical band keys with zero counts for deterministic views/tests.
    #[must_use]
    pub fn active_agent_band_counts(&self) -> BTreeMap<String, usize> {
        let mut counts: BTreeMap<String, usize> = AGENT_ARCHETYPES
            .iter()
            .map(|archetype| ((*archetype).to_string(), 0_usize))
            .collect();
        for bot in self.bots.bots.values().filter(|bot| bot.is_active()) {
            *counts.entry(bot.archetype.clone()).or_insert(0) += 1;
        }
        counts
    }

    pub(crate) fn generated_capital_tier(&self, archetype: &str, serial: u64) -> u8 {
        let mut tiers: Vec<u8> = self
            .rules
            .bots
            .capital_tiers
            .iter()
            .map(|tier| tier.tier)
            .filter(|tier| *tier > 0)
            .collect();
        tiers.sort_unstable();
        tiers.dedup();
        if tiers.is_empty() {
            return 1;
        }
        let max_index = tiers.len().saturating_sub(1);
        let mid_index = max_index.div_ceil(2);
        let options: &[usize] = match archetype {
            "whale" => &[max_index.saturating_sub(1), max_index],
            "market_maker" => &[1_usize.min(max_index), mid_index, max_index],
            "collector_fund" => &[1_usize.min(max_index), mid_index],
            "flipper" | "sniper" | "unboxer_alchemist" => &[0, 1_usize.min(max_index)],
            _ => &[0],
        };
        let mut choices: Vec<usize> = Vec::with_capacity(options.len());
        for index in options {
            let index = (*index).min(max_index);
            if !choices.contains(&index) {
                choices.push(index);
            }
        }
        let upper = i64::try_from(choices.len().saturating_sub(1)).unwrap_or(0);
        let picked = usize::try_from(hash_range(
            self.seed,
            "pop_capital_tier",
            fnv1a(archetype.as_bytes()),
            serial,
            0,
            upper,
        ))
        .unwrap_or(0)
        .min(choices.len().saturating_sub(1));
        tiers[choices[picked]]
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn bots_seed_population_firms(
        &mut self,
        difficulty: &str,
        now_ms: i64,
        stress: bool,
    ) {
        let population = self.rules.simulation.population.clone();
        let targets = population_targets(&population, stress);

        let mut founder_counts: BTreeMap<String, usize> = BTreeMap::new();
        let mut founder_seeds: Vec<SeedFirm> = Vec::new();

        let mut firms = self.leagues.content.firms.clone();
        firms.sort_by(|a, b| a.id.cmp(&b.id));
        for firm in &firms {
            let archetype = if firm.archetype.trim().is_empty() {
                "casual_cohort".to_string()
            } else {
                firm.archetype.clone()
            };
            *founder_counts.entry(archetype.clone()).or_insert(0) += 1;
            founder_seeds.push(SeedFirm {
                id: firm.id.clone(),
                name: firm.name.clone(),
                archetype,
                initials: firm.initials.clone(),
                color: firm.avatar_color.clone(),
                slug: firm.id.to_ascii_lowercase(),
                tagline: firm.tagline.clone(),
                bio: firm.bio.clone(),
                strategy_traits: Vec::new(),
                home_categories: firm.home_categories.clone(),
                risk_profile: firm.risk_profile.clone(),
                capital_tier: firm.capital_tier.max(1),
                strategy_style: String::new(),
                risk_tolerance_bps: 0,
                horizon_ticks: 0,
            });
        }

        let mut analysts = self.leagues.content.analysts.clone();
        analysts.sort_by(|a, b| a.id.cmp(&b.id));
        for analyst in &analysts {
            *founder_counts.entry("analyst".to_string()).or_insert(0) += 1;
            founder_seeds.push(SeedFirm {
                id: analyst.id.clone(),
                name: analyst.name.clone(),
                archetype: "analyst".to_string(),
                initials: analyst.initials.clone(),
                color: analyst.avatar_color.clone(),
                slug: analyst.id.to_ascii_lowercase(),
                tagline: analyst.tagline.clone(),
                bio: String::new(),
                strategy_traits: Vec::new(),
                home_categories: analyst.home_categories.clone(),
                risk_profile: "balanced".to_string(),
                capital_tier: 1,
                strategy_style: String::new(),
                risk_tolerance_bps: 0,
                horizon_ticks: 0,
            });
        }
        founder_seeds.sort_by(|a, b| a.archetype.cmp(&b.archetype).then_with(|| a.id.cmp(&b.id)));

        let mut used_ids: BTreeSet<String> = BTreeSet::new();
        let mut used_names: BTreeSet<String> = BTreeSet::new();
        let mut used_slugs: BTreeSet<String> = BTreeSet::new();
        for bot in self.bots.bots.values() {
            used_ids.insert(bot.id.clone());
            used_names.insert(bot.name.clone());
            used_slugs.insert(if bot.slug.is_empty() {
                bot.id.to_ascii_lowercase()
            } else {
                bot.slug.clone()
            });
        }
        for seed in &founder_seeds {
            used_ids.insert(seed.id.clone());
            used_names.insert(seed.name.clone());
            used_slugs.insert(if seed.slug.is_empty() {
                seed.id.to_ascii_lowercase()
            } else {
                seed.slug.clone()
            });
        }

        let focus_pool = self.bot_focus_pool();
        let mut serial_salt = 0_u64;
        for seed in &founder_seeds {
            serial_salt = serial_salt.saturating_add(1);
            let _ = self.bot_register_with_pool(
                seed,
                difficulty,
                serial_salt,
                now_ms,
                Some(focus_pool.as_ref()),
            );
        }

        let pools = self.agent_identities.clone();
        for archetype in AGENT_ARCHETYPES {
            let band = targets.get(archetype).copied().unwrap_or(0);
            let founder_count = founder_counts.get(archetype).copied().unwrap_or(0);
            let generated = if population.include_founders {
                band.saturating_sub(founder_count)
            } else {
                band
            };
            for serial in 1..=u64::try_from(generated).unwrap_or(0) {
                let identity = generate_agent_identity(
                    self.seed,
                    archetype,
                    serial,
                    &pools,
                    &used_ids,
                    &used_names,
                    &used_slugs,
                );
                used_ids.insert(identity.id.clone());
                used_names.insert(identity.name.clone());
                used_slugs.insert(identity.slug.clone());
                let capital_tier = self.generated_capital_tier(archetype, serial);
                let seed = SeedFirm {
                    id: identity.id.clone(),
                    name: identity.name.clone(),
                    archetype: archetype.to_string(),
                    initials: identity.initials.clone(),
                    color: identity.color.clone(),
                    slug: identity.slug.clone(),
                    tagline: identity.tagline.clone(),
                    bio: identity.bio.clone(),
                    strategy_traits: identity.strategy_traits.clone(),
                    home_categories: identity.home_categories.clone(),
                    risk_profile: identity.risk_profile.clone(),
                    capital_tier,
                    strategy_style: identity.strategy_style.clone(),
                    risk_tolerance_bps: identity.risk_tolerance_bps,
                    horizon_ticks: identity.horizon_ticks,
                };
                serial_salt = serial_salt.saturating_add(1);
                let _ = self.bot_register_with_pool(
                    &seed,
                    difficulty,
                    serial_salt,
                    now_ms,
                    Some(focus_pool.as_ref()),
                );
            }
        }
    }
}
