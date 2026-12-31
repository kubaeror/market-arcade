use super::super::{
    ArmoryRules, BTreeMap, BoomsRules, BuybackStepDown, CategoryCap, ExposureRules, HouseTreasury,
    InitialStock, IntakeQuota, IntakeStates, LeakRules, LotHouseRules, PromoDefaults, QuietDepth,
    QuietDeskRules, VaultIntake, VaultPricing, VaultRules,
};

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
pub(super) fn vault() -> VaultRules {
    VaultRules {
        min_buyback_margin_bps: 300,
        pricing: VaultPricing {
            supply_pressure_max_bps: 3_000,
            demand_pressure_max_bps: 4_000,
            volatility_premium_max_bps: 2_500,
            min_sale_cents: 1,
            min_buyback_cents: 1,
            buyback_pressure_per_unit_bps: 300,
            buyback_pressure_max_bps: 3_000,
        },
        intake: VaultIntake {
            k_soft_bps: 13_000,
            k_hard_bps: 20_000,
            base_target_units: BTreeMap::from([
                ("high".to_owned(), 24),
                ("medium".to_owned(), 14),
                ("low".to_owned(), 6),
            ]),
            category_caps: BTreeMap::from([
                (
                    "knives".to_owned(),
                    CategoryCap {
                        max_units: 800,
                        max_fvm_cents: 50_000_000,
                        max_share_house_bps: 4_000,
                    },
                ),
                (
                    "gloves".to_owned(),
                    CategoryCap {
                        max_units: 400,
                        max_fvm_cents: 15_000_000,
                        max_share_house_bps: 3_000,
                    },
                ),
                (
                    "rifles".to_owned(),
                    CategoryCap {
                        max_units: 6_200,
                        max_fvm_cents: 30_000_000,
                        max_share_house_bps: 2_500,
                    },
                ),
                (
                    "pistols".to_owned(),
                    CategoryCap {
                        max_units: 5_100,
                        max_fvm_cents: 10_000_000,
                        max_share_house_bps: 1_500,
                    },
                ),
                (
                    "smgs".to_owned(),
                    CategoryCap {
                        max_units: 3_700,
                        max_fvm_cents: 8_000_000,
                        max_share_house_bps: 1_500,
                    },
                ),
                (
                    "heavy".to_owned(),
                    CategoryCap {
                        max_units: 2_600,
                        max_fvm_cents: 8_000_000,
                        max_share_house_bps: 1_500,
                    },
                ),
                (
                    "stickers".to_owned(),
                    CategoryCap {
                        max_units: 5_000,
                        max_fvm_cents: 800_000,
                        max_share_house_bps: 4_000,
                    },
                ),
                (
                    "cases_capsules".to_owned(),
                    CategoryCap {
                        max_units: 1_400,
                        max_fvm_cents: 4_000_000,
                        max_share_house_bps: 800,
                    },
                ),
                (
                    "keys".to_owned(),
                    CategoryCap {
                        max_units: 950,
                        max_fvm_cents: 5_000_000,
                        max_share_house_bps: 1_000,
                    },
                ),
                (
                    "collectibles".to_owned(),
                    CategoryCap {
                        max_units: 400,
                        max_fvm_cents: 6_000_000,
                        max_share_house_bps: 1_200,
                    },
                ),
                (
                    "charms".to_owned(),
                    CategoryCap {
                        max_units: 1_000,
                        max_fvm_cents: 4_000_000,
                        max_share_house_bps: 1_000,
                    },
                ),
                (
                    "agents".to_owned(),
                    CategoryCap {
                        max_units: 800,
                        max_fvm_cents: 4_000_000,
                        max_share_house_bps: 1_500,
                    },
                ),
                (
                    "music_kits".to_owned(),
                    CategoryCap {
                        max_units: 1_000,
                        max_fvm_cents: 3_000_000,
                        max_share_house_bps: 800,
                    },
                ),
                (
                    "pins".to_owned(),
                    CategoryCap {
                        max_units: 1_100,
                        max_fvm_cents: 4_000_000,
                        max_share_house_bps: 800,
                    },
                ),
                (
                    "patches".to_owned(),
                    CategoryCap {
                        max_units: 900,
                        max_fvm_cents: 2_500_000,
                        max_share_house_bps: 600,
                    },
                ),
                (
                    "graffiti".to_owned(),
                    CategoryCap {
                        max_units: 850,
                        max_fvm_cents: 1_500_000,
                        max_share_house_bps: 400,
                    },
                ),
            ]),
            quota: IntakeQuota {
                window_ms: 86_400_000,
                base_units_per_window: 100,
                base_value_cents_per_window: 500_000,
                per_sku_units_per_window: 40,
                mina_priority_bps: vec![2_500, 5_000],
            },
            states: IntakeStates {
                limited_tier_multipliers_bps: vec![9_500, 8_800, 8_000],
                resume_threshold_bps: 8_000,
                state_min_duration_ms: 3_600_000,
                reopen_quota_bps: 3_500,
            },
            step_down: BuybackStepDown {
                reserve_low_multipliers_bps: vec![10_000, 9_700, 9_400, 9_000],
                warning_threshold_bps: 5_000,
                halt_threshold_bps: 2_000,
            },
            initial: InitialStock {
                wholesale_stamps: 3,
                wholesale_interval_ms: 86_400_000,
                unique_skin_stock_range: vec![1, 6],
                stackable_stock_range: vec![10, 60],
                flood_days_of_supply_threshold: 30,
                clearance_candidate_days_of_supply: 14,
            },
        },
        house: HouseTreasury {
            reserve_target_cents: 20_000_000,
            reserve_min_operating_cents: 4_000_000,
            recap_interval_ms: BTreeMap::from([
                ("casual".to_owned(), 21_600_000),
                ("standard".to_owned(), 43_200_000),
                ("hardcore".to_owned(), 86_400_000),
            ]),
            recap_target_share_bps: 10_000,
        },
    }
}

