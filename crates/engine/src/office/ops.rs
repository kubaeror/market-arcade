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

    /// Generates bounded deterministic guestbook notes from contacts/rivals
    /// based only on public office contents. Never reads quiet data.
    /// Generates bounded deterministic guestbook notes.
    ///
    /// # Errors
    ///
    /// Returns `profile_not_found` for unknown profiles.
    #[allow(clippy::too_many_lines)]
    pub fn refresh_office_guestbook(
        &mut self,
        profile_id: &str,
        now_ms: i64,
    ) -> Result<Vec<OfficeGuestNote>, WorldError> {
        self.office_ensure(profile_id)?;
        self.hydrate_office_content_if_needed();
        let catalog = self.office.catalog.clone();
        let Some(profile) = self.profile(profile_id).cloned() else {
            return Err(WorldError::ProfileNotFound);
        };
        let mut office = self
            .office
            .offices
            .get(profile_id)
            .cloned()
            .unwrap_or_default();
        let _ = self.office_clean_profile(profile_id, &mut office);
        let (
            display_category,
            display_item,
            sticker_name,
            has_masterwork,
            has_lot_plaque,
            has_league_badge,
        ) = self.office_guest_context(profile_id, &office);
        let mut authors: Vec<(String, String, String)> = Vec::new();
        let mut contacts: Vec<_> = profile
            .contacts
            .iter()
            .filter(|(_, state)| state.unlocked)
            .collect();
        contacts.sort_by(|a, b| {
            b.1.level
                .cmp(&a.1.level)
                .then_with(|| a.0.as_str().cmp(b.0.as_str()))
        });
        for (contact, _) in contacts.into_iter().take(4) {
            let name = self
                .contacts
                .get(contact)
                .map_or_else(|| contact.as_str().to_string(), |def| def.name.clone());
            authors.push((contact.as_str().to_string(), name, "contact".to_string()));
        }
        let mut rivals: Vec<String> = self
            .leagues
            .rival_assignments
            .get(profile_id)
            .map(|assignments| assignments.iter().map(|a| a.firm_id.clone()).collect())
            .unwrap_or_default();
        rivals.sort();
        for firm_id in rivals.into_iter().take(2) {
            let name = self
                .leagues
                .content
                .firm(&firm_id)
                .map_or_else(|| firm_id.clone(), |firm| firm.name.clone());
            authors.push((firm_id, name, "rival".to_string()));
        }
        if authors.is_empty() {
            authors.push((
                "house_desk".to_string(),
                "VAULT730 House Desk".to_string(),
                "contact".to_string(),
            ));
        }
        let template_id = if has_masterwork {
            "guest_masterwork"
        } else if has_lot_plaque {
            "guest_lot"
        } else if has_league_badge {
            "guest_league"
        } else if sticker_name.is_some() {
            "guest_craft"
        } else if display_item.is_some() {
            "guest_wall"
        } else {
            "guest_cozy"
        };
        let template = catalog
            .guestbook_templates
            .iter()
            .find(|t| t.id == template_id)
            .or_else(|| catalog.guestbook_templates.first());
        let mut new_notes = Vec::new();
        let signature = format!(
            "{}|{}|{}|{}|{}",
            profile_id,
            office.layout.theme,
            office.visits,
            display_item.as_deref().unwrap_or(""),
            sticker_name.as_deref().unwrap_or("")
        );
        for (index, (author_id, author_name, author_kind)) in authors.into_iter().enumerate() {
            let serial = self.office.next_note_serial;
            self.office.next_note_serial = serial.saturating_add(1);
            let mut rng = StreamRng::derive(
                self.seed,
                "office_guestbook",
                fnv1a(signature.as_bytes()) ^ fnv1a(author_id.as_bytes()) ^ serial,
            );
            let chosen_template = if template_id == "guest_wall" && rng.chance_bps(3_000) {
                catalog
                    .guestbook_templates
                    .iter()
                    .find(|t| t.id == "guest_hype")
                    .or(template)
            } else {
                template
            };
            let text = chosen_template.map_or_else(
                || format!("{author_name} stopped by the office."),
                |t| {
                    t.template
                        .replace("{category}", display_category.as_deref().unwrap_or("skin"))
                        .replace("{item}", display_item.as_deref().unwrap_or("showcase"))
                        .replace("{sticker}", sticker_name.as_deref().unwrap_or("sticker"))
                },
            );
            let text: String = crate::world_events::sanitize_plain(&text)
                .chars()
                .take(240)
                .collect();
            let _ = index;
            new_notes.push(OfficeGuestNote {
                id: serial,
                author_id,
                author_name,
                author_kind,
                tone: chosen_template.map_or_else(|| "friendly".to_string(), |t| t.tone.clone()),
                text,
                at_ms: now_ms,
                template_id: chosen_template.map_or_else(String::new, |t| t.id.clone()),
            });
        }
        office.guestbook.extend(new_notes.iter().cloned());
        if office.guestbook.len() > MAX_OFFICE_NOTES {
            let overflow = office.guestbook.len() - MAX_OFFICE_NOTES;
            office.guestbook.drain(0..overflow);
        }
        office.last_refresh_ms = now_ms;
        self.office.offices.insert(profile_id.to_string(), office);
        self.revision = self.revision.saturating_add(1);
        Ok(new_notes)
    }

    fn office_guest_context(
        &self,
        profile_id: &str,
        office: &ProfileOffice,
    ) -> (
        Option<String>,
        Option<String>,
        Option<String>,
        bool,
        bool,
        bool,
    ) {
        let layout = &office.layout;
        let mut display_category = None;
        let mut display_item = None;
        let mut sticker_name = None;
        let mut has_masterwork = false;
        for slot in layout.display.iter().flatten() {
            let (sku, stickers) = match slot.kind.as_str() {
                "instance" => self.inventory.instances.get(&slot.id).map_or_else(
                    || (slot.sku.clone(), 0usize),
                    |instance| (instance.sku.clone(), instance.stickers.len()),
                ),
                "stack" => self.inventory.stacks.get(&slot.id).map_or_else(
                    || (slot.sku.clone(), 0usize),
                    |stack| (stack.sku.clone(), 0),
                ),
                _ => (slot.sku.clone(), 0usize),
            };
            if display_item.is_none() {
                display_item = Some(self.item_display_name(&sku));
                display_category = self.catalog.sku(&sku).map(|meta| meta.category.clone());
            }
            if stickers >= 4
                && sticker_name.is_none()
                && let Some(instance) = self.inventory.instances.get(&slot.id)
                && let Some(first) = instance.stickers.first()
            {
                sticker_name = Some(self.item_display_name(&first.sticker_sku));
            }
            if let Some(instance) = self.inventory.instances.get(&slot.id)
                && instance.provenance.certificate.is_some()
            {
                has_masterwork = true;
            }
        }
        let has_lot_plaque = layout
            .trophies
            .iter()
            .flatten()
            .any(|id| id == "display_liquidation_plaque");
        let has_league_badge = layout
            .wall
            .iter()
            .flatten()
            .any(|id| id == "wall_league_badge");
        let _ = profile_id;
        (
            display_category,
            display_item,
            sticker_name,
            has_masterwork,
            has_lot_plaque,
            has_league_badge,
        )
    }

    /// Records a cosmetic public visit (no economic side effects).
    /// Records a cosmetic public visit.
    ///
    /// # Errors
    ///
    /// Returns `profile_not_found` for unknown profiles.
    pub fn visit_office(
        &mut self,
        visitor_id: &str,
        owner_id: &str,
        now_ms: i64,
    ) -> Result<u64, WorldError> {
        if self.profile(visitor_id).is_none() || self.profile(owner_id).is_none() {
            return Err(WorldError::ProfileNotFound);
        }
        self.office_ensure(owner_id)?;
        let visits = if let Some(office) = self.office.offices.get_mut(owner_id) {
            office.visits = office.visits.saturating_add(1);
            office.visits
        } else {
            0
        };
        let _ = now_ms;
        self.revision = self.revision.saturating_add(1);
        Ok(visits)
    }

    /// Office tick hook: clears display slots whose items left inventory.
    /// Emits zero MIB/tape/ledger signals and touches no valuation.
    pub fn on_office_tick(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.office.last_tick_index == Some(tick_index) {
            return;
        }
        self.office.last_tick_index = Some(tick_index);
        let ids: Vec<String> = self
            .profiles
            .iter()
            .filter(|profile| !profile.retired)
            .map(|profile| profile.id.clone())
            .collect();
        let mut changed = false;
        for profile_id in ids {
            if !self.office.offices.contains_key(&profile_id) {
                continue;
            }
            let Some(mut office) = self.office.offices.remove(&profile_id) else {
                continue;
            };
            let cleaned = self.office_clean_profile(&profile_id, &mut office);
            if cleaned {
                changed = true;
            }
            self.office.offices.insert(profile_id, office);
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
    }
}
