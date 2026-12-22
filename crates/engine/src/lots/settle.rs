//! Lot settlement: atomic payment, commission, item transfers, 30m locks,
//! FVM-allocated basis, one public print per lot position, pedigree and MIB.
//!
//! This module is a thin facade over focused submodules: payment mode
//! (`types`), bid refunds (`refunds`), settlement preflight (`preflight`),
//! live settlement orchestration (`settlement`), progress hooks (`progress`)
//! and due-lot expiry handling (`expiry`).

mod expiry;
mod preflight;
mod progress;
mod refunds;
mod settlement;
mod types;

pub(super) use types::LotPayment;
