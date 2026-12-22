//! Deserialization structs for the ByMykel/CSGO-API English datasets.
//!
//! Only fields used by the curated importer are declared; Serde ignores the
//! rest of each source object. Float ranges are converted from decimal JSON
//! numbers into integer micro-units without floating-point arithmetic.

use serde::de::{self, Visitor};
use serde::{Deserialize, Deserializer};

/// Float in micro-units (`1_000_000` = `1.0`), parsed from a source decimal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct MicroFloat(pub i64);

impl<'de> Deserialize<'de> for MicroFloat {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct MicroVisitor;

        impl Visitor<'_> for MicroVisitor {
            type Value = MicroFloat;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a non-negative decimal number with up to six fractional digits")
            }

            fn visit_u64<E: de::Error>(self, value: u64) -> Result<Self::Value, E> {
                let micro = i64::try_from(value)
                    .ok()
                    .and_then(|v| v.checked_mul(1_000_000))
                    .ok_or_else(|| E::custom("float value out of range"))?;
                Ok(MicroFloat(micro))
            }

            fn visit_i64<E: de::Error>(self, value: i64) -> Result<Self::Value, E> {
                if value < 0 {
                    return Err(E::custom("float value must be non-negative"));
                }
                value
                    .checked_mul(1_000_000)
                    .map(MicroFloat)
                    .ok_or_else(|| E::custom("float value out of range"))
            }

            fn visit_f64<E: de::Error>(self, value: f64) -> Result<Self::Value, E> {
                let text = value.to_string();
                decimal_to_micro(&text)
                    .map(MicroFloat)
                    .ok_or_else(|| E::custom(format!("invalid float value `{text}`")))
            }

            fn visit_str<E: de::Error>(self, value: &str) -> Result<Self::Value, E> {
                decimal_to_micro(value)
                    .map(MicroFloat)
                    .ok_or_else(|| E::custom(format!("invalid float value `{value}`")))
            }
        }

        deserializer.deserialize_any(MicroVisitor)
    }
}

/// Converts a non-negative decimal string into micro-units deterministically.
///
/// Rounds half-up when more than six fractional digits are present. Returns
/// `None` for malformed input, negative values, or values above `1.0`.
#[must_use]
pub fn decimal_to_micro(input: &str) -> Option<i64> {
    let input = input.trim();
    if input.is_empty() || input.starts_with('-') || input.starts_with('+') {
        return None;
    }
    if input.starts_with('.') || input.ends_with('.') {
        return None;
    }
    let (whole_str, frac_str) = input.split_once('.').unwrap_or((input, ""));
    if !whole_str.chars().all(|c| c.is_ascii_digit())
        || !frac_str.chars().all(|c| c.is_ascii_digit())
    {
        return None;
    }
    let whole: i64 = if whole_str.is_empty() {
        0
    } else {
        whole_str.parse().ok()?
    };
    if whole > 1 {
        return None;
    }
    let mut fraction = 0_i64;
    let mut scale = 100_000_i64;
    let mut round_up = false;
    for (idx, ch) in frac_str.chars().enumerate() {
        let digit = i64::from(ch.to_digit(10).unwrap_or(0));
        match idx {
            0..=5 => {
                fraction += digit * scale;
                scale /= 10;
            }
            6 => round_up = digit >= 5,
            _ => {}
        }
    }
    let mut micro = whole * 1_000_000 + fraction;
    if round_up {
        micro += 1;
    }
    (micro <= 1_000_000).then_some(micro)
}

/// Minimal `{ id, name }` object used by several source lists.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SourceNamed {
    /// Source id.
    pub id: String,
    /// English display name.
    pub name: String,
}

/// Source reference whose `id` may be numeric or string (tournaments/teams).
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SourceLooseNamed {
    /// Source id (number or string), when present.
    #[serde(default)]
    pub id: Option<serde_json::Value>,
    /// English display name.
    pub name: String,
}

/// Source rarity object with color.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SourceRarity {
    /// Source rarity id.
    pub id: String,
    /// English rarity name.
    pub name: String,
    /// `#rrggbb` color (defaults if the source omits it).
    #[serde(default)]
    pub color: String,
}

