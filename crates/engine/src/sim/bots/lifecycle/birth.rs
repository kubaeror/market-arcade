use domain::content::agent::AGENT_ARCHETYPES;

use super::super::init::SeedFirm;
use super::identity::LifecycleUsedSets;
use crate::world::World;

impl World {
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
    pub(super) fn birth_agent_with_pool_tracked(
        &mut self,
        archetype: &str,
        now_ms: i64,
        focus_pool: &super::super::init::BotFocusPool,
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
}
