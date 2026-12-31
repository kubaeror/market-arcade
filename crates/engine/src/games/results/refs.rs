use std::collections::BTreeSet;

use domain::enums::TradePlatform;
use domain::games::GAME_RESULT_ACTION_MAX_ITEMS;
use domain::pricebook::MAX_PRICE_CENTS;

use crate::error::WorldError;
use crate::games::value::{
    world_intrinsic_instance_value_cents, world_usable_reference_price_cents,
};
use crate::world::World;

use super::preview::{GameResultItemKind, GameResultSellRequest};

const RESULT_ITEM_ID_MAX_CHARS: usize = 64;

pub(super) struct ResolvedRef {
    pub(super) kind: GameResultItemKind,
    pub(super) item_id: String,
    pub(super) sku: String,
    pub(super) qty: u32,
    pub(super) value_cents: i64,
}

pub(super) struct OutcomeRefGroup {
    pub(super) kind: GameResultItemKind,
    pub(super) item_id: String,
    pub(super) sku: String,
    pub(super) display_name: Option<String>,
    pub(super) qty: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct NormalizedResultRef {
    pub(super) kind: GameResultItemKind,
    pub(super) item_id: String,
    pub(super) qty: u32,
}

pub(super) struct RefError {
    pub(super) error: WorldError,
    pub(super) sku: Option<String>,
    pub(super) missing_price: bool,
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

pub(super) fn result_action_error_message(
    world: &World,
    sku: Option<&str>,
    error: &WorldError,
) -> String {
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

pub(super) fn ensure_active_actor(
    world: &World,
    actor_id: &str,
) -> Result<crate::games::GameActor, WorldError> {
    world.resolve_game_actor(actor_id)
}

pub(super) fn validate_result_request(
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
    pub(super) fn resolve_result_ref(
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
}
