//! Per-profile Auto-Buy (Sniper) rules: persistent configuration, strict
//! validation and deterministic execution against resting Market asks on tick
//! boundaries.
//!
//! Rules only ever buy executable Market sell orders (never Vault, auctions,
//! Exchange or Wanted liquidity), skip the owner's own quotes, and settle
//! through the standard matching/escrow/fees/tape/lock pipeline. All engine
//! state lives in [`crate::world::World::auto_buy`] with serde defaults so
//! snapshots without rules keep the exact legacy shape.

#![allow(clippy::option_option)]

mod matching;
mod model;
mod tick;
mod validate;

pub(crate) use model::AutoBuyFillRequest;
pub use model::{
    AutoBuyRule, AutoBuyRuleRequest, AutoBuyRuleUpdate, AutoBuyRuleView, AutoBuyState,
    AutoBuyTrigger, MAX_AUTO_BUY_BUDGET_CENTS, MAX_AUTO_BUY_COOLDOWN_MS, MAX_AUTO_BUY_DISCOUNT_BPS,
    MAX_AUTO_BUY_EXPIRY_HORIZON_MS, MAX_AUTO_BUY_LABEL_CHARS, MAX_AUTO_BUY_PHASE_CHARS,
    MAX_AUTO_BUY_PRICE_CENTS, MAX_AUTO_BUY_QTY_PER_FILL, MAX_AUTO_BUY_RULES_PER_PROFILE,
    MAX_AUTO_BUY_STICKERS, MAX_AUTO_BUY_TOTAL_QTY, MAX_AUTO_BUY_TRIGGERS_PER_RULE,
    PATTERN_TIER_CODES,
};
