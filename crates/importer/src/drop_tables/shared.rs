use crate::model::{BaseItem, DropEntry, Sku, rarity_tier};

use super::STAT_TRAK_CHANCE_BPS;

pub(super) fn expected_base_types(kind: &str) -> Option<&'static [&'static str]> {
    match kind {
        "case" | "souvenir_package" | "souvenir_highlight" => Some(&["skin"]),
        "sticker_capsule" | "autograph_capsule" => Some(&["sticker"]),
        "pins_capsule" => Some(&["collectible", "pin"]),
        "patch_capsule" => Some(&["patch"]),
        "music_kit_box" => Some(&["music_kit"]),
        "graffiti_box" => Some(&["graffiti"]),
        "source_pack" => Some(&[
            "skin",
            "sticker",
            "graffiti",
            "collectible",
            "music_kit",
            "patch",
            "charm",
            "agent",
        ]),
        _ => None,
    }
}

pub(super) fn pick_variant<'a>(skus: &'a [Sku], base_id: &str, edition: &str) -> Option<&'a Sku> {
    const WEAR_ORDER: [&str; 5] = ["ft", "mw", "fn", "ww", "bs"];
    WEAR_ORDER
        .iter()
        .find_map(|wear| {
            skus.iter().find(|sku| {
                sku.base_id == base_id
                    && sku.edition.as_deref() == Some(edition)
                    && sku.wear.as_deref() == Some(*wear)
            })
        })
        .or_else(|| {
            skus.iter()
                .find(|sku| sku.base_id == base_id && sku.edition.as_deref() == Some(edition))
        })
}

pub(super) fn pick_stackable<'a>(skus: &'a [Sku], base_id: &str) -> Option<&'a Sku> {
    skus.iter()
        .find(|sku| sku.base_id == base_id && sku.kind == "stackable")
}

pub(super) fn stat_trak_sku_for<'a>(
    skus: &'a [Sku],
    base: &BaseItem,
    target: &Sku,
) -> Option<&'a Sku> {
    if base.item_type != "skin" || target.edition.as_deref() != Some("normal") {
        return None;
    }
    let wear = target.wear.as_deref();
    skus.iter().find(|sku| {
        sku.base_id == base.id
            && sku.edition.as_deref() == Some("stattrak")
            && sku.wear.as_deref() == wear
    })
}

pub(super) fn make_entry(
    base: &BaseItem,
    target: &Sku,
    group: &str,
    probability_bps: i64,
    is_rare_special: bool,
    st_sku: Option<&Sku>,
) -> DropEntry {
    let stat_trak_chance_bps = if st_sku.is_some() {
        STAT_TRAK_CHANCE_BPS
    } else {
        0
    };
    DropEntry {
        target_base_id: base.id.clone(),
        target_sku: target.id.clone(),
        target_kind: target.kind.clone(),
        target_type: base.item_type.clone(),
        rarity: base.rarity.clone(),
        group: group.to_owned(),
        probability_bps,
        is_rare_special,
        stat_trak_chance_bps,
        stat_trak_sku: st_sku.map(|sku| sku.id.clone()),
    }
}

pub(super) fn sort_entries(entries: &mut [DropEntry]) {
    entries.sort_by(|a, b| {
        let tier_a = rarity_tier(&a.rarity).unwrap_or(99);
        let tier_b = rarity_tier(&b.rarity).unwrap_or(99);
        (
            a.is_rare_special,
            tier_a,
            &a.group,
            &a.target_base_id,
            &a.target_sku,
        )
            .cmp(&(
                b.is_rare_special,
                tier_b,
                &b.group,
                &b.target_base_id,
                &b.target_sku,
            ))
    });
}
