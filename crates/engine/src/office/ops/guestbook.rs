#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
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

    pub(super) fn office_guest_context(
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
                    |instance| {
                        let legal = crate::items::stickers::legal_stickers(self, instance);
                        (instance.sku.clone(), legal.len())
                    },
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
                && let Some(first) = crate::items::stickers::legal_stickers(self, instance).first()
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
}
