//! Validation for T57 tournament/regulatory/narrative event-market templates.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::Param;
use crate::content::config::Config;
use crate::content::events::{Events, MarketEventTemplate};
use crate::model::Catalog;

use super::super::common::{is_safe_id, unique_ids};
use super::shared::{check_channels, check_event_text, check_param_keys};

#[allow(clippy::too_many_lines)]
pub(super) fn check_market_events(
    catalog: &Catalog,
    events: &Events,
    config: &Config,
) -> Result<()> {
    let cfg = &config.simulation.market_events;
    let families: [(&str, &[MarketEventTemplate]); 3] = [
        ("tournament", &events.tournament_events),
        ("regulatory", &events.regulatory_events),
        ("narrative", &events.narrative_events),
    ];
    let mut all_ids = BTreeSet::new();
    let mut outcome_kinds = BTreeSet::new();
    for (family, templates) in families {
        if templates.is_empty() {
            bail!("missing {family} event-market templates");
        }
        unique_ids(
            templates.iter().map(|template| template.id.as_str()),
            "event-market template",
        )?;
        for template in templates {
            if !all_ids.insert(template.id.clone()) {
                bail!("duplicate event-market template id `{}`", template.id);
            }
            if !is_safe_id(&template.id) {
                bail!("event-market template id `{}` is not safe", template.id);
            }
            check_event_text(
                &template.name,
                &template.description,
                "event-market template",
            )?;
            if !(1..=60).contains(&template.duration_days) {
                bail!(
                    "event-market template `{}` duration_days must be within 1..=60",
                    template.id
                );
            }
            if !(1..=10_000).contains(&template.weight_bps) {
                bail!(
                    "event-market template `{}` weight_bps must be within 1..=10000",
                    template.id
                );
            }
            check_channels(&template.channels, "event-market template")?;
            if !is_safe_id(&template.outcome_event_kind) || template.outcome_event_kind.is_empty() {
                bail!(
                    "event-market template `{}` outcome_event_kind is not a safe id",
                    template.id
                );
            }
            if !outcome_kinds.insert(template.outcome_event_kind.clone()) {
                bail!(
                    "event-market template `{}` reuses outcome_event_kind `{}`",
                    template.id,
                    template.outcome_event_kind
                );
            }
            let Some(prediction) = events
                .predictions
                .iter()
                .find(|prediction| prediction.id == template.linked_prediction_template)
            else {
                bail!(
                    "event-market template `{}` links missing prediction template `{}`",
                    template.id,
                    template.linked_prediction_template
                );
            };
            if prediction.resolve_kind != "market_event_outcome" {
                bail!(
                    "event-market template `{}` linked prediction `{}` must use resolver `market_event_outcome`",
                    template.id,
                    template.linked_prediction_template
                );
            }
            let param_ok = match prediction.resolve_params.get("event_kind") {
                Some(Param::Text(value)) => value == family,
                _ => false,
            };
            if !param_ok {
                bail!(
                    "event-market template `{}` linked prediction `{}` resolve_params.event_kind must be `{family}`",
                    template.id,
                    template.linked_prediction_template
                );
            }
            if template.target_categories.is_empty() {
                bail!(
                    "event-market template `{}` needs at least one target category",
                    template.id
                );
            }
            for category in &template.target_categories {
                if !catalog.categories.iter().any(|item| item.id == *category) {
                    bail!(
                        "event-market template `{}` references unknown category `{category}`",
                        template.id
                    );
                }
            }
            if template.demand_shock_bps.unsigned_abs() > cfg.max_demand_shock_bps {
                bail!(
                    "event-market template `{}` demand_shock_bps exceeds simulation.market_events.max_demand_shock_bps",
                    template.id
                );
            }
            if template.supply_shock_bps.unsigned_abs() > cfg.max_supply_shock_bps {
                bail!(
                    "event-market template `{}` supply_shock_bps exceeds simulation.market_events.max_supply_shock_bps",
                    template.id
                );
            }
            if template.attention_bps < 0
                || u64::try_from(template.attention_bps).unwrap_or(u64::MAX) > cfg.max_attention_bps
            {
                bail!(
                    "event-market template `{}` attention_bps exceeds simulation.market_events.max_attention_bps",
                    template.id
                );
            }
            if !(1..=9_999).contains(&template.outcome_yes_weight_bps) {
                bail!(
                    "event-market template `{}` outcome_yes_weight_bps must be within 1..=9999",
                    template.id
                );
            }
            check_param_keys(&template.params, &template.id)?;
        }
    }
    Ok(())
}
