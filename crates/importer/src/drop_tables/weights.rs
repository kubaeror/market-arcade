use anyhow::{Context, Result, bail};

/// Standard case rarity weights (sum to 9 974 bps before the rare-special 26).
#[must_use]
pub fn case_group_weight(rarity: &str) -> i64 {
    match rarity {
        "rarity_rare_weapon" => 7_992,
        "rarity_mythical_weapon" => 1_598,
        "rarity_legendary_weapon" => 320,
        "rarity_ancient_weapon" => 64,
        _ => 1,
    }
}

/// Normalized non-case rarity weights (normalized over present groups).
#[must_use]
pub fn generic_group_weight(rarity: &str) -> i64 {
    match rarity {
        "rarity_common_weapon" | "rarity_rare" => 8_000,
        "rarity_uncommon_weapon" | "rarity_mythical" => 1_600,
        "rarity_rare_weapon" | "rarity_legendary" => 320,
        "rarity_mythical_weapon" | "rarity_ancient" => 64,
        "rarity_legendary_weapon" | "rarity_contraband" => 16,
        _ => 1,
    }
}

/// Distributes integer `total` proportionally to `weights` using largest remainders.
///
/// Deterministic: ties on remainder go to the lower index. Output sums to
/// exactly `total`.
///
/// # Errors
///
/// Fails for empty weights, non-positive weights/total, or if any output is zero.
pub fn normalize_weights(weights: &[i64], total: i64) -> Result<Vec<i64>> {
    if weights.is_empty() {
        bail!("cannot normalize an empty weight list");
    }
    if total <= 0 || weights.iter().any(|&w| w <= 0) {
        bail!("weights and target bps must be positive");
    }
    let sum: i64 = weights.iter().sum();
    let mut out = Vec::with_capacity(weights.len());
    let mut remainders: Vec<(i64, usize)> = Vec::with_capacity(weights.len());
    let mut allocated = 0_i64;
    for (idx, &weight) in weights.iter().enumerate() {
        let numerator = weight * total;
        let base = numerator / sum;
        let rem = numerator % sum;
        out.push(base);
        allocated += base;
        remainders.push((rem, idx));
    }
    remainders.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut leftover = total - allocated;
    for (_, idx) in remainders {
        if leftover == 0 {
            break;
        }
        out[idx] += 1;
        leftover -= 1;
    }
    if leftover != 0 {
        bail!("weight normalization did not converge");
    }
    if out.iter().any(|&v| v <= 0) {
        bail!("normalized allocation left a zero-bps outcome");
    }
    Ok(out)
}

/// Splits `total_bps` as evenly as possible across `count` outcomes.
///
/// # Errors
///
/// Fails when `count` is zero or `total_bps < count` (would create a zero row).
pub fn allocate_uniform(total_bps: i64, count: usize) -> Result<Vec<i64>> {
    if count == 0 {
        bail!("cannot allocate probabilities to zero outcomes");
    }
    if total_bps < i64::try_from(count).unwrap_or(i64::MAX) {
        bail!("not enough bps ({total_bps}) for {count} outcomes");
    }
    let weights = vec![1_i64; count];
    normalize_weights(&weights, total_bps)
}

fn apportion_proportional(weights: &[i64], total: i64) -> Result<Vec<i64>> {
    if weights.is_empty() || total < 0 || weights.iter().any(|&weight| weight <= 0) {
        bail!("proportional apportionment requires positive weights and a non-negative total");
    }
    if total == 0 {
        return Ok(vec![0; weights.len()]);
    }
    let sum: i64 = weights.iter().sum();
    let mut out = Vec::with_capacity(weights.len());
    let mut remainders: Vec<(i64, usize)> = Vec::with_capacity(weights.len());
    let mut allocated = 0_i64;
    for (idx, &weight) in weights.iter().enumerate() {
        let numerator = weight * total;
        out.push(numerator / sum);
        allocated += numerator / sum;
        remainders.push((numerator % sum, idx));
    }
    remainders.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    let mut leftover = total - allocated;
    for (_, idx) in remainders {
        if leftover == 0 {
            break;
        }
        out[idx] += 1;
        leftover -= 1;
    }
    if leftover != 0 {
        bail!("proportional apportionment did not converge");
    }
    Ok(out)
}

/// Splits `total` bps across groups proportionally to `weights`, but never
/// below one bps per outcome (`counts`). Guarantees each group can be split
/// uniformly into positive integer probabilities for large full-catalog pools.
pub(super) fn allocate_group_bps(
    weights: &[i64],
    counts: &[usize],
    total: i64,
) -> Result<Vec<i64>> {
    if weights.is_empty()
        || weights.len() != counts.len()
        || total <= 0
        || weights.iter().any(|&weight| weight <= 0)
        || counts.contains(&0)
    {
        bail!("group allocation requires positive weights/counts and a positive total");
    }
    let proportional = apportion_proportional(weights, total)?;
    if proportional
        .iter()
        .zip(counts)
        .all(|(&bps, &count)| bps >= i64::try_from(count).unwrap_or(i64::MAX))
    {
        return Ok(proportional);
    }
    let minimum: i64 = counts
        .iter()
        .try_fold(0_i64, |sum, &count| {
            sum.checked_add(i64::try_from(count).ok()?)
        })
        .context("group outcome count overflow")?;
    if minimum > total {
        bail!("not enough bps ({total}) for {minimum} outcomes");
    }
    let extras = apportion_proportional(weights, total - minimum)?;
    let out: Vec<i64> = counts
        .iter()
        .zip(extras)
        .map(|(&count, extra)| i64::try_from(count).unwrap_or(i64::MAX) + extra)
        .collect();
    if out.iter().sum::<i64>() != total
        || out
            .iter()
            .zip(counts)
            .any(|(&bps, &count)| bps < i64::try_from(count).unwrap_or(i64::MAX))
    {
        bail!("group allocation invariant failed");
    }
    Ok(out)
}
