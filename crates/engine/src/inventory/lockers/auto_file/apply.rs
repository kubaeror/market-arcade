//! Auto-file rule matching, first-match-wins resolution and dry-run/execute.

use super::{ApplyAutoFileResult, AutoFileMove, AutoFileRule};
use crate::error::WorldError;

impl crate::world::World {
    fn rule_matches(
        &self,
        rule: &AutoFileRule,
        sku: &str,
        source: &str,
        unit_value_cents: i64,
    ) -> bool {
        if !rule.enabled {
            return false;
        }
        let Some(meta) = self.catalog.sku(sku) else {
            return false;
        };
        let base = self.catalog.base(&meta.base_id);
        let c = &rule.conditions;
        if c.category
            .as_deref()
            .is_some_and(|value| value != meta.category)
        {
            return false;
        }
        if let Some(value) = c.container_type.as_deref() {
            let kind_match = base.is_some_and(|base| {
                base.item_type == "container" && base.kind.as_deref() == Some(value)
            });
            if !kind_match {
                return false;
            }
        }
        if c.rarity
            .as_deref()
            .is_some_and(|value| value != meta.rarity)
        {
            return false;
        }
        if let Some(value) = c.collection.as_deref()
            && meta.collection.as_deref() != Some(value)
        {
            return false;
        }
        if c.min_value_cents.is_some_and(|min| unit_value_cents < min) {
            return false;
        }
        if let Some(tag) = c.tag.as_deref()
            && !meta.tags.iter().any(|candidate| candidate == tag)
        {
            return false;
        }
        if c.source.as_deref().is_some_and(|value| value != source) {
            return false;
        }
        if let Some(armory) = c.armory {
            let is_armory = source == "armory";
            if is_armory != armory {
                return false;
            }
        }
        true
    }

    fn matching_locker_for(
        &self,
        profile_id: &str,
        sku: &str,
        source: &str,
        unit_value_cents: i64,
    ) -> Option<(String, String)> {
        let profile = self.profile(profile_id)?;
        for rule in &profile.auto_file_rules {
            if !rule.enabled {
                continue;
            }
            if !profile
                .lockers
                .iter()
                .any(|locker| locker.id == rule.locker_id)
            {
                continue;
            }
            if self.rule_matches(rule, sku, source, unit_value_cents) {
                return Some((rule.locker_id.clone(), rule.id.clone()));
            }
        }
        None
    }

    /// Auto-files a newly acquired instance using the first matching enabled
    /// rule. No match leaves it on the Main Shelf.
    pub fn auto_file_instance(&mut self, profile_id: &str, instance_id: &str) -> Option<String> {
        let (sku, source) = {
            let instance = self.inventory.instances.get(instance_id)?;
            if instance.owner_id != profile_id {
                return None;
            }
            (instance.sku.clone(), instance.source.clone())
        };
        let value = self
            .inventory
            .instances
            .get(instance_id)
            .map_or(0, |instance| {
                crate::vault::pricing::instance_value_cents(self, instance)
            });
        let (locker_id, _rule_id) = self.matching_locker_for(profile_id, &sku, &source, value)?;
        if let Some(instance) = self.inventory.instances.get_mut(instance_id) {
            instance.locker_id = Some(locker_id.clone());
        }
        Some(locker_id)
    }

    /// Resolves the first matching enabled auto-file rule locker for a new
    /// stack drop before minting. Preserves the existing stack unit value
    /// lookup used by rule matching.
    #[must_use]
    pub fn resolve_auto_file_stack_locker(
        &self,
        profile_id: &str,
        sku: &str,
        source: &str,
    ) -> Option<String> {
        let value = crate::vault::pricing::stack_unit_value_cents(self, sku);
        let (locker_id, _rule_id) = self.matching_locker_for(profile_id, sku, source, value)?;
        Some(locker_id)
    }

