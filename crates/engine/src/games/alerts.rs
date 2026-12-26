//! Aggregated private game alerts for watchlist and Wanted Board matches.
//!
//! Alerts are notification-only, bounded, deduplicated and read-only with
//! respect to the watchlist, Wanted ads and Market orders.

use std::collections::BTreeSet;

use crate::games::prizes::OutcomeKind;
use crate::wanted::{WantedStatus, instance_matches_criteria, sku_matches_criteria};
use crate::world::World;

/// Bounded notification message character budget.
const GAME_ALERT_MESSAGE_MAX_CHARS: usize = 256;
/// Maximum listed detail entries per aggregated alert.
const GAME_ALERT_MAX_LISTED: usize = 5;

/// One freshly minted player-owned game outcome candidate for alerting.
pub(crate) struct GamePrizeAlert {
    /// Delivered inventory kind.
    pub kind: OutcomeKind,
    /// Minted instance or stack id.
    pub item_id: String,
    /// Exact delivered SKU.
    pub sku: String,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct VerifiedOutcome {
    kind: OutcomeKind,
    item_id: String,
    sku: String,
}

struct WantedDetail {
    title: String,
    name: String,
}

fn verify_outcome(
    world: &World,
    profile_id: &str,
    outcome: &GamePrizeAlert,
) -> Option<VerifiedOutcome> {
    match outcome.kind {
        OutcomeKind::Instance => {
            let instance = world.inventory.instances.get(&outcome.item_id)?;
            if instance.owner_id != profile_id || instance.sku != outcome.sku {
                return None;
            }
            Some(VerifiedOutcome {
                kind: OutcomeKind::Instance,
                item_id: instance.id.clone(),
                sku: outcome.sku.clone(),
            })
        }
        OutcomeKind::Stack => {
            let stack = world.inventory.stacks.get(&outcome.item_id)?;
            if stack.owner_id != profile_id || stack.sku != outcome.sku {
                return None;
            }
            Some(VerifiedOutcome {
                kind: OutcomeKind::Stack,
                item_id: stack.id.clone(),
                sku: outcome.sku.clone(),
            })
        }
    }
}

/// Builds a bounded message with `prefix`, up to the supplied detail rows,
/// separator and an accurate `(+N more)` suffix for omitted matches.
fn bounded_alert_message(
    prefix: &str,
    details: &[String],
    total: usize,
    separator: &str,
) -> String {
    let max_chars = GAME_ALERT_MESSAGE_MAX_CHARS;
    let prefix_chars = prefix.chars().count();
    let mut body = String::new();
    let mut included = 0_usize;
    for detail in details.iter().take(GAME_ALERT_MAX_LISTED) {
        let sep = if included == 0 { "" } else { separator };
        let candidate_len = body.chars().count() + sep.chars().count() + detail.chars().count();
        let next_included = included + 1;
        let remaining = total.saturating_sub(next_included);
        let suffix_len = if remaining > 0 {
            format!(" (+{remaining} more)").chars().count()
        } else {
            0
        };
        if prefix_chars + candidate_len + suffix_len > max_chars {
            break;
        }
        body.push_str(sep);
        body.push_str(detail);
        included = next_included;
        if included >= GAME_ALERT_MAX_LISTED {
            break;
        }
    }
    let remaining = total.saturating_sub(included);
    let suffix = if remaining > 0 {
        format!(" (+{remaining} more)")
    } else {
        String::new()
    };
    let mut message = format!("{prefix}{body}{suffix}");
    if message.chars().count() > max_chars {
        message = message.chars().take(max_chars).collect();
    }
    message
}

/// Emits at most one private `game_watchlist_match` and one private
/// `game_wanted_match` summary notification for one player mutation.
///
/// `outcomes` must contain only fresh outcomes delivered to the player by the
/// caller's settlement; items not owned by `profile_id` (bot-owned/traded) are
/// ignored. No ads, watchlist entries, orders or journals are mutated.
#[allow(clippy::too_many_lines)]
pub(crate) fn emit_game_alerts(
    world: &mut World,
    profile_id: &str,
    outcomes: &[GamePrizeAlert],
    now_ms: i64,
) {
    if outcomes.is_empty() {
        return;
    }
    let Some(profile) = world.profile(profile_id) else {
        return;
    };
    if profile.retired {
        return;
    }
    let watchlist = profile.watchlist.clone();
    let world_time_ms = world.world_time_ms;

    let mut verified: Vec<VerifiedOutcome> = Vec::new();
    let mut seen_outcomes: BTreeSet<VerifiedOutcome> = BTreeSet::new();
    for outcome in outcomes {
        let Some(verified_outcome) = verify_outcome(world, profile_id, outcome) else {
            continue;
        };
        if seen_outcomes.insert(verified_outcome.clone()) {
            verified.push(verified_outcome);
        }
    }
    if verified.is_empty() {
        return;
    }

    // Watchlist: exact SKU match across unique fresh outcomes, grouped by
    // catalog display name with counts instead of raw ids.
    let mut watched_entries: Vec<(String, usize)> = Vec::new();
    for outcome in &verified {
        if watchlist.contains(&outcome.sku) {
            let name = world.player_item_name(&outcome.sku);
            if let Some(entry) = watched_entries
                .iter_mut()
                .find(|(existing, _)| *existing == name)
            {
                entry.1 = entry.1.saturating_add(1);
            } else {
                watched_entries.push((name, 1));
            }
        }
    }
    if !watched_entries.is_empty() {
        let total = watched_entries.len();
        let details: Vec<String> = watched_entries
            .iter()
            .map(|(name, count)| {
                if *count > 1 {
                    format!("{name} x{count}")
                } else {
                    name.clone()
                }
            })
            .collect();
        let message = bounded_alert_message("", &details, total, "; ");
        if let Some(profile) = world.profile_mut(profile_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "game_watchlist_match",
                "Watchlist match",
                &message,
            );
        }
    }

