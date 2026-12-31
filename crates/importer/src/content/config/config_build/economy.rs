use super::super::{
    BTreeMap, BotRules, CreditRules, FeeRules, LeagueRules, LockerDef, LockerRules,
    PredictionRules, ProvenanceRules, RiskCaps,
};
use super::config_helpers;

pub(super) fn credit() -> CreditRules {
    CreditRules {
        max_ltv_bps: 5_000,
        margin_call_ltv_bps: 6_500,
        liquidation_ltv_bps: 8_000,
        grace_period_ms: 21_600_000,
        origination_fee_bps: 100,
        daily_interest_bps: BTreeMap::from([
            ("casual".to_owned(), 50),
            ("standard".to_owned(), 80),
            ("hardcore".to_owned(), 120),
        ]),
        interest_accrual_interval_ms: 86_400_000,
        haircut_bps: BTreeMap::from([
            ("knives".to_owned(), 3_000),
            ("gloves".to_owned(), 3_000),
            ("rifles".to_owned(), 1_500),
            ("pistols".to_owned(), 1_500),
            ("smgs".to_owned(), 1_500),
            ("heavy".to_owned(), 1_500),
            ("stickers".to_owned(), 2_500),
            ("cases_capsules".to_owned(), 1_500),
            ("keys".to_owned(), 800),
            ("collectibles".to_owned(), 2_500),
            ("charms".to_owned(), 2_500),
            ("agents".to_owned(), 2_000),
            ("music_kits".to_owned(), 2_000),
            ("pins".to_owned(), 2_500),
            ("patches".to_owned(), 3_000),
            ("graffiti".to_owned(), 3_000),
        ]),
        liquidation_discount_bps: 1_500,
        house_credit_budget_cents: 100_000_000,
        utilization_tighten_threshold_bps: 7_000,
        interbank: domain::content::config::InterbankConfig::default(),
        insurance: domain::content::config::InsuranceConfig::default(),
    }
}

pub(super) fn predictions() -> PredictionRules {
    PredictionRules {
        fee_bps: 100,
        active_markets_range: vec![3, 6],
        duration_days_range: vec![1, 7],
        price_min_cents: 1,
        price_max_cents: 99,
        void_payout_cents: 50,
        max_market_payout_cents: 5_000_000,
        max_profile_position_cents: 500_000,
        profile_self_market_cap_bps: 5_000,
    }
}

pub(super) fn leagues() -> LeagueRules {
    LeagueRules {
        season_weeks: 8,
        cohort_size_range: vec![20, 30],
        promote_ratio_bps: 2_500,
        demote_ratio_bps: 2_000,
        inactivity_action_threshold: 1,
        tiebreak_order: vec![
            "liquidation_value".to_owned(),
            "lower_drawdown".to_owned(),
            "achieved_earlier".to_owned(),
        ],
        divisions: vec![
            config_helpers::division("bronze", 1),
            config_helpers::division("silver", 2),
            config_helpers::division("gold", 3),
            config_helpers::division("platinum", 4),
            config_helpers::division("diamond", 5),
            config_helpers::division("vault_elite", 6),
        ],
    }
}

pub(super) fn provenance() -> ProvenanceRules {
    ProvenanceRules {
        eligible_rarities: vec![
            "rarity_legendary_weapon".to_owned(),
            "rarity_ancient_weapon".to_owned(),
            "rarity_contraband_weapon".to_owned(),
        ],
        eligible_classes: vec!["rare".to_owned(), "premium".to_owned()],
        min_fvm_cents: 5_000,
        premium_caps_bps: BTreeMap::from([
            ("curator_choice".to_owned(), 800),
            ("masterwork".to_owned(), 1_200),
            ("featured".to_owned(), 500),
            ("craft_seal".to_owned(), 800),
            ("total_cap".to_owned(), 1_500),
        ]),
        certification_fee_flat_cents: 500,
        certification_fee_percent_bps: 150,
        certification_fee_min_cents: 200,
        certifications_per_day: 3,
    }
}

pub(super) fn lockers() -> LockerRules {
    LockerRules {
        default_lockers: vec![
            LockerDef {
                name: "Main Shelf".to_owned(),
                icon: "shelf".to_owned(),
                color: "#8b5a2b".to_owned(),
            },
            LockerDef {
                name: "Flipping Stock".to_owned(),
                icon: "lightning".to_owned(),
                color: "#3aa17e".to_owned(),
            },
            LockerDef {
                name: "Long Term".to_owned(),
                icon: "mountain".to_owned(),
                color: "#4a6fa5".to_owned(),
            },
            LockerDef {
                name: "Armory Picks".to_owned(),
                icon: "star".to_owned(),
                color: "#c9a227".to_owned(),
            },
        ],
        max_lockers: 12,
        max_auto_file_rules: 20,
        default_auto_file_rules: Vec::new(),
    }
}

pub(super) fn bots() -> BotRules {
    BotRules {
        counts: BTreeMap::from([
            (
                "casual".to_owned(),
                config_helpers::counts(3, 4, 2, 4, 2, 4, 3),
            ),
            (
                "standard".to_owned(),
                config_helpers::counts(4, 5, 3, 4, 3, 5, 4),
            ),
            (
                "hardcore".to_owned(),
                config_helpers::counts(4, 6, 4, 4, 4, 6, 5),
            ),
        ]),
        capital_tiers: vec![
            config_helpers::capital_tier(1, 200_000, 500_000),
            config_helpers::capital_tier(2, 500_000, 1_500_000),
            config_helpers::capital_tier(3, 1_500_000, 5_000_000),
            config_helpers::capital_tier(4, 5_000_000, 20_000_000),
        ],
    }
}

pub(super) fn fees() -> FeeRules {
    FeeRules {
        exchange_commission_bps: 300,
        wanted_commission_bps: 0,
        otc_commission_range_bps: vec![100, 500],
    }
}

pub(super) fn risk_caps() -> RiskCaps {
    RiskCaps {
        max_position_share_of_float_bps: 9_000,
        max_order_units: 1_000,
        max_basket_legs: 10,
        max_pending_orders: 200,
        liquidation_net_worth_hysteresis_bps: 8_000,
    }
}
