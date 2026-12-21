//! Validation for `data/content/contacts.json`.

use std::collections::BTreeSet;

use anyhow::{Result, bail};

use crate::content::contacts::{Contact, Contacts};
use crate::content::{ContentEnvelope, PATHS};

use super::REQUIRED_CONTACTS;
use super::common::{check_envelope, check_text, is_hex_color, is_safe_id, unique_ids};

/// Contact service vocabulary (desks and partner surfaces).
pub(crate) const SERVICE_TYPES: [&str; 16] = [
    "liquidity_desk",
    "whale_desk",
    "quiet_desk",
    "collector_circle",
    "certification",
    "liquidation_desk",
    "liquidation_lots",
    "armory_desk",
    "exchange_partner",
    "wanted_board",
    "craft_studio",
    "capsule_circle",
    "vault_store",
    "intake_desk",
    "trend_contracts",
    "info_network",
];

/// Engine feature tags referenced by perks; the full vocabulary is documented
/// in docs/CONTENT.md and every tag must be implemented by Tasks 8–10.
pub(crate) const FEATURE_TAGS: [&str; 54] = [
    "valuation",
    "market_book",
    "otc_market",
    "otc_vault",
    "deal_feed",
    "watchlist",
    "promo_preview",
    "lot_reserve",
    "intake_overview",
    "intake_priority",
    "buyback_boost",
    "clearance_intel",
    "promo_reservation",
    "tradeup_calculator",
    "odds_overlay",
    "bulk_lots",
    "bulk_lot_alerts",
    "contract_watchlist",
    "pattern_guide",
    "collector_circle",
    "certification",
    "curator_offers",
    "wanted_ads",
    "trend_radar",
    "hype_alerts",
    "trend_contracts",
    "collab_quests",
    "featured_drops",
    "rumor_credibility",
    "calendar_leaks",
    "tomorrow_paper",
    "whispers",
    "deep_throat",
    "whale_watch",
    "float_map",
    "whale_desk",
    "syndicate_seat",
    "quiet_desk",
    "quiet_sourcing",
    "ghost_protocol",
    "liquidation_wire",
    "lot_previews",
    "liquidation_auctions",
    "receivers_circle",
    "armory_ev",
    "rotation_preview",
    "bulk_pass_desk",
    "terminal_overflow",
    "armory_futures",
    "craft_studio",
    "craft_commissions",
    "capsule_circle",
    "showcase_brokerage",
    "masterpiece",
];

/// Contact unlock condition kinds.
pub(crate) const UNLOCK_KINDS: [&str; 15] = [
    "profile_start",
    "campaign_chapter",
    "realized_profit_cents",
    "vault_purchase_count",
    "trade_up_count",
    "wanted_fulfill_count",
    "major_witnessed",
    "rumor_articles_read",
    "exchange_volume_cents",
    "net_worth_cents",
    "float_share_bps",
    "armory_pass_completed",
    "sticker_craft_4x",
    "capsule_open_count",
    "bankruptcy_witnessed",
];

/// Validates the contacts payload and returns the set of contact ids.
pub(crate) fn validate(envelope: &ContentEnvelope<Contacts>) -> Result<BTreeSet<String>> {
    check_envelope(envelope, "contacts.json")?;
    check_text(&envelope.payload.note, "contacts.note", 400)?;
    check_text(
        &envelope.payload.trust_ladder_note,
        "contacts.trust_ladder_note",
        400,
    )?;
    let contacts = &envelope.payload.contacts;
    let ids = unique_ids(
        contacts.iter().map(|contact| contact.id.as_str()),
        "contact",
    )?;
    for required in REQUIRED_CONTACTS {
        if !ids.contains(required) {
            bail!("missing required contact `{required}`");
        }
    }
    if ids.len() != REQUIRED_CONTACTS.len() {
        bail!(
            "expected exactly {} contacts, found {}",
            REQUIRED_CONTACTS.len(),
            ids.len()
        );
    }
    for contact in contacts {
        check_identity(contact)?;
        check_trust_and_perks(contact)?;
        check_unlock(contact)?;
    }
    Ok(ids)
}