pub(super) fn promos() -> PromoDefaults {
    PromoDefaults {
        max_concurrent: 32,
        max_clearance_concurrent: 8,
        duration_range_ms: vec![3_600_000, 172_800_000],
        stock_limit_range: vec![5, 250],
        min_discount_bps: 1_500,
        max_discount_bps: 6_500,
        clearance_discount_bps: 5_000,
        hero_min_active: 4,
        hero_target_active: 5,
        max_hero_campaigns: 6,
        featured_skus_range: vec![4, 5],
        campaign_duration_range_ms: vec![21_600_000, 129_600_000],
        campaign_restock_unique_target: 3,
        campaign_restock_stackable_target: 14,
        upcoming_campaigns: 1,
        promo_overhang_ms: 172_800_000,
    }
}

pub(super) fn booms() -> BoomsRules {
    BoomsRules {
        enabled: true,
        cadence_ms: 21_600_000,
        duration_range_ms: vec![43_200_000, 129_600_000],
        max_active: 2,
        cooldown_ms: 172_800_000,
        bust_chance_bps: 5_000,
        first_boom_delay_ms: 0,
    }
}

pub(super) fn quiet_desk() -> QuietDeskRules {
    QuietDeskRules {
        cut_tiers_bps: vec![400, 350, 300, 250, 200],
        buy_premium_range_bps: vec![10_200, 12_500],
        sell_discount_range_bps: vec![8_000, 9_800],
        depth: QuietDepth {
            max_units_per_sku_per_day: vec![20, 40, 60, 100, 150],
            max_ticket_float_share_bps: vec![2_000, 3_000, 4_000, 6_000, 10_000],
        },
        exposure: ExposureRules {
            max: 100,
            cooling_off_threshold: 85,
            resume_threshold: 70,
            decay_per_game_day: 4,
            base_increment_per_trade: 6,
            counterparty_risk_increment: 2,
            trust_increment_reduction_bps: vec![0, 0, 1_000, 2_000, 3_000],
        },
        leak: LeakRules {
            base_chance_bps: 500,
            chance_per_exposure_point_bps: 100,
            trust_chance_reduction_bps: vec![0, 1_000, 2_000, 3_000, 4_000],
        },
    }
}

pub(super) fn lot_house() -> LotHouseRules {
    LotHouseRules {
        bundle_commission_bps: 300,
        auction_listing_fee_cents: 200,
        auction_seller_commission_bps: 500,
        anti_snipe_window_ms: 300_000,
        anti_snipe_max_extensions: 6,
        max_active_lots_per_profile: 20,
        bundle_duration_days: vec![1, 14],
        bundle_suggested_discount_range_bps: vec![8_500, 9_500],
        auction_durations_ms: vec![21_600_000, 86_400_000, 259_200_000, 604_800_000],
        min_bid_increment_base_cents: 50,
        min_bid_increment_percent_bps: 200,
        auction_max_items: 10,
    }
}

pub(super) fn armory() -> ArmoryRules {
    ArmoryRules {
        pass_price_cents: 999,
        max_active_passes: 5,
        credits_per_pass: 40,
        xp_per_credit: 100,
        rotation_weeks: 4,
        offer_cost_credits_range: vec![5, 40],
        offer_profile_limit_range: vec![5, 20],
        offer_min_fvm_cents: 100,
        offer_max_fvm_cents: 800,
        offer_target_value_per_credit_cents: 20,
        offer_max_ev_bps_per_pass: 9_000,
        offer_max_profile_redeemable_fvm_cents: 10_000,
        redeem_lock_ms: 21_600_000,
        xp_event_caps_per_day: BTreeMap::from([
            ("trade".to_owned(), 1_000),
            ("quest".to_owned(), 5_000),
            ("contract".to_owned(), 3_000),
            ("opening".to_owned(), 1_000),
            ("trade_up".to_owned(), 1_000),
            ("craft".to_owned(), 1_000),
        ]),
        bot_redemption_limit_per_offer: 10,
        bot_redemption_limit_per_rotation: 40,
    }
}
