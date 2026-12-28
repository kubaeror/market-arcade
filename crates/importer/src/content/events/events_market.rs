use super::{BTreeMap, MarketEventTemplate, Param};

// Authored data table: event-market templates for T57 (tournament, regulatory
// and narrative/scandal events linked to prediction markets/T45 instruments).
#[allow(clippy::too_many_lines)]
pub(super) fn tournament_events() -> Vec<MarketEventTemplate> {
    vec![
        template(
            "tpl_esports_major_final",
            "Esports Major Final",
            "An esports major reaches its final; sticker and capsule demand swings with the result.",
            2,
            1_000,
            &["demand", "attention", "volatility"],
            "esports_major_final_resolved",
            "pred_tournament_outcome",
            &["stickers", "cases_capsules"],
            600,
            150,
            1_200,
            6_000,
            &[("teams", Param::int(16))],
        ),
        template(
            "tpl_esports_underdog_run",
            "Esports Underdog Run",
            "A lower-seeded roster advances deep into a tournament and lifts sticker interest.",
            1,
            800,
            &["demand", "attention"],
            "esports_underdog_resolved",
            "pred_tournament_outcome",
            &["stickers"],
            350,
            100,
            900,
            4_000,
            &[("teams", Param::int(8))],
        ),
    ]
}

pub(super) fn regulatory_events() -> Vec<MarketEventTemplate> {
    vec![
        template(
            "tpl_regulatory_trade_review",
            "Skin Trade Review",
            "Regulators open a review of third-party skin trading; case and key flow soften.",
            3,
            700,
            &["supply", "demand", "info"],
            "regulatory_review_resolved",
            "pred_regulatory_outcome",
            &["cases_capsules", "keys"],
            -400,
            -200,
            900,
            3_500,
            &[("review_days", Param::int(5))],
        ),
        template(
            "tpl_regulatory_age_gate",
            "Age Verification Mandate",
            "A proposed age-verification mandate weighs on sticker and agent demand.",
            2,
            500,
            &["supply", "demand", "info"],
            "regulatory_age_gate_resolved",
            "pred_regulatory_outcome",
            &["stickers", "agents"],
            -250,
            -100,
            700,
            3_000,
            &[("proposal_count", Param::int(2))],
        ),
    ]
}

pub(super) fn narrative_events() -> Vec<MarketEventTemplate> {
    vec![
        template(
            "tpl_scandal_whale_audit",
            "Whale Audit Scandal",
            "An audit into a large collector account chills knife and glove demand.",
            2,
            800,
            &["demand", "attention", "volatility"],
            "scandal_audit_resolved",
            "pred_narrative_outcome",
            &["knives", "gloves"],
            -500,
            -150,
            1_500,
            4_500,
            &[("accounts_reviewed", Param::int(3))],
        ),
        template(
            "tpl_narrative_vault_anniversary",
            "Vault Anniversary Storyline",
            "A celebratory anniversary storyline draws attention to rifle and pistol skins.",
            2,
            600,
            &["demand", "attention"],
            "narrative_vault_anniversary_resolved",
            "pred_narrative_outcome",
            &["rifles", "pistols"],
            450,
            80,
            1_100,
            6_500,
            &[("story_chapters", Param::int(3))],
        ),
    ]
}

#[allow(clippy::too_many_arguments)]
fn template(
    id: &str,
    name: &str,
    description: &str,
    duration_days: i64,
    weight_bps: i64,
    channels: &[&str],
    outcome_event_kind: &str,
    linked_prediction_template: &str,
    target_categories: &[&str],
    demand_shock_bps: i64,
    supply_shock_bps: i64,
    attention_bps: i64,
    outcome_yes_weight_bps: i64,
    params: &[(&str, Param)],
) -> MarketEventTemplate {
    MarketEventTemplate {
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
        duration_days,
        weight_bps,
        channels: channels.iter().map(|c| (*c).to_owned()).collect(),
        outcome_event_kind: outcome_event_kind.to_owned(),
        linked_prediction_template: linked_prediction_template.to_owned(),
        target_categories: target_categories.iter().map(|c| (*c).to_owned()).collect(),
        demand_shock_bps,
        supply_shock_bps,
        attention_bps,
        outcome_yes_weight_bps,
        params: params
            .iter()
            .map(|(key, value)| ((*key).to_owned(), value.clone()))
            .collect::<BTreeMap<_, _>>(),
    }
}
