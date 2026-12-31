use super::weights::allocate_group_bps;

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
