use domain::enums::Wallet;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::vault::BuybackRequest;
use crate::world::World;

use super::execute::one_line_buyback_request;
use super::refs::{ensure_active_actor, result_action_error_message, validate_result_request};

/// Kind of one referenced game result item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameResultItemKind {
    /// Unique inventory instance.
    Instance,
    /// Stackable inventory stack lot.
    Stack,
}

/// One referenced game result item with optional quantity.
///
/// Unique instance refs accept only `qty` `None`/`1`. Stack refs accept
/// `qty >= 1` (default `1`); repeated refs to the same canonical stack id are
/// aggregated by summing their quantities.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameResultItemRef {
    /// Instance or stack.
    pub kind: GameResultItemKind,
    /// Instance or stack-lot id.
    pub item_id: String,
    /// Optional quantity; defaults to `1`. Instances require `1`; stacks accept
    /// any positive `u32` (aggregated across repeated refs to the same id).
    #[serde(default)]
    pub qty: Option<u32>,
}

/// Result-action batch Sell-below-to-Vault request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameResultSellRequest {
    /// Referenced outcome items in request order.
    pub items: Vec<GameResultItemRef>,
    /// Optional strict intrinsic-value threshold in cents.
    #[serde(default)]
    pub threshold_cents: Option<i64>,
}

/// Per-item result-action error.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameResultItemError {
    /// Referenced item id.
    pub item_id: String,
    /// Resolved SKU, when known.
    pub sku: Option<String>,
    /// Resolved catalog display name for the SKU when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Stable `WorldError` code.
    pub code: String,
    /// Human-readable message.
    pub message: String,
}

/// One preview line for a referenced result item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameResultSellLine {
    /// Instance or stack.
    pub kind: GameResultItemKind,
    /// Referenced item id.
    pub item_id: String,
    /// Resolved SKU (empty when the reference cannot be resolved).
    pub sku: String,
    /// Resolved catalog display name for the SKU when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    /// Units represented by this reference (`1` for instances; requested stack
    /// quantity for stack lines, aggregated across repeated refs).
    pub qty: u32,
    /// Per-unit current intrinsic value in cents (`None` when unavailable,
    /// never 0). Threshold selection compares this value.
    pub current_intrinsic_value_cents: Option<i64>,
    /// Whether the item passes validation and threshold selection.
    pub selected: bool,
    /// Why a valid item was not selected (for example `threshold_not_met`).
    pub skip_reason: Option<String>,
    /// Simulated buyback unit quote in cents.
    pub buyback_unit_cents: Option<i64>,
    /// Simulated buyback line proceeds in cents.
    pub buyback_total_cents: Option<i64>,
    /// Validation or simulated buyback error for this item.
    pub error: Option<GameResultItemError>,
}

/// Read-only batch Sell-below-to-Vault preview.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameResultSellPreview {
    /// Per-item preview lines in request order.
    pub lines: Vec<GameResultSellLine>,
    /// Number of threshold-selected items.
    pub selected_count: u32,
    /// Sum of simulated selected buyback proceeds in cents.
    pub total_proceeds_cents: i64,
    /// Current profile Vault Balance in cents.
    pub wallet_vault_cents: i64,
    /// True when at least one item is selected and no line has an error.
    pub can_execute: bool,
}

impl World {
    /// Previews an atomic batch Sell-below-to-Vault action without mutation.
    ///
    /// # Errors
    ///
    /// Returns profile/artifact errors, [`WorldError::InvalidGameRequest`] for
    /// invalid request shape, and only internal preview failures (per-item
    /// validation/pricing/buyback problems are returned as line errors).
    #[allow(clippy::too_many_lines)]
    pub fn sell_game_results_preview(
        &self,
        profile_id: &str,
        request: &GameResultSellRequest,
    ) -> Result<GameResultSellPreview, WorldError> {
        let actor = ensure_active_actor(self, profile_id)?;
        let actor_id = actor.id.as_str();
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }
        let normalized = validate_result_request(request)?;
        let mut lines = Vec::with_capacity(normalized.len());
        for item in &normalized {
            match self.resolve_result_ref(actor_id, item) {
                Ok(resolved) => {
                    let selected = request
                        .threshold_cents
                        .is_none_or(|threshold| resolved.value_cents < threshold);
                    lines.push(GameResultSellLine {
                        kind: resolved.kind,
                        item_id: resolved.item_id,
                        display_name: self.catalog.display_name_for_sku(&resolved.sku),
                        sku: resolved.sku,
                        qty: resolved.qty,
                        current_intrinsic_value_cents: Some(resolved.value_cents),
                        selected,
                        skip_reason: (!selected).then(|| "threshold_not_met".to_string()),
                        buyback_unit_cents: None,
                        buyback_total_cents: None,
                        error: None,
                    });
                }
                Err(ref_error) => {
                    lines.push(GameResultSellLine {
                        kind: item.kind,
                        item_id: item.item_id.clone(),
                        display_name: ref_error
                            .sku
                            .as_deref()
                            .and_then(|sku| self.catalog.display_name_for_sku(sku)),
                        sku: ref_error.sku.clone().unwrap_or_default(),
                        qty: item.qty,
                        current_intrinsic_value_cents: None,
                        selected: false,
                        skip_reason: None,
                        buyback_unit_cents: None,
                        buyback_total_cents: None,
                        error: Some(GameResultItemError {
                            item_id: item.item_id.clone(),
                            display_name: ref_error
                                .sku
                                .as_deref()
                                .and_then(|sku| self.catalog.display_name_for_sku(sku)),
                            message: result_action_error_message(
                                self,
                                ref_error.sku.as_deref(),
                                &ref_error.error,
                            ),
                            sku: ref_error.sku,
                            code: ref_error.error.code().to_string(),
                        }),
                    });
                }
            }
        }

        let mut trial = self.clone();
        let simulated_at_ms = self.world_time_ms;
        let mut total_proceeds_cents = 0_i64;
        for line in &mut lines {
            if !line.selected || line.error.is_some() {
                continue;
            }
            let request = BuybackRequest {
                items: vec![one_line_buyback_request(
                    line.kind,
                    &line.item_id,
                    &line.sku,
                    line.qty,
                )],
            };
            match trial.execute_buyback(actor_id, &request, simulated_at_ms) {
                Ok(result) => {
                    let unit_cents = match line.kind {
                        GameResultItemKind::Stack => result
                            .sold_stacks
                            .first()
                            .map_or(result.total_cents, |sold| sold.unit_price_cents),
                        GameResultItemKind::Instance => result.total_cents,
                    };
                    line.buyback_unit_cents = Some(unit_cents);
                    line.buyback_total_cents = Some(result.total_cents);
                    total_proceeds_cents = total_proceeds_cents.saturating_add(result.total_cents);
                }
                Err(err) => {
                    let sku = (!line.sku.is_empty()).then(|| line.sku.clone());
                    line.error = Some(GameResultItemError {
                        item_id: line.item_id.clone(),
                        display_name: self.catalog.display_name_for_sku(&line.sku),
                        message: result_action_error_message(self, sku.as_deref(), &err),
                        sku,
                        code: err.code().to_string(),
                    });
                }
            }
        }
        let selected_count =
            u32::try_from(lines.iter().filter(|line| line.selected).count()).unwrap_or(u32::MAX);
        let can_execute = selected_count > 0 && lines.iter().all(|line| line.error.is_none());
        let wallet_vault_cents = self.venue_balance(actor_id, Wallet::Vault);
        Ok(GameResultSellPreview {
            lines,
            selected_count,
            total_proceeds_cents,
            wallet_vault_cents,
            can_execute,
        })
    }
}
