//! Operator voucher codes stored inside the world snapshot.
//!
//! Codes are case-insensitive (`VAULT-XXXX-XXXX`), credited at face value to
//! the chosen wallet with no fee, tracked per profile and globally, and can
//! expire in real UTC time or be revoked by the operator.

use serde::{Deserialize, Serialize};

use domain::Wallet;

use crate::error::WorldError;

/// Largest single code amount in cents ($100,000.00).
pub const MAX_CODE_AMOUNT_CENTS: i64 = 10_000_000;
/// Largest global redemption limit for one code.
pub const MAX_CODE_REDEMPTIONS: u32 = 10_000;
/// Maximum note length in characters.
pub const MAX_NOTE_CHARS: usize = 200;
/// Minimum normalized code length.
pub const MIN_CODE_LEN: usize = 4;
/// Maximum normalized code length.
pub const MAX_CODE_LEN: usize = 32;
/// Alphabet for generated codes (no ambiguous `0/O/1/I`).
const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

/// Operator request to create a voucher code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewCode {
    /// Optional custom code; generated when `None`.
    pub code: Option<String>,
    /// Wallet credited on redemption.
    pub wallet: Wallet,
    /// Face value in cents (`> 0`).
    pub amount_cents: i64,
    /// Global redemption limit (default 1).
    pub max_redemptions: Option<u32>,
    /// Whether each profile may redeem once (default `true`).
    pub per_profile_once: Option<bool>,
    /// Real UTC expiry timestamp in milliseconds.
    pub expires_at_ms: Option<i64>,
    /// Operator note.
    pub note: Option<String>,
}

/// A voucher code stored in the world snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Code {
    /// Normalized uppercase code string.
    pub code: String,
    /// Wallet credited on redemption.
    pub wallet: Wallet,
    /// Face value in cents.
    pub amount_cents: i64,
    /// Global redemption limit.
    pub max_redemptions: u32,
    /// Redemptions so far.
    #[serde(default)]
    pub redemptions: u32,
    /// Whether each profile may redeem once.
    pub per_profile_once: bool,
    /// Profile ids that already redeemed the code.
    #[serde(default)]
    pub redeemed_by: Vec<String>,
    /// Real UTC expiry timestamp in milliseconds.
    #[serde(default)]
    pub expires_at_ms: Option<i64>,
    /// Operator note.
    #[serde(default)]
    pub note: String,
    /// Real UTC creation timestamp in milliseconds.
    pub created_at_ms: i64,
    /// Revocation marker.
    #[serde(default)]
    pub revoked: bool,
    /// Real UTC revocation timestamp in milliseconds.
    #[serde(default)]
    pub revoked_at_ms: Option<i64>,
}

impl Code {
    /// Remaining global redemptions.
    #[must_use]
    pub const fn remaining_redemptions(&self) -> u32 {
        self.max_redemptions.saturating_sub(self.redemptions)
    }

    /// Whether the code is expired at real UTC `now_ms`.
    #[must_use]
    pub const fn is_expired(&self, now_ms: i64) -> bool {
        match self.expires_at_ms {
            Some(expires) => now_ms >= expires,
            None => false,
        }
    }

    /// Whether `profile_id` already redeemed the code.
    #[must_use]
    pub fn redeemed_by_profile(&self, profile_id: &str) -> bool {
        self.redeemed_by.iter().any(|id| id == profile_id)
    }

    /// Current status label for operator views.
    #[must_use]
    pub fn status(&self, now_ms: i64) -> &'static str {
        if self.revoked {
            "revoked"
        } else if self.is_expired(now_ms) {
            "expired"
        } else if self.remaining_redemptions() == 0 {
            "exhausted"
        } else {
            "active"
        }
    }
}

/// Result of a successful redemption.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeRedeemOutcome {
    /// Normalized code.
    pub code: String,
    /// Credited wallet.
    pub wallet: Wallet,
    /// Credited amount in cents.
    pub amount_cents: i64,
    /// Ledger entry id created for the credit.
    pub ledger_entry_id: u64,
    /// Notification id created for the profile.
    pub notification_id: u64,
    /// Remaining global redemptions after this use.
    pub remaining_redemptions: u32,
}

/// Normalizes user input: trims surrounding whitespace and uppercases ASCII.
#[must_use]
pub fn normalize_code(input: &str) -> String {
    input.trim().to_ascii_uppercase()
}

/// Validates the normalized code format.
///
/// # Errors
///
/// Returns [`WorldError::InvalidCode`] when the code is too short/long,
/// contains characters outside `A–Z`, `0–9` and `-`, or starts/ends with a
/// dash or contains consecutive dashes.
pub fn validate_code_format(code: &str) -> Result<(), WorldError> {
    let len = code.len();
    if !(MIN_CODE_LEN..=MAX_CODE_LEN).contains(&len) {
        return Err(WorldError::InvalidCode);
    }
    let bytes = code.as_bytes();
    if !bytes[0].is_ascii_alphanumeric() || !bytes[len - 1].is_ascii_alphanumeric() {
        return Err(WorldError::InvalidCode);
    }
    if bytes
        .iter()
        .any(|byte| !(byte.is_ascii_uppercase() || byte.is_ascii_digit() || *byte == b'-'))
    {
        return Err(WorldError::InvalidCode);
    }
    if code.contains("--") {
        return Err(WorldError::InvalidCode);
    }
    Ok(())
}

/// Generates a fresh `VAULT-XXXX-XXXX` code string using `rng`.
pub fn generate_code(rng: &mut domain::rng::StreamRng) -> String {
    let first = rng.string_from(CODE_ALPHABET, 4);
    let second = rng.string_from(CODE_ALPHABET, 4);
    format!("VAULT-{first}-{second}")
}

