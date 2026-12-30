//! Intake state machine with hysteresis, category state aggregation, target
//! stock smoothing and bounded sale/price history recording.

use std::collections::BTreeMap;

use super::{CategoryCapStatus, DAY_MS, IntakeState, IntakeTransition};
use crate::mib::MibSignal;
use crate::valuation::mul_div_sat;
use crate::vault::virtual_stock::{
    effective_reference_price_cents, intake_state_for_target, target_units_micro_for_sku,
};

impl crate::world::World {
    /// Recomputes the smoothed target stock from base target × demand score.
    pub fn refresh_vault_target(&mut self, sku: &str, desired_units_micro: i64) -> i64 {
        let state = self.vault_ensure_sku_state(sku);
        let current = state.target_units_micro.max(1_000_000);
        let desired = desired_units_micro.max(1_000_000);
        let diff = desired.saturating_sub(current);
        let step = match diff.cmp(&0) {
            std::cmp::Ordering::Greater => (diff / 64).max(1),
            std::cmp::Ordering::Less => (diff / 64).min(-1),
            std::cmp::Ordering::Equal => 0,
        };
        let next = current.saturating_add(step);
        state.target_units_micro = next.max(1_000_000);
        state.target_units_micro
    }

    /// Desired target stock in micro-units for a SKU from base target and
    /// current demand score (before smoothing).
    #[must_use]
    pub fn desired_vault_target_micro(&self, sku: &str) -> i64 {
        let meta = self.catalog.sku(sku);
        let base_micro = match meta {
            Some(meta) => target_units_micro_for_sku(
                &self.rules.vault,
                self.seed,
                sku,
                meta.stackable,
                &meta.category,
                effective_reference_price_cents(&self.market, sku, meta),
                self.catalog.sku_rarity_tier(meta),
                self.vault_supply_tier(sku),
            ),
            None => 6_000_000,
        };
        let demand = self
            .vault
            .skus
            .get(sku)
            .map_or(10_000, |state| state.demand_bps.clamp(2_000, 30_000));
        mul_div_sat(base_micro, demand, 10_000).max(1_000_000)
    }

    fn emit_intake_transition_signals(
        &mut self,
        sku: &str,
        old: IntakeState,
        new_state: IntakeState,
        now_ms: i64,
    ) {
        let _ = now_ms;
        let strength = match new_state {
            IntakeState::Open => 2_500,
            IntakeState::Limited => 5_000,
            IntakeState::Full => 8_000,
            IntakeState::Reopening => 3_500,
        };
        self.emit_mib(MibSignal::DemandSignal {
            sku: Some(sku.to_string()),
            qty: 0,
            gross_cents: 0,
            side: None,
            source: format!("vault_intake_{}", new_state.as_str()),
            strength_bps: strength,
        });
        if new_state == IntakeState::Full {
            self.emit_mib(MibSignal::AttentionSignal {
                sku: Some(sku.to_string()),
                score_bps: 8_000,
                reason: "vault_overflow".to_string(),
                related_id: Some(format!("{}->{}", old.as_str(), new_state.as_str())),
            });
        }
    }

    /// Applies one intake state transition and emits MIB signals.
    fn apply_intake_transition(&mut self, sku: &str, new_state: IntakeState, now_ms: i64) {
        let Some(old) = self.vault.skus.get(sku).map(|state| state.intake_state) else {
            return;
        };
        if old == new_state {
            return;
        }
        if let Some(state) = self.vault.skus.get_mut(sku) {
            state.intake_state = new_state;
            state.state_since_ms = now_ms;
        }
        let strength = match new_state {
            IntakeState::Open => 2_500,
            IntakeState::Limited => 5_000,
            IntakeState::Full => 8_000,
            IntakeState::Reopening => 3_500,
        };
        self.emit_mib(MibSignal::DemandSignal {
            sku: Some(sku.to_string()),
            qty: 0,
            gross_cents: 0,
            side: None,
            source: format!("vault_intake_{}", new_state.as_str()),
            strength_bps: strength,
        });
        if new_state == IntakeState::Full {
            self.emit_mib(MibSignal::AttentionSignal {
                sku: Some(sku.to_string()),
                score_bps: 8_000,
                reason: "vault_overflow".to_string(),
                related_id: Some(format!("{}->{}", old.as_str(), new_state.as_str())),
            });
        }
    }

