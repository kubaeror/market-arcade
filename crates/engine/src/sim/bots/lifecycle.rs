//! Bounded, deterministic, conserved agent lifecycle (Task T29).
//!
//! Births/replenishment, retirements, bankruptcies and spin-offs are driven
//! exclusively by persisted state, world seed and the T28a
//! `SimulationPopulationConfig` cadences/caps (no wall clock or OS RNG).
//! Every transition keeps the T11/T41a ledgers conserved: births use tracked
//! `ExternalFundingKind::EntrantCapital` via the standard registration path,
//! spin-offs transfer existing cash/inventory with explicit ledger legs and
//! retire/bankrupt release or settle every open obligation before moving the
//! firm into the bounded compact `FormerAgent` archive.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use domain::Wallet;
use domain::content::agent::AGENT_ARCHETYPES;

use super::init::SeedFirm;
use super::{
    AgentStatus, BotFirm, BotMemory, FormerAgent, FrozenAgentMarker, PendingReplenish,
    frozen_agent_cap, generate_agent_identity,
};
use crate::ledger::LedgerKind;
use crate::valuation::mul_div_sat;
use crate::world::World;

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xCBF2_9CE4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn lifecycle_bias_bps(seed: u64, actor_id: &str, serial: u64) -> i64 {
    let mixed = domain::rng::splitmix64(
        seed ^ fnv1a(b"agent_lifecycle_bias")
            ^ domain::rng::splitmix64(fnv1a(actor_id.as_bytes()) ^ serial),
    );
    i64::try_from(mixed % 701).unwrap_or(0) - 350
}

struct LifecycleUsedSets {
    ids: BTreeSet<String>,
    names: BTreeSet<String>,
    slugs: BTreeSet<String>,
}

impl LifecycleUsedSets {
    fn record(&mut self, id: &str, name: &str, slug: &str) {
        self.ids.insert(id.to_string());
        self.names.insert(name.to_string());
        self.slugs.insert(if slug.is_empty() {
            id.to_ascii_lowercase()
        } else {
            slug.to_ascii_lowercase()
        });
    }
}

impl World {
    fn lifecycle_tick_index(&self, now_ms: i64) -> u64 {
        let tick_ms = self.rules.tick_ms.max(1);
        u64::try_from(now_ms.div_euclid(tick_ms)).unwrap_or(0)
    }

    fn lifecycle_used_sets(&self) -> LifecycleUsedSets {
        let mut ids = BTreeSet::new();
        let mut names = BTreeSet::new();
        let mut slugs = BTreeSet::new();
        for bot in self.bots.bots.values() {
            ids.insert(bot.id.clone());
            names.insert(bot.name.clone());
            slugs.insert(if bot.slug.is_empty() {
                bot.id.to_ascii_lowercase()
            } else {
                bot.slug.to_ascii_lowercase()
            });
        }
        for former in self.bots.former_agents.values() {
            ids.insert(former.id.clone());
            names.insert(former.name.clone());
            slugs.insert(if former.slug.is_empty() {
                former.id.to_ascii_lowercase()
            } else {
                former.slug.to_ascii_lowercase()
            });
        }
        for frozen in self.bots.frozen_agents.values() {
            ids.insert(frozen.id.clone());
        }
        for firm in &self.leagues.content.firms {
            ids.insert(firm.id.clone());
            names.insert(firm.name.clone());
            slugs.insert(firm.id.to_ascii_lowercase());
        }
        for analyst in &self.leagues.content.analysts {
            ids.insert(analyst.id.clone());
            names.insert(analyst.name.clone());
            slugs.insert(analyst.id.to_ascii_lowercase());
        }
        LifecycleUsedSets { ids, names, slugs }
    }

