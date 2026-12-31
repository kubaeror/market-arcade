//! Atomic batch Sell-below-to-Vault result actions delegating to the existing
//! VAULT730 buyback with exact stack-lot identity.

mod autosell;
mod execute;
mod preview;
mod refs;

pub use autosell::GameAutoSellResult;
pub use execute::{
    GameResultSellResult, GameResultSkippedGroup, GameResultSoldGroup, GameResultSoldLine,
};
pub use preview::{
    GameResultItemError, GameResultItemKind, GameResultItemRef, GameResultSellLine,
    GameResultSellPreview, GameResultSellRequest,
};
