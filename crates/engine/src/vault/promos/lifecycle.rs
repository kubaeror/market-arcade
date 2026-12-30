//! Promo lifecycle: create/consume promos and deterministic clearance refresh.

use domain::rng::splitmix64;

use crate::error::WorldError;
use crate::mib::MibSignal;
use crate::util::fnv1a;
use crate::vault::state::Promo;

use super::types::MAX_PROMO_RECORDS;

impl crate::world::World {
    /// Maximum safe promo discount in bps for `sku`. Non-containers preserve
    /// the full `1..9999` discount range; containers are bounded so a promo
    /// sale price cannot fall below the current preview-consistent EV
    /// house-edge acquisition floor (no promo opening loophole).
    pub(crate) fn container_promo_max_discount_bps(&self, sku: &str) -> u64 {
        const MAX_CONTAINER_DISCOUNT_BPS: u64 = 9_000;
        let Some(floor_cents) = self.container_sale_floor_cents(sku) else {
            return 9_999;
        };
        let reference = self.market_reference_price(sku).unwrap_or(1).max(1);
        if floor_cents > reference {
            return 0;
        }
        let sale_for_discount = |discount_bps: u64| {
            let scale = 10_000i64.saturating_sub(i64::try_from(discount_bps).unwrap_or(0));
            crate::vault::pricing::round_bps(reference, scale.max(1))
        };
        let mut low = 0_u64;
        let mut high = MAX_CONTAINER_DISCOUNT_BPS;
        while low < high {
            let mid = low.saturating_add(high).saturating_add(1) / 2;
            if sale_for_discount(mid) >= floor_cents {
                low = mid;
            } else {
                high = mid.saturating_sub(1);
            }
        }
        if low == 0 || sale_for_discount(low) >= reference {
            return 0;
        }
        low
    }

    /// Creates a promo (scheduled/config/clearance) after validation.
    ///
    /// Requires a non-finite SKU with both positive tracked stock and positive
    /// purchasable stock (virtual baseline units count as purchasable; scarce
    /// positive-stock SKUs such as Cobblestone containers remain promotable).
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs,
    /// [`WorldError::ItemNotTradable`] for non-tradable SKUs we do not promote
    /// (keys, collectibles and souvenir-only stickers), or [`WorldError::InvalidAmount`]
    /// for invalid discount/qty/time ranges.
    #[allow(clippy::too_many_arguments)]
    pub fn create_vault_promo(
        &mut self,
        sku: &str,
        kind: &str,
        discount_bps: u64,
        qty_limit: u64,
        start_at_ms: i64,
        end_at_ms: i64,
    ) -> Result<Promo, WorldError> {
        if self.catalog.sku(sku).is_none() {
            return Err(WorldError::InvalidSku(sku.to_string()));
        }
        if !self.is_sku_promo_eligible(sku) {
            return Err(WorldError::ItemNotTradable {
                sku: sku.to_string(),
            });
        }
        if self.vault_finite_supply(sku) || self.vault_stock_units(sku) == 0 {
            return Err(WorldError::InvalidAmount(
                "promo requires non-finite SKU with positive stock".to_string(),
            ));
        }
        if self.vault_purchasable_stock_units(sku) == 0 {
            return Err(WorldError::InvalidAmount(
                "promo requires non-finite SKU with positive purchasable stock".to_string(),
            ));
        }
        if discount_bps == 0 || discount_bps >= 10_000 {
            return Err(WorldError::InvalidAmount(
                "promo discount must be 1..9999 bps".to_string(),
            ));
        }
        let max_discount_bps = self.container_promo_max_discount_bps(sku);
        let discount_bps = if discount_bps > max_discount_bps {
            if max_discount_bps == 0 {
                return Err(WorldError::InvalidAmount(
                    "container promo discount would breach the EV house-edge ceiling".to_string(),
                ));
            }
            max_discount_bps
        } else {
            discount_bps
        };
        if qty_limit == 0 || end_at_ms <= start_at_ms {
            return Err(WorldError::InvalidAmount(
                "promo quantity and time window must be positive".to_string(),
            ));
        }
        let serial = self.vault.next_promo_serial;
        let promo = Promo {
            id: format!("promo_{serial:08}"),
            kind: kind.to_string(),
            sku: sku.to_string(),
            discount_bps,
            qty_limit,
            qty_sold: 0,
            start_at_ms,
            end_at_ms,
            created_at_ms: self.world_time_ms,
            campaign_id: None,
            campaign_kind: None,
        };
        self.vault.next_promo_serial = serial.saturating_add(1);
        self.vault.promos.push(promo.clone());
        self.record_promo_overhang(&promo);
        if self.vault.promos.len() > MAX_PROMO_RECORDS {
            let overflow = self.vault.promos.len() - MAX_PROMO_RECORDS;
            self.vault.promos.drain(0..overflow);
        }
        let now = self.world_time_ms;
        if promo.is_active(now) {
            self.emit_mib(MibSignal::DemandSignal {
                sku: Some(sku.to_string()),
                qty: 0,
                gross_cents: 0,
                side: None,
                source: format!("vault_promo_{kind}"),
                strength_bps: i64::try_from(discount_bps / 5).unwrap_or(0).min(2_000),
            });
            self.emit_mib(MibSignal::AttentionSignal {
                sku: Some(sku.to_string()),
                score_bps: 4_000,
                reason: "vault_promo".to_string(),
                related_id: Some(promo.id.clone()),
            });
            if !self.seed_only
                && let Ok(quote) = crate::vault::pricing::sku_quote(self, sku, None)
            {
                let limit = quote.sale_cents.max(1);
                self.cancel_bot_wanted_ads_above_price(sku, limit, now);
                self.cancel_bot_buy_orders_above_price(sku, limit, now);
            }
            self.market_maker_on_promo_change(sku, now);
        }
        self.revision = self.revision.saturating_add(1);
        Ok(promo)
    }

