use importer::images::{PLACEHOLDER_FILENAME, PLACEHOLDER_SVG};
use importer::source::{
    MicroFloat, SourceAgent, SourceBundle, SourceCollectible, SourceCollection, SourceCrate,
    SourceCrateItem, SourceGraffiti, SourceKey, SourceKeychain, SourceLooseNamed, SourceMusicKit,
    SourceNamed, SourcePatch, SourceRarity, SourceSkin, SourceSticker, SourceVariant,
};

pub(super) fn named(id: &str, name: &str) -> SourceNamed {
    SourceNamed {
        id: id.to_owned(),
        name: name.to_owned(),
    }
}

fn loose(name: &str) -> SourceLooseNamed {
    SourceLooseNamed {
        id: None,
        name: name.to_owned(),
    }
}

fn rarity(id: &str) -> SourceRarity {
    let (name, color) = match id {
        "rarity_default" => ("Default", "#ded6cc"),
        "rarity_common" => ("Base Grade", "#b0c3d9"),
        "rarity_common_highlight" => ("Highlight Base Grade", "#ffd7aa"),
        "rarity_common_weapon" => ("Consumer Grade", "#b0c3d9"),
        "rarity_uncommon_weapon" => ("Industrial Grade", "#5e98d9"),
        "rarity_rare_weapon" => ("Mil-Spec Grade", "#4b69ff"),
        "rarity_mythical_weapon" => ("Restricted", "#8847ff"),
        "rarity_legendary_weapon" => ("Classified", "#d32ce6"),
        "rarity_ancient_weapon" => ("Covert", "#eb4b4b"),
        "rarity_rare" => ("High Grade", "#4b69ff"),
        "rarity_mythical" => ("Remarkable", "#8847ff"),
        "rarity_legendary" => ("Exotic", "#d32ce6"),
        "rarity_ancient" => ("Extraordinary", "#eb4b4b"),
        "rarity_rare_character" => ("Distinguished", "#4b69ff"),
        other => panic!("test fixture has no rarity metadata for {other}"),
    };
    SourceRarity {
        id: id.to_owned(),
        name: name.to_owned(),
        color: color.to_owned(),
    }
}

fn category_name(id: &str) -> &'static str {
    match id {
        "Knives" => "Knives",
        "Gloves" => "Gloves",
        "Rifles" => "Rifles",
        "Pistols" => "Pistols",
        "SMGs" => "SMGs",
        "Heavy" => "Heavy",
        "Equipment" => "Equipment",
        other => panic!("unknown category {other}"),
    }
}

fn weapon_for(category: &str) -> SourceNamed {
    let name = match category {
        "Knives" => "Test Knife",
        "Gloves" => "Test Gloves",
        "Rifles" => "AK-47",
        "Pistols" => "P250",
        "SMGs" => "MP5-SD",
        "Heavy" => "Nova",
        "Equipment" => "Zeus x27",
        other => panic!("unknown category {other}"),
    };
    named("weapon-test", name)
}

fn make_skin(
    id: &str,
    name: &str,
    category: &str,
    rarity_id: &str,
    min: Option<i64>,
    max: Option<i64>,
    collection: Option<&str>,
) -> SourceSkin {
    let wears = if min.is_some() {
        vec![named("wear-fn", "Factory New")]
    } else {
        Vec::new()
    };
    SourceSkin {
        id: id.to_owned(),
        name: name.to_owned(),
        description: Some("<b>Test</b> skin".to_owned()),
        weapon: weapon_for(category),
        category: named(&format!("category-{category}"), category_name(category)),
        min_float: min.map(MicroFloat),
        max_float: max.map(MicroFloat),
        rarity: rarity(rarity_id),
        stattrak: true,
        souvenir: false,
        wears,
        collections: collection
            .map(|id| vec![named(id, "Test Collection")])
            .unwrap_or_default(),
        pattern: Some(named("paint-test", "Test Paint")),
        phase: None,
        image: format!("https://example.invalid/{id}.png"),
    }
}

