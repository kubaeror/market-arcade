use super::super::resolve::resolve_partner;
use super::super::types::{PARTNER_PAGE_DEFAULT_LIMIT, PARTNER_PAGE_MAX_LIMIT, PartnerPage};
use super::descriptors::{partner_candidates, partner_info};

/// Deterministic bounded partner page with optional case-insensitive search
/// and exclusive id cursor (stable id tie-break).
#[must_use]
pub fn list_partners_page(
    world: &crate::world::World,
    viewer: Option<&str>,
    query: Option<&str>,
    limit: Option<usize>,
    cursor: Option<&str>,
) -> PartnerPage {
    let limit = limit
        .unwrap_or(PARTNER_PAGE_DEFAULT_LIMIT)
        .clamp(1, PARTNER_PAGE_MAX_LIMIT);
    let needle = query
        .map(|value| value.trim().to_ascii_lowercase())
        .filter(|value| !value.is_empty());
    let cursor = cursor.map(str::trim).filter(|value| !value.is_empty());
    let filtered: Vec<String> = partner_candidates(world, viewer)
        .into_iter()
        .filter(|(_, haystack)| {
            needle
                .as_deref()
                .is_none_or(|needle| haystack.to_ascii_lowercase().contains(needle))
        })
        .map(|(id, _)| id)
        .collect();
    let total = filtered.len();
    let remaining: Vec<String> = match cursor {
        Some(cursor) => {
            if let Some(position) = filtered.iter().position(|id| id == cursor) {
                filtered.into_iter().skip(position + 1).collect()
            } else {
                filtered
                    .into_iter()
                    .filter(|id| id.as_str() > cursor)
                    .collect()
            }
        }
        None => filtered,
    };
    let has_more = remaining.len() > limit;
    let page_ids: Vec<String> = remaining.into_iter().take(limit).collect();
    let next_cursor = if has_more {
        page_ids.last().cloned()
    } else {
        None
    };
    let items = page_ids
        .into_iter()
        .filter_map(|id| resolve_partner(world, &id, viewer).ok())
        .filter(|partner| partner.unlocked || partner.contact.is_some())
        .map(|partner| partner_info(world, partner, viewer))
        .collect();
    PartnerPage {
        items,
        total,
        limit,
        next_cursor,
    }
}
