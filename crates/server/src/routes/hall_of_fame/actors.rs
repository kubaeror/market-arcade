use std::collections::{BTreeMap, BTreeSet};

use engine::inventory::AppliedSticker;
use engine::vault::HOUSE_TRADE_DESK_ACTOR;
use engine::venues::contact_actor;
use engine::world::World;

use crate::dto::hall_of_fame::{HallOwner, HallTitle};
use crate::error::ApiError;
use crate::routes::pagination::QueryParamSource;

use super::{DEFAULT_LIMIT, MAX_LIMIT};

#[derive(Debug, Clone)]
pub(super) struct PublicActor {
    kind: &'static str,
    handle: String,
    profile_id: Option<String>,
    avatar_initials: Option<String>,
    avatar_color: Option<String>,
    archetype: Option<String>,
}

impl PublicActor {
    pub(super) fn to_owner(&self) -> HallOwner {
        HallOwner {
            kind: self.kind.to_string(),
            handle: self.handle.clone(),
            profile_id: self.profile_id.clone(),
            avatar_initials: self.avatar_initials.clone(),
            avatar_color: self.avatar_color.clone(),
            archetype: self.archetype.clone(),
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct CollectorAccum {
    pub(super) owned_instances: usize,
    pub(super) stack_units: u64,
    pub(super) distinct_skus: BTreeSet<String>,
    pub(super) owned_bases: BTreeSet<String>,
}

const LEGACY_VENUE_BOTS: [(&str, &str); 4] = [
    ("bot_collector", "Collector Fund Bot"),
    ("bot_flipper", "Flipper Bot"),
    ("bot_whale", "Whale Bot"),
    ("bot_sniper", "Sniper Bot"),
];

/// Collects the public owner allowlist: non-retired profiles, named bot firms,
/// public contacts, legacy partner bots and the Trade Desk showcase actor.
pub(super) fn public_actors(world: &World) -> BTreeMap<String, PublicActor> {
    let mut actors: BTreeMap<String, PublicActor> = BTreeMap::new();
    for profile in &world.profiles {
        if profile.retired {
            continue;
        }
        actors.insert(
            profile.id.clone(),
            PublicActor {
                kind: "profile",
                handle: profile.name.clone(),
                profile_id: Some(profile.id.clone()),
                avatar_initials: Some(profile.avatar.initials.clone()),
                avatar_color: Some(profile.avatar.color.clone()),
                archetype: None,
            },
        );
    }
    for firm in world.bots.bots.values() {
        let handle = firm.name.trim();
        if firm.actor_id.trim().is_empty() || handle.is_empty() {
            continue;
        }
        actors
            .entry(firm.actor_id.clone())
            .or_insert_with(|| PublicActor {
                kind: "bot",
                handle: handle.to_string(),
                profile_id: None,
                avatar_initials: (!firm.initials.trim().is_empty()).then(|| firm.initials.clone()),
                avatar_color: (!firm.avatar_color.trim().is_empty())
                    .then(|| firm.avatar_color.clone()),
                archetype: Some(firm.archetype.clone()),
            });
    }
    for former in world.bots.former_agents.values() {
        let handle = former.name.trim();
        if former.actor_id.trim().is_empty() || handle.is_empty() {
            continue;
        }
        actors
            .entry(former.actor_id.clone())
            .or_insert_with(|| PublicActor {
                kind: "bot",
                handle: handle.to_string(),
                profile_id: None,
                avatar_initials: (!former.initials.trim().is_empty())
                    .then(|| former.initials.clone()),
                avatar_color: (!former.avatar_color.trim().is_empty())
                    .then(|| former.avatar_color.clone()),
                archetype: Some(former.archetype.clone()),
            });
    }
    actors
        .entry(HOUSE_TRADE_DESK_ACTOR.to_string())
        .or_insert_with(|| PublicActor {
            kind: "venue",
            handle: "VAULT730 Trade Desk".to_string(),
            profile_id: None,
            avatar_initials: None,
            avatar_color: None,
            archetype: Some("trade_desk".to_string()),
        });
    if world.market_maker.seeded {
        let actor_id = world.market_maker.actor_id.clone();
        actors.entry(actor_id).or_insert_with(|| PublicActor {
            kind: "venue",
            handle: "Backed Market Maker".to_string(),
            profile_id: None,
            avatar_initials: None,
            avatar_color: None,
            archetype: Some("market_maker".to_string()),
        });
    }
    for contact in world.contacts.values() {
        actors.insert(
            contact_actor(contact.id),
            PublicActor {
                kind: "venue",
                handle: contact.name.clone(),
                profile_id: None,
                avatar_initials: (!contact.initials.trim().is_empty())
                    .then(|| contact.initials.clone()),
                avatar_color: (!contact.color.trim().is_empty()).then(|| contact.color.clone()),
                archetype: Some("contact".to_string()),
            },
        );
    }
    for (actor_id, handle) in LEGACY_VENUE_BOTS {
        actors
            .entry(actor_id.to_string())
            .or_insert_with(|| PublicActor {
                kind: "bot",
                handle: handle.to_string(),
                profile_id: None,
                avatar_initials: None,
                avatar_color: None,
                archetype: Some("venue_bot".to_string()),
            });
    }
    actors
}

pub(super) fn full_set_layout(stickers: &[&AppliedSticker], slots: usize) -> (bool, bool) {
    let four_sticker_combo = stickers.len() >= 4;
    let all_same = stickers.first().is_some_and(|first| {
        stickers
            .iter()
            .all(|sticker| sticker.sticker_sku == first.sticker_sku)
    });
    (
        four_sticker_combo,
        slots > 0 && stickers.len() >= slots && all_same,
    )
}

pub(super) fn collector_score(
    distinct_skus: usize,
    owned_instances: usize,
    completed: usize,
) -> i64 {
    let distinct = i64::try_from(distinct_skus).unwrap_or(i64::MAX);
    let instances = i64::try_from(owned_instances).unwrap_or(i64::MAX);
    let completed = i64::try_from(completed).unwrap_or(i64::MAX);
    distinct
        .saturating_add(instances)
        .saturating_add(completed.saturating_mul(10))
}

pub(super) fn parse_limit<Q: QueryParamSource + ?Sized>(query: &Q) -> Result<usize, ApiError> {
    let Some(raw) = query.query_param("limit") else {
        return Ok(DEFAULT_LIMIT);
    };
    let trimmed = raw.trim();
    let value = trimmed.parse::<usize>().map_err(|_| {
        ApiError::bad_request(
            "invalid_request",
            format!("limit must be an integer between 1 and {MAX_LIMIT}"),
        )
    })?;
    if value == 0 || value > MAX_LIMIT {
        return Err(ApiError::bad_request(
            "invalid_request",
            format!("limit must be an integer between 1 and {MAX_LIMIT}"),
        ));
    }
    Ok(value)
}

pub(super) fn profile_division(
    world: &World,
    profile_id: &str,
) -> (Option<String>, Option<String>) {
    let Some(division_id) = world
        .leagues
        .league
        .memberships
        .get(profile_id)
        .map(|membership| membership.division_id.clone())
    else {
        return (None, None);
    };
    let name = world
        .leagues
        .content
        .division_meta(&division_id)
        .map(|division| division.name.clone())
        .filter(|name| !name.is_empty())
        .or_else(|| Some(division_id.clone()));
    (Some(division_id), name)
}

pub(super) fn profile_titles(world: &World, title_ids: &[String]) -> Vec<HallTitle> {
    title_ids
        .iter()
        .map(|title_id| {
            world
                .progression
                .content
                .titles
                .iter()
                .find(|title| title.id == *title_id)
                .map_or_else(
                    || HallTitle {
                        id: title_id.clone(),
                        name: title_id.clone(),
                        kind: String::new(),
                    },
                    |title| HallTitle {
                        id: title.id.clone(),
                        name: title.name.clone(),
                        kind: title.kind.clone(),
                    },
                )
        })
        .collect()
}