    /// Records promo units sold; called by checkout after applying promo price.
    /// Early exhaustion starts the post-promo cooling window immediately.
    pub fn consume_vault_promo(&mut self, promo_id: &str, qty: u64) {
        let now = self.world_time_ms;
        let exhausted = if let Some(promo) = self.vault.promos.iter_mut().find(|p| p.id == promo_id)
        {
            promo.qty_sold = promo.qty_sold.saturating_add(qty).min(promo.qty_limit);
            if promo.remaining() == 0 {
                // Early exhaustion ends the promo now; clamp the record end so
                // history fallbacks cannot restart cooling at the old end.
                promo.end_at_ms = promo.end_at_ms.min(now);
                true
            } else {
                false
            }
        } else {
            false
        };
        if exhausted {
            self.record_promo_exhausted_overhang(promo_id, now);
        }
    }

    /// Deterministic tick maintenance: creates at most one clearance promo
    /// from the best overstock/flood candidate when below `max_concurrent`.
    /// Returns the created promo, if any.
    #[allow(clippy::too_many_lines)]
    pub fn refresh_vault_promos_tick(&mut self) -> Option<Promo> {
        let now = self.world_time_ms;
        let live_count = self.vault_live_promo_count(now);
        let active_clearance = self
            .vault
            .promos
            .iter()
            .filter(|promo| {
                promo.is_active(now)
                    && promo.kind == "clearance"
                    && self.is_sku_promo_eligible(&promo.sku)
            })
            .count();
        let max_concurrent = usize::from(self.rules.promos.max_concurrent.max(1));
        let max_clearance = usize::from(self.rules.promos.max_clearance_concurrent.max(1));
        if live_count >= max_concurrent || active_clearance >= max_clearance {
            return None;
        }
        let candidates = self.vault_clearance_candidates();
        if candidates.is_empty() {
            return None;
        }
        let duration = &self.rules.promos.duration_range_ms;
        let min_duration = i64::try_from(duration.first().copied().unwrap_or(3_600_000))
            .unwrap_or(3_600_000)
            .max(1);
        let max_duration = i64::try_from(duration.get(1).copied().unwrap_or(259_200_000))
            .unwrap_or(259_200_000)
            .max(min_duration);
        let stock_range = &self.rules.promos.stock_limit_range;
        let min_qty = stock_range.first().copied().unwrap_or(5).max(1);
        let max_qty = stock_range.get(1).copied().unwrap_or(200).max(min_qty);
        let sim_regime = self.sim_regime_label();
        let candidate = candidates
            .iter()
            .filter(|candidate| {
                if !self.vault_promo_cooldown_elapsed(
                    self.vault
                        .skus
                        .get(&candidate.sku)
                        .and_then(|state| state.last_promo_at_ms),
                    now,
                ) {
                    return false;
                }
                if self.vault_finite_or_scarce_supply(&candidate.sku)
                    || self.vault_purchasable_stock_units(&candidate.sku) == 0
                {
                    return false;
                }
                if self.catalog.container_by_sku(&candidate.sku).is_some()
                    && self.container_promo_max_discount_bps(&candidate.sku) == 0
                {
                    return false;
                }
                true
            })
            .max_by(|a, b| {
                let wa = self.vault_promo_regime_weight_bps(a, &sim_regime);
                let wb = self.vault_promo_regime_weight_bps(b, &sim_regime);
                wa.cmp(&wb).then_with(|| b.sku.cmp(&a.sku))
            })?;
        let regime_discount = self.vault_promo_regime_discount_bps(
            i64::try_from(candidate.suggested_discount_bps).unwrap_or(9_000),
            &sim_regime,
        );
        let serial = self.vault.next_promo_serial;
        let hash = splitmix64(
            self.seed
                ^ fnv1a(candidate.sku.as_bytes())
                ^ splitmix64(serial.wrapping_mul(0x9E37_79B9_7F4A_7C15)),
        );
        let span = u64::try_from(max_duration - min_duration)
            .unwrap_or(0)
            .saturating_add(1);
        let duration_ms =
            min_duration.saturating_add(i64::try_from(hash % span.max(1)).unwrap_or(0));
        let qty_floor = (candidate.stock_units / 4).max(1);
        let mut qty_limit = qty_floor.clamp(min_qty, max_qty);
        let standard_multiplier = self
            .rules
            .difficulties
            .get("standard")
            .map_or(1_000_000, |anchors| {
                anchors.promo_stock_multiplier_micro.max(100_000)
            });
        qty_limit = u64::try_from(crate::valuation::mul_div_sat(
            i64::try_from(qty_limit).unwrap_or(1),
            standard_multiplier,
            1_000_000,
        ))
        .unwrap_or(qty_limit)
        .clamp(min_qty, max_qty);
        let purchasable = self.vault_purchasable_stock_units(&candidate.sku);
        debug_assert!(
            purchasable > 0,
            "clearance candidate filter requires purchasable stock"
        );
        qty_limit = qty_limit.min(purchasable).max(1);
        let requested_discount = u64::try_from(regime_discount)
            .unwrap_or(self.rules.promos.min_discount_bps)
            .max(self.rules.promos.min_discount_bps)
            .min(9_000);
        let discount_bps = if self.catalog.container_by_sku(&candidate.sku).is_some() {
            let max_discount = self.container_promo_max_discount_bps(&candidate.sku);
            debug_assert!(
                max_discount > 0,
                "clearance candidate filter requires a safe container promo discount"
            );
            requested_discount.min(max_discount)
        } else {
            requested_discount
        };
        let promo = Promo {
            id: format!("promo_{serial:08}"),
            kind: "clearance".to_string(),
            sku: candidate.sku.clone(),
            discount_bps,
            qty_limit,
            qty_sold: 0,
            start_at_ms: now,
            end_at_ms: now.saturating_add(duration_ms),
            created_at_ms: now,
            campaign_id: None,
            campaign_kind: None,
        };
        self.vault.next_promo_serial = serial.saturating_add(1);
        self.vault.promos.push(promo.clone());
        self.record_promo_overhang(&promo);
        self.vault_ensure_sku_state(&candidate.sku).last_promo_at_ms = Some(now);
        if self.vault.promos.len() > MAX_PROMO_RECORDS {
            let overflow = self.vault.promos.len() - MAX_PROMO_RECORDS;
            self.vault.promos.drain(0..overflow);
        }
        self.emit_mib(MibSignal::DemandSignal {
            sku: Some(promo.sku.clone()),
            qty: 0,
            gross_cents: 0,
            side: None,
            source: "vault_clearance_promo".to_string(),
            strength_bps: i64::try_from(promo.discount_bps / 5)
                .unwrap_or(0)
                .min(2_000),
        });
        self.emit_mib(MibSignal::AttentionSignal {
            sku: Some(promo.sku.clone()),
            score_bps: 5_000,
            reason: "vault_clearance".to_string(),
            related_id: Some(promo.id.clone()),
        });
        if !self.seed_only
            && let Ok(quote) = crate::vault::pricing::sku_quote(self, &promo.sku, None)
        {
            let limit = quote.sale_cents.max(1);
            self.cancel_bot_wanted_ads_above_price(&promo.sku, limit, now);
            self.cancel_bot_buy_orders_above_price(&promo.sku, limit, now);
        }
        self.market_maker_on_promo_change(&promo.sku, now);
        Some(promo)
    }
}
