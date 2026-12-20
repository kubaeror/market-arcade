//! Office catalog hydration, unlock rules, layout validation/persistence,
//! display slot cleanup and deterministic guestbook generation.

use std::collections::{BTreeMap, BTreeSet};

use domain::content::ContentBundle;
use domain::rng::StreamRng;
use serde_json::Value;

use super::fnv1a;
use super::state::{
    MAX_OFFICE_NOTES, OfficeCatalog, OfficeDisplayItem, OfficeGuestNote, OfficeLayout,
    OfficeLayoutRequest, OfficeUnlock, ProfileOffice,
};
use crate::error::WorldError;
use crate::world::World;

impl World {
    /// Parses `office.json` into the office catalog (idempotent).
    pub fn hydrate_office_content(&mut self, content: &ContentBundle) {
        if self.office.initialized && !self.office.catalog.themes.is_empty() {
            return;
        }
        let Some(doc) = content.raw("office") else {
            return;
        };
        let mut catalog = OfficeCatalog::default();
        if let Some(slots) = doc.get("slots") {
            if let Some(value) = slots.get("display").and_then(Value::as_u64) {
                catalog.slots.display = usize::try_from(value).unwrap_or(12).clamp(1, 12);
            }
            if let Some(value) = slots.get("wall").and_then(Value::as_u64) {
                catalog.slots.wall = usize::try_from(value).unwrap_or(4).clamp(1, 4);
            }
            if let Some(value) = slots.get("desk_floor").and_then(Value::as_u64) {
                catalog.slots.desk_floor = usize::try_from(value).unwrap_or(4).clamp(1, 4);
            }
        }
        catalog.themes = doc
            .get("themes")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        catalog.furniture = doc
            .get("furniture")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        catalog.decor = doc
            .get("decor")
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        if let Some(default_office) = doc.get("default_office") {
            catalog.default_theme = default_office
                .get("theme")
                .and_then(Value::as_str)
                .unwrap_or("theme_default")
                .to_string();
            catalog.default_furniture = default_office
                .get("furniture")
                .and_then(|value| serde_json::from_value(value.clone()).ok())
                .unwrap_or_default();
            catalog.default_decor = default_office
                .get("decor")
                .and_then(|value| serde_json::from_value(value.clone()).ok())
                .unwrap_or_default();
        }
        if catalog.default_theme.is_empty() {
            catalog.default_theme = catalog
                .themes
                .first()
                .map_or_else(|| "theme_default".to_string(), |t| t.id.clone());
        }
        catalog.guestbook_templates = doc
            .get("guestbook")
            .and_then(|value| value.get("comment_templates"))
            .and_then(|value| serde_json::from_value(value.clone()).ok())
            .unwrap_or_default();
        self.office.catalog = catalog;
        self.office.initialized = true;
    }

    /// Evaluates whether one unlock rule is satisfied for `profile_id`.
    #[must_use]
    pub fn office_unlock_met(&self, profile_id: &str, unlock: &OfficeUnlock) -> bool {
        let Some(profile) = self.profile(profile_id) else {
            return false;
        };
        let reference = unlock.reference.as_deref().unwrap_or("");
        match unlock.kind.as_str() {
            "default" => true,
            "path" => self
                .player_progression(profile_id)
                .and_then(|state| state.active_path.clone())
                .is_some_and(|path| path == reference),
            "achievement" => {
                profile.achievements.contains(reference)
                    || profile.titles.iter().any(|title| title == reference)
            }
            "title" => profile.titles.iter().any(|title| title == reference),
            "contact_trust" => {
                let Some((contact_id, level_raw)) = reference.split_once(':') else {
                    return false;
                };
                let required = level_raw.parse::<u8>().unwrap_or(1);
                profile.contacts.iter().any(|(contact, state)| {
                    contact.as_str() == contact_id && state.unlocked && state.level >= required
                })
            }
            "campaign_chapter" => {
                let chapter = reference.parse::<u8>().unwrap_or(0);
                chapter > 0
                    && crate::progression::paths::campaign_chapter_reached(self, profile_id)
                        >= chapter
            }
            "division" => {
                let Some(membership) = self.leagues.league.memberships.get(profile_id) else {
                    return false;
                };
                let order_of = |id: &str| {
                    self.rules
                        .leagues
                        .divisions
                        .iter()
                        .position(|division| division.id == id)
                        .map_or(0, |index| index + 1)
                };
                let have = order_of(&membership.division_id);
                let need = order_of(reference);
                have > 0 && need > 0 && have >= need
            }
            _ => false,
        }
    }

