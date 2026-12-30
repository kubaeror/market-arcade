//! Rumor generation, confirm/deny verdicts and credibility.

use super::super::state::{MAX_RUMORS, RumorRecord};
use super::{ArticleDraft, BTreeMap, World, WorldEvent, sanitize_plain, tier_credibility_bps};
use crate::progression::time::day_index;
use domain::rng::StreamRng;

fn is_rumor_sku(meta: &crate::catalog_index::SkuMeta) -> bool {
    !meta.stackable || meta.category == "cases_capsules"
}

fn rumor_sku_candidate_count(catalog: &crate::catalog_index::CatalogIndex) -> usize {
    catalog
        .skus
        .values()
        .filter(|meta| is_rumor_sku(meta))
        .count()
}

fn rumor_sku_candidate_at(
    catalog: &crate::catalog_index::CatalogIndex,
    idx: usize,
) -> Option<String> {
    catalog
        .skus
        .iter()
        .filter(|(_, meta)| is_rumor_sku(meta))
        .nth(idx)
        .map(|(id, _)| id.clone())
}

impl World {
    /// Creates a persisted rumor with weighted credibility and a newsroom
    /// article. Used by the daily rumor mill and tests.
    #[allow(clippy::too_many_lines)]
    pub fn publish_rumor(&mut self, template_id: Option<&str>, now_ms: i64) -> Option<RumorRecord> {
        let serial = self.world_events.next_rumor_serial;
        let day = day_index(now_ms);
        let mut rng = StreamRng::derive(
            self.seed,
            "news_rumor",
            day.wrapping_mul(97).wrapping_add(serial),
        );
        let template = if let Some(id) = template_id {
            self.world_events.content.rumor_template(id).cloned()
        } else {
            let templates = self.world_events.content.rumors.clone();
            if templates.is_empty() {
                return None;
            }
            let index = usize::try_from(rng.below(templates.len() as u64)).unwrap_or(0);
            templates.into_iter().nth(index)
        }?;
        let tier = if template.credibility_tiers.is_empty() {
            ("unverified".to_string(), 900i64)
        } else {
            let total: i64 = template
                .credibility_tiers
                .iter()
                .map(|tier| tier.weight_bps.max(1))
                .sum();
            let mut roll = rng.range_i64(0, total.max(1));
            let mut chosen = template.credibility_tiers[0].clone();
            for candidate in &template.credibility_tiers {
                roll -= candidate.weight_bps.max(1);
                if roll < 0 {
                    chosen.clone_from(candidate);
                    break;
                }
            }
            {
                let bps = tier_credibility_bps(&chosen.tier, chosen.weight_bps);
                (chosen.tier, bps)
            }
        };
        let sku_candidate_count = rumor_sku_candidate_count(&self.catalog);
        let target_sku = if sku_candidate_count == 0 {
            None
        } else {
            let idx = usize::try_from(rng.below(sku_candidate_count as u64)).unwrap_or(0);
            rumor_sku_candidate_at(&self.catalog, idx)
        };
        let target_category = target_sku
            .as_deref()
            .and_then(|sku| self.catalog.sku(sku))
            .map(|meta| meta.category.clone());
        let item_name = target_sku.as_deref().map_or_else(
            || "the market".to_string(),
            |sku| self.item_display_name(sku),
        );
        let category_label = target_category
            .clone()
            .unwrap_or_else(|| "skins".to_string());
        let container_name = target_sku
            .as_deref()
            .map_or_else(|| "a case".to_string(), |sku| self.item_display_name(sku));
        let direction = if rng.chance_bps(5500) { "up" } else { "down" };
        let mut ctx = BTreeMap::new();
        ctx.insert("collection".to_string(), category_label.clone());
        ctx.insert("category".to_string(), category_label.clone());
        ctx.insert("container".to_string(), container_name);
        ctx.insert("item".to_string(), item_name.clone());
        ctx.insert("direction".to_string(), direction.to_string());
        ctx.insert("theme".to_string(), "the next Armory rotation".to_string());
        ctx.insert("handle".to_string(), "a large holder".to_string());
        let rumor_text = template.headline_templates.first().map_or_else(
            || template.description.clone(),
            |text| Self::render_placeholders(text, &ctx),
        );
        let credibility_label = tier.0.clone();
        let headline_ctx = BTreeMap::from([
            ("credibility".to_string(), credibility_label.clone()),
            ("rumor_text".to_string(), rumor_text.clone()),
        ]);
        let headline = self.render_headline_template(
            "head_rumor",
            "Rumor ({credibility}): {rumor_text}",
            &headline_ctx,
        );
        let lead = format!(
            "A {} rumor is circulating: {}. Credibility is rated {} ({} bps).",
            template.topic, template.description, credibility_label, tier.1
        );
        let body = format!(
            "{rumor_text} The report is rated {credibility_label} at {} bps credibility. Unconfirmed rumors can be confirmed or denied by follow-up events; trade on the information with care.",
            tier.1
        );
        let id = format!("rumor_{serial:06}");
        let draft = ArticleDraft {
            category: "rumours".to_string(),
            channel: "newsroom_headlines".to_string(),
            section: Some("rumor_mill".to_string()),
            headline,
            lead,
            body: body.clone(),
            author_desk: "desk_opinion".to_string(),
            related_skus: target_sku.iter().cloned().collect(),
            rumor_id: Some(id.clone()),
            credibility: Some(credibility_label),
            credibility_bps: Some(tier.1),
            is_rumor: true,
            ..ArticleDraft::default()
        };
        let article = self.insert_news_article(draft, now_ms);
        let record = RumorRecord {
            id,
            template_id: template.id,
            topic: template.topic,
            credibility_tier: tier.0,
            credibility_bps: tier.1,
            headline: rumor_text,
            body: body.clone(),
            target_sku,
            target_category,
            status: "open".to_string(),
            created_at_ms: now_ms,
            resolved_at_ms: None,
            article_id: Some(article.id),
        };
        self.world_events.next_rumor_serial = serial.saturating_add(1);
        self.world_events.rumors.push(record.clone());
        if self.world_events.rumors.len() > MAX_RUMORS {
            let overflow = self.world_events.rumors.len() - MAX_RUMORS;
            self.world_events.rumors.drain(0..overflow);
        }
        let direction_sign = if direction == "up" { 1 } else { -1 };
        self.publish_rumor_signal(
            &record.id,
            record.target_sku.as_deref(),
            record.target_category.as_deref(),
            record.credibility_bps,
            direction_sign,
            now_ms,
        );
        Some(record)
    }

