//! Auto-Buy / Sniper rules DTOs.

use engine::auto_buy::AutoBuyRuleView;
use serde::Serialize;

/// Response for auto-buy rule list and mutation endpoints.
#[derive(Debug, Serialize)]
pub struct AutoBuyRulesResponse {
    /// World revision.
    pub revision: u64,
    /// World game time.
    pub world_time_ms: i64,
    /// Total rules for the active profile.
    pub total: usize,
    /// Rules sorted by id with derived status/progress.
    pub items: Vec<AutoBuyRuleView>,
    /// Created/updated/toggled/deleted rule, when triggered by a mutation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<AutoBuyRuleView>,
    /// Whether a rule was deleted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub removed: Option<bool>,
}
