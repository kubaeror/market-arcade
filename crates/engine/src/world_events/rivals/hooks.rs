//! Task 11 hooks, bankruptcy obituaries, rival day/week/tick hooks and Gazette rows.

use std::collections::BTreeMap;

use super::super::news::{ArticleDraft, format_usd};
use super::super::state::{ObituaryRecord, RivalChallenge};
use crate::progression::time::day_index;
use crate::world::World;

impl World {
    /// Hook for Task 11 bots: records an outbid event in the Rivalry Ledger and
    /// sends a rival comment to the inbox.
    pub fn record_rival_outbid(
        &mut self,
        profile_id: &str,
        rival_id: &str,
        context: &str,
        sku: Option<&str>,
        amount_cents: i64,
        now_ms: i64,
    ) {
        let sku_label =
            sku.map_or_else(|| "the lot".to_string(), |sku| self.item_display_name(sku));
        self.record_rivalry_action(
            Some(profile_id),
            Some(rival_id),
            "outbid",
            sku,
            amount_cents,
            &format!("Outbid by {rival_id} on {sku_label} ({context})"),
            now_ms,
        );
        let body = format!(
            "You outbid {} on {} at {} ({}). I am stepping back for now — the capital is better spent elsewhere.",
            profile_id,
            sku_label,
            format_usd(amount_cents),
            context
        );
        self.push_rival_message(profile_id, rival_id, "Outbid past budget", &body, now_ms);
    }

    /// Generic Task 11 hook for rival public moves/comments.
    #[allow(clippy::too_many_arguments)]
    pub fn record_rival_activity(
        &mut self,
        profile_id: Option<&str>,
        rival_id: &str,
        kind: &str,
        sku: Option<&str>,
        value_cents: i64,
        note: &str,
        now_ms: i64,
    ) {
        self.record_rivalry_action(
            profile_id,
            Some(rival_id),
            kind,
            sku,
            value_cents,
            note,
            now_ms,
        );
    }

    /// Handles a bankrupt rival: records the obituary, marks it bankrupt and
    /// emits a Liquidation Wire captured event. Assigned profile slots are
    /// retained so lifecycle archival detects the inactive rival and replaces
    /// it immediately via `ensure_rivals_for_profile`.
    pub fn record_firm_bankruptcy(&mut self, firm_id: &str, lots_pending: u64, now_ms: i64) {
        if self.leagues.bankrupt_firms.contains(firm_id) {
            return;
        }
        let Some(firm) = self.firm_profile(firm_id) else {
            return;
        };
        self.leagues.bankrupt_firms.insert(firm_id.to_string());
        self.scheduler_unregister_agent(&firm.id, &firm.archetype);
        // Keep stored assignments intact: lifecycle archive detects the
        // inactive/bankrupt firm and replaces it immediately via
        // `ensure_rivals_for_profile`; old refs remain resolvable in history.
        let obituary = ObituaryRecord {
            id: {
                let serial = self.world_events.next_obituary_serial;
                self.world_events.next_obituary_serial = serial.saturating_add(1);
                serial
            },
            firm_id: firm.id.clone(),
            firm_name: firm.name.clone(),
            archetype: firm.archetype.clone(),
            closed_at_ms: now_ms,
            lots_pending,
            note: format!("{} closed its books. Former firm.", firm.name),
        };
        self.world_events.obituaries.push(obituary.clone());
        if self.world_events.obituaries.len() > super::super::state::MAX_OBITUARIES {
            let overflow = self.world_events.obituaries.len() - super::super::state::MAX_OBITUARIES;
            self.world_events.obituaries.drain(0..overflow);
        }
        let mut ctx2 = BTreeMap::new();
        ctx2.insert("firm".to_string(), firm.name.clone());
        ctx2.insert("lots".to_string(), lots_pending.to_string());
        let body2 = Self::render_placeholders(
            "{firm} enters liquidation; {lots} lots pending at the desk.",
            &ctx2,
        );
        let serial = self.world_events.next_wire_serial;
        self.world_events.next_wire_serial = serial.saturating_add(1);
        let author = self
            .leagues
            .content
            .author_for("desk_liquidation")
            .map_or_else(|| "Liquidation Wire".to_string(), |a| a.name.clone());
        self.world_events
            .wires
            .push(super::super::state::WireEntry {
                id: serial,
                channel: "liquidation_wire".to_string(),
                headline: body2.clone(),
                body: body2,
                author,
                world_time_ms: now_ms,
                related_skus: Vec::new(),
                event_id: None,
                trigger: "firm_bankrupt".to_string(),
                featured_items: Vec::new(),
            });
        if self.world_events.wires.len() > super::super::state::MAX_WIRE_ENTRIES {
            let overflow = self.world_events.wires.len() - super::super::state::MAX_WIRE_ENTRIES;
            self.world_events.wires.drain(0..overflow);
        }
        let draft = ArticleDraft {
            category: "updates".to_string(),
            channel: "newsroom_headlines".to_string(),
            section: Some("obituaries".to_string()),
            headline: format!(
                "Obituary: {} ({}) closes its books; {} lots head to liquidation.",
                firm.name, firm.archetype, lots_pending
            ),
            lead: format!(
                "{} has failed and is now a Former firm; {} lots are pending at Elias Ward's Liquidation desk.",
                firm.name, lots_pending
            ),
            body: format!(
                "{} ({}) stopped trading after sustained losses. Forced sales and liquidation lots will test nearby books. This obituary will be archived in The Vault Gazette.",
                firm.name, firm.archetype
            ),
            author_desk: "desk_liquidation".to_string(),
            ..ArticleDraft::default()
        };
        let _ = self.insert_news_article(draft, now_ms);
        self.record_rivalry_action(
            None,
            Some(firm_id),
            "bankrupt",
            None,
            0,
            "Former firm closed its books",
            now_ms,
        );
        self.recompute_macro_state(now_ms);
    }

