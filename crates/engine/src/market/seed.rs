//! Optional deterministic dev/test liquidity helper. Not called at world init.
//!
//! Seeds resting bids/asks around the reference for the first `sku_count`
//! SKUs (liquid tiers first, then SKU id) from one seed-maker bot actor
//! (`bot:seed_maker`). Use for manual API/UI flows; production bots are seeded
//! by the simulation pipeline.

use crate::error::WorldError;
use crate::market::OrderSide;
use crate::market::requests::OrderRequest;

impl crate::world::World {
    /// Seeds a small resting bid/ask around the reference price for the first
    /// `sku_count` SKUs (liquid tiers first, then SKU id) from one seed-maker
    /// bot actor (`bot:seed_maker`). Returns the number of SKUs seeded.
    ///
    /// This is a development/test helper for UI and manual API flows; it does
    /// not run automatically.
    ///
    /// # Errors
    ///
    /// Returns structured errors when the order book/actor limits are hit.
    pub fn seed_deterministic_liquidity(
        &mut self,
        sku_count: usize,
        qty_per_side: i64,
        now_ms: i64,
    ) -> Result<usize, WorldError> {
        if sku_count == 0 || qty_per_side <= 0 {
            return Err(WorldError::InvalidQty(
                "sku_count and qty_per_side must be positive".to_string(),
            ));
        }
        let mut candidates: Vec<(u8, String)> = self
            .market
            .seeds
            .iter()
            .map(|(sku, seed)| {
                let rank = match seed.liquidity_tier.as_str() {
                    "high" => 0,
                    "medium" => 1,
                    _ => 2,
                };
                (rank, sku.clone())
            })
            .collect();
        candidates.sort();
        let actor = "bot:seed_maker";
        self.adjust_actor_cash(actor, 1_000_000_000);
        let mut seeded = 0usize;
        for (_, sku) in candidates.into_iter().take(sku_count) {
            let seed = self
                .market
                .seeds
                .get(&sku)
                .cloned()
                .ok_or_else(|| WorldError::InvalidSku(sku.clone()))?;
            let reference = self
                .market
                .skus
                .get(&sku)
                .map_or(seed.seed_price_cents, |state| state.reference_price_cents)
                .max(1);
            let step = (reference / 100).max(1);
            let ask_price = reference.saturating_add(step).max(1);
            let bid_price = reference.saturating_sub(step).max(1);
            let qty_u64 = u64::try_from(qty_per_side).unwrap_or(1);
            if seed.stackable {
                self.mint_stack(actor, &sku, qty_u64, 0, "seed", None, None)?;
            } else {
                for _ in 0..qty_u64 {
                    self.mint_instance(actor, &sku, 100_000, None, None, 0, "seed", None, None)?;
                }
            }
            self.place_order(
                actor,
                &OrderRequest {
                    kind: "limit".to_string(),
                    side: OrderSide::Sell.as_str().to_string(),
                    sku: sku.clone(),
                    price_cents: Some(ask_price),
                    qty: qty_per_side,
                    ..OrderRequest::default()
                },
                now_ms,
            )?;
            self.place_order(
                actor,
                &OrderRequest {
                    kind: "limit".to_string(),
                    side: OrderSide::Buy.as_str().to_string(),
                    sku: sku.clone(),
                    price_cents: Some(bid_price),
                    qty: qty_per_side,
                    ..OrderRequest::default()
                },
                now_ms,
            )?;
            seeded += 1;
        }
        Ok(seeded)
    }
}
