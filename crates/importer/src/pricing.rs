//! Deterministic heuristic seed prices, liquidity tiers, and provenance classes.
//!
//! All math is integer-only (cents, basis points, FNV-1a hashes). These seeds
//! are placeholders for future snapshot prices and are documented in
//! `docs/CATALOG.md`.

use crate::model::BPS_DENOMINATOR;

/// FNV-1a 64-bit hash with fixed parameters (stable across platforms/releases).
#[must_use]
pub fn fnv1a64(input: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Deterministic jitter multiplier in bps within `[min_bps, max_bps]`.
#[must_use]
pub fn jitter_bps(key: &str, min_bps: i64, max_bps: i64) -> i64 {
    if max_bps <= min_bps {
        return min_bps;
    }
    let span = max_bps - min_bps + 1;
    let modulus = u64::try_from(span).unwrap_or(1);
    let offset = i64::try_from(fnv1a64(key) % modulus).unwrap_or(0);
    min_bps + offset
}

/// Multiplies a non-negative integer amount by bps, rounding half up.
#[must_use]
pub fn mul_bps_round(value: i64, bps: i64) -> i64 {
    (value * bps + BPS_DENOMINATOR / 2) / BPS_DENOMINATOR
}

fn clamp_price(value: i64, min: i64, max: i64) -> i64 {
    value.clamp(min, max)
}

fn wear_multiplier_bps(category: &str, wear: &str) -> i64 {
    let premium = matches!(category, "knives" | "gloves");
    match wear {
        "mw" if premium => 8_200,
        "mw" => 8_000,
        "ft" if premium => 6_200,
        "ft" => 6_000,
        "ww" => 4_800,
        "bs" if premium => 3_000,
        "bs" => 3_500,
        _ => 10_000,
    }
}

fn edition_multiplier_bps(edition: &str) -> i64 {
    match edition {
        "stattrak" => 13_500,
        "souvenir" => 12_500,
        _ => 10_000,
    }
}

fn weapon_category_multiplier_bps(category: &str) -> i64 {
    match category {
        "pistols" => 8_000,
        "smgs" => 7_500,
        "heavy" => 6_500,
        _ => 10_000,
    }
}

fn weapon_rarity_base_cents(rarity: &str) -> Option<i64> {
    match rarity {
        "rarity_common_weapon" => Some(12),
        "rarity_uncommon_weapon" => Some(30),
        "rarity_rare_weapon" => Some(180),
        "rarity_mythical_weapon" => Some(750),
        "rarity_legendary_weapon" => Some(2_800),
        "rarity_ancient_weapon" => Some(9_500),
        "rarity_contraband_weapon" => Some(25_000),
        _ => None,
    }
}

fn sticker_rarity_base_cents(rarity: &str) -> Option<i64> {
    match rarity {
        "rarity_rare" => Some(30),
        "rarity_mythical" => Some(120),
        "rarity_legendary" => Some(480),
        "rarity_ancient" => Some(1_400),
        "rarity_contraband" => Some(2_000),
        _ => None,
    }
}

/// Deterministic seed price (USD cents) for one unique skin variant SKU.
#[must_use]
pub fn skin_seed_price_cents(
    category: &str,
    rarity: &str,
    wear: &str,
    edition: &str,
    sku_key: &str,
) -> i64 {
    let (base, jitter_lo, jitter_hi, min_price, max_price) = match category {
        "knives" => (48_000, 6_500, 13_500, 6_000, 90_000),
        "gloves" => (38_000, 6_500, 13_500, 6_000, 90_000),
        _ => {
            let base = weapon_rarity_base_cents(rarity).unwrap_or(180);
            let base = mul_bps_round(base, weapon_category_multiplier_bps(category));
            (base, 7_500, 12_500, 1, 90_000)
        }
    };
    let mut price = base;
    price = mul_bps_round(price, jitter_bps(sku_key, jitter_lo, jitter_hi));
    price = mul_bps_round(price, wear_multiplier_bps(category, wear));
    price = mul_bps_round(price, edition_multiplier_bps(edition));
    clamp_price(price.max(1), min_price, max_price)
}

fn character_rarity_base_cents(rarity: &str) -> i64 {
    match rarity {
        "rarity_common" => 150,
        "rarity_rare_character" => 400,
        "rarity_mythical_character" => 900,
        "rarity_legendary_character" => 2_200,
        "rarity_ancient_character" => 5_000,
        _ => 400,
    }
}

fn charm_rarity_base_cents(rarity: &str) -> i64 {
    match rarity {
        "rarity_rare" => 250,
        "rarity_mythical" => 650,
        "rarity_legendary" => 1_800,
        "rarity_ancient" => 4_500,
        _ => 250,
    }
}

fn music_kit_base_cents(kind: Option<&str>) -> i64 {
    if kind == Some("stattrak") { 520 } else { 320 }
}

fn patch_rarity_base_cents(rarity: &str) -> i64 {
    match rarity {
        "rarity_rare" => 100,
        "rarity_mythical" => 300,
        "rarity_legendary" => 1_200,
        "rarity_ancient" => 2_800,
        _ => 100,
    }
}

fn graffiti_rarity_base_cents(rarity: &str) -> i64 {
    match rarity {
        "rarity_common" => 50,
        "rarity_rare" => 150,
        "rarity_mythical" => 600,
        "rarity_legendary" => 1_800,
        "rarity_ancient" => 3_000,
        _ => 50,
    }
}

fn pin_rarity_base_cents(rarity: &str) -> i64 {
    match rarity {
        "rarity_common" => 100,
        "rarity_rare" => 220,
        "rarity_mythical" => 520,
        "rarity_legendary" => 1_400,
        "rarity_ancient" => 3_200,
        _ => 220,
    }
}

/// Deterministic seed price (USD cents) for a stackable base item SKU.
#[must_use]
pub fn stackable_seed_price_cents(
    category: &str,
    kind: Option<&str>,
    rarity: &str,
    key: &str,
) -> i64 {
    match category {
        "stickers" => {
            let base = sticker_rarity_base_cents(rarity).unwrap_or(30);
            let priced = mul_bps_round(base, jitter_bps(key, 8_000, 12_000));
            clamp_price(priced.max(1), 5, 3_000)
        }
        "keys" => {
            let priced = mul_bps_round(249, jitter_bps(key, 9_600, 10_400));
            clamp_price(priced.max(1), 30, 3_000)
        }
        "cases_capsules" => {
            let (base, lo, hi) = match kind {
                Some("case") => (900, 4_000, 24_000),
                Some("sticker_capsule") => (300, 7_000, 18_000),
                Some("pins_capsule") => (600, 8_000, 16_000),
                Some("souvenir_package") => (800, 5_000, 22_000),
                _ => (500, 5_000, 20_000),
            };
            let priced = mul_bps_round(base, jitter_bps(key, lo, hi));
            clamp_price(priced.max(1), 30, 3_000)
        }
        "collectibles" => {
            let base = sticker_rarity_base_cents(rarity).unwrap_or(80);
            let priced = mul_bps_round(base, jitter_bps(key, 7_500, 12_500));
            clamp_price(priced.max(1), 30, 3_000)
        }
        "charms" => {
            let base = charm_rarity_base_cents(rarity);
            let priced = mul_bps_round(base, jitter_bps(key, 7_500, 12_500));
            clamp_price(priced.max(1), 50, 8_000)
        }
        "agents" => {
            let base = character_rarity_base_cents(rarity);
            let priced = mul_bps_round(base, jitter_bps(key, 7_500, 12_500));
            clamp_price(priced.max(1), 100, 12_000)
        }
        "music_kits" => {
            let base = music_kit_base_cents(kind);
            let priced = mul_bps_round(base, jitter_bps(key, 7_500, 12_500));
            clamp_price(priced.max(1), 100, 3_000)
        }
        "pins" => {
            let base = pin_rarity_base_cents(rarity);
            let priced = mul_bps_round(base, jitter_bps(key, 7_500, 12_500));
            clamp_price(priced.max(1), 50, 8_000)
        }
        "patches" => {
            let base = patch_rarity_base_cents(rarity);
            let priced = mul_bps_round(base, jitter_bps(key, 7_500, 12_500));
            clamp_price(priced.max(1), 30, 5_000)
        }
        "graffiti" => {
            let base = graffiti_rarity_base_cents(rarity);
            let priced = mul_bps_round(base, jitter_bps(key, 7_500, 12_500));
            clamp_price(priced.max(1), 25, 5_000)
        }
        _ => {
            let priced = mul_bps_round(100, jitter_bps(key, 8_000, 12_000));
            clamp_price(priced.max(1), 30, 3_000)
        }
    }
}

/// Classifies liquidity as `high`, `medium`, or `low` from item attributes.
#[must_use]
pub fn liquidity_tier(category: &str, rarity: &str, kind: Option<&str>) -> &'static str {
    match category {
        "knives" | "gloves" => "low",
        "stickers" => match rarity {
            "rarity_rare" | "rarity_mythical" => "high",
            "rarity_legendary" => "medium",
            _ => "low",
        },
        "keys" => "high",
        "cases_capsules" => match kind {
            Some("case" | "sticker_capsule") => "high",
            _ => "medium",
        },
        "collectibles" => match rarity {
            "rarity_rare" | "rarity_mythical" => "medium",
            _ => "low",
        },
        "charms" => match rarity {
            "rarity_rare" | "rarity_mythical" => "high",
            "rarity_legendary" => "medium",
            _ => "low",
        },
        "agents" => match rarity {
            "rarity_rare_character" | "rarity_mythical_character" => "high",
            "rarity_legendary_character" => "medium",
            _ => "low",
        },
        "music_kits" => "medium",
        "pins" => match rarity {
            "rarity_rare" | "rarity_mythical" => "medium",
            _ => "low",
        },
        "patches" => match rarity {
            "rarity_rare" | "rarity_mythical" => "high",
            "rarity_legendary" => "medium",
            _ => "low",
        },
        "graffiti" => match rarity {
            "rarity_common" | "rarity_rare" => "high",
            "rarity_mythical" => "medium",
            _ => "low",
        },
        "rifles" | "pistols" | "smgs" | "heavy" => match rarity {
            "rarity_common_weapon"
            | "rarity_uncommon_weapon"
            | "rarity_rare_weapon"
            | "rarity_mythical_weapon" => "high",
            "rarity_legendary_weapon" => "medium",
            _ => "low",
        },
        _ => "medium",
    }
}

