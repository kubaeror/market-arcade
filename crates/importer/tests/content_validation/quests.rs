use super::support::{assert_invalid, committed};

#[test]
fn duplicate_quest_id_is_rejected() {
    let (catalog, mut bundle) = committed();
    let first = bundle.quests.payload.quests[0].id.clone();
    bundle.quests.payload.quests[1].id = first;
    assert_invalid(&catalog, &bundle, "duplicate quest id");
}

#[test]
fn unknown_objective_kind_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].objectives[0].kind = "steal_knife".to_owned();
    assert_invalid(&catalog, &bundle, "unknown objective kind");
}

#[test]
fn unknown_reward_kind_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].rewards[0].kind = "pony".to_owned();
    assert_invalid(&catalog, &bundle, "unknown reward kind");
}

#[test]
fn missing_title_reward_reference_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].rewards[0].kind = "title".to_owned();
    bundle.quests.payload.quests[0].rewards[0].title_id = Some("title_nope".to_owned());
    assert_invalid(&catalog, &bundle, "missing title");
}

#[test]
fn missing_questline_milestone_is_rejected() {
    let (catalog, mut bundle) = committed();
    for quest in &mut bundle.quests.payload.quests {
        if quest.contact_questline.as_deref() == Some("mara_voss") && quest.milestone == Some(1) {
            quest.milestone = Some(4);
            quest.id.push_str("_x");
            break;
        }
    }
    assert_invalid(&catalog, &bundle, "missing questline milestone");
}

#[test]
fn unknown_flag_in_choice_is_rejected() {
    let (catalog, mut bundle) = committed();
    let quest = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .find(|quest| !quest.choices.is_empty())
        .unwrap();
    quest.choices[0].effects[0].kind = "set_flag".to_owned();
    quest.choices[0].effects[0].flag = Some("flag_not_declared".to_owned());
    assert_invalid(&catalog, &bundle, "undeclared flag");
}

#[test]
fn missing_capstone_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.paths[0].capstone_quest = "capstone_gone".to_owned();
    assert_invalid(&catalog, &bundle, "does not exist");
}

#[test]
fn unknown_contact_giver_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].giver = "mystery_person".to_owned();
    assert_invalid(&catalog, &bundle, "unknown giver");
}

#[test]
fn unknown_loot_sku_is_rejected() {
    let (catalog, mut bundle) = committed();
    for quest in &mut bundle.quests.payload.quests {
        if let Some(loot) = quest
            .rewards
            .iter_mut()
            .find_map(|reward| reward.loot.as_mut())
        {
            loot.sku = Some("sku-does-not-exist".to_owned());
            loot.category = None;
            loot.rarity = None;
            loot.base_id = None;
            break;
        }
    }
    assert_invalid(&catalog, &bundle, "missing SKU");
}

#[test]
fn html_in_text_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle.quests.payload.quests[0].description = "Buy the <b>dip</b> now.".to_owned();
    assert_invalid(&catalog, &bundle, "must not contain HTML");
}

#[test]
fn missing_contact_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .contacts
        .payload
        .contacts
        .retain(|contact| contact.id != "mara_voss");
    assert_invalid(&catalog, &bundle, "missing required contact `mara_voss`");
}

#[test]
fn too_few_weekly_templates_is_rejected() {
    let (catalog, mut bundle) = committed();
    bundle
        .quests
        .payload
        .quests
        .retain(|quest| quest.category != "weekly");
    assert_invalid(&catalog, &bundle, "weekly templates 0 below minimum");
}

#[test]
fn office_economic_effect_must_be_none() {
    let (catalog, mut bundle) = committed();
    bundle.office.payload.economic_effect = "xp".to_owned();
    assert_invalid(&catalog, &bundle, "economic_effect must be `none`");
}

#[test]
fn armory_challenges_require_rotation_reset_group() {
    let (catalog, mut bundle) = committed();
    for quest in &mut bundle.quests.payload.quests {
        if quest.category == "armory" {
            quest.reset_group = None;
            break;
        }
    }
    assert_invalid(&catalog, &bundle, "must reset with group `armory_rotation`");
}