    fn office_default_layout(&self) -> OfficeLayout {
        let catalog = &self.office.catalog;
        let mut layout = OfficeLayout {
            theme: catalog.default_theme.clone(),
            furniture: BTreeMap::new(),
            wall: vec![None; catalog.slots.wall],
            floor: vec![None; catalog.slots.desk_floor],
            trophies: vec![None; catalog.slots.display],
            display: vec![None; catalog.slots.display],
        };
        for item_id in &catalog.default_furniture {
            if let Some(item) = catalog.furniture.iter().find(|item| item.id == *item_id) {
                layout.furniture.insert(item.slot.clone(), item.id.clone());
            }
        }
        for item_id in &catalog.default_decor {
            if let Some(item) = catalog.decor.iter().find(|item| item.id == *item_id) {
                match item.slot.as_str() {
                    "wall" => {
                        if let Some(slot) = layout.wall.iter_mut().find(|slot| slot.is_none()) {
                            *slot = Some(item.id.clone());
                        }
                    }
                    "floor" => {
                        if let Some(slot) = layout.floor.iter_mut().find(|slot| slot.is_none()) {
                            *slot = Some(item.id.clone());
                        }
                    }
                    "display" => {
                        if let Some(slot) = layout.trophies.iter_mut().find(|slot| slot.is_none()) {
                            *slot = Some(item.id.clone());
                        }
                    }
                    _ => {}
                }
            }
        }
        layout
    }

    /// Ensures a profile has a persisted office (default layout on first use).
    /// Ensures a profile office exists.
    ///
    /// # Errors
    ///
    /// Returns `profile_not_found` for unknown profiles.
    pub fn office_ensure(&mut self, profile_id: &str) -> Result<(), WorldError> {
        if self.profile(profile_id).is_none() {
            return Err(WorldError::ProfileNotFound);
        }
        if !self.office.offices.contains_key(profile_id) {
            let layout = self.office_default_layout();
            self.office.offices.insert(
                profile_id.to_string(),
                ProfileOffice {
                    layout,
                    guestbook: Vec::new(),
                    visits: 0,
                    last_refresh_ms: 0,
                },
            );
        }
        Ok(())
    }

    fn office_clean_profile(&self, profile_id: &str, office: &mut ProfileOffice) -> bool {
        let mut changed = false;
        for slot in &mut office.layout.display {
            let clear = match slot.as_ref() {
                None => false,
                Some(item) if item.kind == "instance" => self
                    .inventory
                    .instances
                    .get(&item.id)
                    .is_none_or(|instance| instance.owner_id != profile_id),
                Some(item) if item.kind == "stack" => self
                    .inventory
                    .stacks
                    .get(&item.id)
                    .is_none_or(|stack| stack.owner_id != profile_id || stack.qty == 0),
                Some(_) => true,
            };
            if clear {
                *slot = None;
                changed = true;
            }
        }
        changed
    }

