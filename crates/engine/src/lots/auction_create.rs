//! Collector auction and liquidation lot creation.

use std::collections::BTreeSet;

use domain::enums::Wallet;

use super::create::validate_text;
use super::state::{CreateAuctionRequest, CreateLiquidationRequest, Lot, LotKind, LotStatus};
use crate::error::WorldError;

impl crate::world::World {
    #[allow(clippy::too_many_arguments)]
    fn validate_auction_fields(
        &self,
        title: &str,
        description: &str,
        start_price_cents: i64,
        reserve_price_cents: Option<i64>,
        buy_now_cents: Option<i64>,
        duration_ms: i64,
        positions: usize,
    ) -> Result<(), WorldError> {
        if title.trim().is_empty() {
            return Err(WorldError::InvalidLot(
                "auction title must not be empty".to_string(),
            ));
        }
        validate_text("title", title, 80)?;
        validate_text("description", description, 400)?;
        if positions == 0 {
            return Err(WorldError::InvalidLot(
                "lot must contain at least one item".to_string(),
            ));
        }
        let config = &self.rules.lot_house;
        if positions > usize::from(config.auction_max_items) {
            return Err(WorldError::InvalidLot(format!(
                "auction supports at most {} positions",
                config.auction_max_items
            )));
        }
        if !config
            .auction_durations_ms
            .iter()
            .any(|allowed| i64::try_from(*allowed).ok() == Some(duration_ms))
        {
            return Err(WorldError::InvalidLot(
                "duration must be one of 6h, 24h, 3d or 7d game time".to_string(),
            ));
        }
        if start_price_cents <= 0 {
            return Err(WorldError::InvalidPrice(
                "start price must be positive".to_string(),
            ));
        }
        if let Some(reserve) = reserve_price_cents
            && reserve < start_price_cents
        {
            return Err(WorldError::InvalidPrice(
                "reserve price must be at least the start price".to_string(),
            ));
        }
        if let Some(buy_now) = buy_now_cents {
            if buy_now <= start_price_cents {
                return Err(WorldError::InvalidPrice(
                    "buy-now price must exceed the start price".to_string(),
                ));
            }
            if reserve_price_cents.is_some_and(|reserve| buy_now < reserve) {
                return Err(WorldError::InvalidPrice(
                    "buy-now price must be at least the reserve price".to_string(),
                ));
            }
        }
        Ok(())
    }

    /// Creates a Collector Auction lot (Iris L3 or Mira L4 consignment, $2
    /// non-refundable listing fee from Vault Balance). Transactional: listing
    /// fee and item escrow commit together or roll back together.
    ///
    /// # Errors
    ///
    /// Returns structured gate/fee/validation/limit errors.
    #[allow(clippy::too_many_lines)]
    pub fn create_auction_lot(
        &mut self,
        profile_id: &str,
        request: &CreateAuctionRequest,
        now_ms: i64,
    ) -> Result<Lot, WorldError> {
        self.ensure_actor_can_act(profile_id)?;
        let owner_is_profile = self.profile(profile_id).is_some();
        if owner_is_profile {
            self.require_consignment_access(profile_id)?;
            if self
                .profile(profile_id)
                .is_some_and(|profile| profile.retired)
            {
                return Err(WorldError::ProfileRetired);
            }
        } else if profile_id.trim().is_empty()
            || !self.venue_accounts.accounts.contains_key(profile_id)
        {
            return Err(WorldError::ProfileNotFound);
        }
        let positions = request.instances.len() + request.stacks.len();
        self.validate_auction_fields(
            &request.title,
            &request.description,
            request.start_price_cents,
            request.reserve_price_cents,
            request.buy_now_cents,
            request.duration_ms,
            positions,
        )?;
        let max_active = usize::from(self.rules.lot_house.max_active_lots_per_profile);
        if self.active_lot_count(profile_id) >= max_active {
            return Err(WorldError::LotLimit {
                max: self.rules.lot_house.max_active_lots_per_profile,
            });
        }
        self.validate_lot_item_inputs(profile_id, &request.instances, &request.stacks)?;
        let fee = self.rules.lot_house.auction_listing_fee_cents.max(0);
        let balance = self.venue_balance(profile_id, Wallet::Vault);
        if balance < fee {
            return Err(WorldError::InsufficientFunds {
                required_cents: fee,
                available_cents: balance,
            });
        }
        let serial = self.lots.next_lot_serial;
        self.lots.next_lot_serial = serial.saturating_add(1);
        let id = format!("lot_{serial:06}");
        if fee > 0 {
            let available = self.venue_balance(profile_id, Wallet::Vault);
            if available < fee {
                return Err(WorldError::InsufficientFunds {
                    required_cents: fee,
                    available_cents: available,
                });
            }
            crate::economy::post_fee_to_house(
                self,
                profile_id,
                Wallet::Vault,
                fee,
                Some(id.clone()),
                "Auction listing fee",
                now_ms,
            )?;
        }
        let items = self.escrow_lot_items(profile_id, &id, &request.instances, &request.stacks)?;
        let increment = self.lot_min_increment(request.start_price_cents);
        let lot = Lot {
            id: id.clone(),
            kind: LotKind::CollectorAuction,
            status: LotStatus::Live,
            owner_id: profile_id.to_string(),
            owner_profile_id: self.profile(profile_id).map(|profile| profile.id.clone()),
            title: request.title.trim().to_string(),
            description: request.description.trim().to_string(),
            items,
            price_cents: None,
            start_price_cents: request.start_price_cents,
            reserve_price_cents: request.reserve_price_cents,
            buy_now_cents: request.buy_now_cents,
            current_price_cents: request.start_price_cents,
            min_increment_cents: increment,
            highest_bid_id: None,
            highest_bidder_id: None,
            highest_bid_cents: None,
            created_at_ms: self.world_time_ms,
            end_at_ms: self.world_time_ms.saturating_add(request.duration_ms),
            extensions: 0,
            bids: Vec::new(),
            watchers: BTreeSet::new(),
            listing_fee_cents: fee,
            source: "auction".to_string(),
            reason: None,
            settlement: None,
            closed_at_ms: None,
        };
        self.lots.lots.insert(id, lot.clone());
        if self.profile(profile_id).is_some() {
            self.record_profile_action(profile_id, "auction_create");
        }
        self.revision = self.revision.saturating_add(1);
        Ok(lot)
    }

