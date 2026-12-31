use domain::Wallet;
use domain::content::agent::AGENT_ARCHETYPES;

use super::super::{BotFirm, BotMemory};
use super::identity::lifecycle_bias_bps;
use crate::ledger::LedgerKind;
use crate::valuation::mul_div_sat;
use crate::world::World;

impl World {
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
    pub(super) fn split_off_agent_with_fault(
        &mut self,
        parent_firm_id: &str,
        now_ms: i64,
    ) -> Option<String> {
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
        let child_actor =
            super::super::accounts::canonical_actor_id(&identity.id, archetype == "analyst");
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
}
