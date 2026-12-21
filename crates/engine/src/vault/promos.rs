//! Promotions: scheduled/config promos, dynamic clearance selection from
//! overstock, active promo queries and deterministic tick maintenance.

use serde::{Deserialize, Serialize};

use domain::rng::splitmix64;

use crate::error::WorldError;
use crate::mib::MibSignal;
use crate::util::fnv1a;
use crate::vault::state::{Promo, PromoOverhang};

/// Maximum promo records retained (active + bounded recent history).
pub const MAX_PROMO_RECORDS: usize = 128;

/// Public promo view returned by Vault read endpoints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PromoView {
    /// Promo id.
    pub id: String,
    /// Kind (`clearance`, `scheduled`, or a hero campaign template kind).
    pub kind: String,
    /// Target SKU.
    pub sku: String,
    /// Discount relative to reference in bps.
    pub discount_bps: u64,
    /// Total units available under the promo.
    pub qty_limit: u64,
    /// Units already sold.
    pub qty_sold: u64,
    /// Remaining promo units.
    pub remaining_qty: u64,
    /// Start game time in ms.
    pub start_at_ms: i64,
    /// End game time in ms.
    pub end_at_ms: i64,
    /// Whether the promo is active at the current world time.
    pub active: bool,
    /// Owning hero campaign id, when this promo belongs to a campaign.
    #[serde(default)]
    pub campaign_id: Option<String>,
    /// Owning hero campaign kind, when applicable.
    #[serde(default)]
    pub campaign_kind: Option<String>,
}

impl PromoView {
    /// Builds a view evaluated at `now_ms`.
    #[must_use]
    pub fn from_promo(promo: &Promo, now_ms: i64) -> Self {
        Self {
            id: promo.id.clone(),
            kind: promo.kind.clone(),
            sku: promo.sku.clone(),
            discount_bps: promo.discount_bps,
            qty_limit: promo.qty_limit,
            qty_sold: promo.qty_sold,
            remaining_qty: promo.remaining(),
            start_at_ms: promo.start_at_ms,
            end_at_ms: promo.end_at_ms,
            active: promo.is_active(now_ms),
            campaign_id: promo.campaign_id.clone(),
            campaign_kind: promo.campaign_kind.clone(),
        }
    }

    /// Builds a view evaluated at `now_ms`.
    #[must_use]
    pub fn at(promo: &Promo, now_ms: i64) -> Self {
        Self::from_promo(promo, now_ms)
    }
}

impl crate::world::World {
    /// Returns the active promo for a SKU at the stored world time.
    #[must_use]
    pub fn vault_active_promo(&self, sku: &str) -> Option<Promo> {
        self.vault_active_promo_at(sku, self.world_time_ms)
    }

    /// Returns the active promo for a SKU evaluated at an explicit time.
    #[must_use]
    pub fn vault_active_promo_at(&self, sku: &str, now_ms: i64) -> Option<Promo> {
        self.vault
            .promos
            .iter()
            .filter(|promo| promo.sku == sku && promo.is_active(now_ms))
            .min_by(|a, b| {
                a.start_at_ms
                    .cmp(&b.start_at_ms)
                    .then_with(|| a.id.cmp(&b.id))
            })
            .cloned()
    }

    /// Returns all active promos at the stored world time (sorted by sku/id).
    #[must_use]
    pub fn vault_active_promos(&self) -> Vec<Promo> {
        self.vault_active_promos_at(self.world_time_ms)
    }

    /// Returns all active promos evaluated at an explicit time.
    #[must_use]
    pub fn vault_active_promos_at(&self, now_ms: i64) -> Vec<Promo> {
        let mut promos: Vec<Promo> = self
            .vault
            .promos
            .iter()
            .filter(|promo| promo.is_active(now_ms))
            .cloned()
            .collect();
        promos.sort_by(|a, b| a.sku.cmp(&b.sku).then_with(|| a.id.cmp(&b.id)));
        promos
    }