/// Provenance bucket for a base item: `none`, `rare`, or `premium`.
#[must_use]
pub fn provenance_class(item_type: &str, category: &str, rarity: &str) -> &'static str {
    if item_type != "skin" {
        return "none";
    }
    if matches!(category, "knives" | "gloves") {
        return "premium";
    }
    if matches!(
        rarity,
        "rarity_ancient_weapon" | "rarity_contraband_weapon" | "rarity_legendary_weapon"
    ) {
        return "rare";
    }
    "none"
}

#[cfg(test)]
mod tests {
    use super::{
        fnv1a64, jitter_bps, liquidity_tier, mul_bps_round, provenance_class,
        skin_seed_price_cents, stackable_seed_price_cents,
    };

    #[test]
    fn hash_and_jitter_are_stable_and_bounded() {
        assert_eq!(fnv1a64("seed"), fnv1a64("seed"));
        assert_ne!(fnv1a64("a"), fnv1a64("b"));
        for key in ["a", "b", "AK-47 | Redline_ft_normal"] {
            let value = jitter_bps(key, 7_500, 12_500);
            assert!((7_500..=12_500).contains(&value));
        }
        assert_eq!(jitter_bps("x", 10_000, 10_000), 10_000);
        assert_eq!(mul_bps_round(100, 12_500), 125);
        assert_eq!(mul_bps_round(1, 5_000), 1);
    }