    /// Creates a Liquidation lot from failed-firm inventory (Task 11 hook).
    /// No listing fee; seller commission 5%; public prints use `LIQUIDATION`.
    ///
    /// # Errors
    ///
    /// Returns structured validation/ownership errors.
    pub fn create_liquidation_lot(
        &mut self,
        owner_id: &str,
        request: &CreateLiquidationRequest,
        _now_ms: i64,
    ) -> Result<Lot, WorldError> {
        self.ensure_actor_can_act(owner_id)?;
        let title = if request.title.trim().is_empty() {
            "Liquidation Lot".to_string()
        } else {
            request.title.clone()
        };
        let positions = request.instances.len() + request.stacks.len();
        self.validate_auction_fields(
            &title,
            &request.description,
            request.start_price_cents,
            request.reserve_price_cents,
            request.buy_now_cents,
            request.duration_ms,
            positions,
        )?;
        self.validate_lot_item_inputs(owner_id, &request.instances, &request.stacks)?;
        if self.profile(owner_id).is_none() && !self.venue_accounts.accounts.contains_key(owner_id)
        {
            // Liquidation sellers may be firm actors without a prior trading
            // account; after validation register a zero-balance account so
            // settlement proceeds realize into an existing wallet (never
            // funded here). Failed creation leaves state unchanged.
            self.venue_accounts.accounts.insert(
                owner_id.to_string(),
                crate::venues::ActorVenueAccount::default(),
            );
        }
        let serial = self.lots.next_lot_serial;
        self.lots.next_lot_serial = serial.saturating_add(1);
        let id = format!("lot_{serial:06}");
        let items = self.escrow_lot_items(owner_id, &id, &request.instances, &request.stacks)?;
        let increment = self.lot_min_increment(request.start_price_cents);
        let owner_profile_id = self.profile(owner_id).map(|profile| profile.id.clone());
        let source = if request.source.trim().is_empty() {
            "liquidation".to_string()
        } else {
            request.source.trim().to_string()
        };
        let lot = Lot {
            id: id.clone(),
            kind: LotKind::Liquidation,
            status: LotStatus::Live,
            owner_id: owner_id.to_string(),
            owner_profile_id,
            title: title.trim().to_string(),
            description: request.description.trim().to_string(),
            items,
            price_cents: None,
            start_price_cents: request.start_price_cents,
            reserve_price_cents: request.reserve_price_cents,
            buy_now_cents: request.buy_now_cents,
            current_price_cents: request.start_price_cents,
            min_increment_cents: increment,
            highest_bid_id: None,
            highest_bidder_id: None,
            highest_bid_cents: None,
            created_at_ms: self.world_time_ms,
            end_at_ms: self.world_time_ms.saturating_add(request.duration_ms),
            extensions: 0,
            bids: Vec::new(),
            watchers: BTreeSet::new(),
            listing_fee_cents: 0,
            source,
            reason: None,
            settlement: None,
            closed_at_ms: None,
        };
        self.lots.lots.insert(id, lot.clone());
        self.revision = self.revision.saturating_add(1);
        Ok(lot)
    }
}
