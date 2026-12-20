//! Read views for the cosmetic office, public office visits and catalog
//! unlock metadata.

use serde::{Deserialize, Serialize};

use super::state::{OfficeDisplayItem, OfficeGuestNote, OfficeLayout, OfficeSlots, ProfileOffice};
use crate::error::WorldError;
use crate::world::World;

/// Catalog item with computed unlock state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficeCatalogItemView {
    pub id: String,
    pub name: String,
    pub description: String,
    pub slot: String,
    pub color: String,
    pub unlock_kind: String,
    pub unlock_description: String,
    pub unlocked: bool,
}

/// Theme view with unlock state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficeThemeView {
    pub id: String,
    pub name: String,
    pub description: String,
    pub wall: serde_json::Value,
    pub floor: serde_json::Value,
    pub unlock_kind: String,
    pub unlock_description: String,
    pub unlocked: bool,
}

/// Displayed slot resolved for rendering/public viewing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficeDisplayView {
    pub slot_index: usize,
    pub kind: String,
    pub id: String,
    pub sku: String,
    pub name: String,
    pub category: Option<String>,
    pub stickers: usize,
}

/// Office catalog + unlock view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficeCatalogView {
    pub slots: OfficeSlots,
    pub themes: Vec<OfficeThemeView>,
    pub furniture: Vec<OfficeCatalogItemView>,
    pub decor: Vec<OfficeCatalogItemView>,
}

/// Owner-facing office view (own profile).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficeView {
    pub profile_id: String,
    pub theme: String,
    pub furniture: std::collections::BTreeMap<String, String>,
    pub wall: Vec<Option<String>>,
    pub floor: Vec<Option<String>>,
    pub trophies: Vec<Option<String>>,
    pub display: Vec<Option<OfficeDisplayItem>>,
    pub display_items: Vec<OfficeDisplayView>,
    pub guestbook: Vec<OfficeGuestNote>,
    pub visits: u64,
    pub last_refresh_ms: i64,
    pub catalog: OfficeCatalogView,
}

/// Public office view: cosmetic contents only, no private profile data.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OfficePublicView {
    pub profile_id: String,
    pub name: String,
    pub avatar: crate::profile::Avatar,
    pub theme: String,
    pub theme_name: String,
    pub furniture: std::collections::BTreeMap<String, String>,
    pub wall: Vec<Option<String>>,
    pub floor: Vec<Option<String>>,
    pub trophies: Vec<Option<String>>,
    pub display_items: Vec<OfficeDisplayView>,
    pub guestbook: Vec<OfficeGuestNote>,
    pub visits: u64,
}

impl World {
    fn office_catalog_view(&self, profile_id: &str) -> OfficeCatalogView {
        let catalog = &self.office.catalog;
        OfficeCatalogView {
            slots: catalog.slots.clone(),
            themes: catalog
                .themes
                .iter()
                .map(|theme| OfficeThemeView {
                    id: theme.id.clone(),
                    name: theme.name.clone(),
                    description: theme.description.clone(),
                    wall: theme.wall.clone(),
                    floor: theme.floor.clone(),
                    unlock_kind: theme.unlock.kind.clone(),
                    unlock_description: theme.unlock.description.clone(),
                    unlocked: self.office_unlock_met(profile_id, &theme.unlock),
                })
                .collect(),
            furniture: catalog
                .furniture
                .iter()
                .map(|item| OfficeCatalogItemView {
                    id: item.id.clone(),
                    name: item.name.clone(),
                    description: item.description.clone(),
                    slot: item.slot.clone(),
                    color: item.color.clone(),
                    unlock_kind: item.unlock.kind.clone(),
                    unlock_description: item.unlock.description.clone(),
                    unlocked: self.office_unlock_met(profile_id, &item.unlock),
                })
                .collect(),
            decor: catalog
                .decor
                .iter()
                .map(|item| OfficeCatalogItemView {
                    id: item.id.clone(),
                    name: item.name.clone(),
                    description: item.description.clone(),
                    slot: item.slot.clone(),
                    color: item.color.clone(),
                    unlock_kind: item.unlock.kind.clone(),
                    unlock_description: item.unlock.description.clone(),
                    unlocked: self.office_unlock_met(profile_id, &item.unlock),
                })
                .collect(),
        }
    }