    /// Recomputes one materialized virtual SKU's target from the newly applied
    /// artifact base target and demand, then synchronizes its intake state
    /// from the new target and effective stock using normal transition
    /// semantics (updating `state_since_ms` and emitting transition MIB
    /// signals when the state changes). Category cap at/near-cap and reserve
    /// warning conditions are incorporated so a `Limited` state caused by
    /// those guards is not incorrectly upgraded to `Open`.
    pub(crate) fn sync_materialized_virtual_state(
        &mut self,
        sku: &str,
        base_target_micro: i64,
        category_status: Option<&CategoryCapStatus>,
    ) {
        let (demand, old_state) = match self.vault.skus.get(sku) {
            Some(state) => (state.demand_bps.clamp(2_000, 30_000), state.intake_state),
            None => return,
        };
        let target = mul_div_sat(base_target_micro, demand, 10_000).max(1_000_000);
        let stock = self.vault_stock_units(sku);
        let mut next_state = intake_state_for_target(&self.rules.vault, target, stock);
        let reserve_ratio = mul_div_sat(
            self.vault_reserve_cents().max(0),
            10_000,
            self.vault.house.treasury.target_cents.max(1),
        );
        let warning =
            i64::try_from(self.rules.vault.intake.step_down.warning_threshold_bps).unwrap_or(5_000);
        if category_status.is_some_and(|status| status.at_cap) {
            next_state = IntakeState::Full;
        } else if next_state == IntakeState::Open
            && (category_status.is_some_and(|status| status.near_cap) || reserve_ratio < warning)
        {
            next_state = IntakeState::Limited;
        }
        if let Some(state) = self.vault.skus.get_mut(sku) {
            state.target_units_micro = target;
        }
        if old_state != next_state {
            self.apply_intake_transition(sku, next_state, self.world_time_ms);
        }
    }

    /// Evaluates and applies the intake state machine for one SKU at game time
    /// `now_ms`. Restrictive transitions are immediate; relaxing transitions
    /// respect `state_min_duration_ms` hysteresis.
    pub fn refresh_vault_intake_sku(&mut self, sku: &str, now_ms: i64) -> Option<IntakeTransition> {
        let category = self.catalog.sku(sku)?.category.clone();
        if self.vault_virtual_stock_enabled() && !self.vault.skus.contains_key(sku) {
            self.vault_ensure_sku_state(sku);
        }
        let category_status = self.vault_category_cap_status(&category);
        self.refresh_vault_intake_sku_cached(sku, now_ms, &category_status)
    }

    /// Refreshes one SKU's intake state and its category aggregate state using
    /// one category-status pass when no SKU transition occurred.
    pub fn refresh_vault_intake_sku_and_category(
        &mut self,
        sku: &str,
        now_ms: i64,
    ) -> Option<IntakeTransition> {
        let category = self.catalog.sku(sku)?.category.clone();
        if self.vault_virtual_stock_enabled() && !self.vault.skus.contains_key(sku) {
            self.vault_ensure_sku_state(sku);
        }
        let category_status = self.vault_category_cap_status(&category);
        let transition = self.refresh_vault_intake_sku_cached(sku, now_ms, &category_status);
        let category_state = if transition.is_some() {
            self.vault_category_state(&category)
        } else {
            category_status.state
        };
        self.vault.category_states.insert(category, category_state);
        transition
    }

    /// Recomputes and stores the aggregate state for one category.
    pub fn refresh_vault_category_state(&mut self, category: &str) -> IntakeState {
        let state = self.vault_category_state(category);
        self.vault
            .category_states
            .insert(category.to_string(), state);
        state
    }

    fn refresh_vault_intake_sku_cached(
        &mut self,
        sku: &str,
        now_ms: i64,
        category_status: &CategoryCapStatus,
    ) -> Option<IntakeTransition> {
        let current = self
            .vault
            .skus
            .get(sku)
            .map_or(IntakeState::Open, |state| state.intake_state);
        let since = self
            .vault
            .skus
            .get(sku)
            .map_or(now_ms, |state| state.state_since_ms);
        let stock = self.vault_stock_units(sku);
        let soft = self.vault_soft_cap_units(sku);
        let hard = self.vault_hard_cap_units(sku).max(soft.saturating_add(1));
        let min_duration = i64::try_from(self.rules.vault.intake.states.state_min_duration_ms)
            .unwrap_or(3_600_000)
            .max(0);
        let elapsed = now_ms.saturating_sub(since);
        let reserve_ratio = mul_div_sat(
            self.vault_reserve_cents().max(0),
            10_000,
            self.vault.house.treasury.target_cents.max(1),
        );
        let warning =
            i64::try_from(self.rules.vault.intake.step_down.warning_threshold_bps).unwrap_or(5_000);
        let resume_threshold = mul_div_sat(
            i64::try_from(soft).unwrap_or(1),
            i64::try_from(self.rules.vault.intake.states.resume_threshold_bps).unwrap_or(8_000),
            10_000,
        )
        .max(0);
        let next = match current {
            IntakeState::Open => {
                if stock >= hard || category_status.at_cap {
                    IntakeState::Full
                } else if stock >= soft || category_status.near_cap || reserve_ratio < warning {
                    IntakeState::Limited
                } else {
                    IntakeState::Open
                }
            }
            IntakeState::Limited => {
                if stock >= hard || category_status.at_cap {
                    IntakeState::Full
                } else if stock < soft && !category_status.near_cap && elapsed >= min_duration {
                    IntakeState::Open
                } else {
                    IntakeState::Limited
                }
            }
            IntakeState::Full => {
                if stock >= hard || category_status.at_cap {
                    IntakeState::Full
                } else if i64::try_from(stock).unwrap_or(i64::MAX) <= resume_threshold
                    && elapsed >= min_duration
                {
                    IntakeState::Reopening
                } else {
                    IntakeState::Full
                }
            }
            IntakeState::Reopening => {
                if stock >= hard || category_status.at_cap {
                    IntakeState::Full
                } else if stock <= soft && elapsed >= min_duration {
                    IntakeState::Open
                } else {
                    IntakeState::Reopening
                }
            }
        };
        if next == current {
            None
        } else {
            self.apply_intake_transition(sku, next, now_ms);
            Some(IntakeTransition {
                sku: sku.to_string(),
                from: current,
                to: next,
            })
        }
    }