    #[test]
    fn skin_prices_are_positive_and_ordered_across_wears_and_editions() {
        let factory_new = skin_seed_price_cents(
            "rifles",
            "rarity_ancient_weapon",
            "fn",
            "normal",
            "AK-47 | Redline_ft_normal",
        );
        let field_tested = skin_seed_price_cents(
            "rifles",
            "rarity_ancient_weapon",
            "ft",
            "normal",
            "AK-47 | Redline_ft_normal",
        );
        let battle_scarred = skin_seed_price_cents(
            "rifles",
            "rarity_ancient_weapon",
            "bs",
            "normal",
            "AK-47 | Redline_ft_normal",
        );
        let st = skin_seed_price_cents(
            "rifles",
            "rarity_ancient_weapon",
            "ft",
            "stattrak",
            "AK-47 | Redline_ft_normal",
        );
        assert!(factory_new > field_tested && field_tested > battle_scarred && battle_scarred > 0);
        assert!(st > field_tested);
        for category in ["knives", "gloves"] {
            for wear in ["fn", "mw", "ft", "ww", "bs"] {
                for edition in ["normal", "stattrak", "souvenir"] {
                    let price =
                        skin_seed_price_cents(category, "rarity_ancient", wear, edition, "k");
                    assert!(
                        (6_000..=90_000).contains(&price),
                        "{category} {wear} {edition} {price}"
                    );
                }
            }
        }
    }

