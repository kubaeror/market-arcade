//! Iris Curator Certification: trust gating, fees, deterministic tiers,
//! one-time certificate, daily cap, premium caps and pedigree certification.

use super::{
    CERTIFIER_CONTACT, Certificate, CertificateTier, CertificationPreview, CertificationResult,
    PedigreeEntry, REQUIRED_TRUST_LEVEL, actor_handle, push_entry,
};
use crate::error::WorldError;
use crate::items::stickers::legal_stickers;
use crate::ledger::LedgerKind;
use crate::mib::MibSignal;
use domain::enums::Wallet;
use domain::format_usd_cents;
use domain::money::mul_div_half_up;

impl crate::world::World {
    /// Base certification fee in cents for `fvm_cents` before the tier
    /// premium component.
    #[must_use]
    pub fn certification_fee_cents(&self, fvm_cents: i64) -> i64 {
        let rules = &self.rules.provenance;
        let flat = rules.certification_fee_flat_cents.max(0);
        let percent = mul_div_half_up(
            fvm_cents.max(0),
            i64::try_from(rules.certification_fee_percent_bps).unwrap_or(150),
            10_000,
        )
        .unwrap_or(0);
        let percent_floor = percent.max(rules.certification_fee_min_cents.max(0));
        flat.max(percent_floor)
    }

    /// Premium base value for certification fees: the larger of the SKU FVM
    /// and its current market reference price. Vault buyback realization is
    /// reference-based (`vault/pricing.rs`), so pricing the premium fee only
    /// on FVM can undercharge whenever reference is materially above FVM.
    #[must_use]
    pub fn certification_premium_base_cents(&self, sku: &str, fvm_cents: i64) -> i64 {
        let fvm = fvm_cents.max(0);
        let reference = self
            .market_reference_price(sku)
            .map_or(fvm, |price| price.max(0));
        fvm.max(reference)
    }

