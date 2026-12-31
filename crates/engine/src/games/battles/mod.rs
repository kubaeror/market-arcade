//! Case Battles: read-only quotes, bot eligibility/selection and atomic
//! Highest/Underdog battle execution.

mod execute;
mod helpers;
mod quote;
#[cfg(test)]
mod tests;

pub use execute::{BattleOutcomeWire, BattleResult, BattleSeatResult, BattleTieBreakWire};
pub use quote::{BattleBotView, BattleCaseInfo, BattleQuote, BattleRequest};

#[allow(unused_imports)]
pub(crate) use execute::ensure_battle_request_valid;
#[allow(unused_imports)]
pub(crate) use helpers::{
    allocate_battle_basis, battle_bot_rank, battle_entry_fee, battle_winner_seat,
    eligible_battle_bots_read_only, select_battle_bots,
};