/// Entry in `skins.json` (one base skin with wear/edition availability).
#[derive(Debug, Clone, Deserialize)]
pub struct SourceSkin {
    /// Source skin id.
    pub id: String,
    /// Base name without wear suffix.
    pub name: String,
    /// Description (may contain HTML markup).
    #[serde(default)]
    pub description: Option<String>,
    /// Weapon object.
    pub weapon: SourceNamed,
    /// Category object (Knives, Gloves, Rifles, …).
    pub category: SourceNamed,
    /// Minimum float range bound.
    pub min_float: Option<MicroFloat>,
    /// Maximum float range bound.
    pub max_float: Option<MicroFloat>,
    /// Rarity object.
    pub rarity: SourceRarity,
    /// Whether `StatTrak` variants exist.
    #[serde(default)]
    pub stattrak: bool,
    /// Whether Souvenir variants exist.
    #[serde(default)]
    pub souvenir: bool,
    /// Available wear objects.
    #[serde(default)]
    pub wears: Vec<SourceNamed>,
    /// Collections containing this skin.
    #[serde(default)]
    pub collections: Vec<SourceNamed>,
    /// Source finish/pattern descriptor.
    #[serde(default)]
    pub pattern: Option<SourceNamed>,
    /// Source phase for phased finishes (`Ruby`, `Phase 1`, …).
    #[serde(default)]
    pub phase: Option<String>,
    /// Source image URL.
    #[serde(default)]
    pub image: String,
}

/// Entry in `skins_not_grouped.json` (one wear × edition variant).
#[derive(Debug, Clone, Deserialize)]
pub struct SourceVariant {
    /// Variant id (unique in the source).
    pub id: String,
    /// Base skin id linking back to `skins.json`.
    pub skin_id: String,
    /// Full display name including wear/edition.
    pub name: String,
    /// Weapon object.
    pub weapon: SourceNamed,
    /// Category object.
    pub category: SourceNamed,
    /// Minimum float range bound.
    pub min_float: Option<MicroFloat>,
    /// Maximum float range bound.
    pub max_float: Option<MicroFloat>,
    /// Wear object, when the item has wears.
    #[serde(default)]
    pub wear: Option<SourceNamed>,
    /// `StatTrak` edition flag.
    #[serde(default)]
    pub stattrak: bool,
    /// Souvenir edition flag.
    #[serde(default)]
    pub souvenir: bool,
    /// Whether the source marks this variant as Genuine.
    #[serde(default)]
    pub genuine: bool,
    /// Rarity object.
    pub rarity: SourceRarity,
    /// Source finish/pattern descriptor.
    #[serde(default)]
    pub pattern: Option<SourceNamed>,
    /// Source phase for phased finishes (`Ruby`, `Phase 1`, …).
    #[serde(default)]
    pub phase: Option<String>,
    /// Steam market hash name, when available.
    #[serde(default)]
    pub market_hash_name: Option<String>,
}

/// Entry in `stickers.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct SourceSticker {
    /// Source sticker id.
    pub id: String,
    /// Full sticker name (`Sticker | …`).
    pub name: String,
    /// Description (may contain HTML markup).
    #[serde(default)]
    pub description: Option<String>,
    /// Source rarity object.
    pub rarity: SourceRarity,
    /// Sticker type (`Team`, `Autograph`, …).
    #[serde(rename = "type", default)]
    pub sticker_type: Option<String>,
    /// Finish/effect label (`Holo`, `Foil`, `Gold`, `Other`, …).
    #[serde(default)]
    pub effect: Option<String>,
    /// Tournament this sticker belongs to, when applicable.
    #[serde(default)]
    pub tournament: Option<SourceLooseNamed>,
    /// Team this sticker belongs to, when applicable.
    #[serde(default)]
    pub team: Option<SourceLooseNamed>,
    /// Crates/capsules containing this sticker.
    #[serde(default)]
    pub crates: Vec<SourceNamed>,
    /// Collections containing this sticker.
    #[serde(default)]
    pub collections: Vec<SourceNamed>,
    /// Steam market hash name, when available.
    #[serde(default)]
    pub market_hash_name: Option<String>,
    /// Source image URL.
    #[serde(default)]
    pub image: String,
}

/// Item reference inside a crate's `contains` / `contains_rare` arrays.
#[derive(Debug, Clone, Deserialize)]
pub struct SourceCrateItem {
    /// Source item id.
    pub id: String,
    /// Base item name.
    pub name: String,
    /// Rarity object.
    pub rarity: SourceRarity,
}

