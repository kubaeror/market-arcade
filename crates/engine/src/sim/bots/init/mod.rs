//! Deterministic bot ecosystem initialization from `firms.json` and config:
//! named firms per archetype + analyst personas, finite capital split across
//! Market/Vault, seeded inventory, focus SKUs, weekly budgets and initial
//! market-maker liquidity.

use std::collections::BTreeSet;

use domain::rng::StreamRng;

use super::{BotFirm, BotMemory};
use crate::valuation::mul_div_sat;
use crate::world::World;

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn hash_range(seed: u64, label: &str, a: u64, b: u64, low: i64, high: i64) -> i64 {
    let low = low.min(high);
    let high = high.max(low);
    let mixed = domain::rng::splitmix64(
        seed ^ fnv1a(label.as_bytes())
            ^ domain::rng::splitmix64(a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b),
    );
    let span = u128::try_from(i128::from(high) - i128::from(low) + 1).unwrap_or(u128::MAX);
    let offset = u128::from(mixed) % span.max(1);
    low.saturating_add(i64::try_from(offset).unwrap_or(0))
}

pub(crate) struct SeedFirm {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) archetype: String,
    pub(crate) initials: String,
    pub(crate) color: String,
    pub(crate) slug: String,
    pub(crate) tagline: String,
    pub(crate) bio: String,
    pub(crate) strategy_traits: Vec<String>,
    pub(crate) home_categories: Vec<String>,
    pub(crate) risk_profile: String,
    pub(crate) capital_tier: u8,
    pub(crate) strategy_style: String,
    pub(crate) risk_tolerance_bps: i64,
    pub(crate) horizon_ticks: u32,
}

mod budget;
mod firms;
mod inventory;
mod population;
mod register;

pub(crate) use firms::BotFocusPool;
pub use population::{population_targets, try_population_targets};

fn seed_firm_from_profile(firm: &crate::world_events::content::FirmProfile) -> SeedFirm {
    SeedFirm {
        id: firm.id.clone(),
        name: firm.name.clone(),
        archetype: firm.archetype.clone(),
        initials: firm.initials.clone(),
        color: firm.avatar_color.clone(),
        slug: String::new(),
        tagline: String::new(),
        bio: String::new(),
        strategy_traits: Vec::new(),
        home_categories: firm.home_categories.clone(),
        risk_profile: firm.risk_profile.clone(),
        capital_tier: firm.capital_tier.max(1),
        strategy_style: String::new(),
        risk_tolerance_bps: 0,
        horizon_ticks: 0,
    }
}

fn roman_suffix(n: usize) -> &'static str {
    match n {
        2 => "II",
        3 => "III",
        4 => "IV",
        5 => "V",
        _ => "Desk",
    }
}

/// Lightweight balance helper used by views/tests.
impl World {
    /// Venue balances for a bot actor (Market, Vault).
    #[must_use]
    pub fn bot_balances_cents(&self, actor_id: &str) -> (i64, i64) {
        self.venue_accounts
            .accounts
            .get(actor_id)
            .map_or((0, 0), |account| {
                (account.market_cents, account.vault_cents)
            })
    }
}
