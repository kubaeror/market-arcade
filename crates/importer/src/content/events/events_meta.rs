use super::{Param, PredictionTemplate, RivalChallenge, RivalObjective, RivalReward, Title, p};

// Authored data table: many lines of content literals, not logic.
#[allow(clippy::too_many_lines)]
pub(super) fn titles() -> Vec<Title> {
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
        title(
            "title_streak_week",
            "Seven-Day Regular",
            "Check in on seven consecutive game days.",
            "achievement",
            "Seven-day check-in streak.",
            "Profile badge and a regular's nod from the newsroom.",
        ),
        title(
            "title_streak_month",
            "Desk Veteran",
            "Check in on thirty consecutive game days.",
            "achievement",
            "Thirty-day check-in streak.",
            "Profile badge and a Gazette profile.",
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

#[allow(clippy::too_many_lines)]
pub(super) fn prediction_templates() -> Vec<PredictionTemplate> {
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
        prediction(
            "pred_tournament_outcome",
            "esports_tournament",
            "Will the scheduled {event} tournament event resolve YES before {when}?",
            "market_event_outcome",
            &[("event_kind", p("tournament"))],
            3_600_000,
            "Resolves from the persisted deterministic tournament/event-market outcome; YES only when the scheduled event resolves YES inside the market window.",
        ),
        prediction(
            "pred_regulatory_outcome",
            "regulatory",
            "Will the scheduled {event} regulatory event resolve YES before {when}?",
            "market_event_outcome",
            &[("event_kind", p("regulatory"))],
            3_600_000,
            "Resolves from the persisted deterministic regulatory event-market outcome; YES only when the scheduled event resolves YES inside the market window.",
        ),
        prediction(
            "pred_narrative_outcome",
            "narrative",
            "Will the scheduled {event} narrative event resolve YES before {when}?",
            "market_event_outcome",
            &[("event_kind", p("narrative"))],
            3_600_000,
            "Resolves from the persisted deterministic narrative event-market outcome; YES only when the scheduled event resolves YES inside the market window.",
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

pub(super) fn rival_challenges() -> Vec<RivalChallenge> {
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
        challenge(
            "rival_newsroom_sprint",
            "Newsroom Sprint",
            "Read five newsroom or Gazette articles this week.",
            "read_article",
            5,
            None,
            None,
            "theo_ghost",
            &[("cash", "vault", 600, None)],
        ),
        challenge(
            "rival_armory_push",
            "Armory Push",
            "Activate two Armory Passes and keep grinding.",
            "armory_pass",
            2,
            None,
            None,
            "hana_sato",
            &[("cash", "market", 700, None)],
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