/// Validates and normalizes a new code definition.
///
/// Returns the normalized code and effective limits.
///
/// # Errors
///
/// Returns [`WorldError::InvalidCodeDefinition`] or
/// [`WorldError::InvalidAmount`] when a field is out of range.
pub fn validate_new_code(
    new: &NewCode,
    now_ms: i64,
) -> Result<(Option<String>, u32, bool, String), WorldError> {
    if new.amount_cents <= 0 || new.amount_cents > MAX_CODE_AMOUNT_CENTS {
        return Err(WorldError::InvalidAmount(format!(
            "amount_cents must be between 1 and {MAX_CODE_AMOUNT_CENTS}"
        )));
    }
    let max_redemptions = new.max_redemptions.unwrap_or(1);
    if max_redemptions == 0 || max_redemptions > MAX_CODE_REDEMPTIONS {
        return Err(WorldError::InvalidCodeDefinition(format!(
            "max_redemptions must be between 1 and {MAX_CODE_REDEMPTIONS}"
        )));
    }
    let per_profile_once = new.per_profile_once.unwrap_or(true);
    let note = new.note.as_deref().unwrap_or("").trim().to_string();
    if note.chars().count() > MAX_NOTE_CHARS {
        return Err(WorldError::InvalidCodeDefinition(format!(
            "note must be at most {MAX_NOTE_CHARS} characters"
        )));
    }
    if note.chars().any(char::is_control) {
        return Err(WorldError::InvalidCodeDefinition(
            "note must not contain control characters".to_string(),
        ));
    }
    if let Some(expires) = new.expires_at_ms
        && expires <= now_ms
    {
        return Err(WorldError::InvalidCodeDefinition(
            "expires_at_ms must be in the future".to_string(),
        ));
    }
    let code = match &new.code {
        Some(raw) => {
            let normalized = normalize_code(raw);
            validate_code_format(&normalized).map_err(|_| {
                WorldError::InvalidCodeDefinition("malformed code string".to_string())
            })?;
            Some(normalized)
        }
        None => None,
    };
    Ok((code, max_redemptions, per_profile_once, note))
}

#[cfg(test)]
mod tests {
    use super::{
        Code, NewCode, generate_code, normalize_code, validate_code_format, validate_new_code,
    };
    use domain::Wallet;
    use domain::rng::StreamRng;

    #[test]
    fn normalization_trims_and_uppercases() {
        assert_eq!(normalize_code("  vault-abcd-2345 \n"), "VAULT-ABCD-2345");
    }

    #[test]
    fn format_validation_rejects_bad_codes() {
        assert!(validate_code_format("VAULT-ABCD-2345").is_ok());
        assert!(validate_code_format("TEST1").is_ok());
        assert!(validate_code_format("ABC").is_err());
        assert!(validate_code_format("vault-abcd").is_err());
        assert!(validate_code_format("-VAULT").is_err());
        assert!(validate_code_format("VAULT-").is_err());
        assert!(validate_code_format("VAULT--ABCD").is_err());
        assert!(validate_code_format("VAULT_ABCD").is_err());
        assert!(validate_code_format(&"A".repeat(33)).is_err());
    }

    #[test]
    fn generated_codes_have_expected_shape_and_differ() {
        let mut rng = StreamRng::derive(7, "codes", 0);
        let a = generate_code(&mut rng);
        let b = generate_code(&mut rng);
        assert_ne!(a, b);
        assert!(a.starts_with("VAULT-"));
        assert_eq!(a.len(), 15);
        assert!(validate_code_format(&a).is_ok());
    }

    #[test]
    fn new_code_validation_applies_defaults_and_limits() {
        let base = NewCode {
            code: None,
            wallet: Wallet::Market,
            amount_cents: 500,
            max_redemptions: None,
            per_profile_once: None,
            expires_at_ms: None,
            note: Some("  promo  ".to_string()),
        };
        let (code, max, once, note) = validate_new_code(&base, 1000).unwrap();
        assert_eq!(code, None);
        assert_eq!(max, 1);
        assert!(once);
        assert_eq!(note, "promo");

        let mut zero = base.clone();
        zero.amount_cents = 0;
        assert!(validate_new_code(&zero, 1000).is_err());

        let mut too_many = base.clone();
        too_many.max_redemptions = Some(0);
        assert!(validate_new_code(&too_many, 1000).is_err());

        let mut expired = base.clone();
        expired.expires_at_ms = Some(1000);
        assert!(validate_new_code(&expired, 1000).is_err());

        let mut custom = base;
        custom.code = Some("  my-code1 ".to_string());
        let (code, _, _, _) = validate_new_code(&custom, 1000).unwrap();
        assert_eq!(code.as_deref(), Some("MY-CODE1"));
    }

    #[test]
    fn code_status_and_expiry() {
        let code = Code {
            code: "VAULT-AAAA-BBBB".to_string(),
            wallet: Wallet::Vault,
            amount_cents: 100,
            max_redemptions: 1,
            redemptions: 0,
            per_profile_once: true,
            redeemed_by: Vec::new(),
            expires_at_ms: Some(5000),
            note: String::new(),
            created_at_ms: 1000,
            revoked: false,
            revoked_at_ms: None,
        };
        assert_eq!(code.status(4999), "active");
        assert_eq!(code.status(5000), "expired");
        assert!(code.is_expired(6000));
        assert_eq!(code.remaining_redemptions(), 1);
    }
}
