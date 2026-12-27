//! Atomic batch Sell-below-to-Vault result actions delegating to the existing
//! VAULT730 buyback with exact stack-lot identity.

use std::collections::BTreeSet;

use domain::enums::{TradePlatform, Wallet};
use domain::games::GAME_RESULT_ACTION_MAX_ITEMS;
use domain::pricebook::MAX_PRICE_CENTS;
use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::games::prizes::OutcomeKind;
use crate::games::state::GameOutcomeWire;
use crate::games::value::{
    world_intrinsic_instance_value_cents, world_usable_reference_price_cents,
};
use crate::vault::{BuybackLineRequest, BuybackRequest};
use crate::world::World;

const RESULT_ITEM_ID_MAX_CHARS: usize = 64;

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

/// Server-authoritative opt-in auto-sell summary returned after result creation
/// when the profile has a saved `auto_sell_threshold_cents` preference.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameAutoSellResult {
    /// Saved opt-in threshold in cents; eligible outcomes strictly below it sell.
    pub threshold_cents: i64,
    /// Actually sold groups aggregated by SKU.
    pub sold_groups: Vec<GameResultSoldGroup>,
    /// Protected/threshold-skipped groups aggregated by SKU and reason.
    pub skipped_groups: Vec<GameResultSkippedGroup>,
    /// Total proceeds credited to the recipient Vault balance immediately.
    pub total_proceeds_cents: i64,
    /// Vault Balance after auto-sell in cents.
    pub wallet_vault_after_cents: i64,
}

struct ResolvedRef {
    kind: GameResultItemKind,
    item_id: String,
    sku: String,
    qty: u32,
    value_cents: i64,
}

struct OutcomeRefGroup {
    kind: GameResultItemKind,
    item_id: String,
    sku: String,
    display_name: Option<String>,
    qty: u32,
}