    #[test]
    fn stackable_ranges_match_the_documented_heuristics() {
        for i in 0..50 {
            let sticker = stackable_seed_price_cents(
                "stickers",
                None,
                "rarity_legendary",
                &format!("sticker-{i}"),
            );
            assert!((384..=576).contains(&sticker), "sticker exotic {sticker}");
            let key =
                stackable_seed_price_cents("keys", None, "rarity_common", &format!("key-{i}"));
            assert!((239..=259).contains(&key), "key {key}");
            for kind in [
                "case",
                "sticker_capsule",
                "pins_capsule",
                "souvenir_package",
            ] {
                let price = stackable_seed_price_cents(
                    "cases_capsules",
                    Some(kind),
                    "rarity_common",
                    &format!("{kind}-{i}"),
                );
                assert!((30..=3_000).contains(&price), "{kind} {price}");
            }
            let collectible = stackable_seed_price_cents(
                "collectibles",
                Some("pin"),
                "rarity_rare",
                &format!("c-{i}"),
            );
            assert!((30..=3_000).contains(&collectible));
        }
    }

    #[test]
    fn liquidity_and_provenance_classes_are_from_allowed_sets() {
        for category in [
            "knives",
            "rifles",
            "stickers",
            "keys",
            "cases_capsules",
            "collectibles",
        ] {
            for rarity in [
                "rarity_rare",
                "rarity_legendary",
                "rarity_ancient_weapon",
                "rarity_common",
            ] {
                for kind in [None, Some("case")] {
                    let tier = liquidity_tier(category, rarity, kind);
                    assert!(matches!(tier, "high" | "medium" | "low"));
                }
            }
        }
        assert_eq!(
            provenance_class("skin", "knives", "rarity_ancient_weapon"),
            "premium"
        );
        assert_eq!(
            provenance_class("skin", "rifles", "rarity_ancient_weapon"),
            "rare"
        );
        assert_eq!(
            provenance_class("skin", "rifles", "rarity_rare_weapon"),
            "none"
        );
        assert_eq!(
            provenance_class("sticker", "stickers", "rarity_legendary"),
            "none"
        );
    }
}
