use domain::Wallet;

use super::super::{
    AgentStatus, FormerAgent, FrozenAgentMarker, PendingReplenish, frozen_agent_cap,
};
use crate::ledger::LedgerKind;
use crate::world::World;

impl World {
    pub(super) fn archive_former_bot(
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
}
