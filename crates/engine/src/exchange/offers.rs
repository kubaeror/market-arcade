//! Exchange offer lifecycle: inbox, create/auto-decision, accept, decline,
//! counter, cancel and expiry.
//!
//! This module is a thin facade over focused submodules: offer creation and
//! preview (`create`), profile offer transitions (`lifecycle`), visibility
//! queries (`queries`), inbox notifications (`notify`) and deterministic tick
//! hooks (`ticks`).

mod create;
mod lifecycle;
mod notify;
mod queries;
mod ticks;