    /// Auto-files a newly acquired stack using the first matching enabled rule.
    /// No-op when the stack is already in the resolved locker.
    pub fn auto_file_stack(&mut self, profile_id: &str, stack_id: &str) -> Option<String> {
        let (sku, source, current_locker) = {
            let stack = self.inventory.stacks.get(stack_id)?;
            if stack.owner_id != profile_id {
                return None;
            }
            (
                stack.sku.clone(),
                stack.source.clone(),
                stack.locker_id.clone(),
            )
        };
        let locker_id = self.resolve_auto_file_stack_locker(profile_id, &sku, &source)?;
        if current_locker.as_deref() == Some(locker_id.as_str()) {
            return Some(locker_id);
        }
        if let Some(stack) = self.inventory.stacks.get_mut(stack_id) {
            stack.locker_id = Some(locker_id.clone());
        }
        Some(locker_id)
    }

    fn compute_auto_file_moves(&self, profile_id: &str) -> Vec<AutoFileMove> {
        let mut moves = Vec::new();
        let mut instance_ids: Vec<String> = self
            .inventory
            .instances
            .values()
            .filter(|instance| instance.owner_id == profile_id)
            .map(|instance| instance.id.clone())
            .collect();
        instance_ids.sort();
        for id in instance_ids {
            let Some(instance) = self.inventory.instances.get(&id) else {
                continue;
            };
            let value = crate::vault::pricing::instance_value_cents(self, instance);
            if let Some((locker_id, rule_id)) =
                self.matching_locker_for(profile_id, &instance.sku, &instance.source, value)
            {
                let from = instance.locker_id.clone();
                if from.as_deref() != Some(locker_id.as_str()) {
                    moves.push(AutoFileMove {
                        kind: "instance".to_string(),
                        item_id: id,
                        sku: instance.sku.clone(),
                        from_locker_id: from,
                        to_locker_id: locker_id,
                        rule_id,
                    });
                }
            }
        }
        let mut stack_ids: Vec<String> = self
            .inventory
            .stacks
            .values()
            .filter(|stack| stack.owner_id == profile_id && stack.qty > 0)
            .map(|stack| stack.id.clone())
            .collect();
        stack_ids.sort();
        for id in stack_ids {
            let Some(stack) = self.inventory.stacks.get(&id) else {
                continue;
            };
            let value = crate::vault::pricing::stack_unit_value_cents(self, &stack.sku);
            if let Some((locker_id, rule_id)) =
                self.matching_locker_for(profile_id, &stack.sku, &stack.source, value)
            {
                let from = stack.locker_id.clone();
                if from.as_deref() != Some(locker_id.as_str()) {
                    moves.push(AutoFileMove {
                        kind: "stack".to_string(),
                        item_id: id,
                        sku: stack.sku.clone(),
                        from_locker_id: from,
                        to_locker_id: locker_id,
                        rule_id,
                    });
                }
            }
        }
        moves.sort_by(|a, b| a.item_id.cmp(&b.item_id));
        moves
    }

    /// Dry-run preview of `apply_rules_now`.
    #[must_use]
    pub fn preview_apply_auto_file_rules(&self, profile_id: &str) -> Vec<AutoFileMove> {
        self.compute_auto_file_moves(profile_id)
    }

    /// Applies all auto-file rules now to existing inventory; when `dry_run`
    /// is true returns the preview without mutating state.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] for unknown profiles.
    pub fn apply_auto_file_rules(
        &mut self,
        profile_id: &str,
        dry_run: bool,
    ) -> Result<ApplyAutoFileResult, WorldError> {
        self.profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        let moves = self.compute_auto_file_moves(profile_id);
        let moved_instances = moves.iter().filter(|m| m.kind == "instance").count();
        let moved_stacks = moves.iter().filter(|m| m.kind == "stack").count();
        if !dry_run {
            for mv in &moves {
                if mv.kind == "instance" {
                    if let Some(instance) = self.inventory.instances.get_mut(&mv.item_id)
                        && instance.owner_id == profile_id
                    {
                        instance.locker_id = Some(mv.to_locker_id.clone());
                    }
                } else if let Some(stack) = self.inventory.stacks.get_mut(&mv.item_id)
                    && stack.owner_id == profile_id
                {
                    stack.locker_id = Some(mv.to_locker_id.clone());
                }
            }
            self.revision = self.revision.saturating_add(1);
        }
        Ok(ApplyAutoFileResult {
            dry_run,
            moves,
            moved_instances,
            moved_stacks,
        })
    }
}
