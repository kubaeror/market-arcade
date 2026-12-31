use super::super::{BTreeMap, CapitalTier, DifficultyProfile, FeeTier, LeagueDivisionConfig};

pub(super) fn difficulty(id: &str, name: &str, description: &str) -> (String, DifficultyProfile) {
    let profile = match id {
        "casual" => DifficultyProfile {
            name: name.to_owned(),
            description: description.to_owned(),
            starting_market_cents: 100_000,
            starting_vault_cents: 100_000,
            seller_fee_tiers: vec![FeeTier {
                below_gross_cents: None,
                rate_bps: 300,
            }],
            vault_base_markup_bps: 1_000,
            vault_base_buyback_margin_bps: 1_200,
            bot_activity_multiplier_micro: 750_000,
            volatility_multiplier_micro: 750_000,
            event_frequency_multiplier_micro: 750_000,
            promo_discount_range_bps: vec![3_000, 5_000],
            promo_stock_multiplier_micro: 1_500_000,
            quest_cash_reward_multiplier_micro: 1_250_000,
            trust_threshold_multiplier_micro: 800_000,
            intake_capacity_multiplier_micro: 1_250_000,
        },
        "hardcore" => DifficultyProfile {
            name: name.to_owned(),
            description: description.to_owned(),
            starting_market_cents: 10_000,
            starting_vault_cents: 10_000,
            seller_fee_tiers: vec![
                FeeTier {
                    below_gross_cents: Some(100_000),
                    rate_bps: 700,
                },
                FeeTier {
                    below_gross_cents: None,
                    rate_bps: 400,
                },
            ],
            vault_base_markup_bps: 2_200,
            vault_base_buyback_margin_bps: 2_500,
            bot_activity_multiplier_micro: 1_250_000,
            volatility_multiplier_micro: 1_350_000,
            event_frequency_multiplier_micro: 1_350_000,
            promo_discount_range_bps: vec![1_000, 3_500],
            promo_stock_multiplier_micro: 800_000,
            quest_cash_reward_multiplier_micro: 800_000,
            trust_threshold_multiplier_micro: 1_200_000,
            intake_capacity_multiplier_micro: 800_000,
        },
        _ => DifficultyProfile {
            name: name.to_owned(),
            description: description.to_owned(),
            starting_market_cents: 35_000,
            starting_vault_cents: 35_000,
            seller_fee_tiers: vec![
                FeeTier {
                    below_gross_cents: Some(100_000),
                    rate_bps: 500,
                },
                FeeTier {
                    below_gross_cents: None,
                    rate_bps: 300,
                },
            ],
            vault_base_markup_bps: 1_600,
            vault_base_buyback_margin_bps: 1_800,
            bot_activity_multiplier_micro: 1_000_000,
            volatility_multiplier_micro: 1_000_000,
            event_frequency_multiplier_micro: 1_000_000,
            promo_discount_range_bps: vec![1_500, 4_500],
            promo_stock_multiplier_micro: 1_000_000,
            quest_cash_reward_multiplier_micro: 1_000_000,
            trust_threshold_multiplier_micro: 1_000_000,
            intake_capacity_multiplier_micro: 1_000_000,
        },
    };
    (id.to_owned(), profile)
}

pub(super) fn division(id: &str, order: u32) -> LeagueDivisionConfig {
    LeagueDivisionConfig {
        id: id.to_owned(),
        order,
    }
}

pub(super) fn counts(
    market_maker: u8,
    flipper: u8,
    sniper: u8,
    collector: u8,
    whale: u8,
    unboxer: u8,
    casual: u8,
) -> BTreeMap<String, u8> {
    BTreeMap::from([
        ("market_maker".to_owned(), market_maker),
        ("flipper".to_owned(), flipper),
        ("sniper".to_owned(), sniper),
        ("collector_fund".to_owned(), collector),
        ("whale".to_owned(), whale),
        ("unboxer_alchemist".to_owned(), unboxer),
        ("casual_cohort".to_owned(), casual),
    ])
}

pub(super) fn capital_tier(tier: u8, min_cents: i64, max_cents: i64) -> CapitalTier {
    CapitalTier {
        tier,
        min_cents,
        max_cents,
        difficulty_multiplier_micro: BTreeMap::from([
            ("casual".to_owned(), 750_000),
            ("standard".to_owned(), 1_000_000),
            ("hardcore".to_owned(), 1_350_000),
        ]),
    }
}
