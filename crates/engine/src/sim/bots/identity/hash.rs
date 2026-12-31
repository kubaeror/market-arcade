pub(super) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

pub(super) fn mix(seed: u64, label: &str, a: u64, b: u64) -> u64 {
    domain::rng::splitmix64(
        seed ^ fnv1a(label.as_bytes())
            ^ domain::rng::splitmix64(a.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ b),
    )
}

pub(super) fn mix_attempt(seed: u64, label: &str, a: u64, b: u64, attempt: usize) -> u64 {
    mix(
        seed,
        label,
        a,
        (b << 8) ^ u64::try_from(attempt).unwrap_or(u64::MAX),
    )
}

pub(super) fn pick(pool: &[String], hash: u64) -> &str {
    if pool.is_empty() {
        return "";
    }
    let index = usize::try_from(hash % u64::try_from(pool.len()).unwrap_or(1)).unwrap_or(0);
    &pool[index.min(pool.len() - 1)]
}

pub(super) fn pick_str<'a>(pool: &'a [&'a str], hash: u64) -> &'a str {
    if pool.is_empty() {
        return "";
    }
    let index = usize::try_from(hash % u64::try_from(pool.len()).unwrap_or(1)).unwrap_or(0);
    pool[index.min(pool.len() - 1)]
}
