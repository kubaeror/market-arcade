use std::collections::BTreeMap;

use crate::progression::time::week_index;
use crate::world::World;
use crate::world_events::state::{FactionRecord, MAX_NARRATIVE_ARCS, NarrativeArcRecord};

impl World {
    pub(super) fn build_narrative_arcs(
        &self,
        now_ms: i64,
        factions: &[FactionRecord],
        totals: &BTreeMap<String, (i64, u64)>,
    ) -> Vec<NarrativeArcRecord> {
        let season_weeks = u64::from(self.season_weeks()).max(1);
        let season_index = week_index(now_ms) / season_weeks;
        let meta = self.calendar_season_metadata(season_index);
        let leader = factions
            .iter()
            .max_by(|a, b| {
                let va = totals.get(&a.id).map_or(0, |v| v.0);
                let vb = totals.get(&b.id).map_or(0, |v| v.0);
                va.cmp(&vb).then_with(|| b.id.cmp(&a.id))
            })
            .map(|faction| (faction.id.clone(), faction.name.clone()));
        let summary = if let Some((_, leader_name)) = &leader {
            format!(
                "{} — {} leads the season book under the {} rotation.",
                meta.title, leader_name, meta.rotation
            )
        } else {
            format!(
                "{} — {} season opens across the agent economy.",
                meta.title, meta.rotation
            )
        };
        let existing_started = self
            .leagues
            .narratives
            .arcs
            .iter()
            .find(|arc| arc.season_index == season_index)
            .map_or(now_ms, |arc| arc.started_at_ms);
        let mut arcs = self.leagues.narratives.arcs.clone();
        let arc = NarrativeArcRecord {
            id: format!("arc_{season_index}"),
            season_index,
            title: meta.title,
            theme: meta.theme,
            rotation: meta.rotation,
            campaign: meta.campaign,
            leader_faction_id: leader.as_ref().map(|(id, _)| id.clone()),
            leader_faction_name: leader.map_or_else(String::new, |(_, name)| name),
            summary,
            started_at_ms: existing_started,
            updated_at_ms: now_ms,
        };
        if let Some(existing) = arcs.iter_mut().find(|a| a.season_index == season_index) {
            *existing = arc;
        } else {
            arcs.push(arc);
        }
        arcs.sort_by_key(|a| a.season_index);
        if arcs.len() > MAX_NARRATIVE_ARCS {
            let overflow = arcs.len() - MAX_NARRATIVE_ARCS;
            arcs.drain(0..overflow);
        }
        arcs
    }
}
