//! Placeholder state structs for subsystems that arrive in later tasks.
//!
//! Every struct is serialized into the world snapshot with `#[serde(default)]`
//! so older snapshots keep loading after later tasks add fields. Task 4 keeps
//! them empty on purpose: the world skeleton, clock, profiles, sessions,
//! codes and operator flows are the only state owned here.

use serde::{Deserialize, Serialize};

/// Bot ecosystem state (Task 11).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BotsState {}

/// Market order books and matching state (Task 5).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MarketState {}

/// VAULT730 storefront, stock, promos and intake state (Task 6).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaultState {}

/// Global Tape and Market Impact Bus state (Task 5).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TapeState {}

/// Quiet Desk state (Task 7).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuietState {}

/// Lot House bundles, auctions and liquidations (Task 7).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LotsState {}

/// Quest, campaign, path and Armory progression (Task 8).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProgressionState {}

/// World calendar, flash/macro events, newsroom and Gazette (Task 9).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorldEventsState {}

/// Rivals, analyst desk and leagues (Task 9).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LeaguesState {}

/// Prediction markets (Task 10).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PredictionsState {}

/// Credit / Lombard state (Task 10).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreditState {}

/// Cosmetic office state (Task 10).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficeState {}