    // Wanted Board: only Open, unexpired ads evaluated at game world_time_ms.
    let mut wanted_count = 0_usize;
    let mut wanted_ad_ids: BTreeSet<String> = BTreeSet::new();
    let mut wanted_details: Vec<WantedDetail> = Vec::new();
    let mut wanted_seen: BTreeSet<(VerifiedOutcome, String)> = BTreeSet::new();
    for ad in world.wanted.ads.values() {
        if ad.status != WantedStatus::Open || ad.expires_at_ms <= world_time_ms {
            continue;
        }
        for outcome in &verified {
            let matched = match outcome.kind {
                OutcomeKind::Instance => world
                    .inventory
                    .instances
                    .get(&outcome.item_id)
                    .is_some_and(|instance| {
                        instance.owner_id == profile_id
                            && instance_matches_criteria(world, instance, &ad.criteria)
                    }),
                OutcomeKind::Stack => {
                    world
                        .inventory
                        .stacks
                        .get(&outcome.item_id)
                        .is_some_and(|stack| stack.owner_id == profile_id)
                        && sku_matches_criteria(world, &outcome.sku, &ad.criteria)
                }
            };
            if !matched {
                continue;
            }
            if wanted_seen.insert((outcome.clone(), ad.id.clone())) {
                wanted_count = wanted_count.saturating_add(1);
                wanted_ad_ids.insert(ad.id.clone());
                if wanted_details.len() < GAME_ALERT_MAX_LISTED {
                    wanted_details.push(WantedDetail {
                        title: ad.title.clone(),
                        name: world.player_item_name(&outcome.sku),
                    });
                }
            }
        }
    }
    if wanted_count > 0 {
        let matched_ad_count = wanted_ad_ids.len();
        let prefix = format!(
            "{wanted_count} match{} across {matched_ad_count} ad{}: ",
            if wanted_count == 1 { "" } else { "es" },
            if matched_ad_count == 1 { "" } else { "s" }
        );
        let details: Vec<String> = wanted_details
            .iter()
            .map(|detail| {
                let title = if detail.title.trim().is_empty() {
                    "(untitled)"
                } else {
                    detail.title.as_str()
                };
                format!("{title}: {}", detail.name)
            })
            .collect();
        let message = bounded_alert_message(&prefix, &details, wanted_count, "; ");
        if let Some(profile) = world.profile_mut(profile_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "game_wanted_match",
                "Wanted match",
                &message,
            );
        }
    }
}
