use super::support::{assert_invalid, committed};

#[test]
fn market_event_templates_validate_links_categories_and_bounds() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.tournament_events[0].linked_prediction_template =
        "missing_pred".to_owned();
    assert_invalid(&catalog, &bundle, "missing prediction template");

    let (catalog, mut bundle) = committed();
    bundle.events.payload.regulatory_events[0].target_categories =
        vec!["not_a_category".to_owned()];
    assert_invalid(&catalog, &bundle, "unknown category");

    let (catalog, mut bundle) = committed();
    bundle.events.payload.narrative_events[0].demand_shock_bps = 9_999;
    assert_invalid(&catalog, &bundle, "max_demand_shock_bps");

    let (catalog, mut bundle) = committed();
    bundle.events.payload.tournament_events[0].outcome_event_kind =
        bundle.events.payload.regulatory_events[0]
            .outcome_event_kind
            .clone();
    assert_invalid(&catalog, &bundle, "reuses outcome_event_kind");

    let (catalog, mut bundle) = committed();
    let pred = bundle
        .events
        .payload
        .predictions
        .iter_mut()
        .find(|prediction| prediction.id == "pred_regulatory_outcome")
        .expect("regulatory prediction template");
    pred.resolve_params.insert(
        "event_kind".to_owned(),
        importer::content::Param::text("tournament"),
    );
    assert_invalid(&catalog, &bundle, "resolve_params.event_kind");
}

#[test]
fn missing_flash_event_kind_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .events
        .payload
        .flash_events
        .retain(|event| event.kind != "streamer_hype");
    assert_invalid(
        &catalog,
        &bundle,
        "missing flash event kind `streamer_hype`",
    );
}

#[test]
fn template_placeholder_missing_from_vocabulary_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.news.wire_templates[0].template =
        "{handle} unboxed {nope} from {container}.".to_owned();
    assert_invalid(
        &catalog,
        &bundle,
        "missing from news.placeholder_vocabulary",
    );
}

#[test]
fn unused_vocabulary_entry_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .events
        .payload
        .news
        .placeholder_vocabulary
        .insert("{unused_token}".to_owned(), "Never rendered.".to_owned());
    assert_invalid(&catalog, &bundle, "never used by any template");
}

#[test]
fn flash_duration_range_must_be_positive_and_ascending() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.flash_events[0].duration_range_ms = vec![21_600_000, 3_600_000];
    assert_invalid(
        &catalog,
        &bundle,
        "duration range must be [positive min, larger max]",
    );
}

#[test]
fn rival_challenge_category_must_be_catalog_id_or_any() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.rival_challenges[0].objective.category =
        Some("not_a_category".to_owned());
    assert_invalid(&catalog, &bundle, "references unknown category");
}

#[test]
fn prediction_close_before_resolve_must_be_positive() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.predictions[0].close_before_resolve_ms = 0;
    assert_invalid(
        &catalog,
        &bundle,
        "close_before_resolve_ms must be positive",
    );
}

#[test]
fn prediction_close_must_precede_minimum_window() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.predictions[0].close_before_resolve_ms = 86_400_000;
    assert_invalid(
        &catalog,
        &bundle,
        "close_before_resolve_ms must be shorter than the minimum window",
    );
}

#[test]
fn macro_duration_range_must_be_positive_and_ascending() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.macro_events[0].duration_range_ms = vec![0, 0];
    assert_invalid(
        &catalog,
        &bundle,
        "duration range must be [positive min, larger max]",
    );
}

#[test]
fn news_channel_metadata_is_checked() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.news.channels[0].name = String::new();
    assert_invalid(&catalog, &bundle, "news channel name must not be empty");
}

#[test]
fn rival_challenge_description_placeholders_are_scanned() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.rival_challenges[0].description =
        "Highest realized P&L on {not_a_declared_token} this week wins.".to_owned();
    assert_invalid(
        &catalog,
        &bundle,
        "missing from news.placeholder_vocabulary",
    );
}

#[test]
fn rival_reward_amount_must_be_positive() {
    let (catalog, mut bundle) = committed();
    let reward = bundle.events.payload.rival_challenges[0]
        .rewards
        .iter_mut()
        .find(|reward| reward.kind == "cash")
        .unwrap();
    reward.amount_cents = Some(0);
    assert_invalid(&catalog, &bundle, "cash reward amount must be positive");
}

#[test]
fn prediction_duration_range_must_be_within_one_to_seven_days() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.predictions[0].duration_range_days = vec![0, 8];
    assert_invalid(&catalog, &bundle, "duration_range_days");
}

#[test]
fn invalid_promo_campaign_category_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.promo_campaigns[0].categories = vec!["not_a_category".to_owned()];
    assert_invalid(&catalog, &bundle, "unknown category");
}

#[test]
fn missing_boom_bust_template_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .events
        .payload
        .boom_events
        .retain(|template| template.kind != "sticker_bust");
    assert_invalid(&catalog, &bundle, "missing boom event kind");
}

#[test]
fn promo_campaign_price_bounds_order_is_validated() {
    let (catalog, mut bundle) = committed();
    let campaign = &mut bundle.events.payload.promo_campaigns[0];
    campaign.min_price_cents = Some(600);
    campaign.max_price_cents = Some(500);
    assert_invalid(
        &catalog,
        &bundle,
        "min_price_cents must be <= max_price_cents",
    );
}

#[test]
fn template_and_config_ranges_must_intersect() {
    let (catalog, mut bundle) = committed();
    bundle.events.payload.promo_campaigns[0].duration_range_ms = vec![1_000, 2_000];
    assert_invalid(
        &catalog,
        &bundle,
        "does not intersect campaign config range",
    );

    let (catalog, mut bundle) = committed();
    bundle.events.payload.promo_campaigns[0].discount_range_bps = vec![8_000, 9_000];
    assert_invalid(
        &catalog,
        &bundle,
        "does not intersect promos config min/max",
    );

    let (catalog, mut bundle) = committed();
    bundle.events.payload.boom_events[0].duration_range_ms = vec![1_000, 2_000];
    assert_invalid(&catalog, &bundle, "does not intersect booms config range");
}
