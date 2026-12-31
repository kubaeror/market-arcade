use std::collections::BTreeMap;

use crate::model::{BaseItem, Sku};
use crate::source::{SourceCrate, SourceCrateItem, SourceRarity};

use super::strategy::KeyStrategy;
use super::weights::allocate_group_bps;
use super::{RARE_SPECIAL_BPS, build_drop_table, build_drop_table_by_id, check_drop_table_sum};

fn source_rarity(id: &str) -> SourceRarity {
    SourceRarity {
        id: id.to_owned(),
        name: id.to_owned(),
        color: "#000000".to_owned(),
    }
}

fn crate_item(id: &str, name: &str, rarity: &str) -> SourceCrateItem {
    SourceCrateItem {
        id: id.to_owned(),
        name: name.to_owned(),
        rarity: source_rarity(rarity),
    }
}

fn base_item(
    id: &str,
    name: &str,
    item_type: &str,
    category: &str,
    rarity: &str,
    stackable: bool,
) -> BaseItem {
    BaseItem {
        id: id.to_owned(),
        name: name.to_owned(),
        item_type: item_type.to_owned(),
        weapon: None,
        kind: None,
        category: category.to_owned(),
        rarity: rarity.to_owned(),
        collection: None,
        collections: Vec::new(),
        image: "placeholder-item.svg".to_owned(),
        description: None,
        min_float_micro: None,
        max_float_micro: None,
        wear_available: Vec::new(),
        editions_available: Vec::new(),
        stackable,
        provenance_class: "none".to_owned(),
        provenance_eligible: false,
        pattern: None,
        phase: None,
        souvenir_only: false,
    }
}

fn sku(
    id: &str,
    base_id: &str,
    kind: &str,
    rarity: &str,
    wear: Option<&str>,
    edition: Option<&str>,
    stackable: bool,
) -> Sku {
    Sku {
        id: id.to_owned(),
        base_id: base_id.to_owned(),
        kind: kind.to_owned(),
        category: "rifles".to_owned(),
        rarity: rarity.to_owned(),
        wear: wear.map(str::to_owned),
        wear_name: wear.map(|_| "Factory New".to_owned()),
        edition: edition.map(str::to_owned),
        min_float_micro: None,
        max_float_micro: None,
        display_name: id.to_owned(),
        market_hash_name: None,
        image: "placeholder-item.svg".to_owned(),
        seed_price_cents: 100,
        liquidity_tier: "high".to_owned(),
        tags: Vec::new(),
        stackable,
        provenance_class: "none".to_owned(),
        provenance_eligible: false,
        phase: None,
    }
}

fn source_crate(
    id: &str,
    name: &str,
    rarity: &str,
    contains: Vec<SourceCrateItem>,
    contains_rare: Vec<SourceCrateItem>,
) -> SourceCrate {
    SourceCrate {
        id: id.to_owned(),
        name: name.to_owned(),
        description: None,
        def_index: None,
        crate_type: None,
        first_sale_date: None,
        market_hash_name: None,
        loot_list: None,
        original: None,
        rarity: source_rarity(rarity),
        contains,
        contains_rare,
        image: String::new(),
    }
}

fn case_fixture() -> (SourceCrate, Vec<BaseItem>, Vec<Sku>) {
    let bases = vec![
        base_item(
            "skin-ak",
            "AK-47 | Test",
            "skin",
            "rifles",
            "rarity_rare_weapon",
            false,
        ),
        base_item(
            "skin-awp",
            "AWP | Test",
            "skin",
            "snipers",
            "rarity_mythical_weapon",
            false,
        ),
        base_item(
            "skin-knife",
            "Knife | Test",
            "skin",
            "knives",
            "rarity_ancient_weapon",
            false,
        ),
    ];
    let skus = vec![
        sku(
            "skin-ak_ft_normal",
            "skin-ak",
            "unique_skin_variant",
            "rarity_rare_weapon",
            Some("ft"),
            Some("normal"),
            false,
        ),
        sku(
            "skin-ak_ft_stattrak",
            "skin-ak",
            "unique_skin_variant",
            "rarity_rare_weapon",
            Some("ft"),
            Some("stattrak"),
            false,
        ),
        sku(
            "skin-awp_mw_normal",
            "skin-awp",
            "unique_skin_variant",
            "rarity_mythical_weapon",
            Some("mw"),
            Some("normal"),
            false,
        ),
        sku(
            "skin-knife_fn_normal",
            "skin-knife",
            "unique_skin_variant",
            "rarity_ancient_weapon",
            Some("fn"),
            Some("normal"),
            false,
        ),
    ];
    let krate = source_crate(
        "crate-case",
        "Test Case",
        "rarity_rare_weapon",
        vec![
            crate_item("skin-ak", "AK-47 | Test", "rarity_rare_weapon"),
            crate_item("skin-awp", "AWP | Test", "rarity_mythical_weapon"),
        ],
        vec![crate_item(
            "skin-knife",
            "Knife | Test",
            "rarity_ancient_weapon",
        )],
    );
    (krate, bases, skus)
}

