//! Optional deterministic dev/test liquidity helper (Task 11 bots replace
//! this with the full market-maker ecosystem). Not called at world init.

use domain::rng::StreamRng;

use crate::error::WorldError;
use crate::market::OrderSide;
use crate::market::requests::OrderRequest;
use crate::util::fnv1a;
use crate::vault::floats::draw_unique_float_attributes_with_fallback;

impl crate::world::World {
    /// Seeds a small resting bid/ask around the reference price for the first
    /// `sku_count` SKUs (liquid tiers first, then SKU id) from one placeholder
    /// bot actor (`bot:seed_maker`). Returns the number of SKUs seeded.
    ///
    /// This is a development/test helper for UI and manual API flows before
    /// the Task 11 bots exist; it does not run automatically.
    ///
    /// # Errors
    ///
    /// Returns structured errors when the order book/actor limits are hit.
    #[allow(clippy::too_many_lines)]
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
        candidates.retain(|(_, sku)| self.is_sku_tradable(sku));
        candidates.sort();
        let actor = "bot:seed_maker";
        crate::economy::open_venue_account(self, actor)?;
        let seed_cash = 1_000_000_000i64;
        let current_cash = self.venue_balance(actor, domain::enums::Wallet::Market);
        if current_cash < seed_cash {
            crate::economy::fund_external_contribution(
                self,
                actor,
                domain::enums::Wallet::Market,
                seed_cash - current_cash,
                crate::economy::ExternalFundingKind::VenueSeed,
                Some("deterministic_liquidity_seed".to_string()),
                "Deterministic liquidity seed funding",
                now_ms,
            )?;
        }
        let mut seeded = 0usize;
        for (_, sku) in candidates.into_iter().take(sku_count) {
            if !self.is_sku_tradable(&sku) {
                continue;
            }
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
                let meta = self.catalog.sku(&sku).cloned();
                let mut rng = StreamRng::derive(self.seed, "seed_liquidity", fnv1a(sku.as_bytes()));
                let mut seen_attrs = std::collections::BTreeSet::new();
                for _ in 0..qty_u64 {
                    let min_float = meta.as_ref().and_then(|meta| meta.min_float_micro);
                    let max_float = meta.as_ref().and_then(|meta| meta.max_float_micro);
                    let wear = meta.as_ref().and_then(|meta| meta.wear.clone());
                    let (drawn_float, drawn_seed) = draw_unique_float_attributes_with_fallback(
                        &mut rng,
                        min_float,
                        max_float,
                        wear.as_deref(),
                        // Legacy fallback range for synthetic no-float SKUs
                        // missing from the catalog; known floatless SKUs are
                        // normalized to (0, 0) below.
                        100_000,
                        100_000,
                        |float, pattern| seen_attrs.contains(&(float, pattern)),
                    );
                    let (float_micro, pattern_seed) = match meta.as_ref() {
                        Some(meta) => crate::vault::unique::normalize_unique_attributes(
                            meta,
                            drawn_float,
                            drawn_seed,
                        ),
                        None => (drawn_float, drawn_seed),
                    };
                    seen_attrs.insert((float_micro, pattern_seed));
                    let id = self.mint_instance(
                        actor,
                        &sku,
                        float_micro,
                        wear,
                        meta.as_ref().and_then(|meta| meta.edition.clone()),
                        0,
                        "seed",
                        None,
                        None,
                    )?;
                    let (tier, label) = match meta.as_ref() {
                        Some(meta) => crate::vault::unique::unique_pattern_attributes(
                            &self.catalog,
                            meta,
                            &sku,
                            pattern_seed,
                        ),
                        None => (None, None),
                    };
                    self.apply_instance_attributes(&id, pattern_seed, tier, label);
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