    /// Refreshes all intake states and aggregated category states at `now_ms`.
    /// Returns the transitions applied (for tests and MIB inspection).
    #[allow(clippy::too_many_lines)]
    pub fn refresh_vault_intake_states(&mut self, now_ms: i64) -> Vec<IntakeTransition> {
        use std::collections::HashMap;
        let virtual_seed = self.vault_virtual_stock_enabled().then_some(self.seed);
        let (statuses, rows) = super::caps::compute_category_statuses(
            &self.catalog,
            &self.vault,
            &self.market,
            &self.rules,
            virtual_seed,
        );
        let min_duration = i64::try_from(self.rules.vault.intake.states.state_min_duration_ms)
            .unwrap_or(3_600_000)
            .max(0);
        let warning =
            i64::try_from(self.rules.vault.intake.step_down.warning_threshold_bps).unwrap_or(5_000);
        let resume_bps =
            i64::try_from(self.rules.vault.intake.states.resume_threshold_bps).unwrap_or(8_000);
        let reserve_ratio = mul_div_sat(
            self.vault.house.treasury.reserve_cents.max(0),
            10_000,
            self.vault.house.treasury.target_cents.max(1),
        );
        let k_soft = i64::try_from(self.rules.vault.intake.k_soft_bps).unwrap_or(13_000);
        let k_hard = i64::try_from(self.rules.vault.intake.k_hard_bps).unwrap_or(20_000);
        let mut transitions: Vec<IntakeTransition> = Vec::new();
        let status_list: Vec<(String, CategoryCapStatus)> = statuses.into_iter().collect();
        let mut category_index: HashMap<&str, usize> = HashMap::with_capacity(status_list.len());
        for (index, (category, _)) in status_list.iter().enumerate() {
            category_index.insert(category.as_str(), index);
        }
        // `(any_open_or_non_full, any_limited, any_reopening, _)` per category;
        // categories without a processed SKU keep `(true, false, false, false)`.
        let mut flags: Vec<(bool, bool, bool, bool)> =
            vec![(true, false, false, false); status_list.len()];
        {
            let skus = &mut self.vault.skus;
            let mut row_iter = rows.iter().peekable();
            for (sku, state) in skus.iter_mut() {
                let sku_str = sku.as_str();
                while row_iter
                    .peek()
                    .is_some_and(|(row_sku, _, _)| row_sku.as_ref() < sku_str)
                {
                    row_iter.next();
                }
                let Some((_, category, stock)) = row_iter
                    .peek()
                    .filter(|(row_sku, _, _)| row_sku.as_ref() == sku_str)
                else {
                    continue;
                };
                let category = category.as_ref();
                let stock = *stock;
                let Some(&cat_idx) = category_index.get(category) else {
                    continue;
                };
                let category_status = &status_list[cat_idx].1;
                let current = state.intake_state;
                let since = state.state_since_ms;
                let target_micro = state.target_units_micro.max(1_000_000);
                let soft =
                    u64::try_from((mul_div_sat(target_micro, k_soft, 10_000) / 1_000_000).max(1))
                        .unwrap_or(1);
                let hard = u64::try_from(
                    (mul_div_sat(target_micro, k_hard, 10_000) / 1_000_000)
                        .max(1)
                        .max(i64::try_from(soft).unwrap_or(1)),
                )
                .unwrap_or(soft.saturating_add(1))
                .max(soft.saturating_add(1));
                let elapsed = now_ms.saturating_sub(since);
                let resume_threshold =
                    mul_div_sat(i64::try_from(soft).unwrap_or(1), resume_bps, 10_000).max(0);
                let next = match current {
                    IntakeState::Open => {
                        if stock >= hard || category_status.at_cap {
                            IntakeState::Full
                        } else if stock >= soft
                            || category_status.near_cap
                            || reserve_ratio < warning
                        {
                            IntakeState::Limited
                        } else {
                            IntakeState::Open
                        }
                    }
                    IntakeState::Limited => {
                        if stock >= hard || category_status.at_cap {
                            IntakeState::Full
                        } else if stock < soft
                            && !category_status.near_cap
                            && elapsed >= min_duration
                        {
                            IntakeState::Open
                        } else {
                            IntakeState::Limited
                        }
                    }
                    IntakeState::Full => {
                        if stock >= hard || category_status.at_cap {
                            IntakeState::Full
                        } else if i64::try_from(stock).unwrap_or(i64::MAX) <= resume_threshold
                            && elapsed >= min_duration
                        {
                            IntakeState::Reopening
                        } else {
                            IntakeState::Full
                        }
                    }
                    IntakeState::Reopening => {
                        if stock >= hard || category_status.at_cap {
                            IntakeState::Full
                        } else if stock <= soft && elapsed >= min_duration {
                            IntakeState::Open
                        } else {
                            IntakeState::Reopening
                        }
                    }
                };
                if next != current {
                    state.intake_state = next;
                    state.state_since_ms = now_ms;
                    transitions.push(IntakeTransition {
                        sku: sku.clone(),
                        from: current,
                        to: next,
                    });
                }
                let entry = &mut flags[cat_idx];
                match next {
                    IntakeState::Limited => {
                        entry.1 = true;
                        entry.0 = false;
                    }
                    IntakeState::Reopening => {
                        entry.2 = true;
                        entry.0 = false;
                    }
                    IntakeState::Full => {}
                    IntakeState::Open => entry.0 = false,
                }
            }
        }
        drop(rows);
        for transition in &transitions {
            self.emit_intake_transition_signals(
                &transition.sku,
                transition.from,
                transition.to,
                now_ms,
            );
        }
        let previous: BTreeMap<String, IntakeState> = self.vault.category_states.clone();
        for (index, (category, status)) in status_list.into_iter().enumerate() {
            let (any_sku, all_full, any_limited, any_reopening) = flags[index];
            let new_state = if status.at_cap || (any_sku && all_full) {
                IntakeState::Full
            } else if any_limited || status.near_cap {
                IntakeState::Limited
            } else if any_reopening {
                IntakeState::Reopening
            } else {
                IntakeState::Open
            };
            self.vault
                .category_states
                .insert(category.clone(), new_state);
            if previous.get(&category).is_some_and(|old| *old != new_state) {
                let strength = match new_state {
                    IntakeState::Open => 2_000,
                    IntakeState::Limited => 4_500,
                    IntakeState::Full => 7_500,
                    IntakeState::Reopening => 3_000,
                };
                self.emit_mib(MibSignal::DemandSignal {
                    sku: None,
                    qty: 0,
                    gross_cents: 0,
                    side: None,
                    source: format!("vault_category_{}_{}", category, new_state.as_str()),
                    strength_bps: strength,
                });
            }
        }
        transitions
    }

