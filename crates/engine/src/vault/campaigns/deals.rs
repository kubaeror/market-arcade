//! CS.MONEY-style deals rows/sections built from real discounted Vault stock.
//! Scans each SKU with a single market quote (no redundant quote calls).

use std::fmt::Write as _;

use std::collections::BTreeMap;

use crate::error::WorldError;
use crate::valuation::mul_div_sat;
use crate::vault::pricing::sku_normal_sale_from_reference;
use crate::vault::state::Promo;
use crate::world::World;

use super::types::{CampaignCtaView, CampaignFilterView, CampaignItemView, DealSectionView};

impl World {
    /// Builds deals rows at the stored world time.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    pub fn vault_deal_sections(
        &self,
        owner_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<DealSectionView>, WorldError> {
        self.vault_deal_sections_at(owner_id, limit, self.world_time_ms)
    }

    /// Builds deals rows evaluated at `now_ms` without mutating world state.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    #[allow(clippy::too_many_lines)]
    pub fn vault_deal_sections_at(
        &self,
        owner_id: Option<&str>,
        limit: usize,
        now_ms: i64,
    ) -> Result<Vec<DealSectionView>, WorldError> {
        let limit = limit.clamp(1, 20);
        let mut sections = Vec::new();
        for campaign in self.vault_active_campaign_views_at(owner_id, now_ms)? {
            let mut items: Vec<CampaignItemView> = campaign
                .items
                .iter()
                .filter(|item| {
                    item.stock_units > 0
                        && (item.promo_id.is_none() || item.promo_available_units > 0)
                        && item.sale_price_cents < item.reference_price_cents
                })
                .cloned()
                .collect();
            items.sort_by(|a, b| {
                b.discount_bps
                    .cmp(&a.discount_bps)
                    .then_with(|| a.sku.cmp(&b.sku))
            });
            let total = items.len();
            items.truncate(limit);
            sections.push(DealSectionView {
                id: format!("campaign:{}", campaign.id),
                title: campaign.title.clone(),
                subtitle: campaign.subtitle.clone(),
                badge: campaign.badge.clone(),
                kind: campaign.kind.clone(),
                theme: campaign.theme.clone(),
                accent: campaign.accent.clone(),
                gradient: campaign.gradient.clone(),
                campaign_id: Some(campaign.id.clone()),
                cta: campaign.cta.clone(),
                items,
                total,
            });
        }
        // Single active promo per SKU map for generic deal rows.
        let active_promos: BTreeMap<&str, &Promo> = self
            .vault
            .promos
            .iter()
            .filter(|promo| promo.is_active(now_ms) && self.is_sku_promo_eligible(&promo.sku))
            .fold(BTreeMap::new(), |mut map, promo| {
                let replace = map.get(promo.sku.as_str()).is_none_or(|current| {
                    promo
                        .start_at_ms
                        .cmp(&current.start_at_ms)
                        .then_with(|| promo.id.cmp(&current.id))
                        .is_lt()
                });
                if replace {
                    map.insert(promo.sku.as_str(), promo);
                }
                map
            });
        let mut real_deals = Vec::new();
        for sku in self.catalog.skus.keys() {
            if !self.is_sku_promo_eligible(sku) || !self.is_sku_retail_sellable(sku) {
                continue;
            }
            if self.vault_stock_units(sku) == 0 {
                continue;
            }
            let Ok((reference_price_cents, fvm_cents)) = self.market_reference_and_fvm(sku) else {
                continue;
            };
            let normal_sale =
                sku_normal_sale_from_reference(self, sku, owner_id, reference_price_cents)?;
            let promo = active_promos.get(sku.as_str()).copied();
            let min_sale = self.rules.vault.pricing.min_sale_cents.max(1);
            let reference = reference_price_cents.max(1);
            let sale_price = match promo {
                Some(promo) => {
                    let bps =
                        10_000i64.saturating_sub(i64::try_from(promo.discount_bps).unwrap_or(0));
                    crate::vault::pricing::round_bps(reference, bps.max(1))
                        .max(min_sale)
                        .max(self.container_sale_floor_cents(sku).unwrap_or(0))
                }
                None => normal_sale,
            };
            if sale_price >= reference {
                continue;
            }
            let item = self.campaign_item_from_quote(
                sku,
                reference_price_cents,
                fvm_cents,
                normal_sale,
                promo,
                now_ms,
            );
            let discount_bps = mul_div_sat(reference.saturating_sub(sale_price), 10_000, reference);
            if discount_bps > 0
                && item.sale_price_cents < item.reference_price_cents
                && (item.promo_id.is_none() || item.promo_available_units > 0)
            {
                real_deals.push(item);
            }
        }
        real_deals.sort_by(|a, b| {
            b.discount_bps
                .cmp(&a.discount_bps)
                .then_with(|| a.sale_price_cents.cmp(&b.sale_price_cents))
                .then_with(|| a.sku.cmp(&b.sku))
        });
        let row = |id: &str,
                   title: &str,
                   subtitle: &str,
                   badge: &str,
                   kind: &str,
                   theme: &str,
                   accent: &str,
                   gradient: &str,
                   categories: Vec<String>,
                   category: Option<String>,
                   max_price_cents: Option<i64>,
                   sort: &str,
                   items: Vec<CampaignItemView>| {
            let total = items.len();
            let mut link = format!("/vault?promo_only=true&sort={sort}");
            if let Some(category_id) = &category {
                let _ = write!(link, "&category={category_id}");
            } else if !categories.is_empty() {
                let _ = write!(link, "&categories={}", categories.join(","));
            }
            DealSectionView {
                id: id.to_string(),
                title: title.to_string(),
                subtitle: subtitle.to_string(),
                badge: badge.to_string(),
                kind: kind.to_string(),
                theme: theme.to_string(),
                accent: accent.to_string(),
                gradient: gradient.to_string(),
                campaign_id: None,
                cta: CampaignCtaView {
                    label: "View all".to_string(),
                    link,
                    filter: CampaignFilterView {
                        categories: categories.clone(),
                        category,
                        collection: None,
                        promo_only: true,
                        max_price_cents,
                        sort: sort.to_string(),
                    },
                },
                items: items.into_iter().take(limit).collect(),
                total,
            }
        };
        let best: Vec<CampaignItemView> = real_deals
            .iter()
            .filter(|item| item.promo_id.is_some())
            .cloned()
            .collect();
        sections.push(row(
            "best_deals",
            "Best Deals",
            "Deepest real promo discounts in the Vault right now.",
            "TOP DISCOUNTS",
            "best_deals",
            "best_deals",
            "#f97316",
            "linear-gradient(135deg,#f97316,#ef4444)",
            Vec::new(),
            None,
            None,
            "discount",
            best,
        ));
        let knives: Vec<CampaignItemView> = real_deals
            .iter()
            .filter(|item| matches!(item.category.as_str(), "knives" | "gloves"))
            .cloned()
            .collect();
        // Strictly above the priciest returned knife/glove so the "below $X"
        // wording never includes an item priced exactly at the stated ceiling
        // (and cents never round down into an off-by-one ceiling).
        let knife_ceiling_dollars = knives
            .iter()
            .map(|item| item.sale_price_cents)
            .max()
            .map_or(150, |max| max / 100 + 1);
        let knives_title = format!("Knives below ${knife_ceiling_dollars}");
        sections.push(row(
            "knives_gloves",
            &knives_title,
            "High-tier knives and gloves at real markdowns.",
            "HIGH TIER",
            "knife_glove_deals",
            "knife_edge",
            "#e11d48",
            "linear-gradient(135deg,#be123c,#7c3aed)",
            vec!["knives".to_string(), "gloves".to_string()],
            None,
            None,
            "discount",
            knives,
        ));
        let stickers = real_deals
            .iter()
            .filter(|item| item.category == "stickers")
            .cloned()
            .collect();
        sections.push(row(
            "stickers",
            "Sticker Boom",
            "Stickers on real sale for the current boom.",
            "STICKERS",
            "sticker_boom",
            "sticker_boom",
            "#38bdf8",
            "linear-gradient(135deg,#0ea5e9,#6366f1)",
            vec!["stickers".to_string()],
            Some("stickers".to_string()),
            None,
            "discount",
            stickers,
        ));
        let cases = real_deals
            .iter()
            .filter(|item| item.category == "cases_capsules")
            .cloned()
            .collect();
        sections.push(row(
            "cases_capsules",
            "Cases & Capsules",
            "Discounted containers and capsules from the live shelf.",
            "CONTAINERS",
            "cases_capsules",
            "container_deals",
            "#38bdf8",
            "linear-gradient(135deg,#0ea5e9,#6366f1)",
            vec!["cases_capsules".to_string()],
            Some("cases_capsules".to_string()),
            None,
            "discount",
            cases,
        ));
        let under_five = real_deals
            .iter()
            .filter(|item| item.sale_price_cents <= 500)
            .cloned()
            .collect();
        sections.push(row(
            "under_5",
            "Under $5",
            "Starter steals and plays under $5.",
            "UNDER $5",
            "under_price",
            "starter_lime",
            "#84cc16",
            "linear-gradient(135deg,#65a30d,#06b6d4)",
            Vec::new(),
            None,
            Some(500),
            "price_asc",
            under_five,
        ));
        Ok(sections)
    }
}
