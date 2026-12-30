use std::collections::{BTreeMap, BTreeSet};

use super::super::accounts::{canonical_actor_id, firm_prefix_alias};
use super::types::{
    AgentPublicPrintView, AgentPublicStats, MAX_PUBLIC_SKUS, MAX_RECENT_PRINTS, RawRecentPrint,
    TapeAggregate,
};
use crate::world::World;

pub(super) fn bounded_tail<T: Clone>(items: &[T], cap: usize) -> Vec<T> {
    let start = items.len().saturating_sub(cap);
    items[start..].to_vec()
}

impl World {
    fn content_alias_map(&self) -> BTreeMap<String, String> {
        let mut aliases = BTreeMap::new();
        for firm in &self.leagues.content.firms {
            aliases
                .entry(firm.id.clone())
                .or_insert_with(|| firm.id.clone());
            aliases
                .entry(canonical_actor_id(&firm.id, false))
                .or_insert_with(|| firm.id.clone());
            aliases
                .entry(firm_prefix_alias(&firm.id))
                .or_insert_with(|| firm.id.clone());
        }
        for analyst in &self.leagues.content.analysts {
            let actor = canonical_actor_id(&analyst.id, true);
            aliases.entry(actor).or_insert_with(|| analyst.id.clone());
            aliases
                .entry(analyst.id.clone())
                .or_insert_with(|| analyst.id.clone());
        }
        aliases
    }

    fn resolve_tape_actor_firm(
        &self,
        actor_id: &str,
        content_aliases: &BTreeMap<String, String>,
    ) -> Option<String> {
        self.firm_id_for_actor_alias(actor_id)
            .or_else(|| content_aliases.get(actor_id).cloned())
    }

    fn record_tape_aggregate(
        aggregate: &mut TapeAggregate,
        entry: &crate::tape::TapeEntry,
        role: &str,
        counterparty_actor: &str,
    ) {
        aggregate.stats.prints = aggregate.stats.prints.saturating_add(1);
        aggregate.stats.volume_cents = aggregate
            .stats
            .volume_cents
            .saturating_add(entry.gross_cents);
        if role == "buyer" {
            aggregate.stats.buy_cents = aggregate.stats.buy_cents.saturating_add(entry.gross_cents);
        }
        if role == "seller" {
            aggregate.stats.sell_cents =
                aggregate.stats.sell_cents.saturating_add(entry.gross_cents);
        }
        aggregate.skus.insert(entry.sku.clone());
        aggregate.stats.last_print_ms = Some(
            aggregate
                .stats
                .last_print_ms
                .map_or(entry.world_time_ms, |old| old.max(entry.world_time_ms)),
        );
        if aggregate.recent.len() < MAX_RECENT_PRINTS {
            aggregate.recent.push(RawRecentPrint {
                tape_id: entry.id,
                world_time_ms: entry.world_time_ms,
                sku: entry.sku.clone(),
                qty: entry.qty,
                unit_price_cents: entry.unit_price_cents,
                gross_cents: entry.gross_cents,
                venue: entry.venue.as_str().to_string(),
                role: role.to_string(),
                counterparty_actor: counterparty_actor.to_string(),
            });
        }
    }

    /// Single-pass tape aggregate keyed by resolved firm id; bounded recent
    /// print storage per firm and one alias lookup per side.
    pub(super) fn collect_agent_tape_map(&self) -> BTreeMap<String, TapeAggregate> {
        let content_aliases = self.content_alias_map();
        let mut map: BTreeMap<String, TapeAggregate> = BTreeMap::new();
        for entry in self.tape.entries.iter().rev() {
            let buyer_firm = self.resolve_tape_actor_firm(&entry.buyer_id, &content_aliases);
            let seller_firm = self.resolve_tape_actor_firm(&entry.seller_id, &content_aliases);
            if let (Some(buyer), Some(seller)) = (&buyer_firm, &seller_firm)
                && buyer == seller
            {
                let aggregate = map.entry(buyer.clone()).or_default();
                aggregate.stats.prints = aggregate.stats.prints.saturating_add(1);
                aggregate.stats.volume_cents = aggregate
                    .stats
                    .volume_cents
                    .saturating_add(entry.gross_cents);
                aggregate.stats.buy_cents =
                    aggregate.stats.buy_cents.saturating_add(entry.gross_cents);
                aggregate.stats.sell_cents =
                    aggregate.stats.sell_cents.saturating_add(entry.gross_cents);
                aggregate.skus.insert(entry.sku.clone());
                aggregate.stats.last_print_ms = Some(
                    aggregate
                        .stats
                        .last_print_ms
                        .map_or(entry.world_time_ms, |old| old.max(entry.world_time_ms)),
                );
                if aggregate.recent.len() < MAX_RECENT_PRINTS {
                    aggregate.recent.push(RawRecentPrint {
                        tape_id: entry.id,
                        world_time_ms: entry.world_time_ms,
                        sku: entry.sku.clone(),
                        qty: entry.qty,
                        unit_price_cents: entry.unit_price_cents,
                        gross_cents: entry.gross_cents,
                        venue: entry.venue.as_str().to_string(),
                        role: "buyer".to_string(),
                        counterparty_actor: entry.seller_id.clone(),
                    });
                }
                continue;
            }
            if let Some(firm_id) = buyer_firm {
                let aggregate = map.entry(firm_id).or_default();
                Self::record_tape_aggregate(aggregate, entry, "buyer", &entry.seller_id);
            }
            if let Some(firm_id) = seller_firm {
                let aggregate = map.entry(firm_id).or_default();
                Self::record_tape_aggregate(aggregate, entry, "seller", &entry.buyer_id);
            }
        }
        map
    }

