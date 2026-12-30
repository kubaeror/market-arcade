#![allow(clippy::wildcard_imports)]
//! Deeper finite-capital bot strategies: attribute-aware sniper valuation and
//! relisting, specialist (capsule/sticker/charm/agent/collectible) trading and
//! opening, and deterministic targeted demand for collectors and whales.
//!
//! Every path is bounded per firm per tick, uses the transient owner index /
//! catalog index instead of scanning the full catalog or inventory, respects
//! trade locks, collateral, weekly budgets, escrow and promo-aware buy caps,
//! and never assumes unfunded external demand or House faucets.

use std::collections::{BTreeMap, BTreeSet};

use super::*;
use crate::inventory::{ItemInstance, ItemStack};
use crate::items::containers::ContainerOpenRequest;
use crate::market::OrderKind;
use crate::sim::bots::{BotBestAsk, BotBookCache};
use crate::vault::supply::SupplyTier;
use crate::vault::unique::pattern_from_phase;
use crate::wanted::{WantedCriteria, WantedStatus};
use domain::enums::TradePlatform;

/// Result of one bounded container-opening demand action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) struct ContainerDeepOutcome {
    /// Containers actually opened (bulk opens may exceed 1).
    pub opened_qty: u64,
    /// Total outcome items minted by the open
    pub outcomes: u64,
}

impl ContainerDeepOutcome {
    /// Whether at least one container opened.
    #[must_use]
    pub(crate) const fn opened(self) -> bool {
        self.opened_qty > 0
    }
}

mod book_cache;
mod demand;
mod queries;
mod roles;
mod sniper;
mod unboxer;
mod valuation;

#[cfg(test)]
mod tests;
