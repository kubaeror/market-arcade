use super::super::{archetype_cadence, fnv1a_local};
use super::state::BotVenue;
use crate::world::World;
use domain::rng::splitmix64;

impl World {
    pub(super) fn primary_venue_for(archetype: &str) -> BotVenue {
        match archetype {
            "unboxer_alchemist" => BotVenue::Craft,
            "analyst" => BotVenue::Predictions,
            _ => BotVenue::Market,
        }
    }

    pub(super) fn secondary_venue_plan(archetype: &str) -> &'static [BotVenue] {
        match archetype {
            "market_maker" => &[
                BotVenue::Vault,
                BotVenue::Exchange,
                BotVenue::Otc,
                BotVenue::Quiet,
                BotVenue::Lots,
                BotVenue::Predictions,
                BotVenue::Armory,
            ],
            "flipper" => &[
                BotVenue::Vault,
                BotVenue::Exchange,
                BotVenue::Quiet,
                BotVenue::Wanted,
                BotVenue::Lots,
                BotVenue::Predictions,
                BotVenue::Circle,
                BotVenue::Armory,
            ],
            "sniper" => &[
                BotVenue::Vault,
                BotVenue::Exchange,
                BotVenue::Wanted,
                BotVenue::Lots,
                BotVenue::Predictions,
                BotVenue::Circle,
                BotVenue::Armory,
            ],
            "collector_fund" | "whale" => &[
                BotVenue::Exchange,
                BotVenue::Otc,
                BotVenue::Quiet,
                BotVenue::Wanted,
                BotVenue::Lots,
                BotVenue::Predictions,
                BotVenue::Circle,
                BotVenue::Armory,
            ],
            "casual_cohort" => &[
                BotVenue::Vault,
                BotVenue::Wanted,
                BotVenue::Lots,
                BotVenue::Armory,
            ],
            // Unboxer/alchemist primary Craft owns containers/trade-ups/stickers;
            // Circle lets eligible uncertified pulls be certified instead of
            // being dumped into market escrow. Analyst primary Predictions owns
            // prediction participation; other arms have no secondary venues.
            "unboxer_alchemist" => &[BotVenue::Circle],
            _ => &[],
        }
    }

    pub(super) fn venue_cadence(venue: BotVenue) -> u64 {
        match venue {
            BotVenue::Market => 6,
            BotVenue::Vault | BotVenue::Predictions => 24,
            BotVenue::Exchange
            | BotVenue::Otc
            | BotVenue::Quiet
            | BotVenue::Wanted
            | BotVenue::Circle
            | BotVenue::Games => 48,
            BotVenue::Lots => 36,
            BotVenue::Craft => 20,
            BotVenue::Armory => 72,
        }
    }

    pub(super) fn venue_due(firm_id: &str, venue: BotVenue, tick_index: u64) -> bool {
        let cadence = Self::venue_cadence(venue).max(1);
        let salt = fnv1a_local(firm_id.as_bytes()) ^ fnv1a_local(venue.as_str().as_bytes());
        tick_index.wrapping_add(salt).is_multiple_of(cadence)
    }

    pub(super) fn primary_cadence_due(
        &self,
        firm_id: &str,
        archetype: &str,
        tick_index: u64,
    ) -> bool {
        let cadence = archetype_cadence(archetype).max(1);
        let offset = domain::rng::splitmix64(self.seed ^ fnv1a_local(firm_id.as_bytes())) % cadence;
        tick_index.wrapping_add(offset).is_multiple_of(cadence)
    }

    /// Deterministic high-activity bonus turn check: only when the effective
    /// calendar multiplier exceeds neutral 10 000 bps, the cadence shortens
    /// deterministically while baseline due slots are never removed.
    pub(super) fn seasonal_cadence_extra_due(
        &self,
        firm_id: &str,
        venue: BotVenue,
        base_cadence: u64,
        tick_index: u64,
        activity_bps: i64,
    ) -> bool {
        if activity_bps <= 10_000 || base_cadence <= 1 {
            return false;
        }
        let clamped = activity_bps.clamp(10_001, 50_000);
        let scaled =
            (u128::from(base_cadence) * 10_000 / u128::try_from(clamped).unwrap_or(50_000)).max(1);
        let Ok(scaled) = u64::try_from(scaled) else {
            return false;
        };
        if scaled >= base_cadence {
            return false;
        }
        let salt = fnv1a_local(firm_id.as_bytes())
            ^ fnv1a_local(venue.as_str().as_bytes()).rotate_left(13);
        let offset = splitmix64(self.seed ^ salt) % scaled;
        tick_index.wrapping_add(offset).is_multiple_of(scaled)
    }
}
