//! Provenance, pedigree and certification data types.

use domain::enums::{ContactId, Venue};
use serde::{Deserialize, Serialize};

/// Contact id that performs curator certification.
pub const CERTIFIER_CONTACT: ContactId = ContactId::IrisChen;
/// Required Iris trust level (L3 = Collector Circle).
pub const REQUIRED_TRUST_LEVEL: u8 = 3;
/// Maximum pedigree entries retained per instance.
pub const MAX_PEDIGREE_ENTRIES: usize = 128;

/// Curator certificate tier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CertificateTier {
    /// Entry tier.
    Verified,
    /// Mid tier.
    Choice,
    /// Top tier.
    Masterwork,
}

impl CertificateTier {
    /// Canonical key.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Choice => "choice",
            Self::Masterwork => "masterwork",
        }
    }

    /// Human-readable certificate label.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Verified => "Curator Verified",
            Self::Choice => "Curator Choice",
            Self::Masterwork => "Masterwork",
        }
    }

    /// Premium cap key in `provenance.premium_caps_bps`.
    #[must_use]
    pub const fn premium_cap_key(self) -> Option<&'static str> {
        match self {
            Self::Verified => None,
            Self::Choice => Some("curator_choice"),
            Self::Masterwork => Some("masterwork"),
        }
    }
}

/// One curator certificate stored on an instance (at most one per item).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Certificate {
    /// Stable certificate id (`cert_00000001`).
    pub id: String,
    /// Tier awarded.
    pub tier: CertificateTier,
    /// Deterministic evaluation score.
    pub score: i64,
    /// Game time of certification.
    pub certified_at_ms: i64,
    /// Bounded valuation premium in bps.
    pub premium_bps: i64,
}

/// One append-only public pedigree entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PedigreeEntry {
    /// Monotonic sequence number within the instance pedigree.
    pub seq: u64,
    /// Game-time timestamp.
    pub at_ms: i64,
    /// Entry kind (`unboxed`, `forged`, `crafted`, `trade`, `certified`,
    /// `featured`, `activated`, `minted`).
    pub kind: String,
    /// Public venue when the entry came from a venue trade.
    #[serde(default)]
    pub venue: Option<Venue>,
    /// Unit trade price in cents when public.
    #[serde(default)]
    pub price_cents: Option<i64>,
    /// Current owner handle after the event.
    pub owner_id: String,
    /// Buyer handle for public trades.
    #[serde(default)]
    pub buyer_id: Option<String>,
    /// Seller handle for public trades.
    #[serde(default)]
    pub seller_id: Option<String>,
    /// Source container SKU for unboxings, when known.
    #[serde(default)]
    pub container_sku: Option<String>,
    /// Whether the entry is flagged `BIG PULL`.
    #[serde(default)]
    pub big_pull: bool,
    /// Plain English description.
    pub note: String,
}

/// Provenance state embedded in every unique instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[allow(clippy::struct_excessive_bools)]
pub struct InstanceProvenance {
    /// Whether provenance is active for this instance.
    #[serde(default)]
    pub eligible: bool,
    /// Game time when provenance first activated.
    #[serde(default)]
    pub activated_at_ms: Option<i64>,
    /// Whether the activation backfill marker has been written.
    #[serde(default)]
    pub backfilled: bool,
    /// At most one curator certificate.
    #[serde(default)]
    pub certificate: Option<Certificate>,
    /// Featured in Gazette/Newsroom (set by the featured-items hook).
    #[serde(default)]
    pub featured: bool,
    /// Append-only public timeline.
    #[serde(default)]
    pub entries: Vec<PedigreeEntry>,
}

/// Public pedigree view returned by the pedigree endpoint.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct PedigreeView {
    /// Instance id.
    pub instance_id: String,
    /// SKU id.
    pub sku: String,
    /// Whether the instance is provenance eligible.
    pub eligible: bool,
    /// Game time provenance activated.
    pub activated_at_ms: Option<i64>,
    /// Curator certificate, if any.
    pub certificate: Option<Certificate>,
    /// Whether the item is featured.
    pub featured: bool,
    /// Bounded provenance premium in bps.
    pub premium_bps: i64,
    /// Append-only pedigree entries oldest first.
    pub entries: Vec<PedigreeEntry>,
}

/// Certificate preview returned by `preview_curator_certification`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct CertificationPreview {
    /// Instance id.
    pub instance_id: String,
    /// SKU id.
    pub sku: String,
    /// FVM used for fee/evaluation in cents.
    pub fvm_cents: i64,
    /// Whether the item is provenance eligible.
    pub eligible: bool,
    /// Whether the item already carries a certificate.
    pub already_certified: bool,
    /// Whether Iris is unlocked for the profile.
    pub contact_unlocked: bool,
    /// Current Iris trust level.
    pub trust_level: u8,
    /// Required Iris trust level.
    pub required_trust: u8,
    /// Deterministic tier the curator would award.
    pub tier: CertificateTier,
    /// Human-readable tier label.
    pub tier_label: String,
    /// Deterministic evaluation score.
    pub score: i64,
    /// Premium in bps the certificate would add (bounded).
    pub premium_bps: i64,
    /// Certification fee in cents.
    pub fee_cents: i64,
    /// Flat fee component in cents.
    pub fee_flat_cents: i64,
    /// Percentage fee component before minimum in cents.
    pub fee_percent_cents: i64,
    /// Minimum percentage fee in cents.
    pub fee_min_cents: i64,
    /// Certifications already used today.
    pub daily_used: u32,
    /// Daily cap.
    pub daily_limit: u8,
    /// Whether the request can be executed right now.
    pub can_certify: bool,
    /// Reason code when `can_certify` is false.
    pub reason: Option<String>,
    /// Current Vault Balance in cents.
    pub vault_balance_cents: i64,
}

/// Result of executing a certification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CertificationResult {
    /// Instance id certified.
    pub instance_id: String,
    /// SKU id.
    pub sku: String,
    /// Issued certificate.
    pub certificate: Certificate,
    /// Fee debited from Vault Balance in cents.
    pub fee_cents: i64,
    /// Vault Balance after the fee.
    pub vault_balance_cents: i64,
    /// Number of pedigree entries after certification.
    pub pedigree_entries: usize,
    /// Updated FVM attribute premium hook in bps for the SKU.
    pub sku_attribute_premium_bps: i64,
    /// Human-readable English message.
    pub message: String,
}
