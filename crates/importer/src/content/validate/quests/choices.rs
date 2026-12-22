//! Quest branching choice validation.

use anyhow::{Result, bail};

use crate::content::CHOICE_EFFECT_KINDS;
use crate::content::quests::Quest;

use super::super::common::{MAX_JOURNAL_LEN, check_text};
use super::rewards::validate_reward_shape;

pub(super) fn check_choices(quest: &Quest) -> Result<()> {
    for choice in &quest.choices {
        check_text(&choice.prompt, "choice prompt", 240)?;
        check_text(&choice.journal, "choice journal", MAX_JOURNAL_LEN)?;
        for effect in &choice.effects {
            if !CHOICE_EFFECT_KINDS.contains(&effect.kind.as_str()) {
                bail!("quest `{}` choice has unknown effect kind", quest.id);
            }
            match effect.kind.as_str() {
                "trust" => {
                    if effect.contact.is_none() || effect.delta.is_none() || effect.delta == Some(0)
                    {
                        bail!(
                            "quest `{}` trust effect needs contact and nonzero delta",
                            quest.id
                        );
                    }
                }
                "set_flag" => {
                    if effect.flag.is_none() {
                        bail!("quest `{}` set_flag effect needs a flag", quest.id);
                    }
                }
                "reward" => {
                    let reward = effect.reward.as_ref().ok_or_else(|| {
                        anyhow::anyhow!("quest `{}` reward effect needs a reward", quest.id)
                    })?;
                    validate_reward_shape(reward, &quest.id)?;
                }
                _ => {}
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::check_choices;
    use crate::content::quests::{Choice, ChoiceEffect, Reward, q};

    fn choice(effect: ChoiceEffect) -> Choice {
        Choice {
            id: "choice-1".to_owned(),
            prompt: "Pick one.".to_owned(),
            effects: vec![effect],
            journal: "Picked.".to_owned(),
        }
    }

    #[test]
    fn choices_check_effect_kinds_and_required_fields() {
        let mut quest = q(
            "q1",
            "daily",
            "Title",
            "Description",
            "daily_board",
            Vec::new(),
            Vec::new(),
        );
        quest.choices = vec![choice(ChoiceEffect {
            kind: "trust".to_owned(),
            contact: None,
            delta: Some(1),
            flag: None,
            reward: None,
        })];
        assert!(
            check_choices(&quest)
                .unwrap_err()
                .to_string()
                .contains("trust effect needs contact")
        );

        quest.choices = vec![choice(ChoiceEffect {
            kind: "reward".to_owned(),
            contact: None,
            delta: None,
            flag: None,
            reward: Some(Reward {
                kind: "xp".to_owned(),
                wallet: None,
                amount_cents: None,
                xp: Some(25),
                trust_amount: None,
                contact: None,
                loot: None,
                title_id: None,
                credits: None,
            }),
        })];
        assert!(check_choices(&quest).is_ok());
    }
}