    fn office_display_views(
        &self,
        profile_id: &str,
        layout: &OfficeLayout,
    ) -> Vec<OfficeDisplayView> {
        let mut out = Vec::new();
        for (index, slot) in layout.display.iter().enumerate() {
            let Some(item) = slot else { continue };
            let (sku, stickers) = match item.kind.as_str() {
                "instance" => match self.inventory.instances.get(&item.id) {
                    Some(instance) if instance.owner_id == profile_id => {
                        (instance.sku.clone(), instance.stickers.len())
                    }
                    _ => continue,
                },
                "stack" => match self.inventory.stacks.get(&item.id) {
                    Some(stack) if stack.owner_id == profile_id && stack.qty > 0 => {
                        (stack.sku.clone(), 0)
                    }
                    _ => continue,
                },
                _ => continue,
            };
            let category = self.catalog.sku(&sku).map(|meta| meta.category.clone());
            out.push(OfficeDisplayView {
                slot_index: index,
                kind: item.kind.clone(),
                id: item.id.clone(),
                sku: sku.clone(),
                name: self.item_display_name(&sku),
                category,
                stickers,
            });
        }
        out
    }

    /// Returns the owner-facing office view (initializes default office if
    /// needed; GET handler should use `office_view_read` if it must not
    /// mutate). Display slots pointing at missing items are filtered out.
    ///
    /// # Errors
    ///
    /// Returns `profile_not_found` for unknown profiles.
    pub fn office_view(&self, profile_id: &str) -> Result<OfficeView, WorldError> {
        if self.profile(profile_id).is_none() {
            return Err(WorldError::ProfileNotFound);
        }
        let default_office;
        let office = if let Some(office) = self.office.offices.get(profile_id) {
            office
        } else {
            default_office = ProfileOffice {
                layout: self.office_default_layout_public(),
                guestbook: Vec::new(),
                visits: 0,
                last_refresh_ms: 0,
            };
            &default_office
        };
        let layout = &office.layout;
        Ok(OfficeView {
            profile_id: profile_id.to_string(),
            theme: layout.theme.clone(),
            furniture: layout.furniture.clone(),
            wall: layout.wall.clone(),
            floor: layout.floor.clone(),
            trophies: layout.trophies.clone(),
            display: layout.display.clone(),
            display_items: self.office_display_views(profile_id, layout),
            guestbook: office.guestbook.clone(),
            visits: office.visits,
            last_refresh_ms: office.last_refresh_ms,
            catalog: self.office_catalog_view(profile_id),
        })
    }

    /// Pure default layout helper for read-only views before first mutation.
    pub(crate) fn office_default_layout_public(&self) -> OfficeLayout {
        let catalog = &self.office.catalog;
        let mut layout = OfficeLayout {
            theme: catalog.default_theme.clone(),
            furniture: std::collections::BTreeMap::new(),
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
                        if let Some(slot) = layout.wall.iter_mut().find(|s| s.is_none()) {
                            *slot = Some(item.id.clone());
                        }
                    }
                    "floor" => {
                        if let Some(slot) = layout.floor.iter_mut().find(|s| s.is_none()) {
                            *slot = Some(item.id.clone());
                        }
                    }
                    "display" => {
                        if let Some(slot) = layout.trophies.iter_mut().find(|s| s.is_none()) {
                            *slot = Some(item.id.clone());
                        }
                    }
                    _ => {}
                }
            }
        }
        layout
    }

    /// Public office view for any profile: cosmetic contents only, never
    /// balances, quiet data, inventory beyond displayed slots, or private
    /// notes.
    ///
    /// # Errors
    ///
    /// Returns `profile_not_found` for unknown profiles.
    pub fn office_public_view(&self, profile_id: &str) -> Result<OfficePublicView, WorldError> {
        let profile = self
            .profile(profile_id)
            .ok_or(WorldError::ProfileNotFound)?;
        let default_office;
        let office = if let Some(office) = self.office.offices.get(profile_id) {
            office
        } else {
            default_office = ProfileOffice {
                layout: self.office_default_layout_public(),
                guestbook: Vec::new(),
                visits: 0,
                last_refresh_ms: 0,
            };
            &default_office
        };
        let layout = &office.layout;
        let theme_name = self
            .office
            .catalog
            .themes
            .iter()
            .find(|theme| theme.id == layout.theme)
            .map_or_else(|| layout.theme.clone(), |theme| theme.name.clone());
        Ok(OfficePublicView {
            profile_id: profile.id.clone(),
            name: profile.name.clone(),
            avatar: profile.avatar.clone(),
            theme: layout.theme.clone(),
            theme_name,
            furniture: layout.furniture.clone(),
            wall: layout.wall.clone(),
            floor: layout.floor.clone(),
            trophies: layout.trophies.clone(),
            display_items: self.office_display_views(profile_id, layout),
            guestbook: office.guestbook.clone(),
            visits: office.visits,
        })
    }
}
