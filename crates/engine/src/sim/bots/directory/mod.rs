//! Public generated-agent directory and profile read models (Task T29).
//!
//! Public data only: generated identity/strategy metadata, lifecycle status,
//! tenure and bounded public-tape stats. Never exposes private balances,
//! orders, watchlists, scenarios or raw internal actor ids.

mod profiles;
mod tape;
mod types;

pub use types::{
    AgentDirectoryPage, AgentDirectoryQuery, AgentPublicPrintView, AgentPublicProfileView,
    AgentPublicStats,
};
