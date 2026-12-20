//! Archetype behaviors: collectors, whales, casual cohorts, unboxers /
//! alchemists, analysts (predictions) and rival capital-war responses.

use std::collections::BTreeMap;

use domain::Wallet;
use domain::enums::LockKind;
use domain::rng::StreamRng;

use super::{BotFirm, fnv1a_local};
use crate::credit::{CreditBorrowRequest, CreditCollateralRequest};
use crate::error::WorldError;
use crate::items::containers::ContainerOpenRequest;
use crate::items::stickers::{StickerCraftRequest, StickerLineRequest};
use crate::items::tradeup::TradeUpRequest;
use crate::predictions::{OutcomeSide, PredictionMarket, PredictionTradeRequest};
use crate::valuation::mul_div_sat;
use crate::venues::StackLine;
use crate::wanted::{WantedAdRequest, WantedCriteria};
use crate::world::World;

const DAY_MS: i64 = 86_400_000;

/// Local hash helper used by archetype selection.
fn hash_index(value: &str, modulo: usize) -> usize {
    if modulo == 0 {
        return 0;
    }
    usize::try_from(super::fnv1a_local(value.as_bytes()) % modulo as u64).unwrap_or(0)
}

mod maintenance;
mod market;
mod predictions;
mod unboxer;
