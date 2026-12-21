//! Profile lifecycle, starting state and append-only ledger helpers.

use std::collections::{BTreeMap, BTreeSet};

use domain::enums::{Difficulty, Wallet};
use domain::money::Money;

use crate::contacts::initial_trust_state;
use crate::error::WorldError;
use crate::ledger::{LedgerEntry, LedgerKind, MAX_LEDGER_ENTRIES};
use crate::profile::{Avatar, Balances, Locker, Profile};

use super::World;

impl World {
    /// Creates a new profile with starting balances and initial state.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::InvalidName`], [`WorldError::InvalidAvatar`],
    /// [`WorldError::ProfileLimit`], [`WorldError::InvalidDifficulty`] or an
    /// arithmetic/ledger error.
    #[allow(clippy::too_many_lines)]
    pub fn create_profile(
        &mut self,
        name: &str,
        difficulty: Difficulty,
        avatar: Option<Avatar>,
        now_ms: i64,
    ) -> Result<Profile, WorldError> {
        let name = Profile::validate_name(name)?;
        let folded = name.to_lowercase();
        if self
            .profiles
            .iter()
            .any(|profile| !profile.retired && profile.name.to_lowercase() == folded)
        {
            return Err(WorldError::NameTaken(name));
        }
        if self.active_profile_count() >= self.rules.max_profiles {
            return Err(WorldError::ProfileLimit(self.rules.max_profiles));
        }
        let anchors = self
            .rules
            .difficulties
            .get(difficulty.as_str())
            .cloned()
            .ok_or_else(|| WorldError::InvalidDifficulty(difficulty.as_str().to_string()))?;
        let avatar = match avatar {
            Some(avatar) => Avatar::validated(&avatar.initials, &avatar.color)?,
            None => Avatar::derived_from_name(&name),
        };
        let id = self.allocate_profile_id();
        let starting_market = Money::from_cents(anchors.starting_market_cents);
        let starting_vault = Money::from_cents(anchors.starting_vault_cents);
        let external_total =
            starting_market
                .checked_add(starting_vault)
                .ok_or(WorldError::InvalidAmount(
                    "starting balance overflow".to_string(),
                ))?;
        let lockers = self.default_lockers();
        let contacts = initial_trust_state(&self.contacts, anchors.trust_multiplier_micro);
        let mut profile = Profile {
            id,
            name,
            avatar,
            difficulty,
            created_at_ms: now_ms,
            last_played_at_ms: None,
            retired: false,
            retired_at_ms: None,
            balances: Balances {
                market_cents: starting_market.cents(),
                vault_cents: starting_vault.cents(),
            },
            escrow: Balances::default(),
            inventory_fvm_cents: 0,
            debt_cents: 0,
            prediction_value_cents: 0,
            watchlist_last_price_cents: BTreeMap::new(),
            watchlist_seen_promos: BTreeSet::new(),
            price_alerts: BTreeMap::new(),
            login_streak_days: 0,
            best_login_streak_days: 0,
            last_login_day: None,
            external_inflow_cents: external_total.cents(),
            settings: BTreeMap::new(),
            flags: BTreeSet::default(),
            journal: Vec::new(),
            titles: Vec::new(),
            achievements: BTreeSet::default(),
            notifications: Vec::new(),
            contacts,
            lockers,
            auto_file_rules: Vec::new(),
            watchlist: BTreeSet::default(),
            trade_favorites: BTreeSet::default(),
            certification_day: 0,
            certifications_today: 0,
            action_week: crate::progression::time::week_index(now_ms),
            action_week_count: 0,
            action_total: 0,
            next_entry_id: 1,
            net_worth_history: Vec::new(),
        };
        let world_time_ms = self.world_time_ms;
        profile.record_net_worth_point(world_time_ms, 0, 0, 0);
        profile.push_journal(now_ms, world_time_ms, "profile_created", "Profile created");
        let profile_id = profile.id.clone();
        self.profiles.push(profile);
        self.push_ledger(
            &profile_id,
            Wallet::Market,
            starting_market.cents(),
            starting_market.cents(),
            LedgerKind::StartingBalance,
            None,
            "Starting Market Balance",
            now_ms,
        );
        self.push_ledger(
            &profile_id,
            Wallet::Vault,
            starting_vault.cents(),
            starting_vault.cents(),
            LedgerKind::StartingBalance,
            None,
            "Starting Vault Balance",
            now_ms,
        );
        self.progression.players.insert(
            profile_id.clone(),
            crate::progression::state::PlayerProgression::default(),
        );
        crate::progression::quests::ensure_auto_quests(self, &profile_id, now_ms);
        self.revision = self.revision.saturating_add(1);
        self.profile(&profile_id)
            .cloned()
            .ok_or(WorldError::ProfileNotFound)
    }

    fn default_lockers(&self) -> Vec<Locker> {
        self.rules
            .lockers
            .default_lockers
            .iter()
            .enumerate()
            .map(|(index, template)| Locker {
                id: format!("locker_{}", index + 1),
                name: template.name.clone(),
                icon: template.icon.clone(),
                color: template.color.clone(),
            })
            .collect()
    }

    pub(super) fn allocate_profile_id(&mut self) -> String {
        loop {
            let serial = self.next_profile_serial;
            self.next_profile_serial = self.next_profile_serial.saturating_add(1);
            let candidate = format!("p_{serial:04}");
            if self.profile(&candidate).is_none() {
                return candidate;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn push_ledger(
        &mut self,
        profile_id: &str,
        wallet: Wallet,
        amount_cents: i64,
        balance_after_cents: i64,
        kind: LedgerKind,
        reference: Option<String>,
        note: &str,
        at_ms: i64,
    ) -> u64 {
        let id = self.next_ledger_id;
        self.next_ledger_id = self.next_ledger_id.saturating_add(1);
        self.ledger.push(LedgerEntry {
            id,
            at_ms,
            world_time_ms: self.world_time_ms,
            profile_id: profile_id.to_string(),
            wallet,
            amount_cents,
            balance_after_cents,
            kind,
            reference,
            note: note.to_string(),
        });
        if self.ledger.len() > MAX_LEDGER_ENTRIES {
            let overflow = self.ledger.len() - MAX_LEDGER_ENTRIES;
            self.ledger.drain(0..overflow);
        }
        id
    }

    /// Retires a profile: ends its session, marks it retired and keeps all
    /// history. The display name becomes reusable by a new profile.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] or
    /// [`WorldError::ProfileAlreadyRetired`].
    pub fn retire_profile(&mut self, profile_id: &str, now_ms: i64) -> Result<Profile, WorldError> {
        let retired = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?
            .retired;
        if retired {
            return Err(WorldError::ProfileAlreadyRetired);
        }
        if self
            .active_session
            .as_ref()
            .is_some_and(|active| active.profile_id == profile_id)
        {
            self.advance_online_to(now_ms);
            self.end_active_session(now_ms);
        }
        self.cancel_all_orders_for_owner(profile_id, now_ms);
        let profile = self
            .profile_mut(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        profile.retired = true;
        profile.retired_at_ms = Some(now_ms);
        profile.last_played_at_ms = Some(now_ms);
        let snapshot = profile.clone();
        self.revision = self.revision.saturating_add(1);
        Ok(snapshot)
    }
}