struct AutoSellCandidate {
    kind: GameResultItemKind,
    item_id: String,
    sku: String,
    display_name: Option<String>,
    qty: u32,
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

fn push_skipped_group(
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

fn auto_sell_skip_reason(error: &WorldError) -> String {
    match error {
        WorldError::InvalidGameRequest(detail) if detail.contains("promo purchase") => {
            "promo_purchase".to_string()
        }
        WorldError::InvalidGameRequest(detail) if detail.contains("escrowed") => {
            "escrowed".to_string()
        }
        WorldError::InvalidGameRequest(detail) if detail.contains("not a game-origin result") => {
            "not_game_origin".to_string()
        }
        other => other.code().to_string(),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct NormalizedResultRef {
    kind: GameResultItemKind,
    item_id: String,
    qty: u32,
}

struct RefError {
    error: WorldError,
    sku: Option<String>,
    missing_price: bool,
}

impl RefError {
    fn validation(error: WorldError, sku: Option<String>) -> Self {
        Self {
            error,
            sku,
            missing_price: false,
        }
    }

    fn missing_price(sku: String) -> Self {
        Self {
            error: WorldError::GamesUnavailable,
            sku: Some(sku),
            missing_price: true,
        }
    }
}

fn result_action_error_message(world: &World, sku: Option<&str>, error: &WorldError) -> String {
    let item = sku.map_or_else(
        || "Item".to_string(),
        |sku| {
            let name = world.player_item_name(sku);
            if name.trim().is_empty() || name == sku {
                "Item".to_string()
            } else {
                name
            }
        },
    );
    match error {
        WorldError::InstanceNotFound { .. } => "Item instance not found".to_string(),
        WorldError::ItemNotTradable { .. } => format!("{item} is not tradable"),
        WorldError::InsufficientItems {
            requested,
            available,
            ..
        } => format!("Only {available} of {requested} requested units are available"),
        WorldError::CollateralLocked { .. } => format!("{item} is pledged as credit collateral"),
        WorldError::ItemLocked { .. } => format!("{item} is locked"),
        WorldError::InvalidGameRequest(detail) => {
            if detail.contains("not a game-origin result") {
                format!("{item} is not a game-origin result")
            } else if detail.contains("escrowed") {
                format!("{item} is escrowed in an order")
            } else if detail.contains("promo purchase") {
                format!("{item} is a promo purchase")
            } else {
                "Item cannot be used for this action".to_string()
            }
        }
        WorldError::VaultIntakeFull { .. } => {
            "VAULT730 is not buying this item right now".to_string()
        }
        WorldError::VaultBuybackSuspended { .. } => {
            "VAULT730 buyback for this item is temporarily suspended".to_string()
        }
        WorldError::VaultOutOfStock {
            requested,
            available,
            ..
        } => {
            format!("VAULT730 stock is insufficient: {requested} requested, {available} available")
        }
        WorldError::VaultQuotaExceeded { remaining, .. } => {
            format!("VAULT730 intake quota would be exceeded ({remaining} units remaining)")
        }
        other => other.to_string(),
    }
}

fn is_game_origin_source(source: &str) -> bool {
    matches!(source, "game_case" | "upgrader" | "game_battle")
}

fn ensure_active_actor(
    world: &World,
    actor_id: &str,
) -> Result<crate::games::GameActor, WorldError> {
    world.resolve_game_actor(actor_id)
}

fn validate_result_request(
    request: &GameResultSellRequest,
) -> Result<Vec<NormalizedResultRef>, WorldError> {
    if request.items.is_empty() || request.items.len() > GAME_RESULT_ACTION_MAX_ITEMS {
        return Err(WorldError::InvalidGameRequest(format!(
            "result batch must contain 1..={GAME_RESULT_ACTION_MAX_ITEMS} items, got {}",
            request.items.len()
        )));
    }
    if let Some(threshold) = request.threshold_cents
        && !(1..=MAX_PRICE_CENTS).contains(&threshold)
    {
        return Err(WorldError::InvalidGameRequest(format!(
            "threshold_cents must be in 1..={MAX_PRICE_CENTS}, got {threshold}"
        )));
    }
    let mut normalized: Vec<NormalizedResultRef> = Vec::with_capacity(request.items.len());
    let mut seen_instances: BTreeSet<String> = BTreeSet::new();
    for item in &request.items {
        let qty = item.qty.unwrap_or(1);
        if qty == 0 {
            return Err(WorldError::InvalidGameRequest(format!(
                "result item `{}` qty must be positive",
                item.item_id
            )));
        }
        if item.kind == GameResultItemKind::Instance && qty != 1 {
            return Err(WorldError::InvalidGameRequest(format!(
                "result item `{}` unique instance qty must be 1",
                item.item_id
            )));
        }
        if item.item_id.trim().is_empty() || item.item_id.chars().count() > RESULT_ITEM_ID_MAX_CHARS
        {
            return Err(WorldError::InvalidGameRequest(format!(
                "result item id must be 1..={RESULT_ITEM_ID_MAX_CHARS} non-empty characters"
            )));
        }
        match item.kind {
            GameResultItemKind::Instance => {
                if !seen_instances.insert(item.item_id.clone()) {
                    return Err(WorldError::InvalidGameRequest(format!(
                        "duplicate result item `{}`",
                        item.item_id
                    )));
                }
                normalized.push(NormalizedResultRef {
                    kind: item.kind,
                    item_id: item.item_id.clone(),
                    qty,
                });
            }
            GameResultItemKind::Stack => {
                if let Some(existing) = normalized
                    .iter_mut()
                    .find(|entry| entry.kind == item.kind && entry.item_id == item.item_id)
                {
                    existing.qty = existing.qty.checked_add(qty).ok_or_else(|| {
                        WorldError::InvalidGameRequest(format!(
                            "result item `{}` aggregated qty overflow",
                            item.item_id
                        ))
                    })?;
                } else {
                    normalized.push(NormalizedResultRef {
                        kind: item.kind,
                        item_id: item.item_id.clone(),
                        qty,
                    });
                }
            }
        }
    }
    Ok(normalized)
}

impl World {
    #[allow(clippy::too_many_lines)]
    fn resolve_result_ref(
        &self,
        profile_id: &str,
        item: &NormalizedResultRef,
    ) -> Result<ResolvedRef, RefError> {
        match item.kind {
            GameResultItemKind::Instance => {
                let Some(instance) = self.inventory.instances.get(&item.item_id) else {
                    return Err(RefError::validation(
                        WorldError::InstanceNotFound {
                            instance_id: item.item_id.clone(),
                        },
                        None,
                    ));
                };
                let sku = instance.sku.clone();
                if instance.owner_id != profile_id {
                    return Err(RefError::validation(
                        WorldError::InstanceNotFound {
                            instance_id: item.item_id.clone(),
                        },
                        Some(sku),
                    ));
                }
                if !self.is_sku_tradable(&sku) {
                    return Err(RefError::validation(
                        WorldError::ItemNotTradable { sku: sku.clone() },
                        Some(sku),
                    ));
                }
                if !is_game_origin_source(instance.effective_origin_source()) {
                    return Err(RefError::validation(
                        WorldError::InvalidGameRequest(format!(
                            "instance `{}` is not a game-origin result",
                            item.item_id
                        )),
                        Some(sku),
                    ));
                }
                if instance.is_collateral() {
                    return Err(RefError::validation(
                        WorldError::CollateralLocked {
                            item_id: item.item_id.clone(),
                        },
                        Some(sku),
                    ));
                }
                if instance.is_locked_for(self.world_time_ms, TradePlatform::NonMarket) {
                    return Err(RefError::validation(
                        WorldError::ItemLocked {
                            item_id: item.item_id.clone(),
                            unlock_at_ms: instance.unlock_at_ms.unwrap_or(self.world_time_ms),
                            lock_scope: instance.lock_scope,
                        },
                        Some(sku),
                    ));
                }
                if instance.escrow_order_id.is_some() {
                    return Err(RefError::validation(
                        WorldError::InvalidGameRequest(format!(
                            "instance `{}` is escrowed in an order",
                            item.item_id
                        )),
                        Some(sku),
                    ));
                }
                if instance.promo_purchase {
                    return Err(RefError::validation(
                        WorldError::InvalidGameRequest(format!(
                            "instance `{}` is a promo purchase",
                            item.item_id
                        )),
                        Some(sku),
                    ));
                }
                if world_usable_reference_price_cents(self, &sku).is_none() {
                    return Err(RefError::missing_price(sku));
                }
                let value_cents = world_intrinsic_instance_value_cents(self, instance);
                Ok(ResolvedRef {
                    kind: item.kind,
                    item_id: item.item_id.clone(),
                    sku,
                    qty: 1,
                    value_cents,
                })
            }
            GameResultItemKind::Stack => {
                let Some(stack) = self.inventory.stacks.get(&item.item_id) else {
                    return Err(RefError::validation(
                        WorldError::InsufficientItems {
                            sku: String::new(),
                            requested: u64::from(item.qty),
                            available: 0,
                        },
                        None,
                    ));
                };
                let sku = stack.sku.clone();
                if stack.owner_id != profile_id || stack.qty == 0 {
                    return Err(RefError::validation(
                        WorldError::InsufficientItems {
                            sku: sku.clone(),
                            requested: u64::from(item.qty),
                            available: if stack.owner_id == profile_id {
                                stack.qty
                            } else {
                                0
                            },
                        },
                        Some(sku),
                    ));
                }
                if stack.qty < u64::from(item.qty) {
                    return Err(RefError::validation(
                        WorldError::InsufficientItems {
                            sku: sku.clone(),
                            requested: u64::from(item.qty),
                            available: stack.qty,
                        },
                        Some(sku),
                    ));
                }
                if !self.is_sku_tradable(&sku) {
                    return Err(RefError::validation(
                        WorldError::ItemNotTradable { sku: sku.clone() },
                        Some(sku),
                    ));
                }
                if !is_game_origin_source(stack.effective_origin_source()) {
                    return Err(RefError::validation(
                        WorldError::InvalidGameRequest(format!(
                            "stack `{}` is not a game-origin result",
                            item.item_id
                        )),
                        Some(sku),
                    ));
                }
                if stack.is_collateral() {
                    return Err(RefError::validation(
                        WorldError::CollateralLocked {
                            item_id: item.item_id.clone(),
                        },
                        Some(sku),
                    ));
                }
                if stack.is_locked_for(self.world_time_ms, TradePlatform::NonMarket) {
                    return Err(RefError::validation(
                        WorldError::ItemLocked {
                            item_id: item.item_id.clone(),
                            unlock_at_ms: stack.unlock_at_ms.unwrap_or(self.world_time_ms),
                            lock_scope: stack.lock_scope,
                        },
                        Some(sku),
                    ));
                }
                if stack.promo_purchase {
                    return Err(RefError::validation(
                        WorldError::InvalidGameRequest(format!(
                            "stack `{}` is a promo purchase",
                            item.item_id
                        )),
                        Some(sku),
                    ));
                }
                let Some(reference) = world_usable_reference_price_cents(self, &sku) else {
                    return Err(RefError::missing_price(sku));
                };
                Ok(ResolvedRef {
                    kind: item.kind,
                    item_id: item.item_id.clone(),
                    sku,
                    qty: item.qty,
                    value_cents: reference,
                })
            }
        }
    }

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

    /// Opt-in auto-sell of newly created game outcome items (T24).
    ///
    /// Returns `Ok(None)` unless the profile saved a positive
    /// `auto_sell_threshold_cents` preference (default off) and outcomes are
    /// non-empty. Protected outcomes (promo, locked, escrowed/collateral,
    /// non-tradable, non-game-origin or unavailable buyback) are skipped with
    /// structured reasons; eligible outcomes strictly below the threshold are
    /// sold atomically through the existing exact-ref batch sell path and
    /// proceeds credit the recipient Vault balance immediately.
    ///
    /// # Errors
    ///
    /// Returns profile errors; per-outcome validation and buyback failures are
    /// reported as skipped groups instead of failing result creation.
    #[allow(clippy::too_many_lines)]
    pub fn auto_sell_game_results(
        &mut self,
        profile_id: &str,
        outcomes: &[GameOutcomeWire],
        now_ms: i64,
    ) -> Result<Option<GameAutoSellResult>, WorldError> {
        let actor = ensure_active_actor(self, profile_id)?;
        if !actor.is_profile() {
            return Ok(None);
        }
        let actor_id = actor.id.clone();
        let preferences = self.game_preferences(&actor_id)?;
        let Some(threshold_cents) = preferences.auto_sell_threshold_cents else {
            return Ok(None);
        };
        if outcomes.is_empty() {
            return Ok(None);
        }

        let mut ref_groups: Vec<OutcomeRefGroup> = Vec::new();
        for outcome in outcomes {
            let kind = match outcome.kind {
                OutcomeKind::Instance => GameResultItemKind::Instance,
                OutcomeKind::Stack => GameResultItemKind::Stack,
            };
            if let Some(existing) = ref_groups
                .iter_mut()
                .find(|entry| entry.kind == kind && entry.item_id == outcome.item_id)
            {
                existing.qty = existing.qty.saturating_add(1);
                if existing.display_name.is_none() {
                    existing.display_name.clone_from(&outcome.display_name);
                }
                continue;
            }
            ref_groups.push(OutcomeRefGroup {
                kind,
                item_id: outcome.item_id.clone(),
                sku: outcome.sku.clone(),
                display_name: outcome.display_name.clone(),
                qty: 1,
            });
        }

        let mut candidates: Vec<AutoSellCandidate> = Vec::new();
        let mut skipped_raw: Vec<(String, Option<String>, u32, String)> = Vec::new();
        for group in &ref_groups {
            let resolved_ref = NormalizedResultRef {
                kind: group.kind,
                item_id: group.item_id.clone(),
                qty: group.qty,
            };
            match self.resolve_result_ref(&actor_id, &resolved_ref) {
                Ok(resolved) => {
                    let display_name = self
                        .catalog
                        .display_name_for_sku(&resolved.sku)
                        .or_else(|| group.display_name.clone());
                    if resolved.value_cents >= threshold_cents {
                        skipped_raw.push((
                            resolved.sku,
                            display_name,
                            resolved.qty,
                            "threshold_not_met".to_string(),
                        ));
                    } else {
                        candidates.push(AutoSellCandidate {
                            kind: resolved.kind,
                            item_id: resolved.item_id,
                            sku: resolved.sku,
                            display_name,
                            qty: resolved.qty,
                        });
                    }
                }
                Err(ref_error) => {
                    let sku = ref_error.sku.unwrap_or_else(|| group.sku.clone());
                    let display_name = self
                        .catalog
                        .display_name_for_sku(&sku)
                        .or_else(|| group.display_name.clone());
                    skipped_raw.push((
                        sku,
                        display_name,
                        group.qty,
                        auto_sell_skip_reason(&ref_error.error),
                    ));
                }
            }
        }

        let ref_for_candidate = |candidate: &AutoSellCandidate| GameResultItemRef {
            kind: candidate.kind,
            item_id: candidate.item_id.clone(),
            qty: Some(match candidate.kind {
                GameResultItemKind::Instance => 1,
                GameResultItemKind::Stack => candidate.qty,
            }),
        };

        if !candidates.is_empty() {
            let preview_refs: Vec<GameResultItemRef> =
                candidates.iter().map(ref_for_candidate).collect();
            match self.sell_game_results_preview(
                &actor_id,
                &GameResultSellRequest {
                    items: preview_refs,
                    threshold_cents: None,
                },
            ) {
                Ok(preview) => {
                    let mut kept = Vec::new();
                    for candidate in candidates {
                        let line = preview
                            .lines
                            .iter()
                            .find(|line| {
                                line.kind == candidate.kind && line.item_id == candidate.item_id
                            })
                            .cloned();
                        if let Some(line) = line {
                            if let Some(error) = &line.error {
                                skipped_raw.push((
                                    candidate.sku,
                                    candidate.display_name,
                                    candidate.qty,
                                    error.code.clone(),
                                ));
                                continue;
                            }
                            if !line.selected {
                                skipped_raw.push((
                                    candidate.sku,
                                    candidate.display_name,
                                    candidate.qty,
                                    line.skip_reason.unwrap_or_else(|| "skipped".to_string()),
                                ));
                                continue;
                            }
                        }
                        kept.push(candidate);
                    }
                    candidates = kept;
                }
                Err(err) => {
                    let reason = auto_sell_skip_reason(&err);
                    for candidate in candidates.drain(..) {
                        skipped_raw.push((
                            candidate.sku,
                            candidate.display_name,
                            candidate.qty,
                            reason.clone(),
                        ));
                    }
                }
            }
        }

        let mut sold_groups = Vec::new();
        let mut total_proceeds_cents = 0_i64;
        let mut wallet_vault_after_cents = self.venue_balance(&actor_id, Wallet::Vault);
        if !candidates.is_empty() {
            let sell_refs: Vec<GameResultItemRef> =
                candidates.iter().map(ref_for_candidate).collect();
            match self.sell_game_results_to_vault(
                &actor_id,
                &GameResultSellRequest {
                    items: sell_refs,
                    threshold_cents: None,
                },
                now_ms,
            ) {
                Ok(result) => {
                    sold_groups.extend(result.sold_groups);
                    skipped_raw.extend(
                        result
                            .skipped_groups
                            .into_iter()
                            .map(|group| (group.sku, group.display_name, group.qty, group.reason)),
                    );
                    total_proceeds_cents = result.total_proceeds_cents;
                    wallet_vault_after_cents = result.wallet_vault_after_cents;
                }
                Err(err) => {
                    let reason = auto_sell_skip_reason(&err);
                    for candidate in candidates {
                        skipped_raw.push((
                            candidate.sku,
                            candidate.display_name,
                            candidate.qty,
                            reason.clone(),
                        ));
                    }
                }
            }
        }
        let mut skipped_groups = Vec::new();
        for (sku, display_name, qty, reason) in skipped_raw {
            push_skipped_group(&mut skipped_groups, &sku, display_name, qty, &reason);
        }
        Ok(Some(GameAutoSellResult {
            threshold_cents,
            sold_groups,
            skipped_groups,
            total_proceeds_cents,
            wallet_vault_after_cents,
        }))
    }
}

fn one_line_buyback_request(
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