    /// Re-enables a replacement firm id after Task 11 seeds a new firm.
    pub fn clear_rival_bankrupt(&mut self, firm_id: &str) {
        self.leagues.bankrupt_firms.remove(firm_id);
        if self.bots.scheduler.index_ready
            && let Some(bot) = self.bots.bots.get(firm_id)
        {
            let archetype = bot.archetype.clone();
            let active = bot.is_active() && !self.firm_actor_is_inactive(&bot.actor_id);
            if active {
                let tick_index =
                    u64::try_from(self.world_time_ms.div_euclid(self.rules.tick_ms.max(1)))
                        .unwrap_or(0);
                self.scheduler_register_agent(firm_id, &archetype, tick_index);
            }
        }
    }

    /// Daily rival hook: ensures assignments, expires stale offers, completes
    /// or expires active challenges and occasionally posts a rival comment.
    pub fn rivals_on_day_boundary(&mut self, now_ms: i64) {
        let day = day_index(now_ms);
        if self.leagues.last_day_index == Some(day) {
            return;
        }
        self.leagues.last_day_index = Some(day);
        let profile_ids: Vec<String> = self
            .profiles
            .iter()
            .filter(|profile| !profile.retired)
            .map(|profile| profile.id.clone())
            .collect();
        for profile_id in &profile_ids {
            let _ = self.ensure_rivals_for_profile(profile_id, now_ms);
        }
        let challenges: Vec<RivalChallenge> = self.leagues.rival_challenges.clone();
        for challenge in challenges {
            if !matches!(challenge.status.as_str(), "offered" | "active") {
                continue;
            }
            let view = self.challenge_progress_view(&challenge, now_ms);
            if challenge.status == "offered" && view.status == "expired" {
                if let Some(stored) = self
                    .leagues
                    .rival_challenges
                    .iter_mut()
                    .find(|c| c.id == challenge.id)
                {
                    stored.status = "expired".to_string();
                }
            } else if challenge.status == "active"
                && challenge.ends_at_ms.is_some_and(|ends| now_ms >= ends)
            {
                let final_status = if view.current_value >= view.required_value {
                    "completed"
                } else {
                    "expired"
                };
                if let Some(stored) = self
                    .leagues
                    .rival_challenges
                    .iter_mut()
                    .find(|c| c.id == challenge.id)
                {
                    stored.status = final_status.to_string();
                    if final_status == "completed" {
                        stored.completed_at_ms = Some(now_ms);
                    }
                }
            }
        }
    }

    /// Weekly rival hook: posts rival watch comments for profiles with rivals.
    pub fn rivals_on_week_boundary(&mut self, _reported_week: u64, now_ms: i64) {
        let profiles: Vec<String> = self
            .profiles
            .iter()
            .filter(|profile| !profile.retired)
            .map(|profile| profile.id.clone())
            .collect();
        for profile_id in profiles {
            let assignments = self
                .leagues
                .rival_assignments
                .get(&profile_id)
                .cloned()
                .unwrap_or_default();
            for assignment in assignments.into_iter().take(1) {
                let ledger = self.compute_rivalry_ledger(&profile_id, &assignment.firm_id);
                let subject = "Rivalry Ledger weekly update";
                let body = format!(
                    "We share {} public SKU(s). Your public volume is {} and mine is {}; rivalry status: {}.",
                    ledger.shared_skus.len(),
                    format_usd(ledger.profile_volume_cents),
                    format_usd(ledger.rival_volume_cents),
                    ledger.rivalry_label
                );
                self.push_rival_message(&profile_id, &assignment.firm_id, subject, &body, now_ms);
            }
        }
    }

    /// Tick hook: lightweight rival assignment sync (idempotent).
    pub fn rivals_tick(&mut self, now_ms: i64) {
        if self.leagues.last_tick_index == Some(u64::try_from(now_ms / 300_000).unwrap_or(0)) {
            return;
        }
        let profiles: Vec<String> = self
            .profiles
            .iter()
            .filter(|profile| !profile.retired)
            .map(|profile| profile.id.clone())
            .collect();
        for profile_id in profiles {
            if self
                .leagues
                .rival_assignments
                .get(&profile_id)
                .is_none_or(std::vec::Vec::is_empty)
            {
                let _ = self.ensure_rivals_for_profile(&profile_id, now_ms);
            }
        }
        self.leagues.last_tick_index = Some(u64::try_from(now_ms / 300_000).unwrap_or(0));
        self.npc_rivalry_tick(now_ms);
    }

    /// Gazette Rival Watch rows computed from public ledgers.
    #[must_use]
    pub fn rivals_gazette_rows(&self, _now_ms: i64) -> Vec<super::super::state::GazetteRivalRow> {
        let mut rows = Vec::new();
        for (profile_id, assignments) in &self.leagues.rival_assignments {
            if self.profile(profile_id).is_none() {
                continue;
            }
            for assignment in assignments {
                let ledger = self.compute_rivalry_ledger(profile_id, &assignment.firm_id);
                let rival_name = self.firm_display_name(&assignment.firm_id);
                rows.push(super::super::state::GazetteRivalRow {
                    profile_id: profile_id.clone(),
                    rival_id: assignment.firm_id.clone(),
                    rival_name,
                    rivalry_label: ledger.rivalry_label,
                    shared_skus: ledger.shared_skus.len(),
                    challenges_played: ledger.challenges_played,
                    challenges_won: ledger.challenges_won,
                });
            }
        }
        rows.truncate(20);
        rows
    }
}
