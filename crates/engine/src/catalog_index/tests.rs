use super::{CatalogIndex, SkuMeta};
use std::collections::BTreeMap;

#[test]
fn sku_rarity_tier_prefers_catalog_map_and_falls_back_to_domain_parity() {
    let meta = SkuMeta {
        rarity: "rarity_ancient_weapon".to_string(),
        ..SkuMeta::default()
    };
    let empty = CatalogIndex::default();
    let domain_tier = domain::catalog::rarity_tier(&meta.rarity).expect("domain rarity tier");
    assert_eq!(domain_tier, 6);
    assert_eq!(empty.sku_rarity_tier(&meta), domain_tier);

    let custom = CatalogIndex {
        rarity_tiers: BTreeMap::from([("rarity_ancient_weapon".to_string(), 42)]),
        ..CatalogIndex::default()
    };
    assert_eq!(
        custom.sku_rarity_tier(&meta),
        42,
        "catalog rarity map takes precedence over the domain fallback"
    );

    let unknown = SkuMeta {
        rarity: "custom_unknown_rarity".to_string(),
        ..SkuMeta::default()
    };
    assert_eq!(domain::catalog::rarity_tier(&unknown.rarity), None);
    assert_eq!(empty.sku_rarity_tier(&unknown), 0);
}
