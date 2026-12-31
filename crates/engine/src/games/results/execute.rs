use domain::enums::Wallet;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::vault::{BuybackLineRequest, BuybackRequest};
use crate::world::World;

use super::preview::{GameResultItemKind, GameResultSellLine, GameResultSellRequest};
use super::refs::{
    ResolvedRef, ensure_active_actor, result_action_error_message, validate_result_request,
};

/// One sold item in an executed result-action batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameResultSoldLine {
    /// Instance or stack.
    pub kind: GameResultItemKind,
    /// Sold item id.
    pub item_id: String,
    /// Sold SKU.
    pub sku: String,
    /// Units sold (`1` for instances; stack quantity for stack lines).
    pub qty: u32,
    /// Per-unit intrinsic value used for threshold selection in cents.
    pub current_intrinsic_value_cents: i64,
    /// Actual buyback proceeds credited to Vault in cents.
    pub proceeds_cents: i64,
    /// Buyback ledger entry id, when present.
    pub ledger_entry_id: Option<u64>,
}

/// Sold lines aggregated by SKU for display/action summaries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameResultSoldGroup {
    /// Sold SKU.
    pub sku: String,
    /// Resolved catalog display name for the SKU when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Total units sold for this SKU.
    pub qty: u32,
    /// Total actual proceeds credited for this SKU in cents.
    pub proceeds_cents: i64,
}

/// Skipped/protected lines aggregated by SKU and reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameResultSkippedGroup {
    /// Skipped SKU.
    pub sku: String,
    /// Resolved catalog display name for the SKU when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Total skipped units for this SKU/reason.
    pub qty: u32,
    /// Stable skip reason (for example `threshold_not_met`, `item_locked`,
    /// `item_not_tradable`, `promo_purchase`).
    pub reason: String,
}

/// Atomic batch Sell-below-to-Vault execute result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameResultSellResult {
    /// Sold lines in request order.
    pub sold: Vec<GameResultSoldLine>,
    /// Valid lines skipped by the strict threshold.
    pub skipped: Vec<GameResultSellLine>,
    /// Total actual proceeds credited to Vault in cents.
    pub total_proceeds_cents: i64,
    /// Vault Balance after all sales in cents.
    pub wallet_vault_after_cents: i64,
    /// Sold lines grouped by SKU for grouped UI summaries.
    #[serde(default)]
    pub sold_groups: Vec<GameResultSoldGroup>,
    /// Skipped lines grouped by SKU/reason.
    #[serde(default)]
    pub skipped_groups: Vec<GameResultSkippedGroup>,
}

fn push_sold_group(
    groups: &mut Vec<GameResultSoldGroup>,
    sku: &str,
    display_name: Option<String>,
    qty: u32,
    proceeds_cents: i64,
) {
    if let Some(existing) = groups.iter_mut().find(|group| group.sku == sku) {
        existing.qty = existing.qty.saturating_add(qty);
        existing.proceeds_cents = existing.proceeds_cents.saturating_add(proceeds_cents);
        if existing.display_name.is_none() {
            existing.display_name = display_name;
        }
        return;
    }
    groups.push(GameResultSoldGroup {
        sku: sku.to_string(),
        display_name,
        qty,
        proceeds_cents,
    });
}

pub(super) fn push_skipped_group(
    groups: &mut Vec<GameResultSkippedGroup>,
    sku: &str,
    display_name: Option<String>,
    qty: u32,
    reason: &str,
) {
    if let Some(existing) = groups
        .iter_mut()
        .find(|group| group.sku == sku && group.reason == reason)
    {
        existing.qty = existing.qty.saturating_add(qty);
        if existing.display_name.is_none() {
            existing.display_name = display_name;
        }
        return;
    }
    groups.push(GameResultSkippedGroup {
        sku: sku.to_string(),
        display_name,
        qty,
        reason: reason.to_string(),
    });
}

impl World {
    /// Executes an atomic batch Sell-below-to-Vault action via existing
    /// one-line buybacks on a trial clone, committing only on full success.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] when the games artifact or any
    /// referenced item's usable price is missing, [`WorldError::InvalidGameRequest`]
    /// for invalid shape/empty selection, [`WorldError::GameResultActionFailed`]
    /// for per-item validation/buyback failures, and profile errors.
    #[allow(clippy::too_many_lines)]
    pub fn sell_game_results_to_vault(
        &mut self,
        profile_id: &str,
        request: &GameResultSellRequest,
        now_ms: i64,
    ) -> Result<GameResultSellResult, WorldError> {
        let actor = ensure_active_actor(self, profile_id)?;
        let actor_id = actor.id.clone();
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }
        let normalized = validate_result_request(request)?;
        let mut resolved = Vec::with_capacity(normalized.len());
        let mut first_validation_error: Option<(String, Option<String>, WorldError)> = None;
        let mut any_missing_price = false;
        for item in &normalized {
            match self.resolve_result_ref(&actor_id, item) {
                Ok(value) => resolved.push(Some(value)),
                Err(ref_error) => {
                    if ref_error.missing_price {
                        any_missing_price = true;
                    } else if first_validation_error.is_none() {
                        first_validation_error =
                            Some((item.item_id.clone(), ref_error.sku, ref_error.error));
                    }
                    resolved.push(None);
                }
            }
        }
        if any_missing_price {
            return Err(WorldError::GamesUnavailable);
        }
        if let Some((item_id, sku, error)) = first_validation_error {
            return Err(WorldError::GameResultActionFailed {
                item_id,
                code: error.code().to_string(),
                message: result_action_error_message(self, sku.as_deref(), &error),
            });
        }

