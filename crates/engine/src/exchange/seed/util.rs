//! Shared hashing, catalog selection and candidate tuple types for seeding.

pub(super) type PlannedUnique = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
);
pub(super) type CandidateUnique = (
    String,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
);
pub(super) type PartnerUniqueCandidate = (
    String,
    String,
    Option<String>,
    Option<String>,
    Option<i64>,
    Option<i64>,
);

pub(super) fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

pub(super) fn select_skus(world: &crate::world::World) -> (Vec<String>, Vec<String>) {
    let mut stackables: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(id, meta)| meta.stackable && world.is_sku_tradable(id))
        .map(|(id, _)| id.clone())
        .collect();
    stackables.sort();
    let mut uniques: Vec<String> = world
        .catalog
        .skus
        .iter()
        .filter(|(id, meta)| !meta.stackable && world.is_sku_tradable(id))
        .map(|(id, _)| id.clone())
        .collect();
    uniques.sort();
    (stackables, uniques)
}

#[cfg(test)]
mod tests {
    use super::fnv1a;

    #[test]
    fn fnv1a_matches_known_vectors() {
        assert_eq!(fnv1a(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a(b"a"), 0xaf63_dc4c_8601_ec8c);
        assert_eq!(fnv1a(b"foobar"), 0x8594_4171_f739_67e8);
    }
}
