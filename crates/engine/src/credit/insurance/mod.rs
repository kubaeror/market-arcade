//! Config-gated credit insurance/guarantee pool (Task T15): deterministic
//! premium transfers into an explicit zero-balance pool account, bounded
//! claims/insolvency handling, policy lifecycle rules and defaulted-collateral
//! liquidation lots reusing the Lot House settlement machinery.

mod auction_bridge;
mod claims;
mod policy;
mod types;

pub use types::{
    DefaultAuction, INSURANCE_POOL_ACTOR, InsuranceClaimResult, InsurancePolicy,
    InsurancePolicyRequest, InsuranceState, MAX_HOUSE_DEFAULT_LOSS_RECORDS,
};
