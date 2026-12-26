//! Manual quest reward application: cash ledger external inflows, XP, trust,
//! titles, Armory credits and contact unlocks.

use serde::{Deserialize, Serialize};

use domain::content::RewardDef;
use domain::enums::Wallet;

use super::super::contacts;
pub use super::loot::mint_loot;
use super::loot::{cash_multiplier, fnv1a};

/// Maps a quest category / reset group to the Armory XP event type used by
/// `config.armory.xp_event_caps_per_day`.
#[must_use]
pub fn xp_event_type_for_category(category: &str, reset_group: Option<&str>) -> &'static str {
    match category {
        "daily" | "job" | "legacy" => "contract",
        _ if reset_group == Some("daily") => "contract",
        _ => "quest",
    }
}
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::mib::MibSignal;
use crate::world::World;

/// One cash grant in a reward summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CashGrant {
    /// Wallet credited.
    pub wallet: String,
    /// Base amount from content.
    pub base_cents: i64,
    /// Scaled amount credited (difficulty multiplier applied).
    pub amount_cents: i64,
}

/// One trust grant in a reward summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrustGrant {
    /// Contact id.
    pub contact: String,
    /// Trust XP granted.
    pub amount: u64,
    /// Trust level before/after.
    pub old_level: u8,
    /// Trust level after.
    pub new_level: u8,
}

/// One loot item minted by a reward.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LootGrant {
    /// Minted SKU.
    pub sku: String,
    /// Quantity minted.
    pub qty: u64,
    /// Minted instance id when unique.
    #[serde(default)]
    pub instance_id: Option<String>,
    /// Minted stack id when stackable.
    #[serde(default)]
    pub stack_id: Option<String>,
    /// Cost basis assigned (= FVM at receipt per §5.6).
    pub cost_basis_cents: i64,
    /// Reward lock expiry in game time.
    pub unlock_at_ms: i64,
}

/// Summary of all rewards granted by a claim or choice effect.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RewardSummary {
    /// Cash grants.
    pub cash: Vec<CashGrant>,
    /// XP granted to the profile (and active Armory passes).
    pub xp: u64,
    /// Trust XP grants.
    pub trust: Vec<TrustGrant>,
    /// Armory credits granted.
    pub armory_credits: u64,
    /// Titles granted.
    pub titles: Vec<String>,
    /// Contacts unlocked.
    pub unlocked_contacts: Vec<String>,
    /// Loot minted.
    pub loot: Vec<LootGrant>,
}

