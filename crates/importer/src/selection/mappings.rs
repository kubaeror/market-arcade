//! Source vocabulary mappings used by the catalog builder.

/// Maps source crate type names to catalog container kinds.
#[must_use]
pub fn container_kind(source_type: Option<&str>) -> Option<&'static str> {
    match source_type.unwrap_or("") {
        "" => Some("source_pack"),
        "Case" => Some("case"),
        "Sticker Capsule" => Some("sticker_capsule"),
        "Autograph Capsule" => Some("autograph_capsule"),
        "Souvenir" => Some("souvenir_package"),
        "Souvenir Highlight" => Some("souvenir_highlight"),
        "Pins" => Some("pins_capsule"),
        "Patch Capsule" => Some("patch_capsule"),
        "Music Kit Box" => Some("music_kit_box"),
        "Graffiti" => Some("graffiti_box"),
        _ => None,
    }
}

/// Maps a source wear display name to its SKU/API code.
#[must_use]
pub fn wear_code(name: &str) -> Option<&'static str> {
    match name {
        "Factory New" => Some("fn"),
        "Minimal Wear" => Some("mw"),
        "Field-Tested" => Some("ft"),
        "Well-Worn" => Some("ww"),
        "Battle-Scarred" => Some("bs"),
        _ => None,
    }
}

/// Maps a wear code back to its source display name.
#[must_use]
pub fn wear_display_name(code: &str) -> Option<&'static str> {
    match code {
        "fn" => Some("Factory New"),
        "mw" => Some("Minimal Wear"),
        "ft" => Some("Field-Tested"),
        "ww" => Some("Well-Worn"),
        "bs" => Some("Battle-Scarred"),
        _ => None,
    }
}

/// Maps source weapon category names to catalog category ids.
#[must_use]
pub fn weapon_category(source_category: &str) -> Option<&'static str> {
    match source_category {
        "Knives" => Some("knives"),
        "Gloves" => Some("gloves"),
        "Rifles" => Some("rifles"),
        "Pistols" => Some("pistols"),
        "SMGs" => Some("smgs"),
        "Heavy" => Some("heavy"),
        "Equipment" => Some("equipment"),
        _ => None,
    }
}