/// Entry in `crates.json` (cases, capsules, packages, boxes).
#[derive(Debug, Clone, Deserialize)]
pub struct SourceCrate {
    /// Source crate id.
    pub id: String,
    /// English crate name.
    pub name: String,
    /// Description (may contain HTML markup).
    #[serde(default)]
    pub description: Option<String>,
    /// Source definition index, when present.
    #[serde(default)]
    pub def_index: Option<String>,
    /// Source type (`Case`, `Sticker Capsule`, `Souvenir`, `Pins`, …).
    #[serde(rename = "type", default)]
    pub crate_type: Option<String>,
    /// First sale date in source format, when present.
    #[serde(default)]
    pub first_sale_date: Option<String>,
    /// Steam market hash name, when present.
    #[serde(default)]
    pub market_hash_name: Option<String>,
    /// Loot list metadata, preserved for auditing.
    #[serde(default)]
    pub loot_list: Option<serde_json::Value>,
    /// Original source object (internal item name, image inventory, …).
    #[serde(default)]
    pub original: Option<serde_json::Value>,
    /// Rarity object.
    pub rarity: SourceRarity,
    /// Regular outcomes.
    #[serde(default)]
    pub contains: Vec<SourceCrateItem>,
    /// Rare special outcomes (knives/gloves for weapon cases).
    #[serde(default)]
    pub contains_rare: Vec<SourceCrateItem>,
    /// Source image URL.
    #[serde(default)]
    pub image: String,
}

/// Entry in `keys.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct SourceKey {
    /// Source key id.
    pub id: String,
    /// English key name.
    pub name: String,
    /// Description (may contain HTML markup).
    #[serde(default)]
    pub description: Option<String>,
    /// Crates opened by this key.
    #[serde(default)]
    pub crates: Vec<SourceNamed>,
    /// Source marketable marker, when provided.
    #[serde(default)]
    pub marketable: Option<serde_json::Value>,
    /// Steam market hash name, when available.
    #[serde(default)]
    pub market_hash_name: Option<String>,
    /// Source image URL.
    #[serde(default)]
    pub image: String,
}

/// Entry in `collectibles.json` (pins, coins, medals, trophies).
#[derive(Debug, Clone, Deserialize)]
pub struct SourceCollectible {
    /// Source collectible id.
    pub id: String,
    /// English collectible name.
    pub name: String,
    /// Description (may contain HTML markup).
    #[serde(default)]
    pub description: Option<String>,
    /// Source rarity object.
    pub rarity: SourceRarity,
    /// Collectible type (`Pin`, trophy type, or null).
    #[serde(rename = "type", default)]
    pub collectible_type: Option<String>,
    /// Whether the source marks the collectible as Genuine.
    #[serde(default)]
    pub genuine: bool,
    /// Steam market hash name, when available.
    #[serde(default)]
    pub market_hash_name: Option<String>,
    /// Source image URL.
    #[serde(default)]
    pub image: String,
}

/// Entry in `keychains.json` (weapon charms).
#[derive(Debug, Clone, Deserialize)]
pub struct SourceKeychain {
    /// Source charm id.
    pub id: String,
    /// English charm name (`Charm | …`).
    pub name: String,
    /// Description (may contain HTML markup).
    #[serde(default)]
    pub description: Option<String>,
    /// Source rarity object.
    pub rarity: SourceRarity,
    /// Collections containing this charm.
    #[serde(default)]
    pub collections: Vec<SourceNamed>,
    /// Steam market hash name, when available.
    #[serde(default)]
    pub market_hash_name: Option<String>,
    /// Source image URL.
    #[serde(default)]
    pub image: String,
}

/// Entry in `agents.json` (player agents).
#[derive(Debug, Clone, Deserialize)]
pub struct SourceAgent {
    /// Source agent id.
    pub id: String,
    /// English agent name.
    pub name: String,
    /// Description (may contain HTML markup).
    #[serde(default)]
    pub description: Option<String>,
    /// Source rarity object.
    pub rarity: SourceRarity,
    /// Source collections containing this agent.
    #[serde(default)]
    pub collections: Vec<SourceNamed>,
    /// Team object (`Counter-Terrorist` / `Terrorist`).
    #[serde(default)]
    pub team: Option<SourceNamed>,
    /// Steam market hash name, when available.
    #[serde(default)]
    pub market_hash_name: Option<String>,
    /// Source image URL.
    #[serde(default)]
    pub image: String,
}

/// Entry in `music_kits.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct SourceMusicKit {
    /// Source music kit id.
    pub id: String,
    /// English music kit name.
    pub name: String,
    /// Description (may contain HTML markup).
    #[serde(default)]
    pub description: Option<String>,
    /// Source rarity object.
    pub rarity: SourceRarity,
    /// Whether the source marks the kit as exclusive.
    #[serde(default)]
    pub exclusive: bool,
    /// Steam market hash name, when available.
    #[serde(default)]
    pub market_hash_name: Option<String>,
    /// Source image URL.
    #[serde(default)]
    pub image: String,
}