fn make_variant(
    skin: &SourceSkin,
    id_suffix: &str,
    edition: &str,
    wear_name: Option<&str>,
    genuine: bool,
) -> SourceVariant {
    let prefix = match edition {
        "stattrak" => "StatTrak™ ",
        "souvenir" => "Souvenir ",
        _ => "",
    };
    let genuine_prefix = if genuine { "Genuine " } else { "" };
    let base_name = format!("{genuine_prefix}{prefix}{}", skin.name);
    let display_name = match wear_name {
        Some(wear) => format!("{base_name} ({wear})"),
        None => base_name,
    };
    SourceVariant {
        id: format!("{}_{id_suffix}", skin.id),
        skin_id: skin.id.clone(),
        name: display_name.clone(),
        weapon: skin.weapon.clone(),
        category: skin.category.clone(),
        min_float: skin.min_float,
        max_float: skin.max_float,
        wear: wear_name.map(|wear| named("wear-test", wear)),
        stattrak: edition == "stattrak",
        souvenir: edition == "souvenir",
        genuine,
        rarity: skin.rarity.clone(),
        pattern: skin.pattern.clone(),
        phase: skin.phase.clone(),
        market_hash_name: Some(display_name),
    }
}

fn push_regular_skin(
    skins: &mut Vec<SourceSkin>,
    variants: &mut Vec<SourceVariant>,
    id: &str,
    name: &str,
    category: &str,
    rarity_id: &str,
    collection: Option<&str>,
) {
    let skin = make_skin(
        id,
        name,
        category,
        rarity_id,
        Some(0),
        Some(700_000),
        collection,
    );
    variants.push(make_variant(
        &skin,
        "fn_normal",
        "normal",
        Some("Factory New"),
        false,
    ));
    skins.push(skin);
}

#[allow(clippy::too_many_arguments)]
fn make_sticker(
    id: &str,
    name: &str,
    rarity_id: &str,
    sticker_type: &str,
    effect: &str,
    tournament: Option<SourceLooseNamed>,
    team: Option<SourceLooseNamed>,
    collections: Vec<SourceNamed>,
) -> SourceSticker {
    SourceSticker {
        id: id.to_owned(),
        name: name.to_owned(),
        description: Some(format!("Sticker <i>{name}</i>")),
        rarity: rarity(rarity_id),
        sticker_type: Some(sticker_type.to_owned()),
        effect: Some(effect.to_owned()),
        tournament,
        team,
        crates: Vec::new(),
        collections,
        market_hash_name: Some(format!("Market {name}")),
        image: format!("https://example.invalid/{id}.png"),
    }
}

fn crate_item_from_skin(skins: &[SourceSkin], id: &str) -> SourceCrateItem {
    let skin = skins.iter().find(|skin| skin.id == id).unwrap();
    SourceCrateItem {
        id: skin.id.clone(),
        name: skin.name.clone(),
        rarity: skin.rarity.clone(),
    }
}

fn crate_item_from_sticker(stickers: &[SourceSticker], id: &str) -> SourceCrateItem {
    let sticker = stickers.iter().find(|sticker| sticker.id == id).unwrap();
    SourceCrateItem {
        id: sticker.id.clone(),
        name: sticker.name.clone(),
        rarity: sticker.rarity.clone(),
    }
}

fn make_crate(
    id: &str,
    name: &str,
    crate_type: Option<&str>,
    rarity_id: &str,
    contains: Vec<SourceCrateItem>,
    contains_rare: Vec<SourceCrateItem>,
) -> SourceCrate {
    SourceCrate {
        id: id.to_owned(),
        name: name.to_owned(),
        description: Some(format!("Container {name}")),
        def_index: None,
        crate_type: crate_type.map(str::to_owned),
        first_sale_date: None,
        market_hash_name: None,
        loot_list: None,
        original: None,
        rarity: rarity(rarity_id),
        contains,
        contains_rare,
        image: format!("https://example.invalid/{id}.png"),
    }
}