    /// Returns active promo views at the stored world time.
    #[must_use]
    pub fn vault_active_promo_views(&self) -> Vec<PromoView> {
        self.vault_active_promo_views_at(self.world_time_ms)
    }

    /// Returns active promo views evaluated at an explicit time.
    #[must_use]
    pub fn vault_active_promo_views_at(&self, now_ms: i64) -> Vec<PromoView> {
        self.vault_active_promos_at(now_ms)
            .iter()
            .map(|promo| PromoView::at(promo, now_ms))
            .collect()
    }

    /// Returns all promo record views at the stored world time.
    #[must_use]
    pub fn vault_all_promo_views(&self) -> Vec<PromoView> {
        self.vault_all_promo_views_at(self.world_time_ms)
    }

    /// Returns all promo record views evaluated at an explicit time.
    #[must_use]
    pub fn vault_all_promo_views_at(&self, now_ms: i64) -> Vec<PromoView> {
        let mut promos = self.vault.promos.clone();
        promos.sort_by(|a, b| {
            b.start_at_ms
                .cmp(&a.start_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        promos
            .iter()
            .map(|promo| PromoView::at(promo, now_ms))
            .collect()
    }

    /// Records a promo's end/discount for post-promo bot buy-price cooling.
    /// Keeps the latest-ending (then deepest) promo per SKU; an early
    /// exhaustion lowers the cooling start for the same promo id.
    pub(crate) fn record_promo_overhang(&mut self, promo: &Promo) {
        let entry = self
            .vault
            .promo_overhangs
            .entry(promo.sku.clone())
            .or_insert_with(|| PromoOverhang {
                promo_id: promo.id.clone(),
                end_at_ms: promo.end_at_ms,
                discount_bps: promo.discount_bps,
            });
        if entry.promo_id == promo.id {
            entry.end_at_ms = entry.end_at_ms.min(promo.end_at_ms);
            entry.discount_bps = entry.discount_bps.max(promo.discount_bps);
        } else if promo.end_at_ms > entry.end_at_ms
            || (promo.end_at_ms == entry.end_at_ms && promo.discount_bps >= entry.discount_bps)
        {
            entry.promo_id.clone_from(&promo.id);
            entry.end_at_ms = promo.end_at_ms;
            entry.discount_bps = promo.discount_bps;
        }
    }

    /// Marks a promo as early-exhausted so its cooling window starts now.
    fn record_promo_exhausted_overhang(&mut self, promo_id: &str, now_ms: i64) {
        let Some(promo) = self
            .vault
            .promos
            .iter()
            .find(|promo| promo.id == promo_id)
            .cloned()
        else {
            return;
        };
        let cooling_start = now_ms.min(promo.end_at_ms);
        let entry = self
            .vault
            .promo_overhangs
            .entry(promo.sku.clone())
            .or_insert_with(|| PromoOverhang {
                promo_id: promo.id.clone(),
                end_at_ms: cooling_start,
                discount_bps: promo.discount_bps,
            });
        if entry.promo_id == promo.id {
            entry.end_at_ms = entry.end_at_ms.min(cooling_start);
            entry.discount_bps = entry.discount_bps.max(promo.discount_bps);
        } else if cooling_start >= entry.end_at_ms {
            entry.promo_id.clone_from(&promo.id);
            entry.end_at_ms = cooling_start;
            entry.discount_bps = promo.discount_bps;
        }
    }

    /// Deterministic tick maintenance for promo cooling: records any promo
    /// history not yet in the persisted map (legacy snapshots/exhaustion) and
    /// prunes entries whose cooling window has fully elapsed.
    pub fn sync_promo_overhangs_tick(&mut self, now_ms: i64) {
        let promos = self.vault.promos.clone();
        for promo in promos {
            if promo.remaining() == 0 && now_ms >= promo.start_at_ms && now_ms < promo.end_at_ms {
                // Clamp the record's effective end so the history fallback
                // cannot restart cooling at the original end timestamp once
                // the map entry has been pruned.
                if let Some(stored) = self
                    .vault
                    .promos
                    .iter_mut()
                    .find(|stored| stored.id == promo.id)
                {
                    stored.end_at_ms = stored.end_at_ms.min(now_ms);
                }
                self.record_promo_exhausted_overhang(&promo.id, now_ms);
            } else {
                self.record_promo_overhang(&promo);
            }
        }
        let window = i64::try_from(self.rules.promos.promo_overhang_ms).unwrap_or(0);
        if window > 0 {
            self.vault
                .promo_overhangs
                .retain(|_, overhang| now_ms < overhang.end_at_ms.saturating_add(window));
        }
    }

    fn sku_promo_sale_cents(&self, sku: &str, discount_bps: u64) -> Option<i64> {
        let reference = self.market.state_or_seed(sku)?.reference_price_cents.max(1);
        let discount = i64::try_from(discount_bps).unwrap_or(0).min(9_000);
        let min_sale = self.rules.vault.pricing.min_sale_cents.max(1);
        Some(
            crate::vault::pricing::round_bps(reference, 10_000i64.saturating_sub(discount).max(1))
                .max(min_sale),
        )
    }

    fn promo_overhang_for_sku(&self, sku: &str, now_ms: i64) -> Option<(i64, u64)> {
        let window = i64::try_from(self.rules.promos.promo_overhang_ms).unwrap_or(0);
        if window <= 0 {
            return None;
        }
        let in_window =
            |end_at_ms: i64| now_ms >= end_at_ms && now_ms < end_at_ms.saturating_add(window);
        // The persisted map is authoritative (including early exhaustion).
        // Promo history is only a legacy fallback for snapshots that predate
        // the map; otherwise an exhausted promo's original end timestamp would
        // re-trigger cooling after the real window already elapsed.
        if let Some(overhang) = self.vault.promo_overhangs.get(sku) {
            return in_window(overhang.end_at_ms)
                .then_some((overhang.end_at_ms, overhang.discount_bps));
        }
        self.vault
            .promos
            .iter()
            .filter(|promo| promo.sku == sku && promo.remaining() > 0 && in_window(promo.end_at_ms))
            .max_by(|a, b| {
                a.end_at_ms
                    .cmp(&b.end_at_ms)
                    .then_with(|| a.discount_bps.cmp(&b.discount_bps))
            })
            .map(|promo| (promo.end_at_ms, promo.discount_bps))
    }

    /// Shared promo-aware bot buy-price cap: never above the active Vault
    /// promo sale price, and after promo expiry/exhaustion ramps linearly from
    /// that promo sale price back to `desired_max_cents` over
    /// `promos.promo_overhang_ms`. Works for any per-unit desired bid (Market,
    /// Wanted, lot components, OTC desk bids, Quiet counterparty bids).
    #[must_use]
    pub fn promo_aware_max_buy_price_at(
        &self,
        sku: &str,
        desired_max_cents: i64,
        now_ms: i64,
    ) -> i64 {
        let desired = desired_max_cents.max(0);
        if desired == 0 {
            return 0;
        }
        if let Some(promo) = self.vault_active_promo_at(sku, now_ms)
            && let Some(sale) = self.sku_promo_sale_cents(sku, promo.discount_bps)
        {
            return desired.min(sale.max(1));
        }
        let Some((cooling_start, discount)) = self.promo_overhang_for_sku(sku, now_ms) else {
            return desired;
        };
        let Some(promo_sale) = self.sku_promo_sale_cents(sku, discount) else {
            return desired;
        };
        if desired <= promo_sale {
            return desired;
        }
        let window = i64::try_from(self.rules.promos.promo_overhang_ms).unwrap_or(0);
        if window <= 0 {
            return desired;
        }
        let elapsed = now_ms.saturating_sub(cooling_start).clamp(0, window);
        let ramp =
            crate::valuation::mul_div_sat(desired.saturating_sub(promo_sale), elapsed, window);
        desired.min(promo_sale.saturating_add(ramp))
    }

    /// Promo-aware max buy price evaluated at the stored world time.
    #[must_use]
    pub fn promo_aware_max_buy_price(&self, sku: &str, desired_max_cents: i64) -> i64 {
        self.promo_aware_max_buy_price_at(sku, desired_max_cents, self.world_time_ms)
    }

    /// Live SKUs currently affected by an active promo or cooling window.
    #[must_use]
    pub fn promo_affected_skus(&self, now_ms: i64) -> Vec<String> {
        let mut out: Vec<String> = self
            .vault
            .promos
            .iter()
            .filter(|promo| {
                promo.is_active(now_ms)
                    || (promo.remaining() == 0
                        && now_ms >= promo.start_at_ms
                        && now_ms < promo.end_at_ms)
            })
            .map(|promo| promo.sku.clone())
            .collect();
        let window = i64::try_from(self.rules.promos.promo_overhang_ms).unwrap_or(0);
        out.extend(
            self.vault
                .promo_overhangs
                .iter()
                .filter(|(_, overhang)| {
                    now_ms >= overhang.end_at_ms
                        && now_ms < overhang.end_at_ms.saturating_add(window.max(0))
                })
                .map(|(sku, _)| sku.clone()),
        );
        out.sort();
        out.dedup();
        out
    }

    /// Creates a promo (scheduled/config/clearance) after validation.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidSku`] for unknown SKUs or
    /// [`WorldError::InvalidAmount`] for invalid discount/qty/time ranges.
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
        if discount_bps == 0 || discount_bps >= 10_000 {
            return Err(WorldError::InvalidAmount(
                "promo discount must be 1..9999 bps".to_string(),
            ));
        }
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

    /// Regime-adjusted clearance candidate weight. Fear/crash markets favor
    /// clearing the deepest overstock, while bull/euphoria clear the smallest
    /// overhang first; calm keeps the base overstock ranking.
    #[must_use]
    pub fn vault_promo_regime_weight_bps(
        &self,
        candidate: &crate::vault::meta::ClearanceCandidate,
        regime: &str,
    ) -> i64 {
        let days = i64::try_from(candidate.days_of_supply)
            .unwrap_or(i64::MAX)
            .clamp(1, 365);
        let stock = i64::try_from(candidate.stock_units)
            .unwrap_or(i64::MAX)
            .clamp(1, 10_000);
        let base = 1_000i64
            .saturating_add(days.saturating_mul(10))
            .saturating_add(stock / 10);
        match regime {
            "fear" | "crash" => base
                .saturating_mul(2)
                .saturating_add(days.saturating_mul(days).min(200_000)),
            "bull" | "euphoria" => {
                (1_000_000i64 / days.saturating_mul(stock / 10 + 1).max(1)).max(1)
            }
            "recovery" => base.saturating_add(days.saturating_mul(5)),
            _ => base,
        }
    }

    /// Regime-adjusted clearance discount in bps (clamped 100..9000).
    #[must_use]
    pub fn vault_promo_regime_discount_bps(&self, base_discount_bps: i64, regime: &str) -> i64 {
        let delta = match regime {
            "fear" => 400,
            "crash" => 700,
            "recovery" => 200,
            "bull" => -100,
            "euphoria" => -200,
            _ => 0,
        };
        base_discount_bps.saturating_add(delta).clamp(100, 9_000)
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
            .filter(|promo| promo.is_active(now) && promo.kind == "clearance")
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
                self.vault
                    .skus
                    .get(&candidate.sku)
                    .and_then(|state| state.last_promo_at_ms)
                    .is_none_or(|last| now.saturating_sub(last) >= min_duration)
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
        let promo = Promo {
            id: format!("promo_{serial:08}"),
            kind: "clearance".to_string(),
            sku: candidate.sku.clone(),
            discount_bps: u64::try_from(regime_discount)
                .unwrap_or(self.rules.promos.min_discount_bps)
                .max(self.rules.promos.min_discount_bps)
                .min(9_000),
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
        if let Some(state) = self.vault.skus.get_mut(&candidate.sku) {
            state.last_promo_at_ms = Some(now);
        }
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
        Some(promo)
    }
}
