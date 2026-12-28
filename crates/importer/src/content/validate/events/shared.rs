//! Shared event-validation vocabularies and text/channel/param helpers.

use anyhow::{Result, bail};

use super::super::common::{check_text, is_safe_id};

pub(super) const CHANNELS: [&str; 6] = [
    "supply",
    "demand",
    "attention",
    "capital",
    "volatility",
    "info",
];
pub(super) const WIRE_TRIGGERS: [&str; 10] = [
    "container_open",
    "container_open_batch",
    "armory_pass",
    "armory_redeem",
    "armory_rotation",
    "lot_sold",
    "big_print",
    "market_comment",
    "firm_bankrupt",
    "record_break",
];
pub(super) const HEADLINE_SECTIONS: [&str; 6] = [
    "movers",
    "whale_watch",
    "calendar",
    "rumor_mill",
    "in_the_vault",
    "market_pulse",
];
pub(super) const RUMOR_TOPICS: [&str; 6] = [
    "new_collection",
    "case_discontinued",
    "balance_change",
    "armory_rotation",
    "price_target",
    "whale_move",
];
pub(super) const CREDIBILITY_TIERS: [&str; 4] = ["unverified", "low", "medium", "high"];
pub(super) const TITLE_KINDS: [&str; 7] = [
    "achievement",
    "path_title",
    "campaign",
    "league",
    "legacy",
    "award",
    "certificate",
];
pub(super) const RESOLVE_KINDS: [&str; 10] = [
    "category_intake_state",
    "reference_price_above",
    "market_mid_above",
    "event_resolved",
    "league_rank_top",
    "armory_rotation_contains",
    "intake_reopen_before",
    "profile_upper_half",
    "regime_equals",
    "market_event_outcome",
];
pub(super) fn check_event_text(name: &str, description: &str, label: &str) -> Result<()> {
    check_text(name, &format!("{label} name"), 80)?;
    check_text(description, &format!("{label} description"), 320)
}

pub(super) fn check_channels(channels: &[String], label: &str) -> Result<()> {
    for channel in channels {
        if !CHANNELS.contains(&channel.as_str()) {
            bail!("{label} has unknown channel `{channel}`");
        }
    }
    Ok(())
}

pub(super) fn check_param_keys(
    params: &std::collections::BTreeMap<String, crate::content::Param>,
    owner: &str,
) -> Result<()> {
    for key in params.keys() {
        if !is_safe_id(key) {
            bail!("`{owner}` param key `{key}` is not a safe id");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{check_channels, check_event_text, check_param_keys};
    use crate::content::Param;
    use std::collections::BTreeMap;

    #[test]
    fn channels_and_param_keys_use_declared_vocabularies() {
        assert!(check_channels(&["supply".to_owned(), "info".to_owned()], "flash event").is_ok());
        assert!(
            check_channels(&["telepathy".to_owned()], "flash event")
                .unwrap_err()
                .to_string()
                .contains("flash event has unknown channel `telepathy`")
        );

        let mut params = BTreeMap::new();
        params.insert("rise_bps".to_owned(), Param::int(500));
        assert!(check_param_keys(&params, "event-1").is_ok());
        params.insert("Bad Key".to_owned(), Param::int(1));
        assert!(
            check_param_keys(&params, "event-1")
                .unwrap_err()
                .to_string()
                .contains("param key `Bad Key` is not a safe id")
        );
    }

    #[test]
    fn event_text_checks_name_and_description_hygiene() {
        assert!(check_event_text("Supply Shock", "A short squeeze.", "world event").is_ok());
        assert!(
            check_event_text("", "A short squeeze.", "world event")
                .unwrap_err()
                .to_string()
                .contains("world event name must not be empty")
        );
        assert!(
            check_event_text("Supply Shock", "<b>HTML</b>", "world event")
                .unwrap_err()
                .to_string()
                .contains("world event description must not contain HTML")
        );
    }
}
