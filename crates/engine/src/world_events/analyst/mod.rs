//! Analyst Desk: deterministic per-SKU consensus from bot analyst models with
//! bounded noise and lag, daily sentiment poll and Gazette Analyst Desk
//! summaries. Only public/past market data is read; no future, quiet or
//! private profile data can influence estimates.

mod consensus;
mod sentiment;
#[cfg(test)]
mod tests;
mod tick;
mod views;

pub use consensus::{ANALYST_NOISE_BPS, ANALYST_TARGET_BOUND_BPS};
