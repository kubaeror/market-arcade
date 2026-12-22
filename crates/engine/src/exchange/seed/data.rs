//! Constant pools and data tables for deterministic venue/partner seeding.
//!
//! These tables define actor selection order, per-actor stock profiles,
//! category targets, lock offsets and RNG/source labels. Keeping them separate
//! from the seeding logic makes the deterministic output easy to audit.

use domain::enums::ContactId;

/// Legacy exchange bots seeded for secondary venues and partner books.
pub(super) const VENUE_BOTS: [&str; 4] =
    ["bot_collector", "bot_flipper", "bot_whale", "bot_sniper"];

/// Contacts with a Liquidity Desk profile (`Mara Voss`, `Viktor Orlov`).
pub(super) const fn is_desk_contact(contact: ContactId) -> bool {
    matches!(contact, ContactId::MaraVoss | ContactId::ViktorOrlov)
}

/// `(stack_count, unique_count, stack_qty, deep)` for desks.
pub(super) const SECONDARY_DESK_PROFILE: (usize, usize, u64, bool) = (8, 4, 200, true);
/// `(stack_count, unique_count, stack_qty, deep)` for regular contacts.
pub(super) const SECONDARY_CONTACT_PROFILE: (usize, usize, u64, bool) = (3, 2, 12, false);
/// `(stack_count, unique_count, stack_qty, deep)` for legacy bots.
pub(super) const SECONDARY_BOT_PROFILE: (usize, usize, u64, bool) = (4, 3, 20, false);

/// Catalog category targets for the Trade Desk unique showcase.
pub(super) const TRADE_DESK_CATEGORY_TARGETS: [(&str, usize); 6] = [
    ("knives", 10),
    ("gloves", 8),
    ("pistols", 10),
    ("rifles", 12),
    ("smgs", 8),
    ("heavy", 8),
];

/// Purchase-lock offsets for the final Trade Desk showcase uniques.
pub(super) const TRADE_DESK_UNLOCK_OFFSETS: [i64; 4] =
    [42 * 60_000, 14 * 3_600_000, 2 * 86_400_000, 3 * 86_400_000];

/// `(stack_count, unique_count, base_qty, lock_count)` for partner bots.
pub(super) const PARTNER_BOT_PROFILE: (usize, usize, u64, usize) = (18, 24, 12, 4);
/// `(stack_count, unique_count, base_qty, lock_count)` for partner desks.
pub(super) const PARTNER_DESK_PROFILE: (usize, usize, u64, usize) = (12, 10, 8, 3);
/// `(stack_count, unique_count, base_qty, lock_count)` for regular contacts.
pub(super) const PARTNER_CONTACT_PROFILE: (usize, usize, u64, usize) = (8, 6, 6, 2);

/// Purchase-lock offsets for partner bot/contact showcase uniques.
pub(super) const PARTNER_UNLOCK_OFFSETS: [i64; 4] =
    [45 * 60_000, 11 * 3_600_000, 26 * 3_600_000, 3 * 86_400_000];

/// RNG domain separator for secondary-venue seeding.
pub(super) const SECONDARY_SEED_LABEL: &str = "venue_seed";
/// Source label for secondary-venue initial stock.
pub(super) const VENUE_INITIAL_SOURCE: &str = "venue_initial";
/// RNG domain separator for Trade Desk stack quantities.
pub(super) const TRADE_DESK_STACK_SEED: &str = "trade_desk_stack";
/// RNG domain separator for Trade Desk unique showcase positions.
pub(super) const TRADE_DESK_UNIQUE_SEED: &str = "trade_desk_unique";
/// Source label for Trade Desk assortment stock.
pub(super) const TRADE_DESK_SOURCE: &str = "trade_desk_assortment";
/// RNG domain separator for partner bot/contact books.
pub(super) const PARTNER_SEED_LABEL: &str = "partner_bots_v1";
/// Source label for partner bot/contact stock.
pub(super) const PARTNER_SOURCE: &str = "partner_bot_assortment";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seed_profiles_and_tables_match_documented_shapes() {
        assert_eq!(VENUE_BOTS.len(), 4);
        assert!(is_desk_contact(ContactId::MaraVoss));
        assert!(is_desk_contact(ContactId::ViktorOrlov));
        assert!(!is_desk_contact(ContactId::SnipeHale));
        assert_eq!(
            TRADE_DESK_CATEGORY_TARGETS
                .iter()
                .map(|(_, target)| *target)
                .sum::<usize>(),
            56
        );
        assert_eq!(TRADE_DESK_UNLOCK_OFFSETS.len(), 4);
        assert_eq!(PARTNER_UNLOCK_OFFSETS.len(), 4);
        assert_eq!(
            TRADE_DESK_UNLOCK_OFFSETS
                .iter()
                .copied()
                .max()
                .expect("offsets"),
            3 * 86_400_000
        );
        assert_eq!(SECONDARY_DESK_PROFILE, (8, 4, 200, true));
        assert_eq!(SECONDARY_CONTACT_PROFILE, (3, 2, 12, false));
        assert_eq!(SECONDARY_BOT_PROFILE, (4, 3, 20, false));
        assert_eq!(PARTNER_BOT_PROFILE, (18, 24, 12, 4));
        assert_eq!(PARTNER_DESK_PROFILE, (12, 10, 8, 3));
        assert_eq!(PARTNER_CONTACT_PROFILE, (8, 6, 6, 2));
    }
}
