use domain::games::GameCaseDef;

use crate::error::WorldError;
use crate::games::value::{
    expected_intrinsic_value_cents_from_premiums, world_usable_reference_price_cents,
};
use crate::world::World;

use super::artifact::GamesCatalog;
use super::views::GameCaseLiveEconomics;

impl GamesCatalog {
    pub(super) fn expected_live_sku_value_cents(
        &self,
        world: &World,
        sku: &str,
    ) -> Result<i64, WorldError> {
        let reference =
            world_usable_reference_price_cents(world, sku).ok_or(WorldError::GamesUnavailable)?;
        let meta = world
            .catalog
            .sku(sku)
            .ok_or_else(|| WorldError::InvalidSku(sku.to_string()))?;
        if meta.stackable {
            return Ok(reference);
        }
        let (float_num, float_den, pattern_num, pattern_den) =
            self.cached_expected_premiums_bps_exact(&world.rules.crafting, sku)?;
        expected_intrinsic_value_cents_from_premiums(
            &world.rules.crafting,
            reference,
            (float_num, float_den),
            (pattern_num, pattern_den),
        )
    }

    pub(super) fn live_drop_values(
        &self,
        world: &World,
        case: &GameCaseDef,
    ) -> Result<Vec<i64>, WorldError> {
        let mut values = Vec::with_capacity(case.drop_table.len());
        for entry in &case.drop_table {
            values.push(self.expected_live_sku_value_cents(world, &entry.sku)?);
        }
        Ok(values)
    }

    pub(super) fn economics_from_values(
        case: &GameCaseDef,
        values: &[i64],
    ) -> Result<GameCaseLiveEconomics, WorldError> {
        if case.price_cents <= 0 {
            return Err(WorldError::InvalidGameRequest(
                "case price must be positive".to_string(),
            ));
        }
        let mut weighted: i128 = 0;
        for (entry, value) in case.drop_table.iter().zip(values) {
            weighted = weighted
                .checked_add(i128::from(entry.probability_bps) * i128::from(*value))
                .ok_or_else(|| {
                    WorldError::InvalidGameRequest("live case EV overflow".to_string())
                })?;
        }
        let live_ev_cents = i64::try_from(weighted / 10_000)
            .map_err(|_| WorldError::InvalidGameRequest("live case EV overflow".to_string()))?;
        let live_rtp_bps = i64::try_from(
            i128::from(live_ev_cents)
                .checked_mul(10_000)
                .ok_or_else(|| {
                    WorldError::InvalidGameRequest("live case RTP overflow".to_string())
                })?
                / i128::from(case.price_cents),
        )
        .map_err(|_| WorldError::InvalidGameRequest("live case RTP overflow".to_string()))?;
        Ok(GameCaseLiveEconomics {
            live_ev_cents,
            live_rtp_bps,
            reference_ev_cents: case.reference_ev_cents,
            reference_rtp_bps: case.computed_rtp_bps,
            price_cents: case.price_cents,
            pricing_source: case.price_basis.clone(),
        })
    }

    /// Live EV/RTP and stored reference economics for `case` at current server
    /// reference prices.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] when any drop SKU lacks a
    /// positive usable world reference price, and valuation errors for invalid
    /// catalog metadata.
    pub fn live_case_economics(
        &self,
        world: &World,
        case: &GameCaseDef,
    ) -> Result<GameCaseLiveEconomics, WorldError> {
        let values = self.live_drop_values(world, case)?;
        Self::economics_from_values(case, &values)
    }
}