fn capsule_fixture() -> (SourceCrate, Vec<BaseItem>, Vec<Sku>) {
    let bases = vec![
        base_item(
            "sticker-a",
            "Sticker | Test A",
            "sticker",
            "stickers",
            "rarity_rare",
            true,
        ),
        base_item(
            "sticker-b",
            "Sticker | Test B",
            "sticker",
            "stickers",
            "rarity_legendary",
            true,
        ),
    ];
    let skus = vec![
        sku(
            "sticker-a_stack",
            "sticker-a",
            "stackable",
            "rarity_rare",
            None,
            None,
            true,
        ),
        sku(
            "sticker-b_stack",
            "sticker-b",
            "stackable",
            "rarity_legendary",
            None,
            None,
            true,
        ),
    ];
    let krate = source_crate(
        "crate-capsule",
        "Test Capsule",
        "rarity_rare",
        vec![
            crate_item("sticker-a", "Test A", "rarity_rare"),
            crate_item("sticker-b", "Test B", "rarity_legendary"),
        ],
        Vec::new(),
    );
    (krate, bases, skus)
}

#[test]
fn allocate_group_bps_sums_exactly_and_respects_outcome_minimums() {
    let exact = allocate_group_bps(&[8_000, 1_600, 320], &[2, 1, 1], 10_000).unwrap();
    assert_eq!(exact.iter().sum::<i64>(), 10_000);
    assert!(exact.iter().all(|&bps| bps > 0));
    let fallback = allocate_group_bps(&[8_000, 64], &[10, 80], 10_000).unwrap();
    assert_eq!(fallback.iter().sum::<i64>(), 10_000);
    assert!(fallback[1] >= 80);
    assert!(fallback[0] >= 10);
    assert!(allocate_group_bps(&[1, 1], &[6_000, 5_000], 10_000).is_err());
}

#[test]
fn build_case_drop_table_is_deterministic_and_strategies_agree() {
    let (krate, bases, skus) = case_fixture();
    let bases_by_name: BTreeMap<&str, &BaseItem> = bases
        .iter()
        .map(|base| (base.name.as_str(), base))
        .collect();
    let bases_by_id: BTreeMap<&str, &BaseItem> =
        bases.iter().map(|base| (base.id.as_str(), base)).collect();

    let by_name = build_drop_table(&krate, "case", &bases_by_name, &skus).unwrap();
    assert_eq!(
        by_name,
        build_drop_table(&krate, "case", &bases_by_name, &skus).unwrap()
    );
    let by_id = build_drop_table_by_id(&krate, "case", &bases_by_id, &skus).unwrap();
    assert_eq!(
        by_id,
        build_drop_table_by_id(&krate, "case", &bases_by_id, &skus).unwrap()
    );
    assert_eq!(by_name.len(), 3);
    assert_eq!(by_name, by_id);
    check_drop_table_sum(&by_name).unwrap();
}

#[test]
fn build_container_drop_table_is_deterministic_and_strategies_agree() {
    let (krate, bases, skus) = capsule_fixture();
    let bases_by_name: BTreeMap<&str, &BaseItem> = bases
        .iter()
        .map(|base| (base.name.as_str(), base))
        .collect();
    let bases_by_id: BTreeMap<&str, &BaseItem> =
        bases.iter().map(|base| (base.id.as_str(), base)).collect();

    let by_name = build_drop_table(&krate, "sticker_capsule", &bases_by_name, &skus).unwrap();
    assert_eq!(
        by_name,
        build_drop_table(&krate, "sticker_capsule", &bases_by_name, &skus).unwrap()
    );
    let by_id = build_drop_table_by_id(&krate, "sticker_capsule", &bases_by_id, &skus).unwrap();
    assert_eq!(
        by_id,
        build_drop_table_by_id(&krate, "sticker_capsule", &bases_by_id, &skus).unwrap()
    );
    assert_eq!(by_name.len(), 2);
    assert_eq!(by_name, by_id);
    check_drop_table_sum(&by_name).unwrap();
}