    /// Certification fee in cents aligned with the premium uplift granted by
    /// a certificate: `max(base fee, premium_base × premium_bps / 10 000)`.
    ///
    /// **Deprecated — FVM-only premium base:** this helper passes `fvm_cents`
    /// for both fee and premium components, which undercharges whenever the
    /// market reference exceeds FVM while Vault buyback still realizes the
    /// reference-based premium. All live callers must use
    /// [`Self::certification_fee_cents_for_premium_base`] with
    /// [`Self::certification_premium_base_cents`] (reference-aware base)
    /// instead.
    ///
    /// The fee is at least the full premium the certificate adds on the
    /// reference/FVM basis; cash realization through Vault buyback is lower
    /// (~82% before state multipliers) and partner/Quiet venue valuations
    /// exclude provenance premiums, so certifying cannot create net positive
    /// realized value.
    #[must_use]
    #[deprecated(
        note = "FVM-only premium base can undercharge when market reference exceeds FVM; use certification_fee_cents_for_premium_base with certification_premium_base_cents"
    )]
    pub fn certification_fee_cents_for_premium(&self, fvm_cents: i64, premium_bps: i64) -> i64 {
        self.certification_fee_cents_for_premium_base(fvm_cents, fvm_cents, premium_bps)
    }

    /// Certification fee with an explicit fee base (`fvm_cents`) for the flat/
    /// percent component and `premium_base_cents` for the tier premium term.
    #[must_use]
    pub fn certification_fee_cents_for_premium_base(
        &self,
        fvm_cents: i64,
        premium_base_cents: i64,
        premium_bps: i64,
    ) -> i64 {
        let base = self.certification_fee_cents(fvm_cents);
        let premium_fee =
            mul_div_half_up(premium_base_cents.max(0), premium_bps.max(0), 10_000).unwrap_or(0);
        base.max(premium_fee)
    }

    /// Certification fee in cents for the premium granted by `tier`.
    ///
    /// **Deprecated — FVM-only premium base:** use
    /// [`Self::certification_fee_cents_for_premium_base`] with
    /// [`Self::certification_premium_base_cents`] so the fee covers the
    /// reference-based premium buyers can actually realize through Vault
    /// buyback.
    #[must_use]
    #[deprecated(
        note = "FVM-only premium base can undercharge when market reference exceeds FVM; compute premium_bps and use certification_fee_cents_for_premium_base with certification_premium_base_cents"
    )]
    pub fn certification_fee_cents_for_tier(&self, fvm_cents: i64, tier: CertificateTier) -> i64 {
        let premium_bps = self.certificate_premium_bps(tier);
        self.certification_fee_cents_for_premium_base(fvm_cents, fvm_cents, premium_bps)
    }

    /// Deterministic curator score and tier for an instance.
    #[must_use]
    pub fn evaluate_certification_tier(&self, instance_id: &str) -> Option<(i64, CertificateTier)> {
        let instance = self.inventory.instances.get(instance_id)?;
        let meta = self.catalog.sku(&instance.sku)?;
        let rarity_tier = self.catalog.rarity_tier(&meta.rarity).unwrap_or(3);
        let mut score = rarity_tier.max(0).saturating_mul(10);
        if instance.float_micro <= 70_000 {
            score += 20;
        } else if instance.float_micro <= 150_000 {
            score += 12;
        } else if instance.float_micro <= 380_000 {
            score += 5;
        }
        if instance.pattern_tier.is_some() {
            score += 15;
        }
        let sticker_count = legal_stickers(self, instance).len();
        let stickers = i64::try_from(sticker_count).unwrap_or(0);
        score += stickers.saturating_mul(4);
        if sticker_count >= 4 {
            score += 10;
        }
        let crafted = instance
            .provenance
            .entries
            .iter()
            .any(|entry| entry.kind == "crafted");
        if crafted {
            score += 10;
        }
        let entry_count = i64::try_from(instance.provenance.entries.len()).unwrap_or(0);
        score += entry_count.min(5).saturating_mul(2);
        if instance.provenance.featured {
            score += 15;
        }
        let tier = if score >= 90 {
            CertificateTier::Masterwork
        } else if score >= 65 {
            CertificateTier::Choice
        } else {
            CertificateTier::Verified
        };
        Some((score, tier))
    }

    /// Bounded premium bps for a certificate tier.
    #[must_use]
    pub fn certificate_premium_bps(&self, tier: CertificateTier) -> i64 {
        let rules = &self.rules.provenance;
        let total_cap = i64::try_from(
            rules
                .premium_caps_bps
                .get("total_cap")
                .copied()
                .unwrap_or(1_500),
        )
        .unwrap_or(1_500);
        let val_cap = self.rules.valuation.fvm.attribute_premium_cap_bps.max(0);
        let bps = match tier.premium_cap_key() {
            Some(key) => rules.premium_caps_bps.get(key).copied().unwrap_or(300),
            None => 300,
        };
        i64::try_from(bps)
            .unwrap_or(300)
            .clamp(0, total_cap.min(val_cap.max(0)))
    }

    /// Previews a curator certification without mutating state.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InstanceNotFound`] when the instance is unknown.
    pub fn preview_curator_certification(
        &self,
        profile_id: &str,
        instance_id: &str,
    ) -> Result<CertificationPreview, WorldError> {
        let instance = self.inventory.instances.get(instance_id).ok_or_else(|| {
            WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            }
        })?;
        if instance.owner_id != profile_id {
            return Err(WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            });
        }
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        let fvm_cents = self.sku_fvm_cents(&instance.sku);
        let eligible = self.sku_is_provenance_eligible(&instance.sku);
        let already_certified = instance.provenance.certificate.is_some();
        let (trust_level, contact_unlocked) = self.contact_level(profile_id, CERTIFIER_CONTACT);
        let required_trust = self
            .contact_service_requirement(CERTIFIER_CONTACT, "Collector Circle")
            .max(REQUIRED_TRUST_LEVEL);
        let (score, tier) = self
            .evaluate_certification_tier(instance_id)
            .unwrap_or((0, CertificateTier::Verified));
        let premium_bps = self.certificate_premium_bps(tier);
        let premium_base = self.certification_premium_base_cents(&instance.sku, fvm_cents);
        let fee_cents =
            self.certification_fee_cents_for_premium_base(fvm_cents, premium_base, premium_bps);
        let day = u64::try_from(self.world_time_ms.div_euclid(86_400_000)).unwrap_or(0);
        let daily_used = if profile.certification_day == day {
            profile.certifications_today
        } else {
            0
        };
        let daily_limit = self.rules.provenance.certifications_per_day;
        let mut reason = None;
        if !eligible {
            reason = Some("provenance_ineligible".to_string());
        } else if already_certified {
            reason = Some("already_certified".to_string());
        } else if !contact_unlocked {
            reason = Some("contact_locked".to_string());
        } else if trust_level < required_trust {
            reason = Some("trust_too_low".to_string());
        } else if daily_used >= u32::from(daily_limit) {
            reason = Some("certification_limit".to_string());
        } else if profile.balances.vault_cents < fee_cents {
            reason = Some("insufficient_funds".to_string());
        }
        Ok(CertificationPreview {
            instance_id: instance.id.clone(),
            sku: instance.sku.clone(),
            fvm_cents,
            eligible,
            already_certified,
            contact_unlocked,
            trust_level,
            required_trust,
            tier,
            tier_label: tier.label().to_string(),
            score,
            premium_bps,
            fee_cents,
            fee_flat_cents: self.rules.provenance.certification_fee_flat_cents,
            fee_percent_cents: mul_div_half_up(
                fvm_cents.max(0),
                i64::try_from(self.rules.provenance.certification_fee_percent_bps).unwrap_or(150),
                10_000,
            )
            .unwrap_or(0),
            fee_min_cents: self.rules.provenance.certification_fee_min_cents,
            daily_used,
            daily_limit,
            can_certify: reason.is_none(),
            reason,
            vault_balance_cents: profile.balances.vault_cents,
        })
    }

    /// Executes Iris curator certification: validates trust, eligibility,
    /// one-time certificate, daily cap and fee; deducts the fee as a sink,
    /// adds a pedigree entry and refreshes the bounded FVM premium hook.
    ///
    /// # Errors
    ///
    /// Returns structured provenance, contact, certification, funds and
    /// instance errors; state is unchanged on failure.
    #[allow(clippy::too_many_lines)]
    pub fn curator_certify(
        &mut self,
        profile_id: &str,
        instance_id: &str,
        now_ms: i64,
    ) -> Result<CertificationResult, WorldError> {
        let preview = self.preview_curator_certification(profile_id, instance_id)?;
        if let Some(reason) = &preview.reason {
            return match reason.as_str() {
                "already_certified" => Err(WorldError::AlreadyCertified {
                    instance_id: instance_id.to_string(),
                }),
                "contact_locked" => Err(WorldError::ContactLocked {
                    contact: CERTIFIER_CONTACT.as_str().to_string(),
                }),
                "trust_too_low" => Err(WorldError::TrustTooLow {
                    contact: CERTIFIER_CONTACT.as_str().to_string(),
                    required: preview.required_trust,
                    current: preview.trust_level,
                }),
                "certification_limit" => Err(WorldError::CertificationLimit {
                    max: preview.daily_limit,
                }),
                "insufficient_funds" => Err(WorldError::InsufficientFunds {
                    required_cents: preview.fee_cents,
                    available_cents: preview.vault_balance_cents,
                }),
                _ => Err(WorldError::ProvenanceIneligible {
                    sku: preview.sku.clone(),
                }),
            };
        }
        self.ensure_instance_provenance(instance_id)?;
        let now_game = self.world_time_ms;
        let serial = self.vault.next_craft_serial;
        self.vault.next_craft_serial = serial.saturating_add(1);
        let cert_id = format!("cert_{serial:08}");
        let certificate = Certificate {
            id: cert_id.clone(),
            tier: preview.tier,
            score: preview.score,
            certified_at_ms: now_game,
            premium_bps: preview.premium_bps,
        };
        let owner_handle = actor_handle(self, profile_id);
        let sku = preview.sku.clone();
        {
            let profile = self
                .profile_mut(profile_id)
                .ok_or(WorldError::ProfileNotFound)?;
            let available = profile.balances.vault_cents;
            if available < preview.fee_cents {
                return Err(WorldError::InsufficientFunds {
                    required_cents: preview.fee_cents,
                    available_cents: available,
                });
            }
            profile.balances.vault_cents -= preview.fee_cents;
            let day = u64::try_from(now_game.div_euclid(86_400_000)).unwrap_or(0);
            if profile.certification_day == day {
                profile.certifications_today = profile.certifications_today.saturating_add(1);
            } else {
                profile.certification_day = day;
                profile.certifications_today = 1;
            }
        }
        let balance_after = self
            .profile(profile_id)
            .map_or(0, |profile| profile.balances.vault_cents);
        self.push_ledger(
            profile_id,
            Wallet::Vault,
            -preview.fee_cents,
            balance_after,
            LedgerKind::Fee,
            Some(cert_id.clone()),
            "Curator Certification fee",
            now_ms,
        );
        {
            let instance = self
                .inventory
                .instances
                .get_mut(instance_id)
                .ok_or_else(|| WorldError::InstanceNotFound {
                    instance_id: instance_id.to_string(),
                })?;
            instance.provenance.certificate = Some(certificate.clone());
            let seq = instance
                .provenance
                .entries
                .last()
                .map_or(1, |entry| entry.seq.saturating_add(1));
            let note = format!(
                "{} certified by Curator Certification ({})",
                preview.tier_label, cert_id
            );
            push_entry(
                &mut instance.provenance.entries,
                PedigreeEntry {
                    seq,
                    at_ms: now_game,
                    kind: "certified".to_string(),
                    venue: None,
                    price_cents: Some(preview.fee_cents),
                    owner_id: owner_handle,
                    buyer_id: None,
                    seller_id: None,
                    container_sku: None,
                    big_pull: false,
                    note,
                },
            );
        }
        {
            crate::economy::house_collect_fee(
                self,
                preview.fee_cents,
                Some(cert_id.clone()),
                "Curator Certification fee",
                now_ms,
            )?;
            self.record_fee_paid(profile_id, preview.fee_cents);
        }
        let premium_hook = self.refresh_sku_attribute_premium(&sku)?;
        self.emit_mib(MibSignal::AttentionSignal {
            sku: Some(sku.clone()),
            score_bps: preview.score.saturating_mul(100).clamp(1_000, 10_000),
            reason: "curator_certified".to_string(),
            related_id: Some(cert_id),
        });
        self.emit_mib(MibSignal::DemandSignal {
            sku: Some(sku.clone()),
            qty: 1,
            gross_cents: preview.fvm_cents,
            side: None,
            source: "curation".to_string(),
            strength_bps: preview.premium_bps.saturating_mul(2),
        });
        let item_name = self.player_item_name(&sku);
        {
            let world_time_ms = self.world_time_ms;
            if let Some(profile) = self.profile_mut(profile_id) {
                profile.push_notification(
                    now_ms,
                    world_time_ms,
                    "certification",
                    "Item certified",
                    &format!(
                        "{} awarded to {} for {}.",
                        preview.tier_label,
                        item_name,
                        format_usd_cents(preview.fee_cents)
                    ),
                );
                profile.push_journal(
                    now_ms,
                    world_time_ms,
                    "certification",
                    &format!("Certified {} ({})", item_name, preview.tier_label),
                );
            }
        }
        self.revision = self.revision.saturating_add(1);
        let pedigree_entries = self
            .inventory
            .instances
            .get(instance_id)
            .map_or(0, |instance| instance.provenance.entries.len());
        Ok(CertificationResult {
            instance_id: instance_id.to_string(),
            sku,
            certificate,
            fee_cents: preview.fee_cents,
            vault_balance_cents: balance_after,
            pedigree_entries,
            sku_attribute_premium_bps: premium_hook,
            message: format!("{} awarded", preview.tier_label),
        })
    }
    /// Bot/non-profile variant of Iris curator certification using the same
    /// eligibility, fee, certificate, pedigree and FVM premium hooks with the
    /// actor's finite Vault account.
    ///
    /// # Errors
    ///
    /// Returns structured provenance/funds/instance errors.
    #[allow(clippy::too_many_lines)]
    pub fn curator_certify_actor(
        &mut self,
        actor_id: &str,
        instance_id: &str,
        now_ms: i64,
    ) -> Result<CertificationResult, WorldError> {
        if self.profile(actor_id).is_some() {
            return self.curator_certify(actor_id, instance_id, now_ms);
        }
        if !self.venue_accounts.accounts.contains_key(actor_id) {
            return Err(WorldError::ProfileNotFound);
        }
        let instance = self
            .inventory
            .instances
            .get(instance_id)
            .cloned()
            .ok_or_else(|| WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            })?;
        if instance.owner_id != actor_id {
            return Err(WorldError::InstanceNotFound {
                instance_id: instance_id.to_string(),
            });
        }
        if !self.sku_is_provenance_eligible(&instance.sku) {
            return Err(WorldError::ProvenanceIneligible {
                sku: instance.sku.clone(),
            });
        }
        if instance.provenance.certificate.is_some() {
            return Err(WorldError::AlreadyCertified {
                instance_id: instance_id.to_string(),
            });
        }
        let fvm_cents = self.sku_fvm_cents(&instance.sku);
        let (score, tier) = self
            .evaluate_certification_tier(instance_id)
            .unwrap_or((0, CertificateTier::Verified));
        let premium_bps = self.certificate_premium_bps(tier);
        let premium_base = self.certification_premium_base_cents(&instance.sku, fvm_cents);
        let fee_cents =
            self.certification_fee_cents_for_premium_base(fvm_cents, premium_base, premium_bps);
        let balance = self.venue_balance(actor_id, Wallet::Vault);
        if balance < fee_cents {
            return Err(WorldError::InsufficientFunds {
                required_cents: fee_cents,
                available_cents: balance,
            });
        }
        self.ensure_instance_provenance(instance_id)?;
        let now_game = self.world_time_ms;
        let serial = self.vault.next_craft_serial;
        self.vault.next_craft_serial = serial.saturating_add(1);
        let cert_id = format!("cert_{serial:08}");
        let certificate = Certificate {
            id: cert_id.clone(),
            tier,
            score,
            certified_at_ms: now_game,
            premium_bps,
        };
        self.debit_venue_wallet(
            actor_id,
            Wallet::Vault,
            fee_cents,
            LedgerKind::Fee,
            Some(cert_id.clone()),
            "Curator Certification fee",
            now_ms,
        )?;
        crate::economy::house_collect_fee(
            self,
            fee_cents,
            Some(cert_id.clone()),
            "Curator Certification fee",
            now_ms,
        )?;
        self.record_fee_paid(actor_id, fee_cents);
        let owner_handle = actor_handle(self, actor_id);
        let sku = instance.sku.clone();
        {
            let stored = self
                .inventory
                .instances
                .get_mut(instance_id)
                .ok_or_else(|| WorldError::InstanceNotFound {
                    instance_id: instance_id.to_string(),
                })?;
            stored.provenance.certificate = Some(certificate.clone());
            let seq = stored
                .provenance
                .entries
                .last()
                .map_or(1, |entry| entry.seq.saturating_add(1));
            push_entry(
                &mut stored.provenance.entries,
                PedigreeEntry {
                    seq,
                    at_ms: now_game,
                    kind: "certified".to_string(),
                    venue: None,
                    price_cents: Some(fee_cents),
                    owner_id: owner_handle,
                    buyer_id: None,
                    seller_id: None,
                    container_sku: None,
                    big_pull: false,
                    note: format!(
                        "{} certified by Curator Certification ({cert_id})",
                        tier.label()
                    ),
                },
            );
        }
        let premium_hook = self.refresh_sku_attribute_premium(&sku)?;
        self.emit_mib(MibSignal::AttentionSignal {
            sku: Some(sku.clone()),
            score_bps: score.saturating_mul(100).clamp(1_000, 10_000),
            reason: "curator_certified".to_string(),
            related_id: Some(cert_id),
        });
        self.emit_mib(MibSignal::DemandSignal {
            sku: Some(sku.clone()),
            qty: 1,
            gross_cents: fvm_cents,
            side: None,
            source: "curation".to_string(),
            strength_bps: premium_bps.saturating_mul(2),
        });
        self.revision = self.revision.saturating_add(1);
        let balance_after = self.venue_balance(actor_id, Wallet::Vault);
        let pedigree_entries = self
            .inventory
            .instances
            .get(instance_id)
            .map_or(0, |stored| stored.provenance.entries.len());
        Ok(CertificationResult {
            instance_id: instance_id.to_string(),
            sku,
            certificate,
            fee_cents,
            vault_balance_cents: balance_after,
            pedigree_entries,
            sku_attribute_premium_bps: premium_hook,
            message: format!("{} awarded", tier.label()),
        })
    }
}
