//! Fallible lot settlement preflight checks.

use super::super::state::Lot;
use super::types::LotPayment;
use crate::error::WorldError;

impl crate::world::World {
    pub(in crate::lots) fn preflight_lot_settlement_for_buy(
        &self,
        lot: &Lot,
        buyer_id: &str,
        hammer_cents: i64,
        payment: LotPayment,
    ) -> Result<(), WorldError> {
        self.preflight_lot_settlement(lot, buyer_id, hammer_cents, payment)
    }

    /// Validates every fallible precondition of lot settlement before any
    /// state mutation, so the success path can run without cloning the world.
    pub(super) fn preflight_lot_settlement(
        &self,
        lot: &Lot,
        buyer_id: &str,
        hammer_cents: i64,
        payment: LotPayment,
    ) -> Result<(), WorldError> {
        if hammer_cents <= 0 {
            return Err(WorldError::InvalidAmount(
                "lot price must be positive".to_string(),
            ));
        }
        if payment == LotPayment::DirectDebit {
            let available = if let Some(profile) = self.profile(buyer_id) {
                profile.balances.vault_cents
            } else if buyer_id == crate::vault::state::HOUSE_TRADE_DESK_ACTOR {
                self.vault.house.trade_desk.cash_cents
            } else {
                self.venue_accounts
                    .accounts
                    .get(buyer_id)
                    .map_or(0, |account| account.vault_cents)
            };
            if available < hammer_cents {
                return Err(WorldError::InsufficientFunds {
                    required_cents: hammer_cents,
                    available_cents: available,
                });
            }
        } else if let Some(profile) = self.profile(buyer_id) {
            let consumed = hammer_cents.min(profile.escrow.vault_cents);
            if consumed != hammer_cents {
                return Err(WorldError::InsufficientFunds {
                    required_cents: hammer_cents,
                    available_cents: consumed,
                });
            }
        }
        for item in &lot.items {
            if item.kind == "instance" {
                let Some(instance_id) = &item.instance_id else {
                    continue;
                };
                if !self.inventory.instances.contains_key(instance_id) {
                    return Err(WorldError::InstanceNotFound {
                        instance_id: instance_id.clone(),
                    });
                }
            } else {
                if buyer_id.trim().is_empty() || item.sku.trim().is_empty() {
                    return Err(WorldError::InvalidQty(
                        "owner_id and sku must not be empty".to_string(),
                    ));
                }
                if item.qty == 0 {
                    return Err(WorldError::InvalidQty(
                        "stack quantity must be positive".to_string(),
                    ));
                }
            }
            if !self.market.seeds.contains_key(&item.sku) {
                return Err(WorldError::InvalidSku(item.sku.clone()));
            }
            self.ensure_sku_tradable(&item.sku)?;
        }
        self.preflight_default_auction_settlement(lot, hammer_cents)?;
        Ok(())
    }
}
