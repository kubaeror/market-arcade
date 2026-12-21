//! CS.MONEY-style hero promotion campaigns: views, deals sections and the
//! deterministic generator/rotation tick. Models and tick helpers live in
//! `campaigns/generate.rs`; this module owns read models and API shapes.

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::valuation::mul_div_sat;
use crate::vault::pricing::{sku_normal_sale_cents, sku_quote};
use crate::vault::state::{Promo, PromoCampaign};

mod generate;

/// Maximum stored campaign records (active + upcoming + bounded history).
pub const MAX_CAMPAIGN_RECORDS: usize = 64;

/// Campaign filter tokens for storefront CTA links.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CampaignFilterView {
    /// Category filter list.
    pub categories: Vec<String>,
    /// Primary category filter.
    pub category: Option<String>,
    /// Resolved collection filter.
    pub collection: Option<String>,
    /// Only discounted promo items.
    pub promo_only: bool,
    /// Maximum sale price in cents.
    pub max_price_cents: Option<i64>,
    /// Sort key.
    pub sort: String,
}

/// Campaign CTA label/link/filter metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CampaignCtaView {
    /// Button label.
    pub label: String,
    /// Storefront route with query string.
    pub link: String,
    /// Structured filter tokens for the frontend.
    pub filter: CampaignFilterView,
}

/// Campaign discount summary in bps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CampaignDiscountView {
    /// Minimum configured discount in bps.
    pub min_bps: u64,
    /// Maximum configured discount in bps.
    pub max_bps: u64,
    /// Actual maximum discount across featured promos in bps.
    pub actual_bps: u64,
}

/// One featured campaign item with real pricing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CampaignItemView {
    /// SKU id.
    pub sku: String,
    /// Base item id.
    pub base_id: String,
    /// Display name.
    pub name: String,
    /// Base item name.
    pub base_name: String,
    /// Catalog image filename.
    pub image: String,
    /// Category id.
    pub category: String,
    /// Rarity id.
    pub rarity: String,
    /// Collection id.
    pub collection: Option<String>,
    /// Whether stackable.
    pub stackable: bool,
    /// Simulated Steam reference price in cents.
    pub reference_price_cents: i64,
    /// Fair Value Mark in cents.
    pub fvm_cents: i64,
    /// Normal Vault sale price before promo in cents.
    pub price_cents: i64,
    /// Effective promotional sale price in cents.
    pub sale_price_cents: i64,
    /// Discount versus reference in bps.
    pub discount_bps: i64,
    /// Active/scheduled promo id.
    pub promo_id: Option<String>,
    /// Promo discount in bps.
    pub promo_discount_bps: Option<u64>,
    /// Current retail stock units.
    pub stock_units: u64,
    /// Remaining promo stock units.
    pub promo_remaining: u64,
}

/// Public hero campaign view returned by `/api/vault/campaigns`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PromoCampaignView {
    /// Campaign id.
    pub id: String,
    /// Content template id.
    pub template_id: String,
    /// Campaign kind.
    pub kind: String,
    /// `active`, `upcoming` or `ended`.
    pub state: String,
    /// Title.
    pub title: String,
    /// Subtitle.
    pub subtitle: String,
    /// Eyebrow label.
    pub eyebrow: String,
    /// Badge text.
    pub badge: String,
    /// CTA label/link/filter.
    pub cta: CampaignCtaView,
    /// Discount summary.
    pub discount_bps: CampaignDiscountView,
    /// Start game time.
    pub starts_at_ms: i64,
    /// End game time.
    pub ends_at_ms: i64,
    /// Countdown in game ms (`0` when ended).
    pub countdown_ms: i64,
    /// Theme token.
    pub theme: String,
    /// Accent color.
    pub accent: String,
    /// Gradient token.
    pub gradient: String,
    /// Banner artwork meta.
    pub banner_art: String,
    /// Primary category filter.
    pub category: Option<String>,
    /// Resolved collection filter.
    pub collection: Option<String>,
    /// Category filters.
    pub categories: Vec<String>,
    /// Collection filters.
    pub collections: Vec<String>,
    /// Total campaign stock units.
    pub stock_total: u64,
    /// Remaining campaign stock units.
    pub stock_left: u64,
    /// Featured SKU ids.
    pub featured_skus: Vec<String>,
    /// Featured SKU cards (real prices).
    pub items: Vec<CampaignItemView>,
    /// Boom kinds tied to this campaign.
    pub boom_kinds: Vec<String>,
}