    /// Publishes a verdict article when a rumor is confirmed or denied.
    pub fn publish_rumor_verdict_article(
        &mut self,
        rumor: &RumorRecord,
        event: &WorldEvent,
        now_ms: i64,
    ) {
        let confirmed = rumor.status == "confirmed";
        let verdict = if confirmed { "confirmed" } else { "denied" };
        let item = rumor.target_sku.as_deref().map_or_else(
            || "the market".to_string(),
            |sku| self.item_display_name(sku),
        );
        let headline_ctx = BTreeMap::from([
            ("credibility".to_string(), rumor.credibility_tier.clone()),
            ("rumor_text".to_string(), rumor.headline.clone()),
            ("event".to_string(), event.name.clone()),
            ("verdict".to_string(), verdict.to_string()),
        ]);
        let headline = self.render_headline_template(
            "head_rumor_verdict",
            "{event}: {credibility} verdict on {rumor_text}",
            &headline_ctx,
        );
        let headline = sanitize_plain(&headline);
        let lead = format!(
            "The {} rumor about {item} has been {verdict} at {} credibility ({} bps).",
            rumor.topic, rumor.credibility_tier, rumor.credibility_bps
        );
        let body = format!(
            "{} {} {} The confirmation event began on {}.",
            lead,
            rumor.body,
            if confirmed {
                "Prices are repricing toward the leaked outcome."
            } else {
                "Speculative positions are unwinding."
            },
            self.world_calendar_label(now_ms)
        );
        let draft = ArticleDraft {
            category: if confirmed { "updates" } else { "rumours" }.to_string(),
            channel: "newsroom_headlines".to_string(),
            section: Some("rumor_mill".to_string()),
            headline,
            lead,
            body,
            author_desk: "desk_opinion".to_string(),
            related_skus: rumor.target_sku.iter().cloned().collect(),
            event_id: Some(event.id.clone()),
            rumor_id: Some(rumor.id.clone()),
            credibility: Some(rumor.credibility_tier.clone()),
            credibility_bps: Some(rumor.credibility_bps),
            is_rumor: true,
            ..ArticleDraft::default()
        };
        let article = self.insert_news_article(draft, now_ms);
        if let Some(stored) = self
            .world_events
            .rumors
            .iter_mut()
            .find(|r| r.id == rumor.id)
        {
            stored.article_id = Some(article.id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rumor_sku_candidate_selection_matches_legacy_sorted_pool() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        let world =
            crate::world::initialize_new_world(&catalog, &content, &config, 730, 1_700_006_400_000)
                .expect("world");
        let mut legacy: Vec<String> = world
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| !meta.stackable || meta.category == "cases_capsules")
            .map(|(id, _)| id.clone())
            .collect();
        legacy.sort();
        let count = rumor_sku_candidate_count(&world.catalog);
        assert_eq!(count, legacy.len());
        assert!(count > 0);
        let mut indices = vec![
            0,
            1,
            count / 4,
            count / 2,
            count.saturating_sub(2),
            count - 1,
        ];
        let step = (count / 17).max(1);
        indices.extend((0..count).step_by(step));
        indices.sort_unstable();
        indices.dedup();
        for idx in indices {
            assert_eq!(
                rumor_sku_candidate_at(&world.catalog, idx).as_deref(),
                Some(legacy[idx].as_str()),
                "candidate mismatch at {idx}"
            );
        }
        assert_eq!(rumor_sku_candidate_at(&world.catalog, count), None);
    }
}
