//! Operator voucher codes stored inside the world snapshot.

use crate::codes::{
    Code, CodeRedeemOutcome, NewCode, generate_code, normalize_code, validate_code_format,
    validate_new_code,
};
use crate::error::WorldError;
use crate::ledger::LedgerKind;

use super::World;

impl World {
    /// Creates an operator voucher code.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidAmount`],
    /// [`WorldError::InvalidCodeDefinition`] or [`WorldError::CodeExists`].
    pub fn create_code(&mut self, new: &NewCode, now_ms: i64) -> Result<Code, WorldError> {
        let (provided, max_redemptions, per_profile_once, note) = validate_new_code(new, now_ms)?;
        let code_string = if let Some(code) = provided {
            code
        } else {
            let salt = self.rng.draws.saturating_add(1);
            let mut stream = self.next_salted_stream("codes", salt);
            let mut attempts = 0u32;
            loop {
                let candidate = generate_code(&mut stream);
                if !self.codes.contains_key(&candidate) {
                    break candidate;
                }
                attempts += 1;
                if attempts > 10_000 {
                    return Err(WorldError::InvalidCodeDefinition(
                        "could not generate a unique code".to_string(),
                    ));
                }
            }
        };
        if self.codes.contains_key(&code_string) {
            return Err(WorldError::CodeExists);
        }
        let code = Code {
            code: code_string.clone(),
            wallet: new.wallet,
            amount_cents: new.amount_cents,
            max_redemptions,
            redemptions: 0,
            per_profile_once,
            redeemed_by: Vec::new(),
            expires_at_ms: new.expires_at_ms,
            note,
            created_at_ms: now_ms,
            revoked: false,
            revoked_at_ms: None,
        };
        self.codes.insert(code_string, code.clone());
        self.revision = self.revision.saturating_add(1);
        Ok(code)
    }

    /// Revokes a code (idempotent). Returns the revoked code.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidCode`] for malformed input and
    /// [`WorldError::CodeNotFound`] when the code does not exist.
    pub fn revoke_code(&mut self, raw_code: &str, now_ms: i64) -> Result<Code, WorldError> {
        let normalized = normalize_code(raw_code);
        validate_code_format(&normalized)?;
        let code = self
            .codes
            .get_mut(&normalized)
            .ok_or(WorldError::CodeNotFound)?;
        if !code.revoked {
            code.revoked = true;
            code.revoked_at_ms = Some(now_ms);
            self.revision = self.revision.saturating_add(1);
        }
        Ok(code.clone())
    }

    /// Redeems a voucher code for `profile_id`, crediting the chosen wallet.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidCode`], [`WorldError::CodeRevoked`],
    /// [`WorldError::CodeExpired`], [`WorldError::CodeAlreadyRedeemed`],
    /// [`WorldError::CodeLimitReached`], [`WorldError::ProfileNotFound`],
    /// [`WorldError::ProfileRetired`] or [`WorldError::InvalidAmount`].
    pub fn redeem_code(
        &mut self,
        raw_code: &str,
        profile_id: &str,
        now_ms: i64,
    ) -> Result<CodeRedeemOutcome, WorldError> {
        let normalized = normalize_code(raw_code);
        validate_code_format(&normalized)?;
        let code = self
            .codes
            .get(&normalized)
            .cloned()
            .ok_or(WorldError::InvalidCode)?;
        if code.revoked {
            return Err(WorldError::CodeRevoked);
        }
        if code.is_expired(now_ms) {
            return Err(WorldError::CodeExpired);
        }
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?
            .clone();
        if profile.retired {
            return Err(WorldError::ProfileRetired);
        }
        if code.per_profile_once && code.redeemed_by_profile(profile_id) {
            return Err(WorldError::CodeAlreadyRedeemed);
        }
        if code.remaining_redemptions() == 0 {
            return Err(WorldError::CodeLimitReached);
        }
        let current_balance = profile.balance(code.wallet);
        let new_balance = current_balance
            .checked_add(code.amount_cents)
            .ok_or_else(|| WorldError::InvalidAmount("balance overflow".to_string()))?;
        let external_total = profile
            .external_inflow_cents
            .checked_add(code.amount_cents)
            .ok_or_else(|| WorldError::InvalidAmount("external inflow overflow".to_string()))?;
        let world_time_ms = self.world_time_ms;
        let notification_id = {
            let profile = self
                .profile_mut(profile_id)
                .ok_or(WorldError::ProfileNotFound)?;
            *profile.balances.get_mut(code.wallet) = new_balance;
            profile.external_inflow_cents = external_total;
            let notification_id = profile.push_notification(
                now_ms,
                world_time_ms,
                "code_redeemed",
                "Code redeemed",
                &format!(
                    "Voucher code credited to your {} balance.",
                    code.wallet.as_str()
                ),
            );
            profile.push_journal(
                now_ms,
                world_time_ms,
                "code_redeemed",
                "Redeemed a voucher code.",
            );
            notification_id
        };
        let ledger_entry_id = self.push_ledger(
            profile_id,
            code.wallet,
            code.amount_cents,
            new_balance,
            LedgerKind::CodeRedeem,
            Some(code.code.clone()),
            "Code redeemed",
            now_ms,
        );
        let remaining_redemptions = {
            let stored = self
                .codes
                .get_mut(&normalized)
                .ok_or(WorldError::CodeNotFound)?;
            stored.redemptions = stored.redemptions.saturating_add(1);
            if !stored.redeemed_by_profile(profile_id) {
                stored.redeemed_by.push(profile_id.to_string());
            }
            stored.remaining_redemptions()
        };
        self.revision = self.revision.saturating_add(1);
        Ok(CodeRedeemOutcome {
            code: code.code,
            wallet: code.wallet,
            amount_cents: code.amount_cents,
            ledger_entry_id,
            notification_id,
            remaining_redemptions,
        })
    }
}
