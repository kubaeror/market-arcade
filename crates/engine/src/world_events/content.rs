//! Typed views over the committed Task 3 content files (`events.json` and
//! `firms.json`) used by the world director, newsroom, rivals, analyst desk
//! and leagues. Unknown fields are ignored; every collection has a serde
//! default so legacy snapshots hydrate cleanly.
//!
//! This module is a thin facade over focused submodules: event templates and
//! lookups (`events`), boom templates (`boom`), promo campaign templates
//! (`campaign`), newsroom templates (`news`), firm content (`firms`) and
//! parsers/param helpers (`parse`), re-exporting the public surface unchanged.

mod boom;
mod campaign;
mod events;
mod firms;
mod news;
mod parse;

pub use boom::BoomEventTemplate;
pub use campaign::PromoCampaignTemplate;
pub use events::{
    ChallengeObjective, ChallengeReward, CredibilityTier, EventsContent, FlashEventTemplate,
    MacroEventTemplate, MarketEventTemplate, RivalChallengeTemplate, RumorTemplate,
    WorldEventTemplate,
};
pub use firms::{
    AnalystPersona, ArchetypeDef, DivisionRewardTier, ExternalFlowRule, FirmProfile, FirmsContent,
    LeagueDivisionMeta, NewsroomAuthor, RivalPool,
};
pub use news::{GazetteSection, HeadlineTemplate, NewsChannel, NewsContent, WireTemplate};
pub use parse::{
    param_i64, param_range_i64, param_string_list, parse_events_content, parse_firms_content,
};
