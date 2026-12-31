use super::super::{BTreeMap, Clock, DifficultyProfile, Locks, Session, Units};
use super::config_helpers;

pub(super) fn game() -> String {
    "Counter-Strike 2".to_owned()
}

pub(super) fn currency() -> String {
    "USD".to_owned()
}

pub(super) fn units() -> Units {
    Units {
        money: "usd_cents".to_owned(),
        rates: "bps".to_owned(),
        floats: "micro".to_owned(),
        duration: "game_ms".to_owned(),
        weights: "bps".to_owned(),
    }
}

pub(super) fn clock() -> Clock {
    Clock {
        tick_ms: 300_000,
        speed_presets: vec![1, 5, 10, 25, 100, 250, 1000],
        default_speed: 1,
        offline_catchup_speed: 1,
    }
}

pub(super) fn session() -> Session {
    Session {
        heartbeat_seconds: 10,
        inactive_end_seconds: 30,
    }
}

pub(super) fn locks() -> Locks {
    Locks {
        purchase_lock_ms: 1_800_000,
        reward_lock_ms: 21_600_000,
        offer_expiry_ms: 43_200_000,
        trade_lock_multiplier_default_bps: 10_000,
    }
}

pub(super) fn difficulty() -> BTreeMap<String, DifficultyProfile> {
    BTreeMap::from([
        (config_helpers::difficulty(
            "casual",
            "Casual",
            "Gentler bots, bigger intake, deeper promos; 1.25x quest cash.",
        )),
        (config_helpers::difficulty(
            "standard",
            "Standard",
            "The balanced baseline; 1.0x on every multiplier.",
        )),
        (config_helpers::difficulty(
            "hardcore",
            "Hardcore",
            "Aggressive bots, tighter intake and volatility; 0.8x quest cash.",
        )),
    ])
}

pub(super) fn comments() -> BTreeMap<String, String> {
    BTreeMap::from([

        ("units".to_owned(), "money in integer USD cents, rates in basis points (1% = 100 bps), floats in micro-units (1.0 = 1 000 000), durations in game milliseconds, weights in bps.".to_owned()),
        ("clock".to_owned(), "One tick equals 5 game minutes; speed presets multiply real elapsed time; offline catch-up always runs at x1.".to_owned()),
        ("session".to_owned(), "A profile session ends 30 s after the last heartbeat; the server keeps the world alive and catches up offline time at x1.".to_owned()),
        ("locks".to_owned(), "Trade locks use game time; macro events (Trade Hold Reform) multiply them via a temporary bps multiplier.".to_owned()),
        ("difficulty".to_owned(), "Seller fee tiers apply to the gross sale value and are ordered: the first tier whose below_gross_cents exceeds the gross wins.".to_owned()),
        ("vault".to_owned(), "Intake caps, quotas and state hysteresis per design §7.7; base_target_units keys are liquidity tiers (high/medium/low).".to_owned()),
        ("quiet_desk".to_owned(), "Quiet Desk cut, depth limits and Exposure/Leak anchors per design §8.4; all values are anchors the Task 8/9 engine consumes.".to_owned()),
        ("lot_house".to_owned(), "Bundle commission, collector auction fees and anti-snipe per design §8.5.".to_owned()),
        ("armory".to_owned(), "Armory Pass price, credit math (1 credit / 100 XP, cap 40), rotation cadence per design §12.5 and live-FVM offer pricing/EV caps (band $1-$8, $0.20 target value per credit, at most 90% pass EV, up to $100 max profile-redeemable FVM per offer).".to_owned()),
        ("credit".to_owned(), "Credit/Lombard LTV ladder, grace period, daily interest and per-category haircuts per design §22.2; credit.interbank configures the opt-in agent-to-agent deposit/lending market and credit.insurance configures the opt-in premium/claim guarantee pool and default-auction rules (both disabled by default).".to_owned()),
        ("predictions".to_owned(), "CPMM fee, market size windows, void payout and per-profile exposure caps per design §22.1.".to_owned()),
        ("leagues".to_owned(), "Season length, cohort sizes, promotion/demotion ratios and tiebreak order per design §12.6.".to_owned()),
        ("provenance".to_owned(), "Provenance is limited to rare/expensive items: eligible rarities plus an FVM threshold; premium caps bound pedigree valuation.".to_owned()),
        ("crafting".to_owned(), "Container bulk-open limits, BIG PULL threshold and EV house-edge ceiling, trade-up input counts, sticker craft slots/uplift rates and unique instance attribute premium caps.".to_owned()),
        ("lockers".to_owned(), "Default lockers are created with each profile; auto-file rules are player-defined and capped.".to_owned()),
        ("bots".to_owned(), "Active bot counts per archetype and difficulty; capital tiers bound initial funding (scaled by difficulty multipliers).".to_owned()),
        ("market".to_owned(), "Order-book anchors: big-print threshold, bounded candle/trade/tape history, ladder step bounds and iceberg tip defaults.".to_owned()),
        ("valuation".to_owned(), "Simulated Steam reference drift/mean reversion, per-print tape impact weights/caps by venue and liquidity proxy, and FVM blend weights/bounds.".to_owned()),
        ("market_maker".to_owned(), "Display-only deterministic indicative Market Maker depth (spread by liquidity/supply tier/confidence/volatility, inventory skew, level step/weights and spread bounds) plus bounded ledger-backed venue quotes in large-catalog (at least 6,000 SKUs) worlds: capital, active SKU cap, levels, units, requote/TTL, inventory/category exposure, reserve and drawdown circuit breaker.".to_owned()),
        ("promos".to_owned(), "CS.MONEY-style VAULT730 promotions: hero campaign cadence, featured stock top-ups, deep discounts up to 65% and clearance limits; R14 promo buyback guard still applies.".to_owned()),
        ("booms".to_owned(), "Deterministic category/collection boom scheduler: cadence, duration window, active cap, cooldown and correction/bust chance; booms drive meta, reference/FVM, bots and promo campaigns.".to_owned()),
        ("simulation".to_owned(), "Full-simulation contract: population bands, scheduler/liquidity/volatility, agent models, fundamentals, news/rivalry, NPC game demand, calendar, order profiles, RFQ/stream/telemetry/scenario, opt-in agent_business and default-disabled realism/instruments/market events. Release config enables population (1,000 agents); serde fallback false; player EV/RTP unchanged.".to_owned()),
    ])
}