#[test]
fn name_strategy_skips_unresolved_and_wrong_type_outcomes() {
    let (mut krate, mut bases, skus) = case_fixture();
    bases.push(base_item(
        "sticker-wrong",
        "Sticker | Wrong Type",
        "sticker",
        "stickers",
        "rarity_rare",
        true,
    ));
    let bases_by_name: BTreeMap<&str, &BaseItem> = bases
        .iter()
        .map(|base| (base.name.as_str(), base))
        .collect();
    let baseline = build_drop_table(&krate, "case", &bases_by_name, &skus).unwrap();

    krate.contains.push(crate_item(
        "missing-regular",
        "Missing Regular Skin",
        "rarity_rare_weapon",
    ));
    krate.contains.push(crate_item(
        "sticker-wrong",
        "Sticker | Wrong Type",
        "rarity_rare",
    ));
    krate.contains_rare.push(crate_item(
        "missing-rare",
        "Missing Rare Knife",
        "rarity_ancient_weapon",
    ));
    krate.contains_rare.push(crate_item(
        "skin-ak",
        "AK-47 | Test",
        "rarity_ancient_weapon",
    ));

    let by_name = build_drop_table(&krate, "case", &bases_by_name, &skus).unwrap();
    assert_eq!(by_name, baseline);
}

#[test]
fn id_strategy_reports_exact_outcome_errors() {
    let (krate, bases, skus) = case_fixture();
    let bases_by_id: BTreeMap<&str, &BaseItem> =
        bases.iter().map(|base| (base.id.as_str(), base)).collect();

    let mut unknown_regular = krate.clone();
    unknown_regular.contains.push(crate_item(
        "missing-regular",
        "Missing",
        "rarity_rare_weapon",
    ));
    let err = build_drop_table_by_id(&unknown_regular, "case", &bases_by_id, &skus).unwrap_err();
    assert_eq!(
        err.to_string(),
        "container `crate-case` outcome references unknown source item `missing-regular`"
    );

    let mut unknown_rare = krate.clone();
    unknown_rare.contains_rare.push(crate_item(
        "missing-rare",
        "Missing",
        "rarity_ancient_weapon",
    ));
    let err = build_drop_table_by_id(&unknown_rare, "case", &bases_by_id, &skus).unwrap_err();
    assert_eq!(
        err.to_string(),
        "case `Test Case` rare outcome references unknown source item `missing-rare`"
    );

    let mut non_knife_rare = krate.clone();
    non_knife_rare.contains_rare.push(crate_item(
        "skin-ak",
        "AK-47 | Test",
        "rarity_ancient_weapon",
    ));
    let err = build_drop_table_by_id(&non_knife_rare, "case", &bases_by_id, &skus).unwrap_err();
    assert_eq!(
        err.to_string(),
        "case `Test Case` rare outcome `skin-ak` is not a knife/glove skin"
    );

    let (mut capsule, mut capsule_bases, capsule_skus) = capsule_fixture();
    capsule_bases.push(base_item(
        "skin-wrong",
        "Wrong Skin",
        "skin",
        "rifles",
        "rarity_rare_weapon",
        false,
    ));
    capsule
        .contains
        .push(crate_item("skin-wrong", "Wrong Skin", "rarity_rare_weapon"));
    let capsule_bases_by_id: BTreeMap<&str, &BaseItem> = capsule_bases
        .iter()
        .map(|base| (base.id.as_str(), base))
        .collect();
    let err = build_drop_table_by_id(
        &capsule,
        "sticker_capsule",
        &capsule_bases_by_id,
        &capsule_skus,
    )
    .unwrap_err();
    assert_eq!(
        err.to_string(),
        "container `crate-capsule` outcome `skin-wrong` has type `skin`, expected sticker"
    );
}

#[test]
fn rare_bps_depends_on_strategy_and_rejects_huge_counts() {
    let (krate, bases, _skus) = case_fixture();
    let bases_by_name: BTreeMap<&str, &BaseItem> = bases
        .iter()
        .map(|base| (base.name.as_str(), base))
        .collect();
    let bases_by_id: BTreeMap<&str, &BaseItem> =
        bases.iter().map(|base| (base.id.as_str(), base)).collect();
    let name_strategy = KeyStrategy::Name(&bases_by_name);
    let id_strategy = KeyStrategy::Id(&bases_by_id);

    assert_eq!(name_strategy.rare_bps(&krate, 0).unwrap(), 0);
    assert_eq!(
        name_strategy.rare_bps(&krate, 27).unwrap(),
        RARE_SPECIAL_BPS
    );
    assert_eq!(id_strategy.rare_bps(&krate, 0).unwrap(), 0);
    assert_eq!(id_strategy.rare_bps(&krate, 1).unwrap(), RARE_SPECIAL_BPS);
    assert_eq!(id_strategy.rare_bps(&krate, 26).unwrap(), RARE_SPECIAL_BPS);
    assert_eq!(id_strategy.rare_bps(&krate, 27).unwrap(), 27);
    assert_eq!(id_strategy.rare_bps(&krate, 9_999).unwrap(), 9_999);

    let err = id_strategy.rare_bps(&krate, 10_000).unwrap_err();
    assert_eq!(
        err.to_string(),
        "case `Test Case` has too many rare outcomes"
    );
}
