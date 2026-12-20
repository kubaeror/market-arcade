//! Drop-table allocation and sum-checker tests.

use importer::drop_tables::{allocate_uniform, check_drop_table_sum, normalize_weights};
use importer::model::DropEntry;

#[test]
fn normalize_weights_sums_exactly_and_preserves_order_priority() {
    let out = normalize_weights(&[8_000, 1_600, 320], 10_000).unwrap();
    assert_eq!(out.iter().sum::<i64>(), 10_000);
    assert_eq!(out.len(), 3);
    assert!(out[0] > out[1] && out[1] > out[2]);
    let ties = normalize_weights(&[1, 1, 1], 10_000).unwrap();
    assert_eq!(ties, vec![3_334, 3_333, 3_333]);
    assert!(normalize_weights(&[], 10_000).is_err());
    assert!(normalize_weights(&[0, 1], 10_000).is_err());
}

#[test]
fn allocate_uniform_differs_by_at_most_one_bps() {
    let out = allocate_uniform(26, 3).unwrap();
    assert_eq!(out, vec![9, 9, 8]);
    assert_eq!(out.iter().sum::<i64>(), 26);
    assert!(allocate_uniform(2, 3).is_err());
    assert!(allocate_uniform(10, 0).is_err());
}

#[test]
fn drop_sum_checker_rejects_bad_totals() {
    let entry = DropEntry {
        target_base_id: "b".to_owned(),
        target_sku: "b_stack".to_owned(),
        target_kind: "stackable".to_owned(),
        target_type: "sticker".to_owned(),
        rarity: "rarity_rare".to_owned(),
        group: "rarity_rare".to_owned(),
        probability_bps: 9_999,
        is_rare_special: false,
        stat_trak_chance_bps: 0,
        stat_trak_sku: None,
    };
    assert!(check_drop_table_sum(std::slice::from_ref(&entry)).is_err());
    let mut good = entry;
    good.probability_bps = 10_000;
    assert!(check_drop_table_sum(&[good]).is_ok());
}