#[allow(clippy::too_many_lines)]
pub(super) fn fixture() -> SourceBundle {
    let mut skins = Vec::new();
    let mut variants = Vec::new();

    for i in 0..9 {
        push_regular_skin(
            &mut skins,
            &mut variants,
            &format!("skin-knife-{i}"),
            &format!("★ Test Knife {i}"),
            "Knives",
            "rarity_ancient_weapon",
            (i == 0).then_some("collection-test"),
        );
    }
    let vanilla = make_skin(
        "skin-vanilla-test",
        "★ Vanilla Test",
        "Knives",
        "rarity_ancient_weapon",
        None,
        None,
        None,
    );
    variants.push(make_variant(&vanilla, "normal", "normal", None, false));
    variants.push(make_variant(&vanilla, "stattrak", "stattrak", None, false));
    skins.push(vanilla);

    for i in 0..30 {
        push_regular_skin(
            &mut skins,
            &mut variants,
            &format!("skin-old-knife-{i}"),
            &format!("★ Old Knife {i}"),
            "Knives",
            "rarity_ancient_weapon",
            None,
        );
    }
    for i in 0..6 {
        push_regular_skin(
            &mut skins,
            &mut variants,
            &format!("skin-glove-{i}"),
            &format!("★ Test Gloves {i}"),
            "Gloves",
            "rarity_ancient_weapon",
            None,
        );
    }
    for i in 0..20 {
        let name = if i < 2 {
            "AK-47 | Same Name".to_owned()
        } else {
            format!("AK-47 | Test Rifle {i}")
        };
        let rarity_id = match i % 4 {
            0 | 1 => "rarity_rare_weapon",
            2 => "rarity_mythical_weapon",
            _ => "rarity_legendary_weapon",
        };
        push_regular_skin(
            &mut skins,
            &mut variants,
            &format!("skin-rifle-{i}"),
            &name,
            "Rifles",
            rarity_id,
            (i == 0).then_some("collection-test"),
        );
    }
    let genuine_alias = {
        let skin = skins.iter().find(|skin| skin.id == "skin-rifle-4").unwrap();
        make_variant(skin, "fn_normal_ge", "normal", Some("Factory New"), true)
    };
    variants.push(genuine_alias);
    push_regular_skin(
        &mut skins,
        &mut variants,
        "skin-equipment-0",
        "Zeus x27 | Test",
        "Equipment",
        "rarity_mythical_weapon",
        None,
    );
    for i in 0..12 {
        push_regular_skin(
            &mut skins,
            &mut variants,
            &format!("skin-pistol-{i}"),
            &format!("P250 | Test Pistol {i}"),
            "Pistols",
            "rarity_rare_weapon",
            None,
        );
    }
    for i in 0..10 {
        push_regular_skin(
            &mut skins,
            &mut variants,
            &format!("skin-smg-{i}"),
            &format!("MP5-SD | Test SMG {i}"),
            "SMGs",
            "rarity_rare_weapon",
            None,
        );
    }
    for i in 0..7 {
        push_regular_skin(
            &mut skins,
            &mut variants,
            &format!("skin-heavy-{i}"),
            &format!("Nova | Test Heavy {i}"),
            "Heavy",
            "rarity_rare_weapon",
            None,
        );
    }
    let mut souvenir_only = make_skin(
        "skin-heavy-souvenir",
        "MP5-SD | Souvenir Only",
        "Heavy",
        "rarity_rare_weapon",
        Some(0),
        Some(350_000),
        None,
    );
    souvenir_only.souvenir = true;
    souvenir_only.stattrak = false;
    variants.push(make_variant(
        &souvenir_only,
        "fn_souvenir",
        "souvenir",
        Some("Factory New"),
        false,
    ));
    skins.push(souvenir_only);

    let mut stickers = Vec::new();
    for i in 0..80 {
        let name = if i < 2 {
            "Sticker | Duplicate Name".to_owned()
        } else {
            format!("Sticker | Ancient {i}")
        };
        stickers.push(make_sticker(
            &format!("sticker-ancient-{i}"),
            &name,
            "rarity_ancient",
            "Other",
            "Other",
            None,
            None,
            Vec::new(),
        ));
    }
    for i in 0..10 {
        if i == 0 {
            stickers.push(make_sticker(
                "sticker-rare-0",
                "Sticker | Taxonomy",
                "rarity_rare",
                "Autograph",
                "Holo",
                Some(loose("Katowice 2014")),
                Some(loose("Natus Vincere")),
                vec![named("collection-test", "Test Collection")],
            ));
        } else {
            stickers.push(make_sticker(
                &format!("sticker-rare-{i}"),
                &format!("Sticker | Rare {i}"),
                "rarity_rare",
                "Team",
                "Foil",
                None,
                None,
                Vec::new(),
            ));
        }
    }
    stickers.push(make_sticker(
        "sticker-default",
        "Sticker | Default",
        "rarity_default",
        "Event",
        "Other",
        None,
        None,
        Vec::new(),
    ));
    for i in 0..75 {
        stickers.push(make_sticker(
            &format!("sticker-extra-{i}"),
            &format!("Sticker | Extra {i}"),
            "rarity_rare",
            "Other",
            "Other",
            None,
            None,
            Vec::new(),
        ));
    }

    let mut crates = Vec::new();
    crates.push(make_crate(
        "crate-case",
        "Test Case",
        Some("Case"),
        "rarity_common",
        vec![
            crate_item_from_skin(&skins, "skin-rifle-0"),
            crate_item_from_skin(&skins, "skin-rifle-1"),
        ],
        vec![
            crate_item_from_skin(&skins, "skin-knife-0"),
            crate_item_from_skin(&skins, "skin-vanilla-test"),
        ],
    ));
    crates.push(make_crate(
        "crate-case-old",
        "Old Case",
        Some("Case"),
        "rarity_common",
        vec![
            crate_item_from_skin(&skins, "skin-rifle-2"),
            crate_item_from_skin(&skins, "skin-rifle-3"),
        ],
        (0..30)
            .map(|i| crate_item_from_skin(&skins, &format!("skin-old-knife-{i}")))
            .collect(),
    ));
    let capsule_a_contents: Vec<SourceCrateItem> = stickers
        .iter()
        .filter(|sticker| {
            sticker.id != "sticker-rare-0"
                && (sticker.id.starts_with("sticker-ancient-")
                    || sticker.id.starts_with("sticker-rare-"))
        })
        .map(|sticker| crate_item_from_sticker(&stickers, &sticker.id))
        .collect();
    crates.push(make_crate(
        "crate-cap-a",
        "Test Capsule",
        Some("Sticker Capsule"),
        "rarity_common",
        capsule_a_contents,
        Vec::new(),
    ));
    crates.push(make_crate(
        "crate-cap-b",
        "Test Capsule",
        Some("Sticker Capsule"),
        "rarity_common",
        vec![
            crate_item_from_sticker(&stickers, "sticker-default"),
            crate_item_from_sticker(&stickers, "sticker-rare-1"),
        ],
        Vec::new(),
    ));
    crates.push(make_crate(
        "crate-auto-cap",
        "Test Autograph Capsule",
        Some("Autograph Capsule"),
        "rarity_common",
        vec![crate_item_from_sticker(&stickers, "sticker-rare-1")],
        Vec::new(),
    ));

    let collectibles: Vec<SourceCollectible> = {
        let mut out = Vec::new();
        for i in 0..12 {
            let rarity_id = if i % 2 == 0 {
                "rarity_rare"
            } else {
                "rarity_mythical"
            };
            out.push(SourceCollectible {
                id: format!("collectible-pin-{i}"),
                name: format!("Test Pin {i}"),
                description: Some("Pin".to_owned()),
                rarity: rarity(rarity_id),
                collectible_type: Some("Pin".to_owned()),
                genuine: false,
                market_hash_name: Some(format!("Market Pin {i}")),
                image: format!("https://example.invalid/collectible-pin-{i}.png"),
            });
        }
        for i in 0..5 {
            let (name, kind) = if i == 4 {
                ("Loyalty Badge".to_owned(), None)
            } else {
                (format!("Test Coin {i}"), Some("Coin".to_owned()))
            };
            out.push(SourceCollectible {
                id: format!("collectible-coin-{i}"),
                name,
                description: Some("Collectible".to_owned()),
                rarity: rarity("rarity_ancient"),
                collectible_type: kind,
                genuine: false,
                market_hash_name: Some(format!("Market Collectible {i}")),
                image: format!("https://example.invalid/collectible-coin-{i}.png"),
            });
        }
        out
    };

    crates.push(make_crate(
        "crate-souvenir",
        "Test Souvenir Package",
        Some("Souvenir"),
        "rarity_common",
        vec![crate_item_from_skin(&skins, "skin-heavy-souvenir")],
        Vec::new(),
    ));
    crates.push(make_crate(
        "crate-highlight",
        "Test Highlight Package",
        Some("Souvenir Highlight"),
        "rarity_common",
        vec![crate_item_from_skin(&skins, "skin-heavy-souvenir")],
        Vec::new(),
    ));
    crates.push(make_crate(
        "crate-pins",
        "Test Pins Capsule",
        Some("Pins"),
        "rarity_common",
        (0..5)
            .map(|i| {
                let id = format!("collectible-pin-{i}");
                let item = collectibles.iter().find(|item| item.id == id).unwrap();
                SourceCrateItem {
                    id: item.id.clone(),
                    name: item.name.clone(),
                    rarity: item.rarity.clone(),
                }
            })
            .collect(),
        Vec::new(),
    ));

    let patches: Vec<SourcePatch> = (0..10)
        .map(|i| SourcePatch {
            id: format!("patch-{i}"),
            name: format!("Patch | Test {i}"),
            description: Some("Patch".to_owned()),
            rarity: rarity(if i % 2 == 0 {
                "rarity_rare"
            } else {
                "rarity_mythical"
            }),
            market_hash_name: Some(format!("Market Patch {i}")),
            image: format!("https://example.invalid/patch-{i}.png"),
        })
        .collect();
    crates.push(make_crate(
        "crate-patches",
        "Test Patch Capsule",
        Some("Patch Capsule"),
        "rarity_common",
        patches
            .iter()
            .take(2)
            .map(|patch| SourceCrateItem {
                id: patch.id.clone(),
                name: patch.name.clone(),
                rarity: patch.rarity.clone(),
            })
            .collect(),
        Vec::new(),
    ));

    let music_kits: Vec<SourceMusicKit> = (0..10)
        .map(|i| SourceMusicKit {
            id: format!("music-{i}"),
            name: if i == 0 {
                "StatTrak™ Test Kit".to_owned()
            } else {
                format!("Test Kit {i}")
            },
            description: Some("Music".to_owned()),
            rarity: rarity("rarity_rare"),
            exclusive: false,
            market_hash_name: Some(format!("Market Music {i}")),
            image: format!("https://example.invalid/music-{i}.png"),
        })
        .collect();
    crates.push(make_crate(
        "crate-music",
        "Test Music Kit Box",
        Some("Music Kit Box"),
        "rarity_common",
        music_kits
            .iter()
            .take(2)
            .map(|kit| SourceCrateItem {
                id: kit.id.clone(),
                name: kit.name.clone(),
                rarity: kit.rarity.clone(),
            })
            .collect(),
        Vec::new(),
    ));

    let graffiti: Vec<SourceGraffiti> = (0..10)
        .map(|i| SourceGraffiti {
            id: format!("graffiti-{i}"),
            name: format!("Sealed Graffiti | Test {i}"),
            description: Some("Graffiti".to_owned()),
            rarity: rarity("rarity_common"),
            tint: None,
            crates: Vec::new(),
            market_hash_name: Some(format!("Market Graffiti {i}")),
            image: format!("https://example.invalid/graffiti-{i}.png"),
        })
        .collect();
    crates.push(make_crate(
        "crate-graffiti",
        "Test Graffiti Box",
        Some("Graffiti"),
        "rarity_common",
        graffiti
            .iter()
            .take(2)
            .map(|item| SourceCrateItem {
                id: item.id.clone(),
                name: item.name.clone(),
                rarity: item.rarity.clone(),
            })
            .collect(),
        Vec::new(),
    ));

    crates.push(make_crate(
        "crate-source-pack",
        "Test Source Pack",
        None,
        "rarity_common",
        vec![
            crate_item_from_skin(&skins, "skin-rifle-4"),
            crate_item_from_sticker(&stickers, "sticker-rare-2"),
        ],
        vec![crate_item_from_skin(&skins, "skin-glove-0")],
    ));
    let mut empty_crate = make_crate(
        "crate-empty",
        "Empty Capsule",
        Some("Sticker Capsule"),
        "rarity_common_highlight",
        Vec::new(),
        Vec::new(),
    );
    empty_crate.market_hash_name = Some("Empty Capsule".to_owned());
    crates.push(empty_crate);

    let keys: Vec<SourceKey> = (0..5)
        .map(|i| SourceKey {
            id: format!("key-{i}"),
            name: format!("Test Key {i}"),
            description: Some("Key".to_owned()),
            crates: match i {
                0 => vec![named("crate-case", "Test Case")],
                1 => vec![named("crate-case-old", "Old Case")],
                2 => vec![named("crate-cap-b", "Test Capsule")],
                _ => Vec::new(),
            },
            marketable: None,
            market_hash_name: Some(format!("Market Key {i}")),
            image: format!("https://example.invalid/key-{i}.png"),
        })
        .collect();

    let keychains: Vec<SourceKeychain> = (0..12)
        .map(|i| SourceKeychain {
            id: format!("keychain-{i}"),
            name: format!("Charm | Test {i}"),
            description: Some("Charm".to_owned()),
            rarity: rarity("rarity_rare"),
            collections: vec![named("collection-test", "Test Collection")],
            market_hash_name: Some(format!("Market Charm {i}")),
            image: format!("https://example.invalid/keychain-{i}.png"),
        })
        .collect();

    let agents: Vec<SourceAgent> = (0..10)
        .map(|i| SourceAgent {
            id: format!("agent-{i}"),
            name: format!("Test Agent {i}"),
            description: Some("Agent".to_owned()),
            rarity: rarity("rarity_rare_character"),
            collections: vec![named("collection-test", "Test Collection")],
            team: Some(named("team-terrorists", "Terrorists")),
            market_hash_name: Some(format!("Market Agent {i}")),
            image: format!("https://example.invalid/agent-{i}.png"),
        })
        .collect();

    let collections = vec![
        SourceCollection {
            id: "collection-test".to_owned(),
            name: "Test Collection".to_owned(),
            release_date: Some("2020-01-01".to_owned()),
            crates: vec![named("crate-case", "Test Case")],
            contains: vec![
                named("sticker-rare-0", "Sticker | Taxonomy"),
                named("skin-knife-0", "★ Test Knife 0"),
                named("graffiti-0", "Sealed Graffiti | Test 0"),
                named("skin-rifle-0", "AK-47 | Same Name"),
                // Duplicate source references deduplicate deterministically.
                named("skin-knife-0", "★ Test Knife 0"),
            ],
        },
        SourceCollection {
            id: "collection-unused".to_owned(),
            name: "Unused Collection".to_owned(),
            release_date: None,
            crates: Vec::new(),
            contains: vec![
                named("skin-rifle-0", "AK-47 | Same Name"),
                named("graffiti-1", "Sealed Graffiti | Test 1"),
            ],
        },
    ];

    SourceBundle {
        skins,
        variants,
        stickers,
        crates,
        keys,
        collectibles,
        collections,
        keychains,
        agents,
        music_kits,
        patches,
        graffiti,
        snapshot_sha256: "a".repeat(64),
    }
}

pub(super) fn write_placeholder(dir: &std::path::Path) -> std::path::PathBuf {
    let images = dir.join("images");
    std::fs::create_dir_all(&images).unwrap();
    std::fs::write(images.join(PLACEHOLDER_FILENAME), PLACEHOLDER_SVG).unwrap();
    images
}