#[test]
fn non_campaign_journal_text_hygiene_is_checked() {
    let (catalog, mut bundle) = committed();
    let quest = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .find(|quest| quest.category == "weekly")
        .unwrap();
    quest.journal = "Buy the <b>dip</b> today.".to_owned();
    assert_invalid(&catalog, &bundle, "must not contain HTML");
}

#[test]
fn contact_trust_and_perk_levels_must_be_exactly_1_to_5() {
    let (catalog, mut bundle) = committed();
    bundle.contacts.payload.contacts[0].trust_levels[1].level = 1;
    assert_invalid(&catalog, &bundle, "trust levels must be exactly 1..=5");

    let (catalog, mut bundle) = committed();
    bundle.contacts.payload.contacts[0].perks[0].level = 2;
    assert_invalid(&catalog, &bundle, "duplicate perk level");
}

#[test]
fn firm_metadata_ids_must_be_unique() {
    let (catalog, mut bundle) = committed();
    bundle.firms.payload.newsroom_authors[1].id =
        bundle.firms.payload.newsroom_authors[0].id.clone();
    assert_invalid(&catalog, &bundle, "duplicate newsroom author id");

    let (catalog, mut bundle) = committed();
    bundle.firms.payload.league_divisions[1].id =
        bundle.firms.payload.league_divisions[0].id.clone();
    assert_invalid(&catalog, &bundle, "duplicate league division id");

    let (catalog, mut bundle) = committed();
    bundle.firms.payload.external_flows.standard[0].id =
        bundle.firms.payload.external_flows.casual[0].id.clone();
    assert_invalid(&catalog, &bundle, "duplicate external flow id");
}

#[test]
fn objective_float_filters_must_be_bounded_and_ordered() {
    let (catalog, mut bundle) = committed();
    let objective = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .flat_map(|quest| quest.objectives.iter_mut())
        .find(|objective| {
            objective.filters.as_ref().is_some_and(|filters| {
                filters.max_float_micro.is_some() || filters.min_float_micro.is_some()
            })
        })
        .unwrap();
    let filters = objective.filters.as_mut().unwrap();
    filters.min_float_micro = Some(500_000);
    filters.max_float_micro = Some(100_000);
    assert_invalid(
        &catalog,
        &bundle,
        "min_float_micro must not exceed max_float_micro",
    );

    let (catalog, mut bundle) = committed();
    let objective = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .flat_map(|quest| quest.objectives.iter_mut())
        .find(|objective| {
            objective.filters.as_ref().is_some_and(|filters| {
                filters.max_float_micro.is_some() || filters.min_float_micro.is_some()
            })
        })
        .unwrap();
    objective.filters.as_mut().unwrap().max_float_micro = Some(2_000_000);
    assert_invalid(&catalog, &bundle, "must not exceed 1000000 micro");
}

#[test]
fn promo_filter_requires_vault_purchase_objective() {
    let (catalog, mut bundle) = committed();
    let objective = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .flat_map(|quest| quest.objectives.iter_mut())
        .find(|objective| objective.kind == "trade_count")
        .unwrap();
    objective.filters = Some(importer::content::quests::ObjectiveFilters {
        promo: Some(true),
        ..Default::default()
    });
    assert_invalid(
        &catalog,
        &bundle,
        "promo filter is only valid on vault_purchase",
    );
}

#[test]
fn shared_campaign_chapters_1_to_12_must_be_path_free() {
    let (catalog, mut bundle) = committed();
    let quest = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .find(|quest| quest.category == "campaign" && quest.chapter == Some(1))
        .unwrap();
    quest.path = Some("architect".to_owned());
    assert_invalid(&catalog, &bundle, "shared campaign quest");
}

#[test]
fn repeatable_quest_with_live_state_objective_is_rejected() {
    let (catalog, mut bundle) = committed();
    let quest = bundle
        .quests
        .payload
        .quests
        .iter_mut()
        .find(|quest| quest.id == "legacy_3")
        .expect("legacy_3");
    assert!(!quest.repeatable, "live-state legacy contract is one-time");
    quest.repeatable = true;
    assert_invalid(&catalog, &bundle, "live-state objective");
}