    pub(super) fn tape_aggregate_to_view(
        &self,
        aggregate: Option<&TapeAggregate>,
    ) -> (AgentPublicStats, Vec<AgentPublicPrintView>) {
        let Some(aggregate) = aggregate else {
            return (AgentPublicStats::default(), Vec::new());
        };
        let mut stats = aggregate.stats.clone();
        stats.skus = aggregate
            .skus
            .iter()
            .take(MAX_PUBLIC_SKUS)
            .cloned()
            .collect();
        let mut recent: Vec<AgentPublicPrintView> = aggregate
            .recent
            .iter()
            .map(|raw| AgentPublicPrintView {
                tape_id: raw.tape_id,
                world_time_ms: raw.world_time_ms,
                sku: raw.sku.clone(),
                item_name: self.item_display_name(&raw.sku),
                qty: raw.qty,
                unit_price_cents: raw.unit_price_cents,
                gross_cents: raw.gross_cents,
                venue: raw.venue.clone(),
                role: raw.role.clone(),
                counterparty_name: crate::economy::public_actor_label(
                    self,
                    &raw.counterparty_actor,
                ),
            })
            .collect();
        recent.sort_by(|a, b| {
            b.world_time_ms
                .cmp(&a.world_time_ms)
                .then_with(|| b.tape_id.cmp(&a.tape_id))
        });
        recent.truncate(MAX_RECENT_PRINTS);
        (stats, recent)
    }

    pub(super) fn agent_public_tape(
        &self,
        aliases: &[String],
    ) -> (AgentPublicStats, Vec<AgentPublicPrintView>) {
        let mut stats = AgentPublicStats::default();
        let mut sku_set = BTreeSet::new();
        let mut recent = Vec::new();
        for entry in self.tape.entries.iter().rev() {
            let is_buyer = aliases.iter().any(|alias| alias == &entry.buyer_id);
            let is_seller = aliases.iter().any(|alias| alias == &entry.seller_id);
            if !is_buyer && !is_seller {
                continue;
            }
            stats.prints = stats.prints.saturating_add(1);
            stats.volume_cents = stats.volume_cents.saturating_add(entry.gross_cents);
            if is_buyer {
                stats.buy_cents = stats.buy_cents.saturating_add(entry.gross_cents);
            }
            if is_seller {
                stats.sell_cents = stats.sell_cents.saturating_add(entry.gross_cents);
            }
            sku_set.insert(entry.sku.clone());
            stats.last_print_ms = Some(
                stats
                    .last_print_ms
                    .map_or(entry.world_time_ms, |old| old.max(entry.world_time_ms)),
            );
            if recent.len() < MAX_RECENT_PRINTS {
                let (role, counterparty_actor) = if is_buyer {
                    ("buyer", entry.seller_id.as_str())
                } else {
                    ("seller", entry.buyer_id.as_str())
                };
                recent.push(AgentPublicPrintView {
                    tape_id: entry.id,
                    world_time_ms: entry.world_time_ms,
                    sku: entry.sku.clone(),
                    item_name: self.item_display_name(&entry.sku),
                    qty: entry.qty,
                    unit_price_cents: entry.unit_price_cents,
                    gross_cents: entry.gross_cents,
                    venue: entry.venue.as_str().to_string(),
                    role: role.to_string(),
                    counterparty_name: crate::economy::public_actor_label(self, counterparty_actor),
                });
            }
        }
        stats.skus = sku_set.into_iter().take(MAX_PUBLIC_SKUS).collect();
        recent.sort_by(|a, b| {
            b.world_time_ms
                .cmp(&a.world_time_ms)
                .then_with(|| b.tape_id.cmp(&a.tape_id))
        });
        recent.truncate(MAX_RECENT_PRINTS);
        (stats, recent)
    }
}
