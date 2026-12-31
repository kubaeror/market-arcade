//! Order placement orchestration: validation, matching loop and resting /
//! terminal order finalization.

mod fills;
mod r#match;
mod place;
mod validate;

pub(crate) use place::OrderAtomicityAbort;

#[cfg(test)]
mod tests;
