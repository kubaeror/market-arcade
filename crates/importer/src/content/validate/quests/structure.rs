//! Quest structure and category-specific scope validation.

use anyhow::{Result, bail};

use crate::content::PATHS;
use crate::content::QUEST_CATEGORIES;
use crate::content::quests::Quest;

use super::super::REQUIRED_CONTACTS;
use super::super::common::{
    MAX_DESCRIPTION_LEN, MAX_JOURNAL_LEN, MAX_TITLE_LEN, check_text, is_safe_id,
};
use super::choices::check_choices;
use super::objectives::validate_objective;
use super::shared::{BOARDS, VISIBILITIES};

pub(super) fn validate_quest_structure(quest: &Quest) -> Result<()> {
    if !is_safe_id(&quest.id) {
        bail!("quest id `{}` is not safe", quest.id);
    }
    if !QUEST_CATEGORIES.contains(&quest.category.as_str()) {
        bail!(
            "quest `{}` has unknown category `{}`",
            quest.id,
            quest.category
        );
    }
    check_text(&quest.title, "quest title", MAX_TITLE_LEN)?;
    check_text(&quest.description, "quest description", MAX_DESCRIPTION_LEN)?;
    if quest.category == "campaign"
        || quest.category == "contact"
        || !quest.journal.trim().is_empty()
    {
        check_text(&quest.journal, "quest journal", MAX_JOURNAL_LEN)?;
    }
    if !BOARDS.contains(&quest.giver.as_str()) && !REQUIRED_CONTACTS.contains(&quest.giver.as_str())
    {
        bail!("quest `{}` has unknown giver `{}`", quest.id, quest.giver);
    }
    if !VISIBILITIES.contains(&quest.visibility.as_str()) {
        bail!("quest `{}` has unknown visibility", quest.id);
    }
    if let Some(path) = quest.path.as_deref().filter(|path| !PATHS.contains(path)) {
        bail!("quest `{}` has unknown path `{path}`", quest.id);
    }
    check_quest_scope(quest)?;
    if quest.time_limit_ms.is_some_and(|limit| limit == 0) {
        bail!("quest `{}` time limit must be positive", quest.id);
    }
    if quest.weight_bps == 0 {
        bail!("quest `{}` weight must be positive", quest.id);
    }
    if quest.objectives.is_empty() {
        bail!("quest `{}` has no objectives", quest.id);
    }
    for objective in quest
        .objectives
        .iter()
        .chain(quest.optional_objectives.iter())
    {
        validate_objective(objective, &quest.id)?;
        if quest.repeatable
            && domain::enums::ObjectiveKind::parse(&objective.kind)
                .is_ok_and(domain::enums::ObjectiveKind::is_live_state)
        {
            bail!(
                "quest `{}` is repeatable but uses live-state objective `{}`; make it one-time or use event-accumulated progress",
                quest.id,
                objective.kind
            );
        }
    }
    check_choices(quest)?;
    check_questline_milestone(quest)?;
    Ok(())
}

/// Checks category-specific scope rules: chapter/act placement, active-path
/// requirements and reset-group membership.
pub(super) fn check_quest_scope(quest: &Quest) -> Result<()> {
    match quest.category.as_str() {
        "campaign" => {
            let chapter_ok = quest
                .chapter
                .is_some_and(|chapter| (1..=16).contains(&chapter));
            let act_ok = quest.act.is_some_and(|act| (1..=4).contains(&act));
            if !chapter_ok || !act_ok {
                bail!(
                    "campaign quest `{}` chapter/act missing or out of range",
                    quest.id
                );
            }
        }
        _ => {
            if quest.chapter.is_some() || quest.act.is_some() {
                bail!("non-campaign quest `{}` must not set chapter/act", quest.id);
            }
        }
    }
    match quest.category.as_str() {
        "job" => {
            if quest.path.is_none() || !quest.requires_active_path {
                bail!("job `{}` must carry its path and require it", quest.id);
            }
        }
        "campaign" => {
            if quest.chapter.is_some_and(|chapter| chapter <= 12) && quest.path.is_some() {
                bail!(
                    "shared campaign quest `{}` (chapters 1-12) must not set a path",
                    quest.id
                );
            }
            if quest.chapter.is_some_and(|chapter| chapter >= 13)
                && (quest.path.is_none() || !quest.requires_active_path)
            {
                bail!(
                    "path-chapter campaign quest `{}` needs path + active-path flag",
                    quest.id
                );
            }
        }
        _ => {
            if quest.requires_active_path {
                bail!("quest `{}` must not require an active path", quest.id);
            }
        }
    }
    let expected_reset = match quest.category.as_str() {
        "weekly" | "job" => Some("weekly"),
        "daily" => Some("daily"),
        "armory" => Some("armory_rotation"),
        _ => None,
    };
    match (expected_reset, quest.reset_group.as_deref()) {
        (Some(expected), actual) if actual != Some(expected) => {
            bail!(
                "quest `{}` (category {}) must reset with group `{expected}`",
                quest.id,
                quest.category
            );
        }
        (None, Some(_)) => bail!("quest `{}` must not set a reset group", quest.id),
        _ => {}
    }
    Ok(())
}

pub(super) fn check_questline_milestone(quest: &Quest) -> Result<()> {
    if quest.contact_questline.is_some() && quest.milestone.is_some_and(|milestone| milestone > 5) {
        bail!("quest `{}` milestone out of range", quest.id);
    }
    if quest.milestone.is_some() && quest.contact_questline.is_none() {
        bail!(
            "quest `{}` has a milestone without a contact questline",
            quest.id
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::validate_quest_structure;
    use crate::content::quests::{Objective, q};

    fn objective(kind: &str) -> Objective {
        Objective {
            kind: kind.to_owned(),
            count: 1,
            min_value_cents: None,
            filters: None,
            difficulty_scale_micro: None,
            description: None,
        }
    }

    #[test]
    fn structure_enforces_category_scope_and_vocabulary() {
        let mut quest = q(
            "q-job",
            "job",
            "A Job",
            "Do the job.",
            "job_board",
            vec![objective("trade_count")],
            Vec::new(),
        );
        assert!(
            validate_quest_structure(&quest)
                .unwrap_err()
                .to_string()
                .contains("must carry its path and require it")
        );

        quest.path = Some("architect".to_owned());
        quest.requires_active_path = true;
        quest.reset_group = Some("weekly".to_owned());
        assert!(validate_quest_structure(&quest).is_ok());

        quest.giver = "mystery_person".to_owned();
        assert!(
            validate_quest_structure(&quest)
                .unwrap_err()
                .to_string()
                .contains("unknown giver")
        );

        let mut daily = q(
            "q-daily",
            "daily",
            "Daily",
            "Daily run.",
            "daily_board",
            vec![objective("trade_count")],
            Vec::new(),
        );
        daily.reset_group = Some("weekly".to_owned());
        assert!(
            validate_quest_structure(&daily)
                .unwrap_err()
                .to_string()
                .contains("must reset with group `daily`")
        );
    }
}