    #[allow(clippy::too_many_lines)]
    fn office_validate_layout(
        &mut self,
        profile_id: &str,
        request: &OfficeLayoutRequest,
    ) -> Result<OfficeLayout, WorldError> {
        self.office_ensure(profile_id)?;
        self.hydrate_office_content_if_needed();
        let catalog = self.office.catalog.clone();
        let theme_id = if request.theme.trim().is_empty() {
            catalog.default_theme.clone()
        } else {
            request.theme.trim().to_string()
        };
        let Some(theme) = catalog.themes.iter().find(|theme| theme.id == theme_id) else {
            return Err(WorldError::InvalidOfficeLayout(format!(
                "unknown theme `{theme_id}`"
            )));
        };
        if !self.office_unlock_met(profile_id, &theme.unlock) {
            return Err(WorldError::OfficeItemLocked { item_id: theme_id });
        }
        let mut furniture = BTreeMap::new();
        for (slot, item_id) in &request.furniture {
            let Some(item) = catalog.furniture.iter().find(|item| item.id == *item_id) else {
                return Err(WorldError::InvalidOfficeLayout(format!(
                    "unknown furniture `{item_id}`"
                )));
            };
            if item.slot != *slot {
                return Err(WorldError::InvalidOfficeLayout(format!(
                    "furniture `{item_id}` does not fit slot `{slot}`"
                )));
            }
            if !self.office_unlock_met(profile_id, &item.unlock) {
                return Err(WorldError::OfficeItemLocked {
                    item_id: item_id.clone(),
                });
            }
            furniture.insert(slot.clone(), item_id.clone());
        }
        let wall = self.office_validate_decor_line(
            profile_id,
            &catalog,
            &request.wall,
            "wall",
            catalog.slots.wall,
        )?;
        let floor = self.office_validate_decor_line(
            profile_id,
            &catalog,
            &request.floor,
            "floor",
            catalog.slots.desk_floor,
        )?;
        let trophies = self.office_validate_decor_line(
            profile_id,
            &catalog,
            &request.trophies,
            "display",
            catalog.slots.display,
        )?;
        if request.display.len() > catalog.slots.display {
            return Err(WorldError::InvalidOfficeLayout(format!(
                "at most {} display slots",
                catalog.slots.display
            )));
        }
        let mut seen_display = BTreeSet::new();
        let mut display = Vec::with_capacity(catalog.slots.display);
        for index in 0..catalog.slots.display {
            let Some(Some(item)) = request.display.get(index) else {
                display.push(None);
                continue;
            };
            match item.kind.as_str() {
                "instance" => {
                    let Some(instance) = self.inventory.instances.get(&item.id) else {
                        return Err(WorldError::OfficeItemNotOwned {
                            item_id: item.id.clone(),
                        });
                    };
                    if instance.owner_id != profile_id {
                        return Err(WorldError::OfficeItemNotOwned {
                            item_id: item.id.clone(),
                        });
                    }
                    if !seen_display.insert(format!("instance:{}", item.id)) {
                        return Err(WorldError::InvalidOfficeLayout(
                            "duplicate display item".to_string(),
                        ));
                    }
                    display.push(Some(OfficeDisplayItem {
                        kind: "instance".to_string(),
                        id: item.id.clone(),
                        sku: instance.sku.clone(),
                    }));
                }
                "stack" => {
                    let Some(stack) = self.inventory.stacks.get(&item.id) else {
                        return Err(WorldError::OfficeItemNotOwned {
                            item_id: item.id.clone(),
                        });
                    };
                    if stack.owner_id != profile_id || stack.qty == 0 {
                        return Err(WorldError::OfficeItemNotOwned {
                            item_id: item.id.clone(),
                        });
                    }
                    if !seen_display.insert(format!("stack:{}", item.id)) {
                        return Err(WorldError::InvalidOfficeLayout(
                            "duplicate display item".to_string(),
                        ));
                    }
                    display.push(Some(OfficeDisplayItem {
                        kind: "stack".to_string(),
                        id: item.id.clone(),
                        sku: stack.sku.clone(),
                    }));
                }
                other => {
                    return Err(WorldError::InvalidOfficeLayout(format!(
                        "unknown display kind `{other}`"
                    )));
                }
            }
        }
        Ok(OfficeLayout {
            theme: theme_id,
            furniture,
            wall,
            floor,
            trophies,
            display,
        })
    }

    fn office_validate_decor_line(
        &self,
        profile_id: &str,
        catalog: &OfficeCatalog,
        line: &[Option<String>],
        slot: &str,
        max: usize,
    ) -> Result<Vec<Option<String>>, WorldError> {
        if line.len() > max {
            return Err(WorldError::InvalidOfficeLayout(format!(
                "at most {max} `{slot}` slots"
            )));
        }
        let mut out = Vec::with_capacity(max);
        for index in 0..max {
            let Some(Some(item_id)) = line.get(index) else {
                out.push(None);
                continue;
            };
            let Some(item) = catalog.decor.iter().find(|item| item.id == *item_id) else {
                return Err(WorldError::InvalidOfficeLayout(format!(
                    "unknown decor `{item_id}`"
                )));
            };
            if item.slot != slot {
                return Err(WorldError::InvalidOfficeLayout(format!(
                    "decor `{item_id}` does not fit slot `{slot}`"
                )));
            }
            if !self.office_unlock_met(profile_id, &item.unlock) {
                return Err(WorldError::OfficeItemLocked {
                    item_id: item_id.clone(),
                });
            }
            out.push(Some(item_id.clone()));
        }
        Ok(out)
    }

    pub(crate) fn hydrate_office_content_if_needed(&mut self) {
        if !self.office.initialized || self.office.catalog.themes.is_empty() {
            // Catalog is hydrated at bootstrap via `hydrate_office_content`.
        }
    }

    /// Persists a validated office layout. Cosmetic only: no ledger, tape,
    /// MIB or inventory changes (displayed items are not locked).
    ///
    /// # Errors
    ///
    /// Returns structured unlock/layout/ownership errors.
    pub fn update_office_layout(
        &mut self,
        profile_id: &str,
        request: &OfficeLayoutRequest,
        now_ms: i64,
    ) -> Result<OfficeLayout, WorldError> {
        let layout = self.office_validate_layout(profile_id, request)?;
        self.office_ensure(profile_id)?;
        if let Some(office) = self.office.offices.get_mut(profile_id) {
            office.layout = layout.clone();
            let _ = now_ms;
        }
        self.revision = self.revision.saturating_add(1);
        Ok(layout)
    }
}

mod guestbook;
mod tick;
