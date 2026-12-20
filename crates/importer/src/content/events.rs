//! `data/content/events.json` — world calendar, flash and macro event
//! templates, newsroom/Gazette/wire templates, rumors, titles/achievements,
//! prediction market templates and rival challenge templates.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::content::{
    COMMITTED_GENERATED_AT, CONTENT_SCHEMA_VERSION, CONTENT_VERSION, ContentEnvelope, Param,
};

/// Events payload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Events {
    pub note: String,
    pub world_events: Vec<WorldEvent>,
    pub flash_events: Vec<FlashEvent>,
    pub macro_events: Vec<MacroEvent>,
    pub news: NewsContent,
    pub rumors: Vec<Rumor>,
    pub titles: Vec<Title>,
    pub predictions: Vec<PredictionTemplate>,
    pub rival_challenges: Vec<RivalChallenge>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldEvent {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub description: String,
    /// Recurrence period in game days (0 = one-off/anchored).
    pub period_days: u64,
    /// Offset of the first occurrence in game days.
    pub offset_days: u64,
    /// Duration of the event window in game ms.
    pub duration_ms: u64,
    pub weight_bps: u64,
    /// Influence channels: supply, demand, attention, capital, volatility, info.
    pub channels: Vec<String>,
    pub params: BTreeMap<String, Param>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FlashEvent {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub description: String,
    pub duration_range_ms: Vec<u64>,
    pub cooldown_ms: u64,
    pub weight_bps: u64,
    /// Regimes that make this event more likely (empty = any).
    pub favored_regimes: Vec<String>,
    pub channels: Vec<String>,
    pub params: BTreeMap<String, Param>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MacroEvent {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub description: String,
    pub duration_range_ms: Vec<u64>,
    pub channels: Vec<String>,
    pub params: BTreeMap<String, Param>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewsContent {
    pub channels: Vec<NewsChannel>,
    pub wire_templates: Vec<WireTemplate>,
    pub headline_templates: Vec<HeadlineTemplate>,
    pub gazette_sections: Vec<GazetteSection>,
    pub placeholder_vocabulary: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NewsChannel {
    pub id: String,
    pub name: String,
    pub cadence: String,
    pub tone: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WireTemplate {
    pub id: String,
    pub channel: String,
    /// The event kind or trigger action this template renders for.
    pub trigger: String,
    pub template: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeadlineTemplate {
    pub id: String,
    pub section: String,
    pub template: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GazetteSection {
    pub id: String,
    pub name: String,
    pub description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rumor {
    pub id: String,
    pub topic: String,
    pub description: String,
    pub credibility_tiers: Vec<CredibilityTier>,
    pub headline_templates: Vec<String>,
    pub confirm_event: String,
    pub deny_event: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredibilityTier {
    pub tier: String,
    pub weight_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Title {
    pub id: String,
    pub name: String,
    pub description: String,
    pub kind: String,
    pub condition_hint: String,
    pub reward_text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PredictionTemplate {
    pub id: String,
    pub category: String,
    pub question_template: String,
    /// Resolver function reading world state at `resolve_at`; the fixed
    /// vocabulary is documented in docs/CONTENT.md.
    pub resolve_kind: String,
    pub resolve_params: BTreeMap<String, Param>,
    pub close_before_resolve_ms: u64,
    pub duration_range_days: Vec<u8>,
    pub rules: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RivalChallenge {
    pub id: String,
    pub name: String,
    pub description: String,
    pub duration_days: u8,
    pub objective: RivalObjective,
    /// "house" or a contact id funding the prize.
    pub sponsor: String,
    pub rewards: Vec<RivalReward>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RivalObjective {
    pub kind: String,
    pub count: u64,
    pub min_value_cents: Option<i64>,
    pub category: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RivalReward {
    pub kind: String,
    pub wallet: Option<String>,
    pub amount_cents: Option<i64>,
    pub title_id: Option<String>,
    pub note: Option<String>,
}

/// Builds the committed events content envelope.
#[must_use]
pub fn build() -> ContentEnvelope<Events> {
    ContentEnvelope {
        schema_version: CONTENT_SCHEMA_VERSION,
        content_version: CONTENT_VERSION.to_owned(),
        generated_at: COMMITTED_GENERATED_AT.to_owned(),
        payload: Events {
            note: "Event, news, title, prediction and rival templates. All text is plain English with {placeholders} rendered from real world numbers by the Task 9 newsroom. Scheduled world events run on the game calendar; flash and macro events are scheduled by the deterministic event director.".to_owned(),
            world_events: world_events(),
            flash_events: flash_events(),
            macro_events: macro_events(),
            news: news_content(),
            rumors: rumors(),
            titles: titles(),
            predictions: prediction_templates(),
            rival_challenges: rival_challenges(),
        },
    }
}

fn p(text: &str) -> Param {
    Param::text(text)
}

fn world_events() -> Vec<WorldEvent> {
    vec![
        WorldEvent {
            id: "evt_weekly_reset".to_owned(),
            kind: "weekly_reset".to_owned(),
            name: "Weekly Reset".to_owned(),
            description: "Care Packages, weekly missions and promo rotation refresh at week start (00:00 game time).".to_owned(),
            period_days: 7,
            offset_days: 0,
            duration_ms: 3_600_000,
            weight_bps: 0,
            channels: vec!["supply".to_owned(), "capital".to_owned()],
            params: BTreeMap::from([
                ("care_package_offers".to_owned(), Param::int(4)),
                ("care_package_choices".to_owned(), Param::int(2)),
                ("missions_refresh".to_owned(), Param::int(3)),
                ("daily_contract_refresh".to_owned(), Param::int(2)),
            ]),
        },
        WorldEvent {
            id: "evt_armory_rotation".to_owned(),
            kind: "armory_rotation".to_owned(),
            name: "Armory Rotation".to_owned(),
            description: "The Armory offer catalog rotates; old offers leave, new themed offers arrive. Credits and passes carry over.".to_owned(),
            period_days: 28,
            offset_days: 0,
            duration_ms: 3_600_000,
            weight_bps: 0,
            channels: vec!["supply".to_owned(), "attention".to_owned(), "capital".to_owned()],
            params: BTreeMap::from([
                ("rotation_weeks".to_owned(), Param::int(4)),
                ("rumor_lead_days_min".to_owned(), Param::int(1)),
                ("rumor_lead_days_max".to_owned(), Param::int(3)),
            ]),
        },
        WorldEvent {
            id: "evt_content_update".to_owned(),
            kind: "content_update".to_owned(),
            name: "Operation / Content Update".to_owned(),
            description: "A themed collection with a new case, capsule and stickers enters the world; rumors run 1-3 days earlier.".to_owned(),
            period_days: 56,
            offset_days: 0,
            duration_ms: 259_200_000,
            weight_bps: 0,
            channels: vec!["supply".to_owned(), "demand".to_owned(), "attention".to_owned(), "info".to_owned()],
            params: BTreeMap::from([
                ("rumor_lead_days_min".to_owned(), Param::int(1)),
                ("rumor_lead_days_max".to_owned(), Param::int(3)),
                ("new_case_count".to_owned(), Param::int(1)),
                ("new_capsule_count".to_owned(), Param::int(1)),
            ]),
        },
        WorldEvent {
            id: "evt_major".to_owned(),
            kind: "major".to_owned(),
            name: "Major Tournament".to_owned(),
            description: "A Major cycle: team and signature capsules, souvenir packages and post-tournament demand shifts.".to_owned(),
            period_days: 56,
            offset_days: 28,
            duration_ms: 604_800_000,
            weight_bps: 0,
            channels: vec!["demand".to_owned(), "attention".to_owned(), "volatility".to_owned()],
            params: BTreeMap::from([
                ("team_capsules".to_owned(), Param::int(2)),
                ("signature_capsules".to_owned(), Param::int(1)),
            ]),
        },
        WorldEvent {
            id: "evt_day_cycle".to_owned(),
            kind: "day_cycle".to_owned(),
            name: "Day Cycle".to_owned(),
            description: "Daily contract refresh, stronger Steam Price repricing and daily summaries at 00:00 game time.".to_owned(),
            period_days: 1,
            offset_days: 0,
            duration_ms: 1_800_000,
            weight_bps: 0,
            channels: vec!["info".to_owned()],
            params: BTreeMap::from([("daily_contract_refresh".to_owned(), Param::int(2))]),
        },
    ]
}

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
fn flash_events() -> Vec<FlashEvent> {
    vec![
        flash(
            "evt_streamer_hype",
            "streamer_hype",
            "Streamer Hype",
            "A streamer shines on one SKU or family: attention and FOMO demand spike, then cool off.",
            &[6_000, 72_000],
            432_000_000,
            900,
            &["bull", "euphoria"],
            &["demand", "attention"],
            &[
                ("attention_spike_bps", Param::int(3_000)),
                ("cool_off_days", Param::int(2)),
            ],
        ),
        flash(
            "evt_vault_clearance",
            "vault_clearance_sale",
            "Vault Clearance Sale",
            "VAULT730 clears overstock with deep discounts, limited stock and a countdown.",
            &[3_600_000, 172_800_000],
            259_200_000,
            1_000,
            &["calm", "fear"],
            &["demand", "supply"],
            &[("discount_range_bps", Param::ints(&[1_000, 5_000]))],
        ),
        flash(
            "evt_case_discontinued",
            "case_discontinued",
            "Case Discontinued",
            "A case or capsule leaves the active drop pool permanently; this event window covers the announcement and the initial repricing as new supply stops and prices drift up if demand holds.",
            &[1_800_000, 21_600_000],
            1_209_600_000,
            700,
            &[],
            &["supply", "attention"],
            &[("supply_flow_stop_bps", Param::int(10_000))],
        ),
        flash(
            "evt_balance_patch",
            "weapon_balance_patch",
            "Weapon Balance Patch",
            "A balance patch shifts demand between weapon categories and their collections.",
            &[21_600_000, 259_200_000],
            1_209_600_000,
            800,
            &[],
            &["demand", "volatility"],
            &[("category_demand_shift_bps", Param::int(1_500))],
        ),
        flash(
            "evt_capsule_flood",
            "capsule_flood",
            "Capsule Flood",
            "A cheap new capsule floods the drop pool; openings flood the market with common results.",
            &[604_800_000, 2_592_000_000],
            1_209_600_000,
            900,
            &["bull", "euphoria"],
            &["supply", "demand"],
            &[("drop_rate_multiplier_micro", Param::int(3_000_000))],
        ),
        flash(
            "evt_rumor_confirmed",
            "rumor_confirmed",
            "Rumor Confirmed",
            "A rumor is confirmed: fast repricing toward the leaked outcome.",
            &[3_600_000, 21_600_000],
            86_400_000,
            600,
            &[],
            &["info", "volatility"],
            &[],
        ),
        flash(
            "evt_rumor_denied",
            "rumor_denied",
            "Rumor Denied",
            "A rumor is denied: speculative positions unwind quickly.",
            &[3_600_000, 21_600_000],
            86_400_000,
            600,
            &[],
            &["info", "volatility"],
            &[],
        ),
        flash(
            "evt_whale_liquidation",
            "whale_liquidation",
            "Whale Liquidation",
            "A large whale dumps a significant portfolio; thin SKUs take the worst of it.",
            &[21_600_000, 604_800_000],
            604_800_000,
            800,
            &["fear", "crash"],
            &["supply", "attention"],
            &[("dump_share_bps", Param::int(4_000))],
        ),
        flash(
            "evt_trade_up_craze",
            "trade_up_craze",
            "Trade-Up Craze",
            "An attractive trade-up path boosts demand for cheap inputs until EV equalizes.",
            &[86_400_000, 604_800_000],
            604_800_000,
            700,
            &["calm", "bull"],
            &["demand", "supply"],
            &[("input_demand_bps", Param::int(2_000))],
        ),
        flash(
            "evt_market_panic",
            "market_panic",
            "Market Panic",
            "A macro shock sends sentiment into Fear or Crash: wider spreads, thinner books.",
            &[21_600_000, 259_200_000],
            1_209_600_000,
            800,
            &[],
            &["volatility", "demand"],
            &[("spread_multiplier_bps", Param::int(2_000))],
        ),
        flash(
            "evt_relief_rally",
            "relief_rally",
            "Relief Rally",
            "Good news reverses the mood: books deepen and prices recover.",
            &[21_600_000, 259_200_000],
            1_209_600_000,
            700,
            &["fear", "crash"],
            &["demand", "volatility"],
            &[("spread_multiplier_bps", Param::int(700))],
        ),
        flash(
            "evt_bankruptcy_wave",
            "bankruptcy_wave",
            "Bankruptcy Wave",
            "Several firms fail in a short window: forced sales hit the tape and liquidation lots fill Elias' desk.",
            &[86_400_000, 604_800_000],
            1_209_600_000,
            800,
            &["fear", "crash"],
            &["supply", "attention", "capital"],
            &[("firms_affected_range", Param::ints(&[2, 5]))],
        ),
        flash(
            "evt_wholesale_shock",
            "wholesale_shock",
            "Wholesale Shock",
            "Wholesale prices or availability change for VAULT730: margins, intake and promos shift.",
            &[259_200_000, 1_209_600_000],
            1_728_000_000,
            500,
            &[],
            &["supply", "capital"],
            &[("wholesale_cost_shift_bps", Param::int(1_000))],
        ),
        flash(
            "evt_quiet_expose",
            "quiet_desk_expose",
            "Quiet Desk Exposé",
            "Theo publishes an investigation into quiet trading: leak odds and Exposure penalties rise for a while.",
            &[86_400_000, 604_800_000],
            2_592_000_000,
            400,
            &[],
            &["info", "attention"],
            &[("leak_chance_multiplier_bps", Param::int(2_000))],
        ),
        flash(
            "evt_armory_reveal",
            "armory_reveal",
            "Armory Reveal",
            "The next Armory rotation is teased: pass purchases and theme attention spike.",
            &[21_600_000, 259_200_000],
            1_209_600_000,
            700,
            &[],
            &["attention", "capital"],
            &[("pass_demand_bps", Param::int(2_500))],
        ),
        flash(
            "evt_vault_awards",
            "vault_awards",
            "Vault Awards",
            "The annual gala: the best flips, firms and crafts are celebrated, and attention lifts the whole market.",
            &[86_400_000, 604_800_000],
            21_024_000_000,
            300,
            &[],
            &["attention", "demand"],
            &[("attention_boost_bps", Param::int(1_500))],
        ),
        flash(
            "evt_vault_anniversary",
            "vault_anniversary",
            "Vault Anniversary",
            "The house birthday: celebratory capsules and promotions across the store.",
            &[86_400_000, 604_800_000],
            21_024_000_000,
            300,
            &[],
            &["demand", "supply"],
            &[("promo_depth_bps", Param::int(1_000))],
        ),
    ]
}

// Authored data-row builder: one parameter per column of the table.
#[allow(clippy::too_many_arguments)]
fn flash(
    id: &str,
    kind: &str,
    name: &str,
    description: &str,
    duration_range_ms: &[u64],
    cooldown_ms: u64,
    weight_bps: u64,
    favored_regimes: &[&str],
    channels: &[&str],
    params: &[(&str, Param)],
) -> FlashEvent {
    FlashEvent {
        id: id.to_owned(),
        kind: kind.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
        duration_range_ms: duration_range_ms.to_vec(),
        cooldown_ms,
        weight_bps,
        favored_regimes: favored_regimes.iter().map(|r| (*r).to_owned()).collect(),
        channels: channels.iter().map(|c| (*c).to_owned()).collect(),
        params: params
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect(),
    }
}

fn macro_events() -> Vec<MacroEvent> {
    vec![
        MacroEvent {
            id: "macro_seasonal_surge".to_owned(),
            kind: "seasonal_demand_surge".to_owned(),
            name: "Seasonal Demand Surge".to_owned(),
            description: "A seasonal wave of external demand (e.g. Winter Sale Influx) lifts knives, rifles and containers; some categories push into LIMITED/FULL.".to_owned(),
            duration_range_ms: vec![604_800_000, 2_592_000_000],
            channels: vec!["demand".to_owned(), "capital".to_owned()],
            params: BTreeMap::from([
                ("external_demand_multiplier_bps".to_owned(), Param::int(2_500)),
                ("categories".to_owned(), Param::texts(&["knives", "rifles", "cases_capsules"])),
            ]),
        },
        MacroEvent {
            id: "macro_sale_influx".to_owned(),
            kind: "sale_influx".to_owned(),
            name: "Sale Influx".to_owned(),
            description: "A seasonal influx of sellers and casual flow: supply deepens and prices soften on commons.".to_owned(),
            duration_range_ms: vec![604_800_000, 1_728_000_000],
            channels: vec!["supply".to_owned()],
            params: BTreeMap::from([("casual_supply_multiplier_bps".to_owned(), Param::int(2_000))]),
        },
        MacroEvent {
            id: "macro_hold_reform_fast".to_owned(),
            kind: "trade_hold_reform_fast".to_owned(),
            name: "Fast Markets".to_owned(),
            description: "Trade holds shorten: purchase lock 15 minutes, reward lock 3 hours. Liquidity up, flip risk up.".to_owned(),
            duration_range_ms: vec![604_800_000, 2_592_000_000],
            channels: vec!["volatility".to_owned()],
            params: BTreeMap::from([("trade_lock_multiplier_bps".to_owned(), Param::int(5_000))]),
        },
        MacroEvent {
            id: "macro_hold_reform_protection".to_owned(),
            kind: "trade_hold_reform_protection".to_owned(),
            name: "Trade Protection Week".to_owned(),
            description: "Trade holds lengthen: purchase lock 2 hours, reward lock 24 hours. Slower flips, more deliberate flow.".to_owned(),
            duration_range_ms: vec![604_800_000, 2_592_000_000],
            channels: vec!["volatility".to_owned()],
            params: BTreeMap::from([("trade_lock_multiplier_bps".to_owned(), Param::int(40_000))]),
        },
        MacroEvent {
            id: "macro_fee_holiday".to_owned(),
            kind: "fee_holiday".to_owned(),
            name: "Fee Holiday".to_owned(),
            description: "A temporary fee cut on one venue boosts volume; rates never go below zero.".to_owned(),
            duration_range_ms: vec![86_400_000, 604_800_000],
            channels: vec!["capital".to_owned(), "demand".to_owned()],
            params: BTreeMap::from([
                ("market_fee_cut_bps".to_owned(), Param::int(200)),
                ("exchange_fee_cut_bps".to_owned(), Param::int(100)),
            ]),
        },
        MacroEvent {
            id: "macro_liquidity_squeeze".to_owned(),
            kind: "liquidity_squeeze".to_owned(),
            name: "Liquidity Squeeze".to_owned(),
            description: "A global credit crunch: lower intake quotas, wider spreads, fewer Armory passes. The counterpoint to a relief rally.".to_owned(),
            duration_range_ms: vec![259_200_000, 1_209_600_000],
            channels: vec!["capital".to_owned(), "volatility".to_owned()],
            params: BTreeMap::from([
                ("intake_quota_multiplier_bps".to_owned(), Param::int(5_000)),
                ("bot_quote_multiplier_bps".to_owned(), Param::int(6_000)),
            ]),
        },
    ]
}

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
fn news_content() -> NewsContent {
    NewsContent {
        channels: vec![
            channel("unboxing_wire", "Unboxing Wire", "real-time", "hype"),
            channel("armory_wire", "Armory Wire", "real-time", "crisp"),
            channel("liquidation_wire", "Liquidation Wire", "real-time", "dry"),
            channel("market_wire", "Market Wire", "real-time", "lively"),
            channel("gazette", "The Vault Gazette", "weekly", "editorial"),
            channel(
                "newsroom_headlines",
                "Newsroom Headlines",
                "real-time",
                "neutral",
            ),
        ],
        wire_templates: vec![
            wire(
                "wire_unbox_big_pull",
                "unboxing_wire",
                "container_open",
                "{handle} unboxed {item} from {container} — valued at {value}.",
            ),
            wire(
                "wire_unbox_batch",
                "unboxing_wire",
                "container_open_batch",
                "{handle} opened {count} {container}s; best pull {item}.",
            ),
            wire(
                "wire_armory_pass",
                "armory_wire",
                "armory_pass",
                "{count} Armory Passes activated since the rotation started.",
            ),
            wire(
                "wire_armory_redeem",
                "armory_wire",
                "armory_redeem",
                "Top redemption this rotation: {item} at {credits} credits.",
            ),
            wire(
                "wire_armory_rotation",
                "armory_wire",
                "armory_rotation",
                "Rotation #{n} is live: {theme}. Old offers leave at the next cycle.",
            ),
            wire(
                "wire_liquidation_start",
                "liquidation_wire",
                "bankruptcy_wave",
                "{firm} enters liquidation; {lots} lots pending at the desk.",
            ),
            wire(
                "wire_liquidation_sold",
                "liquidation_wire",
                "lot_sold",
                "Liquidation lot {lot} sold for {value} via {handle}.",
            ),
            wire(
                "wire_market_big_print",
                "market_wire",
                "big_print",
                "BIG PRINT: {qty} {item} at {price} by {handle}.",
            ),
            wire(
                "wire_market_comment",
                "market_wire",
                "market_comment",
                "{author}: \"{comment}\"",
            ),
            wire(
                "wire_gazette_obituary",
                "gazette",
                "firm_bankrupt",
                "Obituary: {firm} ({archetype}) closed its books this week. Former firm.",
            ),
            wire(
                "wire_gazette_record",
                "gazette",
                "record_break",
                "Record: {item} changed hands at {price}, the week's biggest flip by {handle}.",
            ),
        ],
        headline_templates: vec![
            headline(
                "head_move_up",
                "movers",
                "{item} jumps {pct} after {context}.",
            ),
            headline(
                "head_move_down",
                "movers",
                "{item} slides {pct} as {context}.",
            ),
            headline(
                "head_whale",
                "whale_watch",
                "Whale Watch: {handle} absorbed {pct} of tracked float in {item}.",
            ),
            headline(
                "head_dump",
                "whale_watch",
                "{handle} unwinds {pct} of {item} float; asks deepen.",
            ),
            headline("head_event", "calendar", "{event} begins {when}: {summary}"),
            headline(
                "head_rumor",
                "rumor_mill",
                "Rumor ({credibility}): {rumor_text}",
            ),
            headline(
                "head_promo",
                "in_the_vault",
                "In the Vault: {item} at {discount} off Steam Price, {stock} left.",
            ),
            headline(
                "head_regime",
                "market_pulse",
                "Market regime shifts to {regime} after {trigger}.",
            ),
        ],
        gazette_sections: vec![
            gazette_section(
                "gaz_cover",
                "Cover Story",
                "The week's biggest story, with charts and related SKUs.",
            ),
            gazette_section(
                "gaz_prints",
                "Biggest Prints",
                "The week's largest public prints and flips.",
            ),
            gazette_section(
                "gaz_firms",
                "Firm Reports",
                "Selected firms report P&L, top positions and outlook.",
            ),
            gazette_section(
                "gaz_obituaries",
                "Obituaries",
                "Failed firms, liquidation outcomes and lessons.",
            ),
            gazette_section(
                "gaz_armory",
                "Armory Review",
                "Pass activity, redemptions and rotation outlook.",
            ),
            gazette_section(
                "gaz_rumor",
                "Rumour Verdict",
                "Which rumors were confirmed or denied this week.",
            ),
            gazette_section(
                "gaz_league",
                "League Tables",
                "Weekly division standings, promotions and demotions.",
            ),
            gazette_section(
                "gaz_rival",
                "Rival Watch",
                "Rivalry duels: auctions, float fights and challenge results.",
            ),
        ],
        placeholder_vocabulary: BTreeMap::from([
            (
                "{handle}".to_owned(),
                "Profile, bot firm or contact display handle.".to_owned(),
            ),
            (
                "{item}".to_owned(),
                "Full display name of the SKU or base item.".to_owned(),
            ),
            (
                "{container}".to_owned(),
                "Container display name.".to_owned(),
            ),
            (
                "{value}".to_owned(),
                "USD amount formatted by the frontend.".to_owned(),
            ),
            (
                "{price}".to_owned(),
                "Unit price formatted by the frontend.".to_owned(),
            ),
            (
                "{pct}".to_owned(),
                "Percentage with one decimal.".to_owned(),
            ),
            ("{discount}".to_owned(), "Percentage discount.".to_owned()),
            ("{count}".to_owned(), "Integer count.".to_owned()),
            ("{qty}".to_owned(), "Trade quantity in units.".to_owned()),
            ("{credits}".to_owned(), "Armory credits count.".to_owned()),
            ("{event}".to_owned(), "Event display name.".to_owned()),
            ("{when}".to_owned(), "Game-time date/time.".to_owned()),
            (
                "{regime}".to_owned(),
                "Market regime display name.".to_owned(),
            ),
            (
                "{credibility}".to_owned(),
                "Rumor credibility tier label.".to_owned(),
            ),
            ("{rumor_text}".to_owned(), "Rumor headline text.".to_owned()),
            ("{firm}".to_owned(), "Bot firm display name.".to_owned()),
            ("{archetype}".to_owned(), "Firm archetype label.".to_owned()),
            ("{author}".to_owned(), "Market Wire author name.".to_owned()),
            (
                "{comment}".to_owned(),
                "Short voice line from firms.json.".to_owned(),
            ),
            (
                "{theme}".to_owned(),
                "Armory rotation theme label.".to_owned(),
            ),
            ("{n}".to_owned(), "Rotation or issue number.".to_owned()),
            ("{lot}".to_owned(), "Lot title.".to_owned()),
            ("{lots}".to_owned(), "Lot count.".to_owned()),
            ("{summary}".to_owned(), "One-line event summary.".to_owned()),
            (
                "{context}".to_owned(),
                "Short cause description from the event.".to_owned(),
            ),
            (
                "{trigger}".to_owned(),
                "Regime trigger description.".to_owned(),
            ),
            ("{stock}".to_owned(), "Promo stock remaining.".to_owned()),
            (
                "{category}".to_owned(),
                "Catalog category display name.".to_owned(),
            ),
            (
                "{collection}".to_owned(),
                "Collection display name.".to_owned(),
            ),
            (
                "{direction}".to_owned(),
                "Price direction label, e.g. \"up\" or \"down\".".to_owned(),
            ),
            (
                "{rarity}".to_owned(),
                "Rarity display name (e.g. Covert).".to_owned(),
            ),
            ("{sticker}".to_owned(), "Sticker display name.".to_owned()),
            ("{rival}".to_owned(), "Rival firm display name.".to_owned()),
            (
                "{rumor}".to_owned(),
                "Rumor topic display label.".to_owned(),
            ),
            (
                "{threshold}".to_owned(),
                "Price threshold formatted by the frontend.".to_owned(),
            ),
        ]),
    }
}

fn channel(id: &str, name: &str, cadence: &str, tone: &str) -> NewsChannel {
    NewsChannel {
        id: id.to_owned(),
        name: name.to_owned(),
        cadence: cadence.to_owned(),
        tone: tone.to_owned(),
    }
}

fn wire(id: &str, channel: &str, trigger: &str, template: &str) -> WireTemplate {
    WireTemplate {
        id: id.to_owned(),
        channel: channel.to_owned(),
        trigger: trigger.to_owned(),
        template: template.to_owned(),
    }
}

fn headline(id: &str, section: &str, template: &str) -> HeadlineTemplate {
    HeadlineTemplate {
        id: id.to_owned(),
        section: section.to_owned(),
        template: template.to_owned(),
    }
}

fn gazette_section(id: &str, name: &str, description: &str) -> GazetteSection {
    GazetteSection {
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
    }
}

fn rumors() -> Vec<Rumor> {
    vec![
        rumor(
            "rumor_new_collection",
            "new_collection",
            "A new collection is coming to the next Operation.",
            &[
                "A {collection}-themed operation is said to be in the works.",
                "Wholesale channels mention {category} restocks for an upcoming theme.",
            ],
            900,
        ),
        rumor(
            "rumor_case_discontinued",
            "case_discontinued",
            "A case is about to leave the active drop pool.",
            &[
                "{container} may leave the drop pool soon.",
                "Suppliers are holding {container} stock.",
            ],
            700,
        ),
        rumor(
            "rumor_balance_change",
            "balance_change",
            "A weapon balance patch is coming.",
            &[
                "Balance notes leak: {category} changes incoming.",
                "Pros are testing a patch that touches {category}.",
            ],
            800,
        ),
        rumor(
            "rumor_armory_rotation",
            "armory_rotation",
            "The next Armory rotation theme.",
            &[
                "The next rotation is themed around {theme}.",
                "Armory previews hint at {category} offers.",
            ],
            800,
        ),
        rumor(
            "rumor_price_target",
            "price_target",
            "A price target for a specific item.",
            &[
                "Analysts whisper {item} is headed {direction}.",
                "A desk set a {direction} target on {item}.",
            ],
            600,
        ),
        rumor(
            "rumor_whale_move",
            "whale_move",
            "A whale is accumulating or dumping a position.",
            &[
                "A large holder is quietly building in {item}.",
                "{handle} may be unwinding {item}.",
            ],
            600,
        ),
    ]
}

fn rumor(id: &str, topic: &str, description: &str, templates: &[&str], base_weight: u64) -> Rumor {
    Rumor {
        id: id.to_owned(),
        topic: topic.to_owned(),
        description: description.to_owned(),
        credibility_tiers: vec![
            CredibilityTier {
                tier: "unverified".to_owned(),
                weight_bps: base_weight,
            },
            CredibilityTier {
                tier: "low".to_owned(),
                weight_bps: base_weight / 2,
            },
            CredibilityTier {
                tier: "medium".to_owned(),
                weight_bps: base_weight / 4,
            },
            CredibilityTier {
                tier: "high".to_owned(),
                weight_bps: base_weight / 8,
            },
        ],
        headline_templates: templates.iter().map(|t| (*t).to_owned()).collect(),
        confirm_event: "rumor_confirmed".to_owned(),
        deny_event: "rumor_denied".to_owned(),
    }
}

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
fn titles() -> Vec<Title> {
    vec![
        title(
            "title_first_flip",
            "First Flip",
            "Bank your first dollar of realized profit.",
            "achievement",
            "First realized profit of at least $1.",
            "Profile badge and a Gazette mention.",
        ),
        title(
            "title_ten_into_one",
            "Ten Into One",
            "Complete your first trade-up contract.",
            "achievement",
            "First trade-up completed.",
            "Profile badge and a nod from Boris.",
        ),
        title(
            "title_knife_night",
            "Knife Night",
            "Pull a knife or gloves from a Covert trade-up.",
            "achievement",
            "Covert trade-up yields a knife or gloves.",
            "Profile badge and an Unboxing Wire entry.",
        ),
        title(
            "title_cornered",
            "Cornered",
            "Hold at least 50% of a SKU's estimated float.",
            "achievement",
            "Hold 50%+ of an estimated float.",
            "Profile badge and a Whale Watch entry.",
        ),
        title(
            "title_sticker_artisan",
            "Sticker Artisan",
            "Craft a four-of-a-kind sticker craft.",
            "achievement",
            "First 4x craft.",
            "Profile badge and a Mira studio mention.",
        ),
        title(
            "title_quiet_hand",
            "Quiet Hand",
            "Complete ten quiet trades without a single leak.",
            "achievement",
            "Ten quiet settlements, zero leaks.",
            "Profile badge and a private Cipher note.",
        ),
        title(
            "title_ghost_protocol",
            "Ghost Protocol",
            "Exit a large quiet position without a leak.",
            "achievement",
            "Large quiet exit, zero leaks.",
            "Profile badge and the deep desk's respect.",
        ),
        title(
            "title_liquidator",
            "Liquidator",
            "Buy your first liquidation lot.",
            "achievement",
            "First liquidation lot purchase.",
            "Profile badge and an Elias nod.",
        ),
        title(
            "title_armory_regular",
            "Armory Regular",
            "Complete a full Armory Pass rotation with redemptions.",
            "achievement",
            "40 credits earned and redeemed in one rotation.",
            "Profile badge and an Armory Wire mention.",
        ),
        title(
            "title_cycle_caller",
            "Cycle Caller",
            "Close a correct Signal Call.",
            "achievement",
            "A Signal Call graded correct at the bell.",
            "Profile badge and a Gazette verdict.",
        ),
        title(
            "title_market_architect",
            "Market Architect",
            "Complete the Architect path capstone.",
            "path_title",
            "The Architect capstone, completed.",
            "Path title, banner and Legacy entry.",
        ),
        title(
            "title_the_curator",
            "The Curator",
            "Complete the Curator path capstone.",
            "path_title",
            "The Curator capstone, completed.",
            "Path title, banner and Legacy entry.",
        ),
        title(
            "title_shadow_baron",
            "Shadow Baron",
            "Complete the Syndicate path capstone.",
            "path_title",
            "The Syndicate capstone, completed.",
            "Path title, banner and Legacy entry.",
        ),
        title(
            "title_the_signal",
            "The Signal",
            "Complete the Signal path capstone.",
            "path_title",
            "The Signal capstone, completed.",
            "Path title, banner and Legacy entry.",
        ),
        title(
            "title_vault_files_solved",
            "Vault Files Solved",
            "Close the Vault Files investigation with a verdict.",
            "campaign",
            "Chapter 12 completed.",
            "Campaign title and a Gazette spread.",
        ),
        title(
            "title_vault_champion",
            "Vault Champion",
            "Win the Vault Elite season.",
            "league",
            "First place in the Vault Elite season table.",
            "League banner, title and Hall of Fame entry.",
        ),
        title(
            "title_corner_king",
            "Corner King",
            "Complete the Corner King Legacy contract.",
            "legacy",
            "Hold 50% of a float (Legacy contract).",
            "Legacy title and a Gazette profile.",
        ),
        title(
            "title_vault_legend",
            "Vault Legend",
            "Reach $10,000 net worth.",
            "legacy",
            "Net worth of $10,000 in FVM.",
            "Legacy title and a Hall of Fame entry.",
        ),
        title(
            "title_auction_week",
            "Auction of the Week",
            "Win the most valuable collector auction of the week.",
            "award",
            "Highest settled auction win of the week.",
            "Weekly award badge and a Gazette feature.",
        ),
        title(
            "title_vault_award",
            "Vault Award Winner",
            "Win a category at the annual Vault Awards.",
            "award",
            "Won a Vault Awards category.",
            "Award badge and a Gazette feature.",
        ),
        title(
            "title_rival_float",
            "Duel Winner",
            "Win a Rivalry Challenge against a named rival.",
            "award",
            "Rivalry challenge won.",
            "Challenge badge and a Rival Watch entry.",
        ),
        title(
            "title_curator_verified",
            "Curator Verified",
            "A certification granted by Iris.",
            "certificate",
            "Certified item in your inventory.",
            "Pedigree entry on the certified item.",
        ),
        title(
            "title_curator_choice",
            "Curator Choice",
            "An exceptional certification granted by Iris.",
            "certificate",
            "Exceptional certification.",
            "Pedigree entry and premium cap.",
        ),
        title(
            "title_masterwork",
            "Masterwork",
            "The highest certification granted by Iris.",
            "certificate",
            "Masterwork certification.",
            "Pedigree entry and premium cap.",
        ),
        title(
            "title_craft_seal",
            "Craft Seal",
            "Mira's seal on an outstanding craft.",
            "certificate",
            "Sealed craft.",
            "Pedigree entry and premium cap.",
        ),
        title(
            "title_featured",
            "Featured",
            "An item featured in the Gazette or newsroom.",
            "certificate",
            "Featured item.",
            "Pedigree entry.",
        ),
    ]
}

fn title(id: &str, name: &str, description: &str, kind: &str, hint: &str, reward: &str) -> Title {
    Title {
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
        kind: kind.to_owned(),
        condition_hint: hint.to_owned(),
        reward_text: reward.to_owned(),
    }
}

fn prediction_templates() -> Vec<PredictionTemplate> {
    vec![
        prediction(
            "pred_category_full",
            "vault_intake",
            "Will the {category} category hit FULL intake before the next weekly reset?",
            "category_intake_state",
            &[("state", p("full"))],
            21_600_000,
            "Resolves YES if the category's intake state is FULL for at least one tick inside the window.",
        ),
        prediction(
            "pred_sku_price_above",
            "sku_price",
            "Will the Steam Price of {item} be above {threshold} at the next weekly reset?",
            "reference_price_above",
            &[],
            21_600_000,
            "Resolves against the simulated reference price of the SKU at resolve time.",
        ),
        prediction(
            "pred_sku_mid_above",
            "sku_price",
            "Will the Market mid of {item} be above {threshold} by {when}?",
            "market_mid_above",
            &[],
            3_600_000,
            "Resolves against the Market mid price at the stated time.",
        ),
        prediction(
            "pred_rumor_resolves",
            "event_outcome",
            "Will the rumor about {rumor} be confirmed before {when}?",
            "event_resolved",
            &[("event_kind", p("rumor_confirmed"))],
            3_600_000,
            "Resolves YES if the matching confirm event resolves before the window closes.",
        ),
        prediction(
            "pred_rival_top5",
            "league_rank",
            "Will {rival} finish in the top 5 of the division this week?",
            "league_rank_top",
            &[("rank", Param::int(5))],
            21_600_000,
            "Resolves from the official weekly division table.",
        ),
        prediction(
            "pred_rotation_contains",
            "armory",
            "Will the next Armory rotation include a {category} offer?",
            "armory_rotation_contains",
            &[],
            43_200_000,
            "Resolves at rotation start from the published offer catalog.",
        ),
        prediction(
            "pred_intake_reopen",
            "vault_intake",
            "Will Vault intake for {category} reopen before {when}?",
            "intake_reopen_before",
            &[],
            10_800_000,
            "Resolves YES if the category leaves FULL and reopens inside the window.",
        ),
        prediction(
            "pred_profile_upper_half",
            "league_rank",
            "Will I finish in the upper half of my division this week?",
            "profile_upper_half",
            &[],
            21_600_000,
            "Self-markets carry a reduced exposure cap to prevent self-dealing.",
        ),
        prediction(
            "pred_regime_at",
            "regime",
            "Will the market regime be {regime} at the next daily reset?",
            "regime_equals",
            &[],
            10_800_000,
            "Resolves from the regime classifier at the stated reset.",
        ),
    ]
}

// Authored data-row builder: one parameter per column of the table.
#[allow(clippy::too_many_arguments)]
fn prediction(
    id: &str,
    category: &str,
    question: &str,
    resolve_kind: &str,
    resolve_params: &[(&str, Param)],
    close_before_resolve_ms: u64,
    rules: &str,
) -> PredictionTemplate {
    PredictionTemplate {
        id: id.to_owned(),
        category: category.to_owned(),
        question_template: question.to_owned(),
        resolve_kind: resolve_kind.to_owned(),
        resolve_params: resolve_params
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect(),
        close_before_resolve_ms,
        duration_range_days: vec![1, 7],
        rules: rules.to_owned(),
    }
}

fn rival_challenges() -> Vec<RivalChallenge> {
    vec![
        challenge(
            "rival_pnl_category",
            "Category Duel",
            "Highest realized P&L on {category} this week wins.",
            "realized_profit",
            1,
            Some(0),
            Some("any"),
            "house",
            &[("cash", "vault", 1_000, None)],
        ),
        challenge(
            "rival_auction_week",
            "Auction of the Week",
            "The best single auction win of the week takes the prize.",
            "auction_win",
            1,
            None,
            None,
            "house",
            &[("cash", "vault", 1_200, None)],
        ),
        challenge(
            "rival_float_fight",
            "Float Fight",
            "The bigger position in a chosen SKU without a leak wins.",
            "hold_float_percent",
            10,
            None,
            None,
            "house",
            &[("title", "", 0, Some("title_rival_float"))],
        ),
        challenge(
            "rival_promo_sprint",
            "Promo Sprint",
            "Most promo purchases closed for profit this week.",
            "vault_purchase",
            3,
            None,
            None,
            "house",
            &[("cash", "market", 800, None)],
        ),
        challenge(
            "rival_quiet_discipline",
            "Quiet Discipline",
            "Most quiet trades completed without a leak.",
            "quiet_trade",
            4,
            None,
            None,
            "cipher_nowak",
            &[("cash", "vault", 900, None)],
        ),
        challenge(
            "rival_cycle_call",
            "Cycle Call",
            "Best realized P&L inside an event window.",
            "realized_profit",
            1,
            Some(2_500),
            None,
            "house",
            &[("cash", "market", 1_000, None)],
        ),
    ]
}

// Authored data-row builder: one parameter per column of the table.
#[allow(clippy::too_many_arguments)]
fn challenge(
    id: &str,
    name: &str,
    description: &str,
    kind: &str,
    count: u64,
    min_value_cents: Option<i64>,
    category: Option<&str>,
    sponsor: &str,
    rewards: &[(&str, &str, i64, Option<&str>)],
) -> RivalChallenge {
    RivalChallenge {
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
        duration_days: 7,
        objective: RivalObjective {
            kind: kind.to_owned(),
            count,
            min_value_cents,
            category: category.map(str::to_owned),
        },
        sponsor: sponsor.to_owned(),
        rewards: rewards
            .iter()
            .map(|(kind, wallet, amount_cents, title_id)| RivalReward {
                kind: (*kind).to_owned(),
                wallet: if wallet.is_empty() {
                    None
                } else {
                    Some((*wallet).to_owned())
                },
                amount_cents: if *kind == "cash" {
                    Some(*amount_cents)
                } else {
                    None
                },
                title_id: title_id.map(str::to_owned),
                note: None,
            })
            .collect(),
    }
}

/// Serializes the events envelope as compact readable JSON.
#[must_use]
/// # Panics
/// Panics if serialization fails, which cannot happen for these
/// fixed-content structs (no maps with non-string keys, no floats).
pub fn to_json() -> String {
    serde_json::to_string_pretty(&build()).expect("events serialize")
}