/// Entry in `patches.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct SourcePatch {
    /// Source patch id.
    pub id: String,
    /// English patch name (`Patch | …`).
    pub name: String,
    /// Description (may contain HTML markup).
    #[serde(default)]
    pub description: Option<String>,
    /// Source rarity object.
    pub rarity: SourceRarity,
    /// Steam market hash name, when available.
    #[serde(default)]
    pub market_hash_name: Option<String>,
    /// Source image URL.
    #[serde(default)]
    pub image: String,
}

/// Entry in `graffiti.json` (sealed graffiti patterns).
#[derive(Debug, Clone, Deserialize)]
pub struct SourceGraffiti {
    /// Source graffiti id.
    pub id: String,
    /// English graffiti name (`Sealed Graffiti | …`).
    pub name: String,
    /// Description (may contain HTML markup).
    #[serde(default)]
    pub description: Option<String>,
    /// Source rarity object.
    pub rarity: SourceRarity,
    /// Optional color tint descriptor from the source.
    #[serde(default)]
    pub tint: Option<serde_json::Value>,
    /// Source crates containing this graffiti.
    #[serde(default)]
    pub crates: Vec<SourceNamed>,
    /// Steam market hash name, when available.
    #[serde(default)]
    pub market_hash_name: Option<String>,
    /// Source image URL.
    #[serde(default)]
    pub image: String,
}

/// Entry in `collections.json`.
#[derive(Debug, Clone, Deserialize)]
pub struct SourceCollection {
    /// Source collection id.
    pub id: String,
    /// English collection name.
    pub name: String,
    /// Source release date (`YYYY-MM-DD`).
    #[serde(default)]
    pub release_date: Option<String>,
    /// Crates associated with this collection.
    #[serde(default)]
    pub crates: Vec<SourceNamed>,
    /// Items contained in this collection.
    #[serde(default)]
    pub contains: Vec<SourceNamed>,
}

/// All parsed source datasets plus the deterministic snapshot hash.
#[derive(Debug, Clone, Deserialize)]
pub struct SourceBundle {
    /// `skins.json`.
    pub skins: Vec<SourceSkin>,
    /// `skins_not_grouped.json`.
    pub variants: Vec<SourceVariant>,
    /// `stickers.json`.
    pub stickers: Vec<SourceSticker>,
    /// `crates.json`.
    pub crates: Vec<SourceCrate>,
    /// `keys.json`.
    pub keys: Vec<SourceKey>,
    /// `collectibles.json`.
    pub collectibles: Vec<SourceCollectible>,
    /// `collections.json`.
    pub collections: Vec<SourceCollection>,
    /// `keychains.json`.
    pub keychains: Vec<SourceKeychain>,
    /// `agents.json`.
    pub agents: Vec<SourceAgent>,
    /// `music_kits.json`.
    pub music_kits: Vec<SourceMusicKit>,
    /// `patches.json`.
    pub patches: Vec<SourcePatch>,
    /// `graffiti.json`.
    pub graffiti: Vec<SourceGraffiti>,
    /// SHA-256 over the raw source file bytes.
    pub snapshot_sha256: String,
}

#[cfg(test)]
mod tests {
    use super::{MicroFloat, decimal_to_micro};

    #[test]
    fn parses_decimal_ranges_into_micros_without_floats() {
        assert_eq!(decimal_to_micro("0"), Some(0));
        assert_eq!(decimal_to_micro("1"), Some(1_000_000));
        assert_eq!(decimal_to_micro("0.1"), Some(100_000));
        assert_eq!(decimal_to_micro("0.060000"), Some(60_000));
        assert_eq!(decimal_to_micro("0.123456"), Some(123_456));
        assert_eq!(decimal_to_micro("0.1234567"), Some(123_457));
        assert_eq!(decimal_to_micro("0.1234564"), Some(123_456));
    }

    #[test]
    fn rejects_malformed_or_out_of_range_floats() {
        assert_eq!(decimal_to_micro(""), None);
        assert_eq!(decimal_to_micro("-0.1"), None);
        assert_eq!(decimal_to_micro(".5"), None);
        assert_eq!(decimal_to_micro("0."), None);
        assert_eq!(decimal_to_micro("1.1"), None);
        assert_eq!(decimal_to_micro("abc"), None);
    }

    #[test]
    fn deserializes_json_numbers_to_micro_floats() {
        let value: MicroFloat = serde_json::from_str("0.15").unwrap();
        assert_eq!(value.0, 150_000);
        let whole: MicroFloat = serde_json::from_str("1").unwrap();
        assert_eq!(whole.0, 1_000_000);
        let wrapped: Option<MicroFloat> = serde_json::from_str("null").unwrap();
        assert_eq!(wrapped, None);
    }
}