        let mut lines: Vec<(ResolvedRef, bool)> = Vec::with_capacity(normalized.len());
        let mut selected_indices = Vec::new();
        let mut skipped = Vec::new();
        for (index, item) in normalized.iter().enumerate() {
            let Some(value) = resolved[index].take() else {
                return Err(WorldError::InvalidGameRequest(
                    "result item resolution failed".to_string(),
                ));
            };
            let selected = request
                .threshold_cents
                .is_none_or(|threshold| value.value_cents < threshold);
            if selected {
                selected_indices.push(index);
            } else {
                skipped.push(GameResultSellLine {
                    kind: item.kind,
                    item_id: value.item_id.clone(),
                    display_name: self.catalog.display_name_for_sku(&value.sku),
                    sku: value.sku.clone(),
                    qty: value.qty,
                    current_intrinsic_value_cents: Some(value.value_cents),
                    selected: false,
                    skip_reason: Some("threshold_not_met".to_string()),
                    buyback_unit_cents: None,
                    buyback_total_cents: None,
                    error: None,
                });
            }
            lines.push((value, selected));
        }
        if selected_indices.is_empty() {
            return Err(WorldError::InvalidGameRequest(
                "no selected result items".to_string(),
            ));
        }

        let mut trial = self.clone();
        let mut sold = Vec::with_capacity(selected_indices.len());
        let mut total_proceeds_cents = 0_i64;
        for index in selected_indices {
            let resolved = &lines[index].0;
            let buyback_request = BuybackRequest {
                items: vec![one_line_buyback_request(
                    resolved.kind,
                    &resolved.item_id,
                    &resolved.sku,
                    resolved.qty,
                )],
            };
            let result = trial
                .execute_buyback(&actor_id, &buyback_request, now_ms)
                .map_err(|err| WorldError::GameResultActionFailed {
                    item_id: resolved.item_id.clone(),
                    code: err.code().to_string(),
                    message: result_action_error_message(self, Some(&resolved.sku), &err),
                })?;
            let proceeds_cents = result.total_cents;
            total_proceeds_cents = total_proceeds_cents.saturating_add(proceeds_cents);
            sold.push(GameResultSoldLine {
                kind: resolved.kind,
                item_id: resolved.item_id.clone(),
                sku: resolved.sku.clone(),
                qty: resolved.qty,
                current_intrinsic_value_cents: resolved.value_cents,
                proceeds_cents,
                ledger_entry_id: (result.ledger_entry_id > 0).then_some(result.ledger_entry_id),
            });
        }
        let wallet_vault_after_cents = trial.venue_balance(&actor_id, Wallet::Vault);
        let mut sold_groups = Vec::new();
        for line in &sold {
            push_sold_group(
                &mut sold_groups,
                &line.sku,
                self.catalog.display_name_for_sku(&line.sku),
                line.qty,
                line.proceeds_cents,
            );
        }
        let mut skipped_groups = Vec::new();
        for line in &skipped {
            let reason = line.skip_reason.as_deref().unwrap_or("skipped");
            push_skipped_group(
                &mut skipped_groups,
                &line.sku,
                line.display_name
                    .clone()
                    .or_else(|| self.catalog.display_name_for_sku(&line.sku)),
                line.qty,
                reason,
            );
        }
        *self = trial;
        Ok(GameResultSellResult {
            sold,
            skipped,
            total_proceeds_cents,
            wallet_vault_after_cents,
            sold_groups,
            skipped_groups,
        })
    }
}

pub(super) fn one_line_buyback_request(
    kind: GameResultItemKind,
    item_id: &str,
    sku: &str,
    qty: u32,
) -> BuybackLineRequest {
    match kind {
        GameResultItemKind::Instance => BuybackLineRequest {
            instance_id: Some(item_id.to_string()),
            sku: None,
            qty: Some(1),
            stack_id: None,
        },
        GameResultItemKind::Stack => BuybackLineRequest {
            instance_id: None,
            sku: Some(sku.to_string()),
            qty: Some(u64::from(qty)),
            stack_id: Some(item_id.to_string()),
        },
    }
}
