//! Deterministic procedural agent identity generator (Task T28).
//!
//! Generated identities are composed only from the validated T03 pools in
//! `data/content/agent_identities.json` plus the caller's deterministic
//! `(seed, archetype, serial)` tuple and collision sets. No OS RNG, wall clock
//! or network input is used. Collision resolution is bounded and deterministic:
//! repeated calls with the same inputs and collision sets produce identical
//! [`GeneratedIdentity`] values.

mod hash;
mod pools;
mod rebrand;

pub(crate) use rebrand::generate_rebrand_parts;
pub use rebrand::{
    GeneratedIdentity, generate_agent_identity, personality_metadata, personality_metadata_for_id,
};

#[cfg(test)]
use domain::content::AgentIdentityConfig;
#[cfg(test)]
use pools::{initials_for, name_is_safe, slugify};
#[cfg(test)]
use std::collections::BTreeSet;

#[cfg(test)]
mod tests;