/// One CS.MONEY-style row in `/api/vault/deals`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DealSectionView {
    /// Stable section id.
    pub id: String,
    /// Section title.
    pub title: String,
    /// Section subtitle.
    pub subtitle: String,
    /// Badge.
    pub badge: String,
    /// Section kind (`campaign` or row kind).
    pub kind: String,
    /// Theme token.
    pub theme: String,
    /// Accent color.
    pub accent: String,
    /// Gradient token.
    pub gradient: String,
    /// Campaign id when the row is a campaign.
    pub campaign_id: Option<String>,
    /// CTA metadata.
    pub cta: CampaignCtaView,
    /// Real discounted items.
    pub items: Vec<CampaignItemView>,
    /// Total item count in this section (after limit).
    pub total: usize,
}

/// Shell-ticker campaign/promo summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CampaignSummaryView {
    /// Active campaigns.
    pub active_campaigns: usize,
    /// Upcoming campaigns.
    pub upcoming_campaigns: usize,
    /// Active SKU promo records.
    pub active_promos: usize,
    /// Active boom kinds.
    pub active_boom_kinds: Vec<String>,
    /// Headline campaign for the ticker.
    pub headline: Option<CampaignHeadlineView>,
}

/// Compact headline campaign for shell ticker/status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CampaignHeadlineView {
    /// Campaign id.
    pub id: String,
    /// Kind.
    pub kind: String,
    /// Title.
    pub title: String,
    /// Badge.
    pub badge: String,
    /// Theme token.
    pub theme: String,
    /// Accent.
    pub accent: String,
    /// Max discount in bps.
    pub discount_bps: u64,
    /// End time.
    pub ends_at_ms: i64,
    /// Countdown ms.
    pub countdown_ms: i64,
}

impl crate::world::World {
    /// Sums `(stock_total, stock_left)` across the real promos of a campaign.
    #[must_use]
    pub fn vault_campaign_stock(&self, campaign: &PromoCampaign) -> (u64, u64) {
        let mut total = 0u64;
        let mut left = 0u64;
        for promo in self
            .vault
            .promos
            .iter()
            .filter(|promo| promo.campaign_id.as_deref() == Some(campaign.id.as_str()))
        {
            total = total.saturating_add(promo.qty_limit);
            left = left.saturating_add(promo.remaining());
        }
        (total, left)
    }