/// Applies a single reward definition and folds it into `summary`.
///
/// # Errors
///
/// Returns structured wallet/contact/inventory errors.
#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
pub fn apply_reward(
    world: &mut World,
    profile_id: &str,
    source_id: &str,
    reward: &RewardDef,
    index: usize,
    xp_event_type: &str,
    now_ms: i64,
    summary: &mut RewardSummary,
) -> Result<(), WorldError> {
    match reward.kind.as_str() {
        "cash" => {
            let wallet_key = reward.wallet.as_deref().unwrap_or("market");
            let wallet = Wallet::parse(wallet_key)?;
            let base = reward.amount_cents.unwrap_or(0).max(1);
            let scaled =
                crate::valuation::mul_div_sat(base, cash_multiplier(world, profile_id), 1_000_000)
                    .max(1);
            let balance_after = {
                let profile = world
                    .profile_mut(profile_id)
                    .ok_or(WorldError::ProfileNotFound)?;
                let slot = profile.balances.get_mut(wallet);
                *slot = slot.saturating_add(scaled);
                profile.external_inflow_cents =
                    profile.external_inflow_cents.saturating_add(scaled);
                *slot
            };
            world.push_ledger(
                profile_id,
                wallet,
                scaled,
                balance_after,
                LedgerKind::QuestCashReward,
                Some(source_id.to_string()),
                "Quest cash reward",
                now_ms,
            );
            crate::progression::emit_progression_signal(
                world,
                MibSignal::CapitalFlow {
                    profile_id: Some(profile_id.to_string()),
                    wallet,
                    amount_cents: scaled,
                    direction: "inflow".to_string(),
                    source: "quest_reward".to_string(),
                },
            );
            crate::progression::emit_progression_signal(
                world,
                MibSignal::ExternalFlow {
                    profile_id: Some(profile_id.to_string()),
                    sku: None,
                    amount_cents: scaled,
                    delta_bps: 0,
                    source: "quest_reward".to_string(),
                },
            );
            summary.cash.push(CashGrant {
                wallet: wallet_key.to_string(),
                base_cents: base,
                amount_cents: scaled,
            });
        }
        "xp" => {
            let amount = reward.xp.unwrap_or(0);
            if amount > 0 {
                crate::progression::armory::earn_profile_xp(
                    world,
                    profile_id,
                    xp_event_type,
                    amount,
                    now_ms,
                );
                summary.xp = summary.xp.saturating_add(amount);
            }
        }
        "trust" => {
            let Some(contact_raw) = reward.contact.as_deref() else {
                return Ok(());
            };
            let contact = domain::enums::ContactId::parse(contact_raw)?;
            let amount = reward.trust_amount.unwrap_or(0);
            let (old_level, new_level) =
                contacts::apply_reward_trust(world, profile_id, contact, amount, source_id, now_ms);
            summary.trust.push(TrustGrant {
                contact: contact_raw.to_string(),
                amount,
                old_level,
                new_level,
            });
        }
        "loot" => {
            if let Some(spec) = reward.loot.as_ref() {
                let salt = fnv1a(format!("{profile_id}|{source_id}|{index}").as_bytes());
                let grant = mint_loot(
                    world,
                    profile_id,
                    spec,
                    "quest_loot",
                    salt,
                    "quest_reward",
                    now_ms,
                )?;
                summary.loot.push(grant);
            }
        }
        "armory_credits" => {
            let amount = reward.credits.unwrap_or(0);
            if amount > 0 {
                crate::progression::armory::grant_armory_credits(
                    world,
                    profile_id,
                    amount,
                    "quest_reward",
                    now_ms,
                );
                summary.armory_credits = summary.armory_credits.saturating_add(amount);
            }
        }
        "title" => {
            if let Some(title_id) = reward.title_id.as_deref()
                && grant_title(world, profile_id, title_id, now_ms)
            {
                summary.titles.push(title_id.to_string());
            }
        }
        "unlock_contact" => {
            if let Some(contact_raw) = reward.contact.as_deref() {
                let contact = domain::enums::ContactId::parse(contact_raw)?;
                if contacts::unlock_contact(world, profile_id, contact, "quest_reward", now_ms) {
                    summary.unlocked_contacts.push(contact_raw.to_string());
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// Grants a title id (idempotent). Returns `true` when newly granted.
pub fn grant_title(world: &mut World, profile_id: &str, title_id: &str, now_ms: i64) -> bool {
    if !world.progression.content.has_title(title_id) {
        return false;
    }
    let already = world
        .profile(profile_id)
        .is_some_and(|profile| profile.titles.iter().any(|title| title == title_id));
    if already {
        return false;
    }
    let name = world
        .progression
        .content
        .titles
        .iter()
        .find(|title| title.id == title_id)
        .map_or_else(|| title_id.to_string(), |title| title.name.clone());
    let world_time_ms = world.world_time_ms;
    if let Some(profile) = world.profile_mut(profile_id) {
        profile.titles.push(title_id.to_string());
        profile.achievements.insert(title_id.to_string());
        profile.push_journal(
            now_ms,
            world_time_ms,
            "title_awarded",
            &format!("Title awarded: {name}"),
        );
        profile.push_notification(
            now_ms,
            world_time_ms,
            "title_awarded",
            "Title awarded",
            &format!("You earned the title {name}."),
        );
    }
    if let Some(state) = world.player_progression_mut(profile_id) {
        state.push_story(
            now_ms,
            world_time_ms,
            "title",
            None,
            None,
            None,
            Some(title_id),
            &format!("Title earned: {name}"),
        );
    }
    crate::progression::emit_progression_signal(
        world,
        MibSignal::ReputationSignal {
            profile_id: Some(profile_id.to_string()),
            delta: 2,
            reason: format!("title_awarded:{title_id}"),
            source: "progression".to_string(),
        },
    );
    crate::progression::emit_progression_signal(
        world,
        MibSignal::AttentionSignal {
            sku: None,
            score_bps: 4_000,
            reason: format!("title_awarded_{title_id}"),
            related_id: Some(profile_id.to_string()),
        },
    );
    true
}

/// Applies all rewards of a quest in order and notifies the profile.
///
/// # Errors
///
/// Returns the first structured reward application error.
pub fn apply_rewards(
    world: &mut World,
    profile_id: &str,
    quest_id: &str,
    rewards: &[RewardDef],
    xp_event_type: &str,
    now_ms: i64,
) -> Result<RewardSummary, WorldError> {
    let mut summary = RewardSummary::default();
    for (index, reward) in rewards.iter().enumerate() {
        apply_reward(
            world,
            profile_id,
            quest_id,
            reward,
            index,
            xp_event_type,
            now_ms,
            &mut summary,
        )?;
    }
    let world_time_ms = world.world_time_ms;
    if let Some(profile) = world.profile_mut(profile_id) {
        let mut parts = Vec::new();
        if !summary.cash.is_empty() {
            let total: i64 = summary.cash.iter().map(|grant| grant.amount_cents).sum();
            parts.push(format!("cash {}", domain::format_usd_cents(total)));
        }
        if summary.xp > 0 {
            parts.push(format!("{} XP", summary.xp));
        }
        if summary.armory_credits > 0 {
            parts.push(format!("{} Armory credits", summary.armory_credits));
        }
        if !summary.loot.is_empty() {
            parts.push(format!("{} item reward(s)", summary.loot.len()));
        }
        if !summary.titles.is_empty() {
            parts.push(format!("{} title(s)", summary.titles.len()));
        }
        if !summary.unlocked_contacts.is_empty() {
            parts.push(format!("{} contact(s)", summary.unlocked_contacts.len()));
        }
        let text = if parts.is_empty() {
            "Quest rewards claimed".to_string()
        } else {
            format!("Quest rewards claimed: {}", parts.join(", "))
        };
        profile.push_journal(now_ms, world_time_ms, "quest_claimed", &text);
        profile.push_notification(
            now_ms,
            world_time_ms,
            "quest_claimed",
            "Rewards claimed",
            &text,
        );
    }
    let _ = world.refresh_profile_inventory_fvm(profile_id);
    Ok(summary)
}
