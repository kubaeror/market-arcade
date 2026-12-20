//! Auto-file rule data types, matching, CRUD and apply operations.

mod apply;
mod rules;

pub use rules::{
    ApplyAutoFileResult, AutoFileConditions, AutoFileMove, AutoFileRule, AutoFileRuleInput,
    AutoFileRuleUpdate,
};