    /// Evaluates a campaign state at `now_ms`.
    #[must_use]
    pub fn vault_campaign_state(&self, campaign: &PromoCampaign, now_ms: i64) -> &'static str {
        let (_, left) = self.vault_campaign_stock(campaign);
        if campaign.ended_early_ms.is_some() || now_ms >= campaign.ends_at_ms || left == 0 {
            "ended"
        } else if now_ms < campaign.starts_at_ms {
            "upcoming"
        } else {
            "active"
        }
    }

    fn campaign_promo(&self, campaign_id: &str, sku: &str) -> Option<&Promo> {
        self.vault
            .promos
            .iter()
            .filter(|promo| promo.campaign_id.as_deref() == Some(campaign_id) && promo.sku == sku)
            .max_by(|a, b| {
                a.start_at_ms
                    .cmp(&b.start_at_ms)
                    .then_with(|| a.id.cmp(&b.id))
            })
    }

    fn campaign_item_view(
        &self,
        campaign_id: Option<&str>,
        sku: &str,
        owner_id: Option<&str>,
    ) -> Result<Option<CampaignItemView>, WorldError> {
        let Some(meta) = self.catalog.sku(sku).cloned() else {
            return Ok(None);
        };
        let promo = campaign_id
            .and_then(|id| self.campaign_promo(id, sku))
            .cloned();
        let quote = sku_quote(self, sku, owner_id)?;
        let market_quote = self.quote(sku, owner_id)?;
        let normal_sale = sku_normal_sale_cents(self, sku, owner_id)?;
        let now = self.world_time_ms;
        let promo_active = promo.as_ref().is_some_and(|p| p.is_active(now));
        let sale_price = if promo_active {
            quote.sale_cents
        } else if let Some(promo) = promo
            .as_ref()
            .filter(|p| now < p.end_at_ms && p.remaining() > 0)
        {
            let bps = 10_000i64.saturating_sub(i64::try_from(promo.discount_bps).unwrap_or(0));
            let min_sale = self.rules.vault.pricing.min_sale_cents.max(1);
            crate::vault::pricing::round_bps(normal_sale, bps.max(1)).max(min_sale)
        } else {
            quote.sale_cents
        };
        let reference = market_quote.reference_price_cents.max(1);
        let discount_bps = mul_div_sat(reference.saturating_sub(sale_price), 10_000, reference);
        let base_name = self
            .catalog
            .base(&meta.base_id)
            .map_or_else(|| meta.base_id.clone(), |base| base.name.clone());
        let name = if meta.display_name.is_empty() {
            base_name.clone()
        } else {
            meta.display_name.clone()
        };
        Ok(Some(CampaignItemView {
            sku: sku.to_string(),
            base_id: meta.base_id.clone(),
            name,
            base_name,
            image: meta.image.clone(),
            category: meta.category.clone(),
            rarity: meta.rarity.clone(),
            collection: meta.collection.clone(),
            stackable: meta.stackable,
            reference_price_cents: market_quote.reference_price_cents,
            fvm_cents: market_quote.fvm_cents,
            price_cents: normal_sale,
            sale_price_cents: sale_price,
            discount_bps,
            promo_id: promo.as_ref().map(|p| p.id.clone()),
            promo_discount_bps: promo.as_ref().map(|p| p.discount_bps),
            stock_units: self.vault_stock_units(sku),
            promo_remaining: promo.as_ref().map_or(0, Promo::remaining),
        }))
    }

    /// Builds one public campaign view.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    pub fn vault_campaign_view(
        &self,
        campaign: &PromoCampaign,
        owner_id: Option<&str>,
    ) -> Result<PromoCampaignView, WorldError> {
        let now = self.world_time_ms;
        let state = self.vault_campaign_state(campaign, now);
        let (stock_total, stock_left) = self.vault_campaign_stock(campaign);
        let mut items = Vec::new();
        let mut actual = 0u64;
        for sku in &campaign.featured_skus {
            if let Some(item) = self.campaign_item_view(Some(&campaign.id), sku, owner_id)? {
                actual = actual.max(item.promo_discount_bps.unwrap_or(0));
                items.push(item);
            }
        }
        let primary_category = if campaign.categories.len() == 1 {
            campaign.categories.first().cloned()
        } else {
            None
        };
        let filter = CampaignFilterView {
            categories: campaign.categories.clone(),
            category: primary_category.clone(),
            collection: campaign.collection.clone(),
            promo_only: true,
            max_price_cents: campaign.max_price_cents,
            sort: campaign.sort.clone(),
        };
        let link = format!("/vault?campaign={}&promo_only=true", campaign.id);
        let countdown_ms = if state == "active" {
            campaign.ends_at_ms.saturating_sub(now).max(0)
        } else {
            0
        };
        Ok(PromoCampaignView {
            id: campaign.id.clone(),
            template_id: campaign.template_id.clone(),
            kind: campaign.kind.clone(),
            state: state.to_string(),
            title: campaign.title.clone(),
            subtitle: campaign.subtitle.clone(),
            eyebrow: campaign.eyebrow.clone(),
            badge: campaign.badge.clone(),
            cta: CampaignCtaView {
                label: campaign.cta_label.clone(),
                link,
                filter,
            },
            discount_bps: CampaignDiscountView {
                min_bps: campaign.discount_min_bps,
                max_bps: campaign.discount_max_bps,
                actual_bps: actual,
            },
            starts_at_ms: campaign.starts_at_ms,
            ends_at_ms: campaign.ends_at_ms,
            countdown_ms,
            theme: campaign.theme.clone(),
            accent: campaign.accent.clone(),
            gradient: campaign.gradient.clone(),
            banner_art: campaign.banner_art.clone(),
            category: primary_category,
            collection: campaign.collection.clone(),
            categories: campaign.categories.clone(),
            collections: campaign.collections.clone(),
            stock_total,
            stock_left,
            featured_skus: campaign.featured_skus.clone(),
            items,
            boom_kinds: campaign.boom_kinds.clone(),
        })
    }

    /// Returns active hero campaign views sorted by discount then id.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    pub fn vault_active_campaign_views(
        &self,
        owner_id: Option<&str>,
    ) -> Result<Vec<PromoCampaignView>, WorldError> {
        let now = self.world_time_ms;
        let mut views = Vec::new();
        for campaign in &self.vault.promo_campaigns {
            if self.vault_campaign_state(campaign, now) == "active" {
                views.push(self.vault_campaign_view(campaign, owner_id)?);
            }
        }
        views.sort_by(|a, b| {
            b.discount_bps
                .actual_bps
                .cmp(&a.discount_bps.actual_bps)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(views)
    }

    /// Returns upcoming hero campaign views ordered by start time then id.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    pub fn vault_upcoming_campaign_views(
        &self,
        owner_id: Option<&str>,
    ) -> Result<Vec<PromoCampaignView>, WorldError> {
        let now = self.world_time_ms;
        let mut views = Vec::new();
        for campaign in &self.vault.promo_campaigns {
            if self.vault_campaign_state(campaign, now) == "upcoming" {
                views.push(self.vault_campaign_view(campaign, owner_id)?);
            }
        }
        views.sort_by(|a, b| {
            a.starts_at_ms
                .cmp(&b.starts_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(views)
    }

    /// Returns all campaign views (active, upcoming, then ended) optionally
    /// including ended history.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    pub fn vault_campaign_views(
        &self,
        include_ended: bool,
        owner_id: Option<&str>,
    ) -> Result<Vec<PromoCampaignView>, WorldError> {
        let now = self.world_time_ms;
        let mut campaigns: Vec<&PromoCampaign> = self
            .vault
            .promo_campaigns
            .iter()
            .filter(|campaign| include_ended || self.vault_campaign_state(campaign, now) != "ended")
            .collect();
        campaigns.sort_by(|a, b| {
            let rank = |c: &PromoCampaign| match self.vault_campaign_state(c, now) {
                "active" => 0,
                "upcoming" => 1,
                _ => 2,
            };
            rank(a)
                .cmp(&rank(b))
                .then_with(|| a.starts_at_ms.cmp(&b.starts_at_ms))
                .then_with(|| a.id.cmp(&b.id))
        });
        let mut views = Vec::with_capacity(campaigns.len());
        for campaign in campaigns {
            views.push(self.vault_campaign_view(campaign, owner_id)?);
        }
        Ok(views)
    }

    /// Shell ticker summary of campaign/promo/boom state.
    #[must_use]
    pub fn vault_campaign_summary(&self) -> CampaignSummaryView {
        let now = self.world_time_ms;
        let mut active = 0usize;
        let mut upcoming = 0usize;
        let mut headline: Option<(PromoCampaignView, CampaignHeadlineView)> = None;
        for campaign in &self.vault.promo_campaigns {
            match self.vault_campaign_state(campaign, now) {
                "active" => {
                    active += 1;
                    if let Ok(view) = self.vault_campaign_view(campaign, None) {
                        let candidate = CampaignHeadlineView {
                            id: view.id.clone(),
                            kind: view.kind.clone(),
                            title: view.title.clone(),
                            badge: view.badge.clone(),
                            theme: view.theme.clone(),
                            accent: view.accent.clone(),
                            discount_bps: view.discount_bps.actual_bps,
                            ends_at_ms: view.ends_at_ms,
                            countdown_ms: view.countdown_ms,
                        };
                        let better = headline.as_ref().is_none_or(|(current, _)| {
                            candidate
                                .discount_bps
                                .cmp(&current.discount_bps.actual_bps)
                                .then_with(|| candidate.id.cmp(&current.id))
                                .is_gt()
                        });
                        if better {
                            headline = Some((view, candidate));
                        }
                    }
                }
                "upcoming" => upcoming += 1,
                _ => {}
            }
        }
        CampaignSummaryView {
            active_campaigns: active,
            upcoming_campaigns: upcoming,
            active_promos: self
                .vault
                .promos
                .iter()
                .filter(|promo| promo.is_active(now))
                .count(),
            active_boom_kinds: self
                .world_events
                .active_booms
                .iter()
                .filter(|boom| now >= boom.started_at_ms && now < boom.ends_at_ms)
                .map(|boom| boom.kind.clone())
                .collect(),
            headline: headline.map(|(_, headline)| headline),
        }
    }

    /// Builds CS.MONEY-style deals rows/carousels from real discounted stock.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    #[allow(clippy::too_many_lines)]
    pub fn vault_deal_sections(
        &self,
        owner_id: Option<&str>,
        limit: usize,
    ) -> Result<Vec<DealSectionView>, WorldError> {
        let limit = limit.clamp(1, 20);
        let now = self.world_time_ms;
        let mut sections = Vec::new();
        for campaign in self.vault_active_campaign_views(owner_id)? {
            let mut items: Vec<CampaignItemView> = campaign
                .items
                .iter()
                .filter(|item| {
                    item.stock_units > 0 && item.sale_price_cents < item.reference_price_cents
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
        // Generic rows built from every SKU with a real discount vs reference.
        let mut real_deals = Vec::new();
        for sku in self.catalog.skus.keys() {
            let Ok(quote) = sku_quote(self, sku, owner_id) else {
                continue;
            };
            let Ok(market_quote) = self.quote(sku, owner_id) else {
                continue;
            };
            if self.vault_stock_units(sku) == 0 {
                continue;
            }
            let reference = market_quote.reference_price_cents.max(1);
            if quote.sale_cents >= reference {
                continue;
            }
            let Some(item) = self.campaign_item_view(None, sku, owner_id)? else {
                continue;
            };
            if item.discount_bps > 0 && item.sale_price_cents < item.reference_price_cents {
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
                    link: format!("/vault?promo_only=true&sort={sort}"),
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
        let mut best = real_deals
            .iter()
            .filter(|i| i.promo_id.is_some())
            .cloned()
            .collect::<Vec<_>>();
        if best.len() < 4 {
            best.clone_from(&real_deals);
        }
        sections.push(row(
            "best_deals",
            "Best Deals",
            "Deepest real discounts in the Vault right now.",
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
        let knives = real_deals
            .iter()
            .filter(|i| matches!(i.category.as_str(), "knives" | "gloves"))
            .cloned()
            .collect();
        sections.push(row(
            "knives_gloves",
            "Knives & Gloves",
            "High-tier plays at real markdowns.",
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
            .filter(|i| i.category == "stickers")
            .cloned()
            .collect();
        sections.push(row(
            "stickers",
            "Sticker Deals",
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
        let under_five = real_deals
            .iter()
            .filter(|i| i.sale_price_cents <= 500)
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
        let _ = now;
        Ok(sections)
    }
}