fn check_identity(contact: &Contact) -> Result<()> {
    check_text(&contact.name, "contact name", 60)?;
    check_text(&contact.nickname, "contact nickname", 40)?;
    check_text(&contact.role, "contact role", 120)?;
    check_text(&contact.firm, "contact firm", 60)?;
    check_text(&contact.bio, "contact bio", 400)?;
    if !is_safe_id(&contact.id) {
        bail!("contact id `{}` is not safe", contact.id);
    }
    if contact.avatar.initials.chars().count() > 4 {
        bail!("contact `{}` avatar initials too long", contact.id);
    }
    if !is_hex_color(&contact.avatar.color) || !is_hex_color(&contact.avatar.accent) {
        bail!("contact `{}` avatar colors must be #rrggbb", contact.id);
    }
    check_text(&contact.voice.tone, "contact voice tone", 24)?;
    check_text(&contact.voice.greeting, "contact greeting", 160)?;
    for service in &contact.services {
        if !SERVICE_TYPES.contains(&service.as_str()) {
            bail!("contact `{}` has unknown service `{service}`", contact.id);
        }
    }
    for path in contact.patron_of.iter().chain(contact.ally_of.iter()) {
        if !PATHS.contains(&path.as_str()) {
            bail!("contact `{}` references unknown path `{path}`", contact.id);
        }
    }
    Ok(())
}

fn check_trust_and_perks(contact: &Contact) -> Result<()> {
    if contact.trust_levels.len() != 5 {
        bail!("contact `{}` must define five trust levels", contact.id);
    }
    let mut previous_xp = 0_u64;
    let trust_levels: Vec<u8> = contact
        .trust_levels
        .iter()
        .map(|level| level.level)
        .collect();
    if trust_levels != vec![1, 2, 3, 4, 5] {
        bail!(
            "contact `{}` trust levels must be exactly 1..=5 in order",
            contact.id
        );
    }
    for level in &contact.trust_levels {
        if level.xp_required < previous_xp {
            bail!("contact `{}` trust XP must not decrease", contact.id);
        }
        previous_xp = level.xp_required;
    }
    if contact.perks.len() != 5 {
        bail!("contact `{}` must define five perks", contact.id);
    }
    unique_ids(contact.perks.iter().map(|perk| perk.id.as_str()), "perk")?;
    let mut perk_levels = BTreeSet::new();
    for perk in &contact.perks {
        if !(1..=5).contains(&perk.level) {
            bail!("perk `{}` has invalid level", perk.id);
        }
        if !perk_levels.insert(perk.level) {
            bail!(
                "contact `{}` has duplicate perk level {}",
                contact.id,
                perk.level
            );
        }
        if !is_safe_id(&perk.id) {
            bail!("perk id `{}` is not safe", perk.id);
        }
        check_text(&perk.name, "perk name", 80)?;
        check_text(&perk.description, "perk description", 240)?;
        for tag in &perk.feature_tags {
            if !FEATURE_TAGS.contains(&tag.as_str()) {
                bail!("perk `{}` references unknown feature tag `{tag}`", perk.id);
            }
        }
        for key in perk.params.keys() {
            if !is_safe_id(key) {
                bail!("perk `{}` param key `{key}` is not safe", perk.id);
            }
        }
    }
    if perk_levels != BTreeSet::from([1, 2, 3, 4, 5]) {
        bail!(
            "contact `{}` perk levels must cover exactly 1..=5",
            contact.id
        );
    }
    Ok(())
}

fn check_unlock(contact: &Contact) -> Result<()> {
    if contact.unlock.conditions.is_empty() {
        bail!(
            "contact `{}` must define at least one unlock condition",
            contact.id
        );
    }
    for condition in &contact.unlock.conditions {
        if !UNLOCK_KINDS.contains(&condition.kind.as_str()) {
            bail!(
                "contact `{}` has unknown unlock condition `{}`",
                contact.id,
                condition.kind
            );
        }
        check_text(&condition.note, "unlock note", 200)?;
        match condition.kind.as_str() {
            "campaign_chapter" => {
                if !condition
                    .chapter
                    .is_some_and(|chapter| (1..=16).contains(&chapter))
                {
                    bail!(
                        "contact `{}` campaign_chapter condition needs chapter 1..=16",
                        contact.id
                    );
                }
            }
            "profile_start" => {}
            _ => {
                if condition.value.is_none_or(|value| value <= 0) {
                    bail!(
                        "contact `{}` stat unlock condition needs a positive value",
                        contact.id
                    );
                }
            }
        }
    }
    if !contact
        .unlock
        .conditions
        .iter()
        .any(|condition| condition.kind != "campaign_chapter")
    {
        bail!("contact `{}` has no reachable unlock condition", contact.id);
    }
    Ok(())
}
