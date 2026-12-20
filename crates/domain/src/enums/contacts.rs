//! The twelve fixed contact ids from `data/content/contacts.json`.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::DomainError;

/// The twelve fixed contact ids from `contacts.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ContactId {
    /// Mara Voss — Liquidity Desk mentor (Architect).
    MaraVoss,
    /// Snipe Hale — Architect ally.
    SnipeHale,
    /// Mina Park — Architect patron.
    MinaPark,
    /// Boris Volkov — Curator patron.
    BorisVolkov,
    /// Dr. Iris Chen — Curator patron.
    IrisChen,
    /// Nadia Reyes — Syndicate/Signal ally.
    NadiaReyes,
    /// Theo "Ghost" — Signal patron.
    TheoGhost,
    /// Viktor Orlov — Syndicate patron.
    ViktorOrlov,
    /// Tomasz "Cipher" Nowak — Quiet Desk.
    CipherNowak,
    /// Elias Ward — Lot House.
    EliasWard,
    /// Hana Sato — Armory.
    HanaSato,
    /// Mira Okafor — Curator patron.
    MiraOkafor,
}

impl ContactId {
    /// Every contact in data-file order.
    pub const ALL: [Self; 12] = [
        Self::MaraVoss,
        Self::SnipeHale,
        Self::MinaPark,
        Self::BorisVolkov,
        Self::IrisChen,
        Self::NadiaReyes,
        Self::TheoGhost,
        Self::ViktorOrlov,
        Self::CipherNowak,
        Self::EliasWard,
        Self::HanaSato,
        Self::MiraOkafor,
    ];

    /// Canonical `snake_case` id matching `contacts.json`.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MaraVoss => "mara_voss",
            Self::SnipeHale => "snipe_hale",
            Self::MinaPark => "mina_park",
            Self::BorisVolkov => "boris_volkov",
            Self::IrisChen => "iris_chen",
            Self::NadiaReyes => "nadia_reyes",
            Self::TheoGhost => "theo_ghost",
            Self::ViktorOrlov => "viktor_orlov",
            Self::CipherNowak => "cipher_nowak",
            Self::EliasWard => "elias_ward",
            Self::HanaSato => "hana_sato",
            Self::MiraOkafor => "mira_okafor",
        }
    }

    /// Parses a contact id.
    ///
    /// # Errors
    ///
    /// Returns [`DomainError::UnknownVocabulary`] when the id is unknown.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        Self::ALL
            .into_iter()
            .find(|id| id.as_str() == value)
            .ok_or_else(|| DomainError::UnknownVocabulary {
                kind: "contact",
                value: value.to_string(),
            })
    }
}

impl fmt::Display for ContactId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ContactId {
    type Err = DomainError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::parse(s)
    }
}
