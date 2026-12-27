//! Validation for `data/content/agent_identities.json`.

use anyhow::Result;

use domain::content::AgentIdentityConfig;

use crate::content::ContentEnvelope;

use super::common::check_envelope;

/// Validates the generated-agent identity pools envelope.
pub(crate) fn validate(envelope: &ContentEnvelope<AgentIdentityConfig>) -> Result<()> {
    check_envelope(envelope, "agent_identities.json")?;
    envelope.payload.validate()?;
    Ok(())
}
