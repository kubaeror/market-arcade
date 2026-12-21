//! Watchlist price and promo target alerts generated on live ticks and
//! offline catch-up (bounded notifications, private to the profile).

use std::collections::BTreeMap;

use crate::world::World;

/// Bounded history of ended promo ids retained per profile watchlist.
const MAX_ENDED_PROMO_HISTORY: usize = 64;

impl World {
    /// Checks profile watchlists and creates price/promo alerts. Runs on
    /// ticks and catch-up; deterministic and bounded.
    #[allow(clippy::too_many_lines)]
    pub fn on_sim_watchlist_tick(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.last_watchlist_tick == Some(tick_index) {
            return;
        }
        self.last_watchlist_tick = Some(tick_index);
        let profile_ids: Vec<String> = self
            .profiles
            .iter()
            .filter(|profile| {
                !profile.retired
                    && (!profile.watchlist.is_empty() || !profile.price_alerts.is_empty())
            })
            .map(|profile| profile.id.clone())
            .collect();
        if profile_ids.is_empty() {
            return;
        }
        let promos = self.vault_active_promos();
        let mut price_cache: BTreeMap<String, (i64, Option<String>)> = BTreeMap::new();
        let mut changed = false;
        for profile_id in profile_ids {
            let (watchlist, last_prices, seen_promos, mut price_alerts) = {
                let Some(profile) = self.profile(&profile_id) else {
                    continue;
                };
                (
                    profile.watchlist.clone(),
                    profile.watchlist_last_price_cents.clone(),
                    profile.watchlist_seen_promos.clone(),
                    profile.price_alerts.clone(),
                )
            };
            let mut new_prices = last_prices.clone();
            let mut new_seen = seen_promos.clone();
            let mut alerts: Vec<(String, String, String)> = Vec::new();
            let mut price_alerts_changed = false;
            for sku in watchlist.iter().take(60) {
                let (price, promo_id) = if let Some(cached) = price_cache.get(sku) {
                    cached.clone()
                } else {
                    let price = self.quote(sku, None).map_or_else(
                        |_| self.sku_fvm_cents(sku).max(1),
                        |quote| {
                            quote
                                .mid_cents
                                .or(quote.last_price_cents)
                                .unwrap_or(quote.fvm_cents)
                                .max(1)
                        },
                    );
                    let promo = self.vault_active_promo(sku).map(|promo| promo.id);
                    let pair = (price, promo);
                    price_cache.insert(sku.clone(), pair.clone());
                    pair
                };
                if let Some(previous) = last_prices.get(sku).copied()
                    && previous > 0
                {
                    let change_bps = crate::valuation::mul_div_sat(
                        price.saturating_sub(previous),
                        10_000,
                        previous,
                    );
                    if change_bps.abs() >= 500 {
                        let direction = if change_bps > 0 { "up" } else { "down" };
                        alerts.push((
                            "watchlist_price_alert".to_string(),
                            format!("Price alert: {}", self.item_display_name(sku)),
                            format!(
                                "{} moved {} bps ({direction}) to {} cents since your last alert.",
                                self.item_display_name(sku),
                                change_bps.abs(),
                                price
                            ),
                        ));
                        new_prices.insert(sku.clone(), price);
                    }
                } else {
                    new_prices.insert(sku.clone(), price);
                }
                if let Some(promo_id) = promo_id
                    && !seen_promos.contains(&promo_id)
                {
                    new_seen.insert(promo_id.clone());
                    let promo = promos
                        .iter()
                        .find(|promo| promo.id == promo_id)
                        .map_or(0, |promo| promo.discount_bps);
                    alerts.push((
                        "watchlist_promo_alert".to_string(),
                        format!("Promo on watched item: {}", self.item_display_name(sku)),
                        format!(
                            "{} is on promo ({} bps off reference) limited to {} units.",
                            self.item_display_name(sku),
                            promo,
                            self.vault_active_promo(sku)
                                .map_or(0, |promo| promo.remaining())
                        ),
                    ));
                }
            }
            // Keep every currently active promo id plus a bounded,
            // deterministic history of recently ended promo ids. Prune on
            // every tick even when no new alert fires.
            let active_ids: std::collections::BTreeSet<&str> =
                promos.iter().map(|promo| promo.id.as_str()).collect();
            let mut active_seen: Vec<String> = new_seen
                .iter()
                .filter(|id| active_ids.contains(id.as_str()))
                .cloned()
                .collect();
            let mut ended: Vec<String> = new_seen
                .iter()
                .filter(|id| !active_ids.contains(id.as_str()))
                .cloned()
                .collect();
            if ended.len() > MAX_ENDED_PROMO_HISTORY {
                ended.drain(0..ended.len() - MAX_ENDED_PROMO_HISTORY);
            }
            active_seen.extend(ended);
            active_seen.sort();
            active_seen.dedup();
            // User-set target alerts: bounded per tick, once per crossing with
            // re-arm when price moves back inside the band.
            let alert_skus: Vec<String> = price_alerts.keys().cloned().collect();
            for sku in alert_skus.iter().take(60) {
                if alerts.len() >= 12 {
                    break;
                }
                let Some(alert) = price_alerts.get_mut(sku) else {
                    continue;
                };
                let (price, _) = if let Some(cached) = price_cache.get(sku) {
                    cached.clone()
                } else {
                    let price = self.quote(sku, None).map_or_else(
                        |_| self.sku_fvm_cents(sku).max(1),
                        |quote| {
                            quote
                                .mid_cents
                                .or(quote.last_price_cents)
                                .unwrap_or(quote.fvm_cents)
                                .max(1)
                        },
                    );
                    let pair = (price, self.vault_active_promo(sku).map(|promo| promo.id));
                    price_cache.insert(sku.clone(), pair.clone());
                    pair
                };
                let name = self.item_display_name(sku);
                if let Some(above) = alert.above_cents {
                    if price >= above && !alert.above_triggered {
                        alert.above_triggered = true;
                        price_alerts_changed = true;
                        alerts.push((
                            "watchlist_target_alert".to_string(),
                            format!("Price target hit: {name}"),
                            format!(
                                "{name} rose to ${}.{:02}, at or above your ${}.{:02} target.",
                                price / 100,
                                price % 100,
                                above / 100,
                                above % 100
                            ),
                        ));
                    } else if price < above && alert.above_triggered {
                        alert.above_triggered = false;
                        price_alerts_changed = true;
                    }
                }
                if let Some(below) = alert.below_cents {
                    if price <= below && !alert.below_triggered {
                        alert.below_triggered = true;
                        price_alerts_changed = true;
                        alerts.push((
                            "watchlist_target_alert".to_string(),
                            format!("Price target hit: {name}"),
                            format!(
                                "{name} fell to ${}.{:02}, at or below your ${}.{:02} target.",
                                price / 100,
                                price % 100,
                                below / 100,
                                below % 100
                            ),
                        ));
                    } else if price > below && alert.below_triggered {
                        alert.below_triggered = false;
                        price_alerts_changed = true;
                    }
                }
            }
            let pruned_seen: std::collections::BTreeSet<String> = active_seen.into_iter().collect();
            if alerts.is_empty()
                && new_prices == last_prices
                && pruned_seen == seen_promos
                && !price_alerts_changed
            {
                continue;
            }
            let world_time_ms = self.world_time_ms;
            if let Some(profile) = self.profile_mut(&profile_id) {
                for (kind, title, message) in alerts {
                    profile.push_notification(tick_end_ms, world_time_ms, &kind, &title, &message);
                }
                profile.watchlist_last_price_cents = new_prices;
                profile.watchlist_seen_promos = pruned_seen;
                profile.price_alerts = price_alerts;
            }
            changed = true;
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
    }
}