    /// Records a retail sale sample for velocity/days-of-supply accounting.
    pub fn record_vault_sale_sample(&mut self, sku: &str, qty: u64) {
        let now = self.world_time_ms;
        let state = self.vault_ensure_sku_state(sku);
        state
            .recent_sales
            .push(crate::vault::state::SaleSample { at_ms: now, qty });
        let cutoff = now.saturating_sub(DAY_MS * 7);
        state.recent_sales.retain(|sample| sample.at_ms > cutoff);
        if state.recent_sales.len() > 256 {
            let overflow = state.recent_sales.len() - 256;
            state.recent_sales.drain(0..overflow);
        }
    }

    /// Records a quote point in bounded price history for a SKU.
    pub fn record_vault_price_history(
        &mut self,
        sku: &str,
        sale_cents: i64,
        buyback_cents: Option<i64>,
        promo_id: Option<String>,
    ) {
        let fvm = self.sku_fvm_cents(sku);
        let now = self.world_time_ms;
        let state = self.vault_ensure_sku_state(sku);
        state.last_sale_cents = Some(sale_cents);
        if buyback_cents.is_some() {
            state.last_buyback_cents = buyback_cents;
        }
        state
            .price_history
            .push(crate::vault::state::VaultPricePoint {
                at_ms: now,
                sale_cents,
                buyback_cents,
                fvm_cents: fvm,
                promo_id,
            });
        if state.price_history.len() > 64 {
            let overflow = state.price_history.len() - 64;
            state.price_history.drain(0..overflow);
        }
    }
}
