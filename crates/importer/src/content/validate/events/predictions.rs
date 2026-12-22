//! Prediction template shape and resolver validation.

use anyhow::{Result, bail};

use crate::content::events::Events;

use super::super::common::check_text;
use super::shared::{RESOLVE_KINDS, check_param_keys};

pub(super) fn check_predictions(events: &Events) -> Result<()> {
    for template in &events.predictions {
        if !RESOLVE_KINDS.contains(&template.resolve_kind.as_str()) {
            bail!(
                "prediction template `{}` has unknown resolver `{}`",
                template.id,
                template.resolve_kind
            );
        }
        check_text(&template.question_template, "prediction question", 240)?;
        check_text(&template.rules, "prediction rules", 240)?;
        if template.close_before_resolve_ms == 0 {
            bail!(
                "prediction template `{}` close_before_resolve_ms must be positive",
                template.id
            );
        }
        if template.duration_range_days.len() != 2
            || template.duration_range_days[0] == 0
            || template.duration_range_days[0] > template.duration_range_days[1]
            || template.duration_range_days[1] > 7
        {
            bail!(
                "prediction template `{}` duration_range_days must be [min, max] within 1..=7",
                template.id
            );
        }
        let min_window_ms = u64::from(template.duration_range_days[0]) * 86_400_000;
        if template.close_before_resolve_ms >= min_window_ms {
            bail!(
                "prediction template `{}` close_before_resolve_ms must be shorter than the minimum window",
                template.id
            );
        }
        check_param_keys(&template.resolve_params, &template.id)?;
    }
    Ok(())
}