    fn lifecycle_founder_counts(&self) -> BTreeMap<String, usize> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for firm in &self.leagues.content.firms {
            let archetype = if firm.archetype.trim().is_empty() {
                "casual_cohort".to_string()
            } else {
                firm.archetype.clone()
            };
            *counts.entry(archetype).or_insert(0) += 1;
        }
        for _ in &self.leagues.content.analysts {
            *counts.entry("analyst".to_string()).or_insert(0) += 1;
        }
        counts
    }

    fn lifecycle_active_by_archetype(&self) -> BTreeMap<String, usize> {
        let mut counts: BTreeMap<String, usize> = BTreeMap::new();
        for bot in self.bots.bots.values().filter(|bot| bot.is_active()) {
            *counts.entry(bot.archetype.clone()).or_insert(0) += 1;
        }
        counts
    }

    fn lifecycle_generate_identity_with_used(
        &self,
        archetype: &str,
        start_serial: u64,
        used: &LifecycleUsedSets,
    ) -> Option<(u64, super::GeneratedIdentity)> {
        for attempt in 0..64_u64 {
            let serial = start_serial.saturating_add(attempt);
            let identity = generate_agent_identity(
                self.seed,
                archetype,
                serial,
                &self.agent_identities,
                &used.ids,
                &used.names,
                &used.slugs,
            );
            if !used.ids.contains(&identity.id)
                && !self.bots.former_agents.contains_key(&identity.id)
                && !self.bots.frozen_agents.contains_key(&identity.id)
            {
                return Some((serial, identity));
            }
        }
        None
    }

    fn lifecycle_generate_identity(
        &self,
        archetype: &str,
        start_serial: u64,
    ) -> Option<(u64, super::GeneratedIdentity)> {
        let used = self.lifecycle_used_sets();
        self.lifecycle_generate_identity_with_used(archetype, start_serial, &used)
    }

    fn lifecycle_difficulty(&self) -> String {
        if !self.bots.difficulty.trim().is_empty() {
            return self.bots.difficulty.clone();
        }
        self.active_profile()
            .map(|profile| profile.difficulty.as_str().to_string())
            .or_else(|| {
                self.profiles
                    .iter()
                    .find(|profile| !profile.retired)
                    .map(|profile| profile.difficulty.as_str().to_string())
            })
            .unwrap_or_else(|| "standard".to_string())
    }

    /// Creates one new generated agent with tracked external funding via the
    /// standard registration path. Returns `None` when the hard `max_active`
    /// cap, an invalid archetype or identity/register guards reject the birth.
    #[must_use]
    pub fn birth_agent(&mut self, archetype: &str, now_ms: i64) -> Option<String> {
        let archetype = archetype.trim();
        if !AGENT_ARCHETYPES.contains(&archetype) {
            return None;
        }
        let max_active = usize::try_from(self.rules.simulation.population.max_active).unwrap_or(0);
        if max_active > 0 && self.active_agent_count() >= max_active {
            return None;
        }
        let start_serial = self
            .bots
            .next_agent_serial
            .max(self.bots.next_entrant_serial)
            .saturating_add(1);
        let (serial, identity) = self.lifecycle_generate_identity(archetype, start_serial)?;
        let capital_tier = self.generated_capital_tier(archetype, serial);
        let seed = SeedFirm {
            id: identity.id.clone(),
            name: identity.name.clone(),
            archetype: archetype.to_string(),
            initials: identity.initials.clone(),
            color: identity.color.clone(),
            slug: identity.slug.clone(),
            tagline: identity.tagline.clone(),
            bio: identity.bio.clone(),
            strategy_traits: identity.strategy_traits.clone(),
            home_categories: identity.home_categories.clone(),
            risk_profile: identity.risk_profile.clone(),
            capital_tier,
            strategy_style: identity.strategy_style.clone(),
            risk_tolerance_bps: identity.risk_tolerance_bps,
            horizon_ticks: identity.horizon_ticks,
        };
        let difficulty = self.lifecycle_difficulty();
        let focus_pool = self.bot_focus_pool();
        let actor = self.bot_register_with_pool(
            &seed,
            &difficulty,
            serial,
            now_ms,
            Some(focus_pool.as_ref()),
        );
        if actor.is_empty() {
            return None;
        }
        self.bots.next_agent_serial = serial;
        self.bots.lifecycle_births_total = self.bots.lifecycle_births_total.saturating_add(1);
        self.revision = self.revision.saturating_add(1);
        self.rebuild_liquidity_index();
        Some(seed.id)
    }

    /// Birth using an already-built focus pool (batch replenishment reuse).
    /// `used` carries the shared identity-avoidance sets across a replenish
    /// batch; `None` rebuilds them for a standalone birth.
    fn birth_agent_with_pool_tracked(
        &mut self,
        archetype: &str,
        now_ms: i64,
        focus_pool: &super::init::BotFocusPool,
        used: Option<&mut LifecycleUsedSets>,
    ) -> Option<String> {
        let archetype = archetype.trim();
        if !AGENT_ARCHETYPES.contains(&archetype) {
            return None;
        }
        let max_active = usize::try_from(self.rules.simulation.population.max_active).unwrap_or(0);
        if max_active > 0 && self.active_agent_count() >= max_active {
            return None;
        }
        let start_serial = self
            .bots
            .next_agent_serial
            .max(self.bots.next_entrant_serial)
            .saturating_add(1);
        let identity_result = if let Some(used_sets) = used.as_deref() {
            self.lifecycle_generate_identity_with_used(archetype, start_serial, used_sets)
        } else {
            let used_sets = self.lifecycle_used_sets();
            self.lifecycle_generate_identity_with_used(archetype, start_serial, &used_sets)
        };
        let (serial, identity) = identity_result?;
        let capital_tier = self.generated_capital_tier(archetype, serial);
        let seed = SeedFirm {
            id: identity.id.clone(),
            name: identity.name.clone(),
            archetype: archetype.to_string(),
            initials: identity.initials.clone(),
            color: identity.color.clone(),
            slug: identity.slug.clone(),
            tagline: identity.tagline.clone(),
            bio: identity.bio.clone(),
            strategy_traits: identity.strategy_traits.clone(),
            home_categories: identity.home_categories.clone(),
            risk_profile: identity.risk_profile.clone(),
            capital_tier,
            strategy_style: identity.strategy_style.clone(),
            risk_tolerance_bps: identity.risk_tolerance_bps,
            horizon_ticks: identity.horizon_ticks,
        };
        let difficulty = self.lifecycle_difficulty();
        let actor =
            self.bot_register_with_pool(&seed, &difficulty, serial, now_ms, Some(focus_pool));
        if actor.is_empty() {
            return None;
        }
        if let Some(used_sets) = used {
            used_sets.record(&seed.id, &seed.name, &seed.slug);
        }
        self.bots.next_agent_serial = serial;
        self.bots.lifecycle_births_total = self.bots.lifecycle_births_total.saturating_add(1);
        self.revision = self.revision.saturating_add(1);
        Some(seed.id)
    }

    fn archive_former_bot(
        &mut self,
        firm_id: &str,
        status: AgentStatus,
        now_ms: i64,
        rebuild_alias_indexes: bool,
    ) -> bool {
        let Some(bot) = self.bots.bots.remove(firm_id) else {
            return false;
        };
        self.bots.lifecycle_deaths_total = self.bots.lifecycle_deaths_total.saturating_add(1);
        self.scheduler_unregister_agent(&bot.id, &bot.archetype);
        self.games.prune_inactive_npc_actors(&self.bots);
        let is_analyst = bot.is_analyst || bot.archetype == "analyst";
        self.bots.frozen_agents.insert(
            bot.id.clone(),
            FrozenAgentMarker {
                id: bot.id.clone(),
                actor_id: bot.actor_id.clone(),
                name: bot.name.clone(),
                status,
                is_analyst,
                archived_at_ms: now_ms,
            },
        );
        let mut former = FormerAgent::from_bot(&bot, status, now_ms);
        former.archived_at_ms = now_ms;
        self.bots.former_agents.insert(former.id.clone(), former);
        self.prune_former_archive(now_ms);
        let tick_index = self.lifecycle_tick_index(now_ms);
        let delay = self.rules.simulation.population.replenish_delay_ticks;
        self.bots.pending_replenishes.push(PendingReplenish {
            archetype: bot.archetype.clone(),
            due_tick: tick_index.saturating_add(delay),
            former_id: bot.id.clone(),
        });
        if self.bots.pending_replenishes.len() > 8_192 {
            let overflow = self.bots.pending_replenishes.len() - 8_192;
            self.bots.pending_replenishes.drain(0..overflow);
        }
        if rebuild_alias_indexes {
            self.rebuild_agent_alias_indexes();
        }
        self.rebuild_liquidity_index();
        // Reassign any profile rivals that pointed at this archived agent.
        let profile_ids: Vec<String> = self
            .profiles
            .iter()
            .filter(|profile| !profile.retired)
            .map(|profile| profile.id.clone())
            .collect();
        for profile_id in profile_ids {
            let needs =
                self.leagues
                    .rival_assignments
                    .get(&profile_id)
                    .is_some_and(|assignments| {
                        assignments
                            .iter()
                            .any(|assignment| !self.firm_is_active(&assignment.firm_id))
                    });
            if needs {
                let _ = self.ensure_rivals_for_profile(&profile_id, now_ms);
            }
        }
        self.revision = self.revision.saturating_add(1);
        true
    }

    fn is_content_founder_firm(&self, firm_id: &str) -> bool {
        self.leagues
            .content
            .firms
            .iter()
            .any(|firm| firm.id == firm_id)
            || self
                .leagues
                .content
                .analysts
                .iter()
                .any(|analyst| analyst.id == firm_id)
    }

    /// Bounds the public tombstone archive and the durable frozen marker set.
    /// Pruned public tombstones have their residual account cash swept to the
    /// House Treasury via ledger transfer and inventory transferred (with
    /// supply-owner ledger transfer) to the House Liquidation Desk so no
    /// retired actor state remains unbounded; frozen markers remain for guard
    /// and status resolution (founders are retained; generated markers prune
    /// deterministically oldest-first at [`frozen_agent_cap`]).
    fn prune_former_archive(&mut self, now_ms: i64) {
        let max_archived =
            usize::try_from(self.rules.simulation.population.max_archived).unwrap_or(usize::MAX);
        while self.bots.former_agents.len() > max_archived {
            let victim = self
                .bots
                .former_agents
                .iter()
                .min_by(|a, b| {
                    a.1.archived_at_ms
                        .cmp(&b.1.archived_at_ms)
                        .then_with(|| a.0.cmp(b.0))
                })
                .map(|(id, _)| id.clone());
            match victim {
                Some(id) => {
                    if let Some(former) = self.bots.former_agents.remove(&id) {
                        self.sweep_pruned_agent_state(&former.id, &former.actor_id, now_ms);
                    }
                    self.leagues.bankrupt_firms.remove(&id);
                    self.leagues.rival_capital.remove(&id);
                }
                None => break,
            }
        }
        let frozen_limit = frozen_agent_cap(max_archived);
        while self.bots.frozen_agents.len() > frozen_limit {
            let victim = self
                .bots
                .frozen_agents
                .iter()
                .filter(|(id, _)| !self.is_content_founder_firm(id))
                .min_by(|a, b| {
                    a.1.archived_at_ms
                        .cmp(&b.1.archived_at_ms)
                        .then_with(|| a.0.cmp(b.0))
                })
                .map(|(id, _)| id.clone());
            let Some(id) = victim else {
                break;
            };
            self.bots.frozen_agents.remove(&id);
            self.leagues.bankrupt_firms.remove(&id);
        }
    }

    /// Conserved cleanup of pruned archived-agent account/inventory state.
    fn sweep_pruned_agent_state(&mut self, firm_id: &str, actor_id: &str, now_ms: i64) {
        let sweep_cash = |world: &mut World, wallet: Wallet, balance: i64| {
            if balance <= 0 {
                return;
            }
            // Route both wallet residuals into the House Treasury Vault book
            // (always a valid house wallet) with explicit ledger legs.
            let _ = crate::economy::post_transfer_cross(
                world,
                actor_id,
                wallet,
                crate::vault::state::HOUSE_TREASURY_ACTOR,
                Wallet::Vault,
                balance,
                LedgerKind::Other,
                Some(format!("pruned_agent:{firm_id}")),
                "Pruned archived agent residual cash sweep to House Treasury",
                now_ms,
            );
        };
        let market = self.venue_balance(actor_id, Wallet::Market).max(0);
        let vault = self.venue_balance(actor_id, Wallet::Vault).max(0);
        sweep_cash(self, Wallet::Market, market);
        sweep_cash(self, Wallet::Vault, vault);
        let market_left = self.venue_balance(actor_id, Wallet::Market);
        let vault_left = self.venue_balance(actor_id, Wallet::Vault);
        if market_left == 0 && vault_left == 0 {
            self.venue_accounts.accounts.remove(actor_id);
            self.market.actor_cash.remove(actor_id);
        }
        // Move remaining inventory to the House Liquidation Desk with matching
        // supply-owner ledger transfers (no mint/burn).
        let instance_ids: Vec<String> = self
            .owned_instances(actor_id)
            .into_iter()
            .map(|instance| instance.id.clone())
            .collect();
        let house_actor = crate::credit::HOUSE_LIQUIDATION_ACTOR;
        for instance_id in instance_ids {
            let Some(instance) = self.inventory.instances.get(&instance_id).cloned() else {
                continue;
            };
            if instance.owner_id != actor_id {
                continue;
            }
            let _ = self.record_supply_transfer(
                &instance.sku,
                1,
                actor_id,
                house_actor,
                Some(&instance_id),
            );
            if let Some(stored) = self.inventory.instances.get_mut(&instance_id) {
                stored.owner_id = house_actor.to_string();
                stored.escrow_order_id = None;
                stored.collateral_id = None;
                stored.locker_id = None;
            }
            self.inventory
                .on_instance_owner_changed(&instance_id, actor_id);
        }
        let stacks: Vec<(String, String, u64)> = self
            .owned_stacks(actor_id)
            .into_iter()
            .map(|stack| (stack.id.clone(), stack.sku.clone(), stack.qty))
            .collect();
        for (stack_id, sku, qty) in stacks {
            if qty == 0 {
                continue;
            }
            let _ = self.record_supply_transfer(&sku, qty, actor_id, house_actor, None);
            if let Some(stored) = self.inventory.stacks.get_mut(&stack_id) {
                stored.owner_id = house_actor.to_string();
                stored.collateral_id = None;
                stored.locker_id = None;
            }
            self.inventory.on_stack_removed(&stack_id, actor_id, &sku);
            self.inventory
                .on_stack_inserted(&stack_id, house_actor, &sku);
        }
        if self.credit.accounts.get(actor_id).is_some_and(|account| {
            account.loan.is_none()
                && account.collateral_instances.is_empty()
                && account.collateral_stacks.is_empty()
        }) {
            self.credit.accounts.remove(actor_id);
        }
        self.quiet.exposures.remove(actor_id);
    }

    #[allow(clippy::too_many_lines)]
    fn settle_agent_obligations(&mut self, firm_id: &str, actor_id: &str, now_ms: i64) {
        // Market orders, icebergs and ladders (cash/items/stack escrow).
        let _ = self.bot_cancel_all_orders(firm_id, now_ms);
        self.cancel_all_orders_for_owner(actor_id, now_ms);

        // Wanted ads: release remaining Vault escrow.
        let wanted_ids: Vec<(String, i64)> = self
            .wanted
            .ads
            .values()
            .filter(|ad| ad.poster_id == actor_id && ad.status == crate::wanted::WantedStatus::Open)
            .map(|ad| (ad.id.clone(), ad.escrow_remaining_cents))
            .collect();
        let had_wanted_ads = !wanted_ids.is_empty();
        if had_wanted_ads {
            self.bump_wanted_cache_epoch();
        }
        for (id, refund) in wanted_ids {
            if refund > 0 {
                let _ = crate::economy::credit_existing_account(
                    self,
                    actor_id,
                    Wallet::Vault,
                    refund,
                    LedgerKind::WantedSettlement,
                    Some(id.clone()),
                    "Wanted ad cancelled on agent lifecycle transition",
                    now_ms,
                );
            }
            if let Some(ad) = self.wanted.ads.get_mut(&id) {
                ad.escrow_remaining_cents = 0;
                ad.status = crate::wanted::WantedStatus::Cancelled;
            }
        }
        // Credit refreshes may regenerate transient accounting/index views
        // while an ad still carries its old escrow; invalidate again after the
        // mutations so no intermediate view survives.
        if had_wanted_ads {
            self.bump_wanted_cache_epoch();
        }

        // Owned live lots: operator cancel returns items and refunds bids.
        let owned_lot_ids: Vec<String> = self
            .lots
            .lots
            .values()
            .filter(|lot| {
                lot.is_live()
                    && (lot.owner_id == actor_id
                        || lot.owner_profile_id.as_deref() == Some(actor_id))
            })
            .map(|lot| lot.id.clone())
            .collect();
        for lot_id in owned_lot_ids {
            let _ = self.operator_cancel_lot(&lot_id, "agent lifecycle transition", now_ms);
        }

        // Active bids on other lots: refund escrow and clear highest.
        let lot_bids: Vec<(String, Vec<(String, i64)>)> = self
            .lots
            .lots
            .values()
            .filter_map(|lot| {
                let bids: Vec<(String, i64)> = lot
                    .bids
                    .iter()
                    .filter(|bid| {
                        bid.bidder_id == actor_id && bid.status == crate::lots::LotBidStatus::Active
                    })
                    .map(|bid| (bid.id.clone(), bid.amount_cents))
                    .collect();
                (!bids.is_empty()).then(|| (lot.id.clone(), bids))
            })
            .collect();
        for (lot_id, bids) in lot_bids {
            for (bid_id, amount_cents) in bids {
                self.refund_lot_bidder(actor_id, amount_cents, &lot_id, now_ms);
                if let Some(lot) = self.lots.lots.get_mut(&lot_id) {
                    if let Some(bid) = lot.bids.iter_mut().find(|bid| bid.id == bid_id) {
                        bid.status = crate::lots::LotBidStatus::Refunded;
                    }
                    if lot.highest_bid_id.as_deref() == Some(bid_id.as_str()) {
                        lot.highest_bid_id = None;
                        lot.highest_bidder_id = None;
                        lot.highest_bid_cents = None;
                    }
                }
            }
        }

        // Open Quiet deals owned by this actor: release private escrow.
        let quiet_ids: Vec<String> = self
            .quiet
            .deals
            .values()
            .filter(|deal| deal.profile_id == actor_id && deal.status.is_open())
            .map(|deal| deal.id.clone())
            .collect();
        for deal_id in quiet_ids {
            if let Some(mut deal) = self.quiet.deals.get(&deal_id).cloned() {
                self.release_quiet_escrow(&mut deal, now_ms);
                deal.status = crate::quiet::QuietDealStatus::Cancelled;
                deal.decline_reason = Some("agent lifecycle transition".to_string());
                self.quiet.deals.insert(deal_id, deal);
            }
        }

        // Open Exchange offers involving the actor cannot remain actionable.
        for offer in self.exchange.offers.values_mut() {
            if (offer.profile_id == actor_id || offer.partner_actor == actor_id)
                && offer.status.is_open()
            {
                offer.status = crate::exchange::OfferStatus::Cancelled;
                offer.decline_reason = Some("agent lifecycle transition".to_string());
            }
        }

        // Credit: liquidate/close any open loan and release collateral through
        // the canonical conservation-safe path.
        let has_loan = self
            .credit
            .accounts
            .get(actor_id)
            .is_some_and(|account| account.loan.is_some());
        if has_loan {
            self.credit_liquidate_actor(actor_id, now_ms);
        }
        self.settle_interbank_for_actor(actor_id, now_ms);
    }

    /// Whether retiring/bankrupting `bot` would drop active market-maker desks
    /// below the configured minimum coverage floor.
    fn market_maker_retirement_breaks_coverage(&self, bot: &BotFirm) -> bool {
        if bot.archetype != "market_maker"
            || !self.rules.simulation.population.enabled
            || !self.liquidity.enabled
        {
            return false;
        }
        let active_mm = self
            .bots
            .bots
            .values()
            .filter(|candidate| candidate.is_active() && candidate.archetype == "market_maker")
            .count();
        let min_desks = usize::from(self.rules.simulation.liquidity.min_desks_per_sku).max(2);
        active_mm == min_desks
    }

    /// Retires one active agent: settles/releases every open obligation,
    /// freezes trading and archives a compact tombstone. Returns `false` for
    /// unknown/already-inactive firms.
    pub fn retire_agent(&mut self, firm_id: &str, now_ms: i64) -> bool {
        self.retire_agent_with_index_rebuild(firm_id, now_ms, true)
    }

    fn retire_agent_with_index_rebuild(
        &mut self,
        firm_id: &str,
        now_ms: i64,
        rebuild_alias_indexes: bool,
    ) -> bool {
        let firm_id = firm_id.trim();
        let Some(bot) = self.bots.bots.get(firm_id).cloned() else {
            return false;
        };
        if !bot.is_active() || self.market_maker_retirement_breaks_coverage(&bot) {
            return false;
        }
        self.settle_agent_obligations(firm_id, &bot.actor_id, now_ms);
        self.archive_former_bot(firm_id, AgentStatus::Retired, now_ms, rebuild_alias_indexes)
    }

    /// Bankrupts one active agent: settles/releases obligations, runs bounded
    /// liquidation hooks, records the public obituary and archives a compact
    /// `bankrupt` tombstone. Returns `false` for unknown/inactive firms.
    #[allow(clippy::too_many_lines)]
    pub fn bankrupt_agent(&mut self, firm_id: &str, now_ms: i64) -> bool {
        let firm_id = firm_id.trim();
        let Some(bot) = self.bots.bots.get(firm_id).cloned() else {
            return false;
        };
        if !bot.is_active() || self.market_maker_retirement_breaks_coverage(&bot) {
            return false;
        }
        self.settle_agent_obligations(firm_id, &bot.actor_id, now_ms);
        // Bounded forced-sale hooks (same deterministic limits as legacy
        // bankruptcy path; leftovers remain frozen in the archived account).
        let stacks: Vec<(String, u64)> = self
            .owned_stacks(&bot.actor_id)
            .into_iter()
            .filter(|stack| {
                !stack.is_locked_for(self.world_time_ms, domain::enums::TradePlatform::NonMarket)
                    && !stack.is_collateral()
                    && self.is_sku_tradable(&stack.sku)
            })
            .map(|stack| (stack.sku.clone(), stack.qty))
            .collect();
        for (sku, qty) in stacks.into_iter().take(6) {
            let _ = self.bot_sell_vault_sku(firm_id, &sku, qty.min(5), now_ms);
        }
        let unique_ids: Vec<String> = self
            .owned_instances(&bot.actor_id)
            .into_iter()
            .filter(|instance| {
                !instance.is_escrowed()
                    && !instance
                        .is_locked_for(self.world_time_ms, domain::enums::TradePlatform::NonMarket)
                    && self.is_sku_tradable(&instance.sku)
            })
            .map(|instance| instance.id.clone())
            .take(4)
            .collect();
        let mut lots_pending = 0u64;
        if !unique_ids.is_empty() {
            let fvm_sum: i64 = unique_ids
                .iter()
                .filter_map(|id| self.inventory.instances.get(id))
                .map(|instance| {
                    crate::vault::pricing::instance_cashout_value_cents(self, instance).max(1)
                })
                .fold(0, i64::saturating_add);
            let start = mul_div_sat(fvm_sum, 5_000, 10_000).max(1);
            let buy_now = mul_div_sat(fvm_sum, 8_000, 10_000).max(start);
            let duration = i64::try_from(
                self.rules
                    .lot_house
                    .auction_durations_ms
                    .first()
                    .copied()
                    .unwrap_or(21_600_000),
            )
            .unwrap_or(21_600_000)
            .max(60_000);
            let request = crate::lots::CreateLiquidationRequest {
                title: format!("{} liquidation", bot.name),
                description: "Failed firm inventory sold by the House Liquidation Desk."
                    .to_string(),
                instances: unique_ids,
                start_price_cents: start,
                reserve_price_cents: None,
                buy_now_cents: Some(buy_now),
                duration_ms: duration,
                source: "liquidation:firm".to_string(),
                stacks: Vec::new(),
            };
            if self
                .create_liquidation_lot(&bot.actor_id, &request, now_ms)
                .is_ok()
            {
                lots_pending = 1;
            }
        }
        self.record_firm_bankruptcy(&bot.id, lots_pending, now_ms);
        self.bots.total_bankruptcies = self.bots.total_bankruptcies.saturating_add(1);
        self.archive_former_bot(firm_id, AgentStatus::Bankrupt, now_ms, true)
    }

    /// Replenishes due deferred slots and restores archetype bands up to the
    /// configured `max_active`, bounded by `max_births_per_tick`. Returns the
    /// number of births admitted.
    #[allow(clippy::too_many_lines, clippy::missing_panics_doc)]
    pub fn replenish_population(&mut self, now_ms: i64) -> usize {
        let config = self.rules.simulation.population.clone();
        let max_active = usize::try_from(config.max_active).unwrap_or(usize::MAX);
        let max_births = usize::try_from(config.max_births_per_tick).unwrap_or(usize::MAX);
        if max_births == 0 || self.active_agent_count() >= max_active {
            return 0;
        }
        let tick_index = self.lifecycle_tick_index(now_ms);
        let mut due: Vec<PendingReplenish> = Vec::new();
        let mut waiting: Vec<PendingReplenish> = Vec::new();
        for entry in std::mem::take(&mut self.bots.pending_replenishes) {
            if entry.due_tick <= tick_index {
                due.push(entry);
            } else {
                waiting.push(entry);
            }
        }
        self.bots.pending_replenishes = waiting;
        due.sort_by(|a, b| {
            a.due_tick
                .cmp(&b.due_tick)
                .then_with(|| a.former_id.cmp(&b.former_id))
        });
        let founder_counts = self.lifecycle_founder_counts();
        let Ok(targets) = super::try_population_targets(&config, false) else {
            return 0;
        };
        let targets: BTreeMap<String, usize> = targets
            .into_iter()
            .map(|(archetype, band)| {
                let target = if config.include_founders {
                    band
                } else {
                    band.saturating_add(founder_counts.get(&archetype).copied().unwrap_or(0))
                };
                (archetype, target)
            })
            .collect();
        let mut births = 0usize;
        let mut active_by_archetype = self.lifecycle_active_by_archetype();
        let mut focus_pool: Option<Arc<super::init::BotFocusPool>> = None;
        let mut used_sets: Option<LifecycleUsedSets> = None;
        let target_for = |archetype: &str| {
            targets
                .get(archetype)
                .copied()
                .unwrap_or_else(|| config.bands.get(archetype).copied().unwrap_or(0) as usize)
        };
        // 1. Process due deferred slots deterministically.
        for entry in due {
            if births >= max_births || self.active_agent_count() >= max_active {
                // Keep unprocessed slots deferred for the next birth cadence.
                self.bots.pending_replenishes.push(entry);
                continue;
            }
            let active = active_by_archetype
                .get(&entry.archetype)
                .copied()
                .unwrap_or(0);
            if active >= target_for(&entry.archetype) {
                continue;
            }
            if focus_pool.is_none() {
                focus_pool = Some(self.bot_focus_pool());
            }
            if used_sets.is_none() {
                used_sets = Some(self.lifecycle_used_sets());
            }
            let born = self
                .birth_agent_with_pool_tracked(
                    &entry.archetype,
                    now_ms,
                    focus_pool
                        .as_ref()
                        .expect("focus pool initialized")
                        .as_ref(),
                    used_sets.as_mut(),
                )
                .is_some();
            if born {
                births += 1;
                *active_by_archetype.entry(entry.archetype).or_insert(0) += 1;
            }
        }
        // 2. Fill remaining band deficits (excluding still-pending slots).
        let mut pending_counts: BTreeMap<String, usize> = BTreeMap::new();
        for entry in &self.bots.pending_replenishes {
            *pending_counts.entry(entry.archetype.clone()).or_insert(0) += 1;
        }
        for archetype in AGENT_ARCHETYPES {
            if births >= max_births || self.active_agent_count() >= max_active {
                break;
            }
            let target = target_for(archetype);
            let active = active_by_archetype.get(archetype).copied().unwrap_or(0);
            let pending = pending_counts.get(archetype).copied().unwrap_or(0);
            let deficit = target.saturating_sub(active).saturating_sub(pending);
            for _ in 0..deficit {
                if births >= max_births || self.active_agent_count() >= max_active {
                    break;
                }
                if focus_pool.is_none() {
                    focus_pool = Some(self.bot_focus_pool());
                }
                if used_sets.is_none() {
                    used_sets = Some(self.lifecycle_used_sets());
                }
                let born = self
                    .birth_agent_with_pool_tracked(
                        archetype,
                        now_ms,
                        focus_pool
                            .as_ref()
                            .expect("focus pool initialized")
                            .as_ref(),
                        used_sets.as_mut(),
                    )
                    .is_some();
                if born {
                    births += 1;
                    *active_by_archetype
                        .entry(archetype.to_string())
                        .or_insert(0) += 1;
                } else {
                    break;
                }
            }
        }
        if births > 0 {
            self.rebuild_liquidity_index();
        }
        births
    }

    /// Creates a spin-off child of an active parent: new deterministic
    /// identity/actor/account plus a conserved transfer of a bounded share of
    /// parent cash and unlocked inventory with an ownership link.
    pub fn split_off_agent(&mut self, parent_firm_id: &str, now_ms: i64) -> Option<String> {
        self.split_off_agent_impl(parent_firm_id, now_ms, false)
    }

    fn split_off_agent_impl(
        &mut self,
        parent_firm_id: &str,
        now_ms: i64,
        force_fault: bool,
    ) -> Option<String> {
        let mut trial = self.clone();
        let result = trial.split_off_agent_inner(parent_firm_id, now_ms, force_fault);
        if result.is_some() {
            *self = trial;
        }
        result
    }

    #[cfg(test)]
    fn split_off_agent_with_fault(&mut self, parent_firm_id: &str, now_ms: i64) -> Option<String> {
        self.split_off_agent_impl(parent_firm_id, now_ms, true)
    }

    #[allow(clippy::too_many_lines)]
    fn split_off_agent_inner(
        &mut self,
        parent_firm_id: &str,
        now_ms: i64,
        force_fault: bool,
    ) -> Option<String> {
        let canonical_parent = self.canonical_firm_id(parent_firm_id);
        let parent_id = canonical_parent.as_str();
        let parent = self.bots.bots.get(parent_id)?.clone();
        if !parent.is_active() {
            return None;
        }
        let max_active = usize::try_from(self.rules.simulation.population.max_active).unwrap_or(0);
        if max_active > 0 && self.active_agent_count() >= max_active {
            return None;
        }
        let archetype = parent.archetype.clone();
        if !AGENT_ARCHETYPES.contains(&archetype.as_str()) {
            return None;
        }
        let start_serial = self
            .bots
            .next_agent_serial
            .max(self.bots.next_entrant_serial)
            .saturating_add(1);
        let (serial, identity) = self.lifecycle_generate_identity(&archetype, start_serial)?;
        let child_actor = super::accounts::canonical_actor_id(&identity.id, archetype == "analyst");
        if self.bots.bots.contains_key(&identity.id)
            || self.bots.former_agents.contains_key(&identity.id)
            || self.bots.frozen_agents.contains_key(&identity.id)
            || self.venue_accounts.accounts.contains_key(&child_actor)
            || self.market.actor_cash.contains_key(&child_actor)
            || crate::venues::is_legacy_venue_seed_actor(&child_actor)
        {
            return None;
        }
        let parent_actor = parent.actor_id.clone();
        if crate::economy::open_venue_account(self, &child_actor).is_err() {
            return None;
        }

        // Cash transfer: bounded quarter share of each wallet (at least 1 cent
        // when the parent holds cash, never negative).
        let parent_market = self.venue_balance(&parent_actor, Wallet::Market).max(0);
        let parent_vault = self.venue_balance(&parent_actor, Wallet::Vault).max(0);
        let market_transfer = if parent_market > 0 {
            mul_div_sat(parent_market, 2_500, 10_000)
                .max(1)
                .min(parent_market)
        } else {
            0
        };
        let vault_transfer = if parent_vault > 0 {
            mul_div_sat(parent_vault, 2_500, 10_000)
                .max(1)
                .min(parent_vault)
        } else {
            0
        };
        let reference = Some(format!("agent_split_off:{}:{}", parent_id, identity.id));
        if market_transfer > 0
            && crate::economy::post_transfer(
                self,
                &parent_actor,
                &child_actor,
                Wallet::Market,
                market_transfer,
                LedgerKind::Other,
                reference.clone(),
                "Agent split-off capital transfer",
                now_ms,
            )
            .is_err()
        {
            return None;
        }
        if force_fault {
            return None;
        }
        if vault_transfer > 0
            && crate::economy::post_transfer(
                self,
                &parent_actor,
                &child_actor,
                Wallet::Vault,
                vault_transfer,
                LedgerKind::Other,
                reference.clone(),
                "Agent split-off capital transfer",
                now_ms,
            )
            .is_err()
        {
            return None;
        }

        // Inventory transfer: deterministic bounded share of unlocked
        // unescrowed, non-collateral items; ownership and cost basis move
        // without minting or burning.
        let mut transferred_basis = 0i64;
        let now = self.world_time_ms;
        let mut instance_ids: Vec<String> = self
            .owned_instances(&parent_actor)
            .into_iter()
            .filter(|instance| {
                !instance.is_escrowed()
                    && !instance.is_collateral()
                    && !instance.is_locked_for(now, domain::enums::TradePlatform::NonMarket)
            })
            .map(|instance| instance.id.clone())
            .collect();
        instance_ids.sort();
        let instance_take = if instance_ids.is_empty() {
            0
        } else {
            (instance_ids.len() / 4).clamp(1, 4).min(instance_ids.len())
        };
        for instance_id in instance_ids.into_iter().take(instance_take) {
            let old_owner = parent_actor.clone();
            let basis = if let Some(instance) = self.inventory.instances.get_mut(&instance_id) {
                if instance.owner_id != parent_actor {
                    continue;
                }
                instance.owner_id.clone_from(&child_actor);
                instance.cost_basis_cents.max(0)
            } else {
                continue;
            };
            self.inventory
                .on_instance_owner_changed(&instance_id, &old_owner);
            transferred_basis = transferred_basis.saturating_add(basis);
        }
        let mut stack_ids: Vec<String> = self
            .owned_stacks(&parent_actor)
            .into_iter()
            .filter(|stack| {
                stack.qty > 0
                    && !stack.is_collateral()
                    && !stack.is_locked_for(now, domain::enums::TradePlatform::NonMarket)
            })
            .map(|stack| stack.id.clone())
            .collect();
        stack_ids.sort();
        let stack_take = if stack_ids.is_empty() {
            0
        } else {
            (stack_ids.len() / 4).clamp(1, 2).min(stack_ids.len())
        };
        for stack_id in stack_ids.into_iter().take(stack_take) {
            let Some(stack) = self.inventory.stacks.get(&stack_id).cloned() else {
                continue;
            };
            if stack.owner_id != parent_actor || stack.qty == 0 {
                continue;
            }
            let basis = stack.cost_basis_total_cents.max(0);
            if let Some(stored) = self.inventory.stacks.get_mut(&stack_id) {
                stored.owner_id.clone_from(&child_actor);
            }
            self.inventory
                .on_stack_removed(&stack_id, &parent_actor, &stack.sku);
            self.inventory
                .on_stack_inserted(&stack_id, &child_actor, &stack.sku);
            transferred_basis = transferred_basis.saturating_add(basis);
        }
        let transferred_cash = market_transfer.saturating_add(vault_transfer);
        let transferred_total = transferred_cash.saturating_add(transferred_basis).max(1);
        let child_market = self.venue_balance(&child_actor, Wallet::Market);
        self.market
            .actor_cash
            .insert(child_actor.clone(), child_market);
        let previous_parent_external = parent.external_inflow_cents;
        let basis_reallocated = transferred_total.min(previous_parent_external);
        if let Some(parent_bot) = self.bots.bots.get_mut(parent_id) {
            parent_bot.external_inflow_cents = parent_bot
                .external_inflow_cents
                .saturating_sub(basis_reallocated);
            parent_bot.initial_capital_cents = parent_bot
                .initial_capital_cents
                .saturating_sub(basis_reallocated);
            parent_bot.week_start_external_inflow_cents = parent_bot
                .week_start_external_inflow_cents
                .saturating_sub(basis_reallocated);
        }
        let weekly_budget = mul_div_sat(transferred_total, 3_000, 10_000).max(1_000);
        let bias_bps = lifecycle_bias_bps(self.seed, &child_actor, serial);
        // Bounded trait inheritance: inherit a deterministic slice of parent
        // traits (1..=2) and blend bounded personality metadata, filling the
        // remaining trait slots from the fresh identity (never unbounded).
        let mut inherited_traits: Vec<String> = Vec::new();
        let inherit_count = if parent.strategy_traits.is_empty() {
            0
        } else {
            1 + usize::try_from(serial % 2).unwrap_or(0)
        };
        for offset in 0..inherit_count.min(parent.strategy_traits.len()).min(2) {
            let index = usize::try_from(
                (serial.wrapping_add(offset as u64)) % parent.strategy_traits.len() as u64,
            )
            .unwrap_or(0);
            let trait_id = &parent.strategy_traits[index];
            if !inherited_traits.iter().any(|existing| existing == trait_id) {
                inherited_traits.push(trait_id.clone());
            }
        }
        for trait_id in &identity.strategy_traits {
            if inherited_traits.len() >= 4 {
                break;
            }
            if !inherited_traits.iter().any(|existing| existing == trait_id) {
                inherited_traits.push(trait_id.clone());
            }
        }
        if inherited_traits.is_empty() {
            inherited_traits.extend(identity.strategy_traits.iter().take(4).cloned());
        }
        let parent_style = parent.strategy_style.trim();
        let child_style = if !parent_style.is_empty() && serial % 2 == 0 {
            parent_style.to_string()
        } else if !identity.strategy_style.trim().is_empty() {
            identity.strategy_style.clone()
        } else {
            parent_style.to_string()
        };
        let parent_risk = if parent.risk_tolerance_bps > 0 {
            parent.risk_tolerance_bps
        } else {
            identity.risk_tolerance_bps
        };
        let child_risk_tolerance =
            ((parent_risk.saturating_mul(2)).saturating_add(identity.risk_tolerance_bps) / 3)
                .clamp(1_000, 9_000);
        let parent_horizon = if parent.horizon_ticks > 0 {
            parent.horizon_ticks
        } else {
            identity.horizon_ticks
        };
        let child_horizon =
            i64::midpoint(i64::from(parent_horizon), i64::from(identity.horizon_ticks))
                .clamp(4, 2_880);
        let child_horizon = u32::try_from(child_horizon).unwrap_or(identity.horizon_ticks);
        let lineage_root = if parent.lineage_root_id.trim().is_empty() {
            parent.id.clone()
        } else {
            parent.lineage_root_id.clone()
        };
        let child_generation = parent.spin_off_generation.saturating_add(1).min(8);
        let child_trust = i64::midpoint(parent.trust_bps, 5_000).clamp(0, 10_000);
        let child = BotFirm {
            id: identity.id.clone(),
            actor_id: child_actor.clone(),
            name: identity.name.clone(),
            archetype: archetype.clone(),
            initials: identity.initials.clone(),
            avatar_color: identity.color.clone(),
            slug: identity.slug.clone(),
            tagline: identity.tagline.clone(),
            bio: identity.bio.clone(),
            strategy_traits: inherited_traits,
            home_categories: identity.home_categories.clone(),
            risk_profile: identity.risk_profile.clone(),
            capital_tier: parent.capital_tier.max(1),
            strategy_style: child_style,
            risk_tolerance_bps: child_risk_tolerance,
            horizon_ticks: child_horizon,
            career_tier: 1,
            promotions: 0,
            demotions: 0,
            trust_bps: child_trust,
            last_reputation_day: None,
            last_reputation_realized_pnl_cents: 0,
            last_career_review_day: None,
            lineage_root_id: lineage_root,
            spin_off_generation: child_generation,
            former_names: Vec::new(),
            former_slugs: Vec::new(),
            rebrand_history: Vec::new(),
            career_history: Vec::new(),
            status: "active".to_string(),
            initial_capital_cents: basis_reallocated,
            realized_pnl_cents: 0,
            fees_cents: 0,
            external_inflow_cents: basis_reallocated,
            weekly_budget_cents: weekly_budget,
            weekly_spent_cents: 0,
            week_index: crate::progression::time::week_index(now_ms),
            focus_skus: parent.focus_skus.iter().take(5).cloned().collect(),
            memory: BotMemory {
                bias_bps,
                last_action_tick: None,
                observations: 0,
                last_regime: String::new(),
                distress_ticks: 0,
                war_intensity: 0,
                cert_day: 0,
                cert_today: 0,
            },
            reputation: 0,
            obituary_issued: false,
            became_former_at_ms: None,
            is_analyst: archetype == "analyst",
            last_supply_week: 0,
            week_start_net_worth_cents: transferred_total,
            week_start_external_inflow_cents: basis_reallocated,
            last_net_worth_cents: transferred_total,
            last_unrealized_pnl_cents: 0,
            last_report_week: 0,
            computed_weekly_budget_cents: weekly_budget,
            high_water_net_worth_cents: transferred_total,
            weekly_budget_overridden: false,
            joined_at_ms: now_ms,
            parent_firm_id: Some(parent_id.to_string()),
            model_state: crate::sim::bots::AgentModelState::default(),
        };
        self.bots.bots.insert(identity.id.clone(), child);
        self.bots.lifecycle_births_total = self.bots.lifecycle_births_total.saturating_add(1);
        self.index_bot_aliases(&identity.id, &child_actor, archetype == "analyst");
        let tick_index = u64::try_from(now_ms.div_euclid(self.rules.tick_ms.max(1))).unwrap_or(0);
        self.scheduler_register_agent(&identity.id, &archetype, tick_index);
        self.bots.next_agent_serial = serial;
        let _ = self.refresh_agent_accounting(&child_actor);
        let _ = self.refresh_agent_accounting(&parent_actor);
        self.revision = self.revision.saturating_add(1);
        self.rebuild_liquidity_index();
        Some(identity.id)
    }

    /// Per-tick lifecycle scheduler called from maintenance. Honors T28a
    /// cadences/caps; no-op while the staged population flag is disabled.
    pub fn on_agent_lifecycle_tick(&mut self, tick_end_ms: i64) {
        if !self.bots.initialized || !self.rules.simulation.population.enabled {
            return;
        }
        let tick_index = self.lifecycle_tick_index(tick_end_ms);
        if tick_index == 0 {
            return;
        }
        let config = self.rules.simulation.population.clone();
        if config.birth_cadence_ticks > 0
            && tick_index.is_multiple_of(config.birth_cadence_ticks)
            && self.bots.last_lifecycle_birth_tick != Some(tick_index)
        {
            self.bots.last_lifecycle_birth_tick = Some(tick_index);
            let _ = self.replenish_population(tick_end_ms);
        }
        if config.retire_cadence_ticks > 0
            && tick_index.is_multiple_of(config.retire_cadence_ticks)
            && self.bots.last_lifecycle_retire_tick != Some(tick_index)
        {
            self.bots.last_lifecycle_retire_tick = Some(tick_index);
            let cap = usize::try_from(config.max_retirements_per_tick).unwrap_or(1);
            let retire_salt = self.seed
                ^ fnv1a(b"agent_retire_pick")
                ^ tick_index.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut candidates: Vec<(u64, String)> = self
                .bots
                .bots
                .values()
                .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
                .map(|bot| {
                    (
                        domain::rng::splitmix64(retire_salt ^ fnv1a(bot.id.as_bytes())),
                        bot.id.clone(),
                    )
                })
                .collect();
            candidates.sort_by_key(|a| a.0);
            candidates.truncate(cap);
            let mut retired_any = false;
            // Intermediate archive/retire steps do not depend on changes to
            // or mutate the alias index (any indirect lookup via display
            // names sees unchanged active-firm mappings), and retirements
            // leave active-firm alias mappings unchanged while the final
            // rebuild also re-adds former-archive aliases. Keeping
            // `agent_alias_index` stale between retirements is therefore
            // safe; rebuild it once after the batch loop.
            for (_, firm_id) in candidates {
                retired_any |= self.retire_agent_with_index_rebuild(&firm_id, tick_end_ms, false);
            }
            if retired_any {
                self.rebuild_agent_alias_indexes();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use domain::catalog::parse_catalog;
    use domain::content::{CONTENT_FILES, parse_content};

    use super::*;
    use crate::world::initialize_new_world;

    const T0: i64 = 1_700_006_400_000;

    fn enabled_world() -> World {
        let data_dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
        let catalog_text =
            std::fs::read_to_string(data_dir.join("catalog.json")).expect("read curated catalog");
        let catalog = parse_catalog(&catalog_text).expect("catalog parses");
        let documents = CONTENT_FILES
            .into_iter()
            .map(|stem| {
                let path = data_dir.join("content").join(format!("{stem}.json"));
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
                (stem.to_string(), text)
            })
            .collect::<BTreeMap<_, _>>();
        let mut content = parse_content(&documents).expect("content parses");
        content.config.simulation.population.enabled = true;
        content.config.simulation.population.include_founders = false;
        content.config.simulation.population.bands = AGENT_ARCHETYPES
            .iter()
            .map(|archetype| ((*archetype).to_string(), 1_u32))
            .collect();
        content.config.simulation.population.stress_multiplier_bps = 10_000;
        content.config.simulation.population.max_active = 60;
        initialize_new_world(&catalog, &content, &content.config, 730, T0).expect("world")
    }

    #[test]
    fn lifecycle_birth_and_death_counters_track_transitions() {
        let mut world = enabled_world();
        let before_births = world.bots.lifecycle_births_total;
        let before_deaths = world.bots.lifecycle_deaths_total;
        let firm_id = world
            .bots
            .bots
            .values()
            .find(|bot| bot.is_active() && bot.archetype != "market_maker")
            .expect("retirable non-market-maker firm")
            .id
            .clone();
        let archetype = world
            .bots
            .bots
            .get(&firm_id)
            .expect("firm")
            .archetype
            .clone();
        assert!(world.retire_agent(&firm_id, T0 + 1_000));
        assert_eq!(world.bots.lifecycle_deaths_total, before_deaths + 1);
        let former = world
            .bots
            .former_agents
            .get(&firm_id)
            .expect("archived former");
        assert_eq!(former.status, AgentStatus::Retired);
        assert!(world.birth_agent(&archetype, T0 + 2_000).is_some());
        assert_eq!(world.bots.lifecycle_births_total, before_births + 1);
    }

    #[test]
    fn split_off_failure_is_atomic_and_leaves_no_orphan_account() {
        let mut world = enabled_world();
        let parent = world
            .bots
            .bots
            .values()
            .find(|bot| {
                bot.is_active()
                    && bot.id.starts_with("firm_")
                    && world.bot_balances_cents(&bot.actor_id).0 > 0
                    && world.bot_balances_cents(&bot.actor_id).1 > 0
            })
            .expect("funded generated parent")
            .clone();
        let before_bots = world.bots.bots.clone();
        let before_accounts = world.venue_accounts.accounts.clone();
        let before_actor_cash = world.market.actor_cash.clone();
        let before_inventory = world.inventory.clone();
        let before_ledger = world.ledger.clone();
        let before_serial = world.bots.next_agent_serial;
        let before_revision = world.revision;
        let result = world.split_off_agent_with_fault(&parent.id, T0 + 1_000);
        assert!(result.is_none(), "forced failure returns None");
        assert_eq!(world.bots.bots, before_bots);
        assert_eq!(world.venue_accounts.accounts, before_accounts);
        assert_eq!(world.market.actor_cash, before_actor_cash);
        assert_eq!(world.inventory, before_inventory);
        assert_eq!(world.ledger, before_ledger);
        assert_eq!(world.bots.next_agent_serial, before_serial);
        assert_eq!(world.revision, before_revision);
        assert!(
            !world
                .venue_accounts
                .accounts
                .keys()
                .any(|actor| actor != &parent.actor_id
                    && actor.starts_with("bot_firm_")
                    && !before_accounts.contains_key(actor))
        );
    }

    #[test]
    fn batch_retire_reindex_matches_per_retire_rebuild() {
        let mut batch_world = enabled_world();
        let mut reference_world = enabled_world();
        assert_eq!(batch_world, reference_world);
        let now = T0;
        batch_world.on_agent_lifecycle_tick(now);

        let tick_index = reference_world.lifecycle_tick_index(now);
        let config = reference_world.rules.simulation.population.clone();
        if config.birth_cadence_ticks > 0
            && tick_index.is_multiple_of(config.birth_cadence_ticks)
            && reference_world.bots.last_lifecycle_birth_tick != Some(tick_index)
        {
            reference_world.bots.last_lifecycle_birth_tick = Some(tick_index);
            let _ = reference_world.replenish_population(now);
        }
        if config.retire_cadence_ticks > 0
            && tick_index.is_multiple_of(config.retire_cadence_ticks)
            && reference_world.bots.last_lifecycle_retire_tick != Some(tick_index)
        {
            reference_world.bots.last_lifecycle_retire_tick = Some(tick_index);
            let cap = usize::try_from(config.max_retirements_per_tick).unwrap_or(1);
            let retire_salt = reference_world.seed
                ^ fnv1a(b"agent_retire_pick")
                ^ tick_index.wrapping_mul(0x9E37_79B9_7F4A_7C15);
            let mut candidates: Vec<(u64, String)> = reference_world
                .bots
                .bots
                .values()
                .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
                .map(|bot| {
                    (
                        domain::rng::splitmix64(retire_salt ^ fnv1a(bot.id.as_bytes())),
                        bot.id.clone(),
                    )
                })
                .collect();
            candidates.sort_by_key(|candidate| candidate.0);
            candidates.truncate(cap);
            for (_, firm_id) in candidates {
                let _ = reference_world.retire_agent(&firm_id, now);
            }
        }
        assert!(
            batch_world.bots.lifecycle_deaths_total > 0,
            "test must exercise at least one retirement"
        );
        assert_eq!(batch_world, reference_world);
    }

    #[test]
    fn batch_births_with_reused_used_sets_match_per_birth_rebuild() {
        let mut batch_world = enabled_world();
        let mut single_world = enabled_world();
        assert_eq!(batch_world, single_world);
        let batch_focus = batch_world.bot_focus_pool();
        let single_focus = single_world.bot_focus_pool();
        let mut used = batch_world.lifecycle_used_sets();
        let archetypes = ["flipper", "sniper", "unboxer_alchemist", "market_maker"];
        let mut batch_ids = Vec::new();
        let mut single_ids = Vec::new();
        for (index, archetype) in archetypes.iter().enumerate() {
            let now = T0 + 1_000 + i64::try_from(index).expect("index");
            let batch_id = batch_world
                .birth_agent_with_pool_tracked(
                    archetype,
                    now,
                    batch_focus.as_ref(),
                    Some(&mut used),
                )
                .expect("batch birth");
            let single_id = single_world
                .birth_agent_with_pool_tracked(archetype, now, single_focus.as_ref(), None)
                .expect("single birth");
            batch_ids.push(batch_id);
            single_ids.push(single_id);
        }
        assert_eq!(batch_ids, single_ids);
        let rebuilt = batch_world.lifecycle_used_sets();
        assert_eq!(used.ids, rebuilt.ids);
        assert_eq!(used.names, rebuilt.names);
        assert_eq!(used.slugs, rebuilt.slugs);
        assert_eq!(
            batch_world, single_world,
            "reused identity sets and per-birth rebuilds must be equivalent"
        );
    }
}
