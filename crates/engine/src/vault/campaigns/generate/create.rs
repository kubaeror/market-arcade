use std::collections::BTreeSet;

use domain::rng::StreamRng;

use crate::mib::MibSignal;
use crate::util::{range_bounds, roll_range};
use crate::vault::promos::MAX_PROMO_RECORDS;
use crate::vault::state::{Promo, PromoCampaign};
use crate::world::World;
use crate::world_events::content::PromoCampaignTemplate;

use super::super::rotate::CampaignLeftIndex;
use super::missing_required_valid_collection;

impl World {
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub(in crate::vault::campaigns) fn create_campaign_from_template(
        &mut self,
        template: &PromoCampaignTemplate,
        start_at_ms: i64,
        now_ms: i64,
        excluded_skus: &BTreeSet<String>,
        max_promos: usize,
        index: &mut CampaignLeftIndex,
    ) -> Option<String> {
        let promos_cfg = self.rules.promos.clone();
        let max_concurrent = usize::from(promos_cfg.max_concurrent.max(1));
        let live_promos = self.vault_live_promo_count(now_ms);
        let available_slots = max_concurrent.saturating_sub(live_promos).min(max_promos);
        if available_slots == 0 {
            return None;
        }
        let (feat_lo, feat_hi) = range_bounds(&template.featured_skus_range, (4, 5));
        let (cfg_lo, cfg_hi) = range_bounds(&promos_cfg.featured_skus_range, (4, 5));
        let lo = feat_lo.max(cfg_lo).max(1);
        let hi = feat_hi.min(cfg_hi).max(lo);
        // Never truncate a campaign below the configured/template featured
        // minimum just to squeeze into a tight promo cap.
        let lo_usize = usize::try_from(lo).unwrap_or(1).max(1);
        if available_slots < lo_usize {
            return None;
        }
        let serial = self.vault.next_campaign_serial;
        let campaign_id = format!("camp_{serial:08}");
        let mut rng = StreamRng::derive(self.seed, "vault_campaign_template", serial);
        let baseline_arc = self.vault_virtual_stock_enabled().then(|| {
            crate::vault::intake::caps::cached_vault_virtual_baseline(
                &self.catalog,
                &self.market,
                &self.rules,
                self.seed,
            )
        });
        let baseline = baseline_arc.as_deref();
        let (mut probe, collection) = if let Some(baseline) = baseline {
            let (mut probe, collections) =
                self.template_candidates_virtual(template, None, excluded_skus, now_ms, baseline);
            let has_candidate_collections = !collections.is_empty();
            let valid_collections: BTreeSet<&str> = collections
                .into_iter()
                .filter(|collection| {
                    probe
                        .iter()
                        .filter(|sku| {
                            baseline
                                .sku_baseline(sku)
                                .and_then(|entry| entry.collection.as_deref())
                                == Some(*collection)
                        })
                        .count()
                        >= lo_usize
                })
                .collect();
            if missing_required_valid_collection(
                template,
                has_candidate_collections,
                valid_collections.is_empty(),
            ) {
                return None;
            }
            let collection =
                Self::resolve_campaign_collection(template, &mut rng, &valid_collections);
            if let Some(collection) = collection.as_deref() {
                probe.retain(|sku| {
                    baseline
                        .sku_baseline(sku)
                        .and_then(|entry| entry.collection.as_deref())
                        == Some(collection)
                });
            }
            (probe, collection)
        } else {
            let (probe, collections) = self.template_candidates_with_collections_catalog(
                template,
                None,
                excluded_skus,
                now_ms,
            );
            let has_candidate_collections = !collections.is_empty();
            let valid_collections: BTreeSet<&str> = collections
                .into_iter()
                .filter(|collection| {
                    probe
                        .iter()
                        .filter(|sku| {
                            self.catalog
                                .sku(sku)
                                .and_then(|meta| meta.collection.as_deref())
                                == Some(*collection)
                        })
                        .count()
                        >= lo_usize
                })
                .collect();
            if missing_required_valid_collection(
                template,
                has_candidate_collections,
                valid_collections.is_empty(),
            ) {
                return None;
            }
            let collection =
                Self::resolve_campaign_collection(template, &mut rng, &valid_collections);
            let probe = if let Some(collection) = collection.as_deref() {
                self.template_candidates_with_collections_catalog(
                    template,
                    Some(collection),
                    excluded_skus,
                    now_ms,
                )
                .0
            } else {
                probe
            };
            (probe, collection)
        };
        if probe.is_empty() {
            return None;
        }
        let rolled = usize::try_from(roll_range(&mut rng, lo, hi))
            .unwrap_or(4)
            .max(1);
        if probe.len() < lo_usize {
            return None;
        }
        let wanted = rolled.min(available_slots).min(probe.len()).max(1);
        if wanted < lo_usize {
            return None;
        }
        let mut sku_rng = StreamRng::derive(
            self.seed,
            "vault_campaign_skus",
            serial.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        );
        sku_rng.shuffle(&mut probe);
        let featured: Vec<String> = probe.into_iter().take(wanted).map(str::to_string).collect();
        if featured.is_empty() {
            return None;
        }
        let (t_lo, t_hi) = range_bounds(&template.duration_range_ms, (21_600_000, 129_600_000));
        let (c_lo, c_hi) = range_bounds(
            &promos_cfg.campaign_duration_range_ms,
            (21_600_000, 129_600_000),
        );
        let dur_lo = t_lo.max(c_lo);
        let dur_hi = t_hi.min(c_hi).max(dur_lo);
        let duration_ms = i64::try_from(roll_range(&mut rng, dur_lo, dur_hi)).unwrap_or(43_200_000);
        let end_at_ms = start_at_ms.saturating_add(duration_ms.max(1));
        let (disc_lo, disc_hi) = range_bounds(&template.discount_range_bps, (2_000, 5_000));
        let disc_lo = disc_lo
            .max(promos_cfg.min_discount_bps)
            .min(promos_cfg.max_discount_bps);
        let disc_hi = disc_hi
            .max(disc_lo)
            .min(promos_cfg.max_discount_bps.max(disc_lo));
        let stock_range = &promos_cfg.stock_limit_range;
        let max_qty = stock_range.get(1).copied().unwrap_or(250).max(1);
        let standard_multiplier = self
            .rules
            .difficulties
            .get("standard")
            .map_or(1_000_000, |anchors| {
                anchors.promo_stock_multiplier_micro.max(100_000)
            });
        let active_now = start_at_ms <= now_ms;
        let signal_sku = collection.as_deref().map(Self::meta_collection_key);
        // Pre-validate featured candidates and container discount ceilings
        // before any campaign-restock mutation or RNG draws so a skipped
        // campaign (below featured minimum) leaves stock/inventory/ledger
        // untouched and never advances campaign/promo serials.
        let mut prepared: Vec<(String, Option<u64>)> = Vec::new();
        let mut needs_stock_backup = false;
        for sku in &featured {
            if self.vault_finite_or_scarce_supply(sku) {
                continue;
            }
            let container_max_discount = if self.catalog.container_by_sku(sku).is_some() {
                let max_discount = self.container_promo_max_discount_bps(sku);
                if max_discount == 0 {
                    continue;
                }
                Some(max_discount)
            } else {
                None
            };
            if self.vault_purchasable_stock_units(sku) == 0 {
                if self.campaign_stock_topup_plan(sku).is_none() {
                    continue;
                }
                needs_stock_backup = true;
            }
            prepared.push((sku.clone(), container_max_discount));
        }
        if prepared.len() < lo_usize {
            return None;
        }
        let backup = needs_stock_backup.then(|| self.clone());
        let mut promos = Vec::new();
        let mut featured_skus = Vec::new();
        let mut next_promo_serial = self.vault.next_promo_serial;
        for (sku, container_max_discount) in prepared {
            let _ = self.ensure_campaign_stock(&sku, now_ms);
            if self.vault_finite_or_scarce_supply(&sku) {
                continue;
            }
            let stock = self.vault_purchasable_stock_units(&sku);
            if stock == 0 {
                continue;
            }
            let discount = if let Some(max_discount) = container_max_discount {
                roll_range(&mut rng, disc_lo, disc_hi)
                    .min(9_000)
                    .min(max_discount)
            } else {
                roll_range(&mut rng, disc_lo, disc_hi).min(9_000)
            };
            let base_qty = stock.min(max_qty).max(1);
            let qty_limit = u64::try_from(crate::valuation::mul_div_sat(
                i64::try_from(base_qty).unwrap_or(1),
                standard_multiplier,
                1_000_000,
            ))
            .unwrap_or(base_qty)
            .clamp(1, max_qty);
            let promo_serial = next_promo_serial;
            let promo_id = format!("promo_{promo_serial:08}");
            next_promo_serial = promo_serial.saturating_add(1);
            promos.push(Promo {
                id: promo_id,
                kind: template.kind.clone(),
                sku: sku.clone(),
                discount_bps: discount,
                qty_limit,
                qty_sold: 0,
                start_at_ms,
                end_at_ms,
                created_at_ms: now_ms,
                campaign_id: Some(campaign_id.clone()),
                campaign_kind: Some(template.kind.clone()),
            });
            featured_skus.push(sku);
        }
        if featured_skus.len() < lo_usize {
            if let Some(backup) = backup {
                *self = backup;
            }
            return None;
        }
        self.vault.next_promo_serial = next_promo_serial;
        if active_now {
            for sku in &featured_skus {
                self.vault_ensure_sku_state(sku).last_promo_at_ms = Some(now_ms);
            }
        }
        let campaign = PromoCampaign {
            id: campaign_id.clone(),
            template_id: template.id.clone(),
            kind: template.kind.clone(),
            title: template.title.clone(),
            subtitle: template.subtitle.clone(),
            eyebrow: template.eyebrow.clone(),
            badge: template.badge.clone(),
            cta_label: template.cta_label.clone(),
            theme: template.theme.clone(),
            accent: template.accent.clone(),
            gradient: template.gradient.clone(),
            banner_art: template.banner_art.clone(),
            categories: template.categories.clone(),
            collections: template.collections.clone(),
            collection,
            min_price_cents: template.min_price_cents,
            max_price_cents: template.max_price_cents,
            sort: template.sort.clone(),
            discount_min_bps: disc_lo,
            discount_max_bps: disc_hi,
            starts_at_ms: start_at_ms,
            ends_at_ms: end_at_ms,
            created_at_ms: now_ms,
            featured_skus,
            boom_kinds: template.boom_kinds.clone(),
            ended_early_ms: None,
        };
        self.vault.next_campaign_serial = serial.saturating_add(1);
        let campaign_title = campaign.title.clone();
        let campaign_subtitle = campaign.subtitle.clone();
        self.vault.promo_campaigns.push(campaign);
        if active_now && !self.seed_only {
            let _ = self.notify_all_profiles_once(
                crate::world_events::StartNotifyScope::Campaign,
                "promo_started",
                &campaign_id,
                &format!("Promo live: {campaign_title}"),
                &campaign_subtitle,
                now_ms,
            );
        }
        let mut promo_caps: std::collections::BTreeMap<String, i64> =
            std::collections::BTreeMap::new();
        let mut active_promo_skus: Vec<String> = Vec::new();
        for promo in promos {
            let active = promo.is_active(now_ms);
            let sku = promo.sku.clone();
            if active {
                active_promo_skus.push(sku.clone());
                self.emit_mib(MibSignal::DemandSignal {
                    sku: Some(signal_sku.clone().unwrap_or_else(|| promo.sku.clone())),
                    qty: 0,
                    gross_cents: 0,
                    side: None,
                    source: format!("vault_campaign_{}", promo.kind),
                    strength_bps: i64::try_from(promo.discount_bps / 5)
                        .unwrap_or(0)
                        .min(2_000),
                });
                self.emit_mib(MibSignal::AttentionSignal {
                    sku: if signal_sku.is_some() {
                        None
                    } else {
                        Some(promo.sku.clone())
                    },
                    score_bps: 5_000,
                    reason: "vault_campaign".to_string(),
                    related_id: Some(promo.id.clone()),
                });
            }
            self.record_promo_overhang(&promo);
            self.vault.promos.push(promo);
            if active
                && !self.seed_only
                && let Ok(quote) = crate::vault::pricing::sku_quote(self, &sku, None)
            {
                let limit = quote.sale_cents.max(1);
                promo_caps
                    .entry(sku.clone())
                    .and_modify(|cap| *cap = (*cap).min(limit))
                    .or_insert(limit);
            }
        }
        if !promo_caps.is_empty() {
            self.cancel_bot_wanted_ads_above_caps(&promo_caps, now_ms);
            self.cancel_bot_buy_orders_above_caps(&promo_caps, now_ms);
        }
        for sku in active_promo_skus {
            self.market_maker_on_promo_change(&sku, now_ms);
        }
        if self.vault.promos.len() > MAX_PROMO_RECORDS {
            let overflow = self.vault.promos.len() - MAX_PROMO_RECORDS;
            self.vault.promos.drain(0..overflow);
        }
        index.rebuild(self);
        self.prune_campaign_records(index);
        Some(campaign_id)
    }
}
