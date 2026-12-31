use super::super::{
    BTreeMap, ContainerCraftRules, CraftingRules, FvmRules, MarketMakerConfidencePenaltyRules,
    MarketMakerRules, MarketRules, ReferenceValuationRules, StickerCraftRules, TapeImpactRules,
    TradeUpRules, UniquePricingRules, ValuationRules,
};

pub(super) fn market() -> MarketRules {
    MarketRules {
        big_print_threshold_cents: 50_000,
        tick_candle_history_ticks: 500,
        ladder_min_steps: 2,
        ladder_max_steps: 10,
        recent_trades_limit: 100,
        tape_history_entries: 5_000,
        iceberg_default_tip_bps: 2_000,
        iceberg_min_tip_qty: 1,
    }
}

pub(super) fn valuation() -> ValuationRules {
    ValuationRules {
        reference: ReferenceValuationRules {
            min_price_cents: 1,
            daily_drift_max_bps: 150,
            daily_mean_reversion_bps: 100,
            tick_mean_reversion_bps: 5,
            shock_max_bps: 5_000,
        },
        tape_impact: TapeImpactRules {
            base_impact_bps: 2_500,
            min_impact_cents: 1,
            max_print_impact_bps: 250,
            max_size_ratio_bps: 50_000,
            size_reference_units: BTreeMap::from([
                ("high".to_owned(), 200),
                ("medium".to_owned(), 80),
                ("low".to_owned(), 25),
            ]),
            vault_buyback_size_reference_units: BTreeMap::from([
                ("high".to_owned(), 8),
                ("medium".to_owned(), 4),
                ("low".to_owned(), 2),
            ]),
            venue_weights_bps: BTreeMap::from([
                ("market".to_owned(), 10_000),
                ("vault_retail".to_owned(), 8_000),
                ("vault_buyback".to_owned(), 10_000),
                ("exchange".to_owned(), 5_000),
                ("wanted".to_owned(), 5_000),
                ("otc".to_owned(), 4_000),
                ("quiet".to_owned(), 0),
                ("bundle".to_owned(), 4_000),
                ("auction".to_owned(), 5_000),
                ("liquidation".to_owned(), 6_000),
            ]),
        },
        fvm: FvmRules {
            min_cents: 1,
            liquidity_weights_bps: BTreeMap::from([
                ("high".to_owned(), 4_000),
                ("medium".to_owned(), 2_500),
                ("low".to_owned(), 1_000),
            ]),
            liquidity_confidence_bps: BTreeMap::from([
                ("high".to_owned(), 8_000),
                ("medium".to_owned(), 5_000),
                ("low".to_owned(), 2_500),
            ]),
            one_sided_quote_weight_bps: 2_500,
            max_quote_deviation_bps: 1_500,
            max_tick_move_bps: 300,
            vault_weight_bps: 2_000,
            attribute_premium_cap_bps: 1_500,
        },
    }
}

pub(super) fn market_maker() -> MarketMakerRules {
    MarketMakerRules {
        enabled: true,
        backed_enabled: false,
        capital_cents: 50_000_000,
        max_active_skus: 32,
        levels_per_side: 2,
        unique_units_per_side: 2,
        stack_units: 12,
        requote_interval_ticks: 1,
        quote_ttl_ticks: 5,
        max_inventory_value_cents: 25_000_000,
        category_exposure_cents: 10_000_000,
        max_drawdown_bps: 2_500,
        min_reserve_cents: 5_000_000,
        indicative_levels: 3,
        base_spread_bps: BTreeMap::from([
            ("high".to_owned(), 80),
            ("medium".to_owned(), 150),
            ("low".to_owned(), 300),
        ]),
        supply_tier_spread_bps: vec![600, 350, 200, 100, 40, 0],
        confidence_penalty_bps: MarketMakerConfidencePenaltyRules {
            live: 0,
            heuristic: 40,
            stale: 80,
        },
        volatility_spread_bps: 250,
        inventory_skew_max_bps: 30,
        level_step_bps: 60,
        level_qty_weights_bps: vec![10_000, 6_000, 3_500],
        min_spread_bps: 20,
        max_spread_bps: 1_200,
    }
}

pub(super) fn crafting() -> CraftingRules {
    CraftingRules {
        containers: ContainerCraftRules {
            max_bulk_open: 500,
            big_pull_threshold_cents: 50_000,
            ev_house_edge_bps: 1_000,
        },
        trade_up: TradeUpRules {
            standard_inputs: 10,
            covert_inputs: 5,
        },
        stickers: StickerCraftRules {
            max_slots: 5,
            apply_rate_bps: 3_000,
            combo_bonus_bps: 1_000,
            uplift_cap_bps: 5_000,
        },
        unique_pricing: UniquePricingRules {
            float_premium_max_bps: 1_000,
            pattern_premium_max_bps: 2_000,
            total_premium_cap_bps: 8_000,
        },
    }
}
