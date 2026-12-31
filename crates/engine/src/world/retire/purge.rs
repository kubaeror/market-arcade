use std::collections::BTreeSet;

use domain::enums::Wallet;

use super::super::World;

impl World {
    /// Number of retired profiles currently retained.
    #[must_use]
    pub fn retired_profile_count(&self) -> usize {
        self.profiles
            .iter()
            .filter(|profile| profile.retired)
            .count()
    }

    /// Removes up to `limit` retired profiles whose `retired_at_ms <=
    /// before_ms`, oldest retirement first (deterministic id tie-break).
    /// Only profiles with no remaining open references are purged; skipped
    /// profiles stay retained for a later retry. Returns purged profile ids.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn purge_retired_profiles(&mut self, before_ms: i64, limit: usize) -> Vec<String> {
        if limit == 0 {
            return Vec::new();
        }
        let bot_stats_before = self.games.bot_stats.len();
        let npc_actors_before = self.games.npc_actors.len();
        self.games.prune_inactive_bot_stats(&self.bots);
        self.games.prune_inactive_npc_actors(&self.bots);
        if self.games.bot_stats.len() != bot_stats_before
            || self.games.npc_actors.len() != npc_actors_before
        {
            self.revision = self.revision.saturating_add(1);
        }
        let mut candidates: Vec<(i64, String)> = self
            .profiles
            .iter()
            .filter(|profile| {
                profile.retired
                    && profile.retired_at_ms.is_some_and(|at| at <= before_ms)
                    && self
                        .active_session
                        .as_ref()
                        .is_none_or(|session| session.profile_id != profile.id)
            })
            .map(|profile| {
                (
                    profile.retired_at_ms.unwrap_or(i64::MAX),
                    profile.id.clone(),
                )
            })
            .collect();
        candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        let mut purged = Vec::new();
        for (_, profile_id) in candidates {
            if purged.len() >= limit {
                break;
            }
            if self.purge_retired_profile_internal(&profile_id, before_ms) {
                purged.push(profile_id);
            }
        }
        purged
    }

    /// Purges one specific retired profile (used by explicit operator smoke
    /// cleanup) when quiesced. Returns `true` when the profile was removed,
    /// and `false` for a missing, active or non-quiesced profile.
    #[must_use]
    pub fn purge_retired_profile(&mut self, profile_id: &str) -> bool {
        let Some(profile) = self.profile(profile_id).cloned() else {
            return false;
        };
        if !profile.retired {
            return false;
        }
        let now_ms = profile.retired_at_ms.unwrap_or(self.world_time_ms);
        self.purge_retired_profile_internal(profile_id, now_ms)
    }

    fn purge_retired_profile_internal(&mut self, profile_id: &str, now_ms: i64) -> bool {
        let Some(profile) = self.profile(profile_id).cloned() else {
            return false;
        };
        if !profile.retired {
            return false;
        }
        let cleanup_now = self
            .world_time_ms
            .max(profile.retired_at_ms.unwrap_or(now_ms));
        self.cleanup_profile_state_for_retirement(profile_id, cleanup_now);
        self.games.cleanup_profile(profile_id);
        let bot_stats_before = self.games.bot_stats.len();
        let npc_actors_before = self.games.npc_actors.len();
        self.games.prune_inactive_bot_stats(&self.bots);
        self.games.prune_inactive_npc_actors(&self.bots);
        if self.games.bot_stats.len() != bot_stats_before
            || self.games.npc_actors.len() != npc_actors_before
        {
            self.revision = self.revision.saturating_add(1);
        }
        if self.profile_has_open_references(profile_id) {
            return false;
        }
        self.purge_profile_state(profile_id, cleanup_now);
        self.revision = self.revision.saturating_add(1);
        true
    }

    /// Removes a quiesced retired profile and its private per-profile state.
    /// Terminal public history is retained by design: Global Tape prints,
    /// ledger records, public market recent trades, terminal Wanted ads and
    /// fills, Lot House records/bids/settlements, prediction tape entries,
    /// prediction subject references needed for active markets and terminal
    /// Exchange offers shared with another local profile. Private state
    /// (inventory, progression, credit, office, journal, Quiet history,
    /// vault intake quotas, idempotency entries, MIB signals and per-profile
    /// notifications) is removed.
    #[allow(clippy::too_many_lines)]
    pub(super) fn purge_profile_state(&mut self, profile_id: &str, now_ms: i64) {
        // Deleting the wallet row removes its balances from the money supply;
        // return the residual to the external sector so conservation stays
        // exact (same tracked-remittance contract as retire/buyback flows).
        let (market_cents, vault_cents) = self.profile(profile_id).map_or((0, 0), |profile| {
            (
                profile.balances.market_cents.max(0),
                profile.balances.vault_cents.max(0),
            )
        });
        for (wallet, amount_cents) in [(Wallet::Market, market_cents), (Wallet::Vault, vault_cents)]
        {
            if amount_cents > 0 {
                let _ = crate::economy::remit_to_external(
                    self,
                    profile_id,
                    wallet,
                    amount_cents,
                    "profile purge residual balance remitted to external sector",
                    now_ms,
                );
            }
        }
        let mut removed_item_ids: BTreeSet<String> = BTreeSet::new();
        // Inventory owned by the purged profile.
        let instance_ids: Vec<String> = self
            .inventory
            .instances
            .iter()
            .filter(|(_, instance)| instance.owner_id == profile_id)
            .map(|(id, _)| id.clone())
            .collect();
        let stack_ids: Vec<String> = self
            .inventory
            .stacks
            .iter()
            .filter(|(_, stack)| stack.owner_id == profile_id)
            .map(|(id, _)| id.clone())
            .collect();
        // Validate and commit the complete burn ledger before removing items.
        let bucket = self.supply_owner_bucket(profile_id);
        let mut next_ledger = self.supply_ledger.clone();
        for id in &instance_ids {
            if let Some(instance) = self.inventory.instances.get(id)
                && let Err(_err) =
                    next_ledger.record_burn(&instance.sku, 1, bucket, Some(id), "profile_purge")
            {
                return;
            }
        }
        for id in &stack_ids {
            if let Some(stack) = self.inventory.stacks.get(id)
                && stack.qty > 0
                && let Err(_err) =
                    next_ledger.record_burn(&stack.sku, stack.qty, bucket, None, "profile_purge")
            {
                return;
            }
        }
        self.supply_ledger = next_ledger;
        for id in instance_ids {
            removed_item_ids.insert(id.clone());
            if let Some(removed) = self.inventory.instances.remove(&id) {
                self.inventory
                    .on_instance_removed(&removed.id, &removed.owner_id, &removed.sku);
            }
        }
        for id in stack_ids {
            removed_item_ids.insert(id.clone());
            if let Some(removed) = self.inventory.stacks.remove(&id) {
                self.inventory
                    .on_stack_removed(&removed.id, &removed.owner_id, &removed.sku);
            }
        }
        if !removed_item_ids.is_empty() {
            self.trade_lock_notified
                .retain(|key| !key.split(':').any(|token| removed_item_ids.contains(token)));
        }

        // Market records owned by the profile (terminal history).
        let market_order_ids: Vec<String> = self
            .market
            .book_index
            .all_ids_for_owner(profile_id)
            .cloned()
            .collect();
        for order_id in market_order_ids {
            self.market.remove_stored_order(&order_id);
        }
        self.market
            .ladders
            .retain(|_, ladder| ladder.owner_id != profile_id);
        self.market
            .icebergs
            .retain(|_, iceberg| iceberg.owner_id != profile_id);

        // Exchange: remove private desk offers owned by the deleted profile,
        // but keep terminal offers where another local profile is a
        // counterparty so that profile's trade history stays intact.
        let partner_ref = format!("{}{}", crate::venues::PROFILE_PREFIX, profile_id);
        self.exchange.offers.retain(|_, offer| {
            let deleted_is_player = offer.profile_id == profile_id;
            let deleted_is_partner = offer.partner_id == partner_ref;
            if !deleted_is_player && !deleted_is_partner {
                return true;
            }
            if deleted_is_partner && offer.profile_id != profile_id {
                return true;
            }
            deleted_is_player && offer.partner_id.starts_with(crate::venues::PROFILE_PREFIX)
        });
        self.otc
            .trades
            .retain(|trade| trade.profile_id != profile_id);

        // Wanted ads/fills are public terminal history after cleanup cancelled
        // any open ad (escrow refunded); preserve them.

        // Quiet Desk: remove private per-profile history and scrub leaks.
        let removed_deals: BTreeSet<String> = self
            .quiet
            .deals
            .values()
            .filter(|deal| deal.profile_id == profile_id)
            .map(|deal| deal.id.clone())
            .collect();
        self.quiet
            .deals
            .retain(|_, deal| deal.profile_id != profile_id);
        self.quiet
            .ledger
            .retain(|entry| entry.profile_id != profile_id);
        self.quiet.leaks.retain(|leak| {
            leak.profile_id.as_deref() != Some(profile_id) && !removed_deals.contains(&leak.deal_id)
        });
        self.quiet.exposures.remove(profile_id);
        let depth_prefix = format!("{profile_id}|");
        self.quiet
            .depth_usage
            .retain(|key, _| !key.starts_with(&depth_prefix));

        // Lot House: preserve terminal lots, bids and settlements as public
        // history; only drop watcher entries for the deleted profile.
        for lot in self.lots.lots.values_mut() {
            lot.watchers.remove(profile_id);
        }

        // Credit, vault intake quotas, progression, journal, offline report,
        // catch-up progress.
        self.credit.accounts.remove(profile_id);
        self.vault.quotas.remove(profile_id);
        self.progression.players.remove(profile_id);
        if self
            .catchup_progress
            .as_ref()
            .is_some_and(|progress| progress.profile_id == profile_id)
        {
            self.catchup_progress = None;
        }
        self.trade_journal.profiles.remove(profile_id);
        self.auto_buy.profiles.remove(profile_id);
        self.purge_rfq_profile_state(profile_id);
        self.offline_reports.remove(profile_id);
        for code in self.codes.values_mut() {
            code.redeemed_by.retain(|id| id != profile_id);
        }

        // Office state and guestbook notes authored by the profile.
        self.office.offices.remove(profile_id);
        for office in self.office.offices.values_mut() {
            office.guestbook.retain(|note| note.author_id != profile_id);
        }

        // Rivals / leagues history references.
        self.leagues.rival_assignments.remove(profile_id);
        self.leagues
            .rival_challenges
            .retain(|challenge| challenge.profile_id != profile_id);
        self.leagues
            .rival_messages
            .retain(|message| message.profile_id != profile_id);
        self.leagues
            .rivalry_actions
            .retain(|action| action.profile_id.as_deref() != Some(profile_id));
        self.leagues.league.memberships.remove(profile_id);
        self.leagues.league.trophies.remove(profile_id);
        for week in self.leagues.league.weeks.values_mut() {
            for division in week.divisions.values_mut() {
                division.rows.retain(|row| row.participant_id != profile_id);
                division.promotions.retain(|id| id != profile_id);
                division.demotions.retain(|id| id != profile_id);
                division.top_reward_ids.retain(|id| id != profile_id);
                for (index, row) in division.rows.iter_mut().enumerate() {
                    row.rank = u32::try_from(index + 1).unwrap_or(u32::MAX);
                }
            }
        }
        for season in &mut self.leagues.league.seasons {
            for standings in season.standings.values_mut() {
                standings.retain(|row| row.participant_id != profile_id);
            }
            season
                .champions
                .retain(|_, champion| champion.profile_id.as_deref() != Some(profile_id));
        }
        for issue in &mut self.world_events.gazette_issues {
            issue.rival_watch.retain(|row| row.profile_id != profile_id);
            for table in &mut issue.league_tables {
                table.rows.retain(|row| row.participant_id != profile_id);
            }
        }

        // Predictions: positions are already gone; scrub resolved/void subject
        // refs. Keep an active Open/Closed subject id so `profile_upper_half`
        // resolves NO (missing profile) rather than VOID (missing parameter),
        // and preserve prediction tape entries as public trade history.
        for market in self.predictions.markets.values_mut() {
            market.positions.remove(profile_id);
            let active = matches!(
                market.status,
                crate::predictions::PredictionMarketStatus::Open
                    | crate::predictions::PredictionMarketStatus::Closed
            );
            if !active && market.params.profile_id.as_deref() == Some(profile_id) {
                market.params.profile_id = None;
            }
        }

        // Games profile state/history/stats/preferences/progression, feed and
        // isolated NPC actor records for retired/inactive agents.
        self.games.cleanup_profile(profile_id);
        self.games.prune_inactive_bot_stats(&self.bots);
        self.games.prune_inactive_npc_actors(&self.bots);

        // Idempotency cache entries, MIB signals and private credentials are
        // removed; the append-only ledger is preserved as public history.
        self.idempotency
            .entries
            .retain(|_, entry| entry.profile_id != profile_id);
        self.mib
            .pending
            .retain(|signal| !mib_signal_references_profile(signal, profile_id));
        self.mib
            .collected
            .retain(|signal| !mib_signal_references_profile(signal, profile_id));

        // Finally remove the profile row itself.
        self.profiles.retain(|profile| profile.id != profile_id);
    }
}

fn mib_signal_references_profile(signal: &crate::mib::MibSignal, profile_id: &str) -> bool {
    use crate::mib::MibSignal;
    match signal {
        MibSignal::TapePrint {
            buyer_id,
            seller_id,
            ..
        } => buyer_id == profile_id || seller_id == profile_id,
        MibSignal::CapitalFlow { profile_id: id, .. }
        | MibSignal::LeakSignal { profile_id: id, .. }
        | MibSignal::ExternalFlow { profile_id: id, .. }
        | MibSignal::ReputationSignal { profile_id: id, .. } => id.as_deref() == Some(profile_id),
        MibSignal::SupplyChange { related_id, .. }
        | MibSignal::AttentionSignal { related_id, .. }
        | MibSignal::RumorSignal { related_id, .. } => related_id.as_deref() == Some(profile_id),
        MibSignal::DemandSignal { .. } => false,
    }
}
