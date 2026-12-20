//! Personal lockers, stack-safe moves and ordered auto-file rules (Task 6).

mod auto_file;
mod moves;

pub use auto_file::{
    ApplyAutoFileResult, AutoFileConditions, AutoFileMove, AutoFileRule, AutoFileRuleInput,
    AutoFileRuleUpdate,
};
pub use moves::{MoveInventoryRequest, MoveInventoryResult, StackMoveRequest};

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::profile::Locker;

/// Result of deleting a locker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeleteLockerResult {
    /// Removed locker id.
    pub locker_id: String,
    /// Instances moved to Main Shelf.
    pub moved_instances: usize,
    /// Stacks moved to Main Shelf.
    pub moved_stacks: usize,
    /// Rules disabled because they targeted the removed locker.
    pub disabled_rules: usize,
}

fn validate_locker_fields(
    name: &str,
    icon: &str,
    color: &str,
) -> Result<(String, String, String), WorldError> {
    let name = name.trim();
    let chars = name.chars().count();
    if chars == 0 || chars > 40 || name.chars().any(char::is_control) {
        return Err(WorldError::InvalidLocker(
            "name must be 1-40 printable characters".to_string(),
        ));
    }
    let icon = icon.trim();
    if icon.is_empty()
        || icon.len() > 24
        || !icon
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
    {
        return Err(WorldError::InvalidLocker(
            "icon must be 1-24 safe characters".to_string(),
        ));
    }
    let color = color.trim().to_lowercase();
    let valid_color = color.len() == 7
        && color.starts_with('#')
        && color[1..].chars().all(|ch| ch.is_ascii_hexdigit());
    if !valid_color {
        return Err(WorldError::InvalidLocker(
            "color must be in #rrggbb format".to_string(),
        ));
    }
    Ok((name.to_string(), icon.to_string(), color))
}

fn allocate_locker_id(profile: &crate::profile::Profile) -> String {
    let mut max = 0u64;
    for locker in &profile.lockers {
        if let Some(suffix) = locker.id.strip_prefix("locker_")
            && let Ok(value) = suffix.parse::<u64>()
        {
            max = max.max(value);
        }
    }
    let mut next = max.saturating_add(1);
    loop {
        let candidate = format!("locker_{next}");
        if !profile.lockers.iter().any(|locker| locker.id == candidate) {
            return candidate;
        }
        next = next.saturating_add(1);
    }
}

impl crate::world::World {
    /// Creates a new locker (max `lockers.max_lockers` = 12).
    ///
    /// # Errors
    ///
    /// Returns structured locker/profile errors.
    pub fn create_locker(
        &mut self,
        profile_id: &str,
        name: &str,
        icon: &str,
        color: &str,
    ) -> Result<Locker, WorldError> {
        let (name, icon, color) = validate_locker_fields(name, icon, color)?;
        let max_lockers = self.rules.lockers.max_lockers;
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if u32::try_from(profile.lockers.len()).unwrap_or(u32::MAX) >= max_lockers {
            return Err(WorldError::LockerLimit { max: max_lockers });
        }
        let id = allocate_locker_id(profile);
        let locker = Locker {
            id,
            name,
            icon,
            color,
        };
        let profile = self
            .profile_mut(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        profile.lockers.push(locker.clone());
        self.revision = self.revision.saturating_add(1);
        Ok(locker)
    }

    /// Updates a locker's name/icon/color. Contents stay assigned to its id.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::LockerNotFound`] or [`WorldError::InvalidLocker`].
    pub fn update_locker(
        &mut self,
        profile_id: &str,
        locker_id: &str,
        name: Option<&str>,
        icon: Option<&str>,
        color: Option<&str>,
    ) -> Result<Locker, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        let existing = profile
            .lockers
            .iter()
            .find(|locker| locker.id == locker_id)
            .cloned()
            .ok_or(WorldError::LockerNotFound)?;
        let (name, icon, color) = validate_locker_fields(
            name.unwrap_or(&existing.name),
            icon.unwrap_or(&existing.icon),
            color.unwrap_or(&existing.color),
        )?;
        let updated = Locker {
            id: existing.id,
            name,
            icon,
            color,
        };
        if let Some(profile) = self.profile_mut(profile_id)
            && let Some(slot) = profile
                .lockers
                .iter_mut()
                .find(|locker| locker.id == locker_id)
        {
            *slot = updated.clone();
        }
        self.revision = self.revision.saturating_add(1);
        Ok(updated)
    }

    /// Deletes a non-Main locker, moving its contents to Main Shelf and
    /// disabling rules that targeted it.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::LockerNotFound`] or [`WorldError::InvalidLocker`]
    /// when trying to delete the Main Shelf.
    pub fn delete_locker(
        &mut self,
        profile_id: &str,
        locker_id: &str,
    ) -> Result<DeleteLockerResult, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        if profile
            .lockers
            .first()
            .is_some_and(|main| main.id == locker_id)
        {
            return Err(WorldError::InvalidLocker(
                "Main Shelf cannot be deleted".to_string(),
            ));
        }
        if !profile.lockers.iter().any(|locker| locker.id == locker_id) {
            return Err(WorldError::LockerNotFound);
        }
        let mut moved_instances = 0usize;
        let mut moved_stacks = 0usize;
        for instance in self.inventory.instances.values_mut() {
            if instance.owner_id == profile_id && instance.locker_id.as_deref() == Some(locker_id) {
                instance.locker_id = None;
                moved_instances += 1;
            }
        }
        for stack in self.inventory.stacks.values_mut() {
            if stack.owner_id == profile_id && stack.locker_id.as_deref() == Some(locker_id) {
                stack.locker_id = None;
                moved_stacks += 1;
            }
        }
        let mut disabled_rules = 0usize;
        let profile = self
            .profile_mut(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        profile.lockers.retain(|locker| locker.id != locker_id);
        for rule in &mut profile.auto_file_rules {
            if rule.locker_id == locker_id {
                if rule.enabled {
                    disabled_rules += 1;
                }
                rule.enabled = false;
            }
        }
        self.revision = self.revision.saturating_add(1);
        Ok(DeleteLockerResult {
            locker_id: locker_id.to_string(),
            moved_instances,
            moved_stacks,
            disabled_rules,
        })
    }
}
