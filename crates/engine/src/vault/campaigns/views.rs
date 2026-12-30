//! Read models for hero campaigns and shell summaries, evaluable at an
//! explicit (possibly projected idle) world time without mutating state.

use crate::error::WorldError;
use crate::valuation::mul_div_sat;
use crate::vault::pricing::{round_bps, sku_normal_sale_from_reference};
use crate::vault::state::{Promo, PromoCampaign};
use crate::world::World;

use super::types::{
    CampaignCtaView, CampaignDiscountView, CampaignFilterView, CampaignHeadlineView,
    CampaignItemView, CampaignSummaryView, PromoCampaignView,
};

impl World {
    /// Sums `(stock_total, stock_left)` across the real promos of a campaign.
    #[must_use]
    pub fn vault_campaign_stock(&self, campaign: &PromoCampaign) -> (u64, u64) {
        let mut total = 0u64;
        let mut left = 0u64;
        for promo in self.vault.promos.iter().filter(|promo| {
            promo.campaign_id.as_deref() == Some(campaign.id.as_str())
                && self.is_sku_promo_eligible(&promo.sku)
        }) {
            total = total.saturating_add(promo.qty_limit);
            left = left.saturating_add(promo.remaining());
        }
        (total, left)
    }

    /// Sums effective purchasable promo units across campaign promos active
    /// at `now_ms` (`min(purchasable stock, remaining)` per promo).
    #[must_use]
    pub fn vault_campaign_available_units(&self, campaign: &PromoCampaign, now_ms: i64) -> u64 {
        self.vault
            .promos
            .iter()
            .filter(|promo| {
                promo.campaign_id.as_deref() == Some(campaign.id.as_str())
                    && self.is_sku_promo_eligible(&promo.sku)
                    && promo.is_active(now_ms)
            })
            .map(|promo| {
                self.vault_purchasable_stock_units_at(&promo.sku, now_ms)
                    .min(promo.remaining())
            })
            .fold(0u64, u64::saturating_add)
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

    pub(super) fn campaign_promo(&self, campaign_id: &str, sku: &str) -> Option<&Promo> {
        self.vault
            .promos
            .iter()
            .filter(|promo| {
                promo.campaign_id.as_deref() == Some(campaign_id)
                    && promo.sku == sku
                    && self.is_sku_promo_eligible(&promo.sku)
            })
            .max_by(|a, b| {
                a.start_at_ms
                    .cmp(&b.start_at_ms)
                    .then_with(|| a.id.cmp(&b.id))
            })
    }

    pub(super) fn campaign_item_from_quote(
        &self,
        sku: &str,
        reference_price_cents: i64,
        fvm_cents: i64,
        normal_sale: i64,
        promo: Option<&Promo>,
        now_ms: i64,
    ) -> CampaignItemView {
        let Some(meta) = self.catalog.sku(sku) else {
            return CampaignItemView {
                sku: sku.to_string(),
                ..CampaignItemView::default()
            };
        };
        let active_promo = promo.filter(|promo| {
            promo.is_active(now_ms)
                && promo.remaining() > 0
                && self.is_sku_promo_eligible(sku)
                && self.is_sku_retail_sellable(sku)
        });
        let reference = reference_price_cents.max(1);
        let min_sale = self.rules.vault.pricing.min_sale_cents.max(1);
        let sale_price = match active_promo {
            Some(promo) => {
                let bps = 10_000i64.saturating_sub(i64::try_from(promo.discount_bps).unwrap_or(0));
                round_bps(reference, bps.max(1))
                    .max(min_sale)
                    .max(self.container_sale_floor_cents(sku).unwrap_or(0))
            }
            None => normal_sale,
        };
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
        let promo_available_units = active_promo.map_or(0, |promo| {
            self.vault_purchasable_stock_units_at(sku, now_ms)
                .min(promo.remaining())
        });
        CampaignItemView {
            sku: sku.to_string(),
            base_id: meta.base_id.clone(),
            name,
            base_name,
            image: meta.image.clone(),
            category: meta.category.clone(),
            rarity: meta.rarity.clone(),
            collection: meta.collection.clone(),
            stackable: meta.stackable,
            reference_price_cents,
            fvm_cents,
            price_cents: normal_sale,
            sale_price_cents: sale_price,
            discount_bps,
            promo_id: active_promo.map(|promo| promo.id.clone()),
            promo_discount_bps: active_promo.map(|promo| promo.discount_bps),
            stock_units: self.vault_stock_units(sku),
            promo_remaining: active_promo.map_or(0, Promo::remaining),
            promo_available_units,
            promo_qty_limit: active_promo.map_or(0, |promo| promo.qty_limit),
        }
    }

    fn campaign_item_view_at(
        &self,
        campaign_id: &str,
        sku: &str,
        owner_id: Option<&str>,
        now_ms: i64,
    ) -> Result<Option<CampaignItemView>, WorldError> {
        if self.catalog.sku(sku).is_none()
            || !self.is_sku_promo_eligible(sku)
            || !self.is_sku_retail_sellable(sku)
        {
            return Ok(None);
        }
        let promo = self.campaign_promo(campaign_id, sku);
        let market_quote = self.quote(sku, owner_id)?;
        let normal_sale = sku_normal_sale_from_reference(
            self,
            sku,
            owner_id,
            market_quote.reference_price_cents,
        )?;
        Ok(Some(self.campaign_item_from_quote(
            sku,
            market_quote.reference_price_cents,
            market_quote.fvm_cents,
            normal_sale,
            promo,
            now_ms,
        )))
    }

    /// Builds one public campaign view evaluated at `now_ms`.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    #[allow(clippy::too_many_lines)]
    pub fn vault_campaign_view_at(
        &self,
        campaign: &PromoCampaign,
        owner_id: Option<&str>,
        now_ms: i64,
    ) -> Result<PromoCampaignView, WorldError> {
        let state = self.vault_campaign_state(campaign, now_ms);
        let (stock_total, stock_left) = self.vault_campaign_stock(campaign);
        let promo_available_units = self.vault_campaign_available_units(campaign, now_ms);
        let mut items = Vec::new();
        let mut visible_skus = Vec::new();
        let mut actual = 0u64;
        for sku in &campaign.featured_skus {
            if let Some(item) = self.campaign_item_view_at(&campaign.id, sku, owner_id, now_ms)? {
                actual = actual.max(item.promo_discount_bps.unwrap_or(0));
                visible_skus.push(sku.clone());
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
            campaign.ends_at_ms.saturating_sub(now_ms).max(0)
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
            promo_available_units,
            featured_skus: visible_skus,
            items,
            boom_kinds: campaign.boom_kinds.clone(),
        })
    }

    /// Builds one public campaign view at the stored world time.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    pub fn vault_campaign_view(
        &self,
        campaign: &PromoCampaign,
        owner_id: Option<&str>,
    ) -> Result<PromoCampaignView, WorldError> {
        self.vault_campaign_view_at(campaign, owner_id, self.world_time_ms)
    }

    /// Returns active hero campaign views evaluated at `now_ms`.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    pub fn vault_active_campaign_views_at(
        &self,
        owner_id: Option<&str>,
        now_ms: i64,
    ) -> Result<Vec<PromoCampaignView>, WorldError> {
        let mut views = Vec::new();
        for campaign in &self.vault.promo_campaigns {
            if self.vault_campaign_state(campaign, now_ms) == "active" {
                views.push(self.vault_campaign_view_at(campaign, owner_id, now_ms)?);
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

    /// Returns active hero campaign views at the stored world time.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    pub fn vault_active_campaign_views(
        &self,
        owner_id: Option<&str>,
    ) -> Result<Vec<PromoCampaignView>, WorldError> {
        self.vault_active_campaign_views_at(owner_id, self.world_time_ms)
    }

    /// Returns upcoming hero campaign views evaluated at `now_ms`.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    pub fn vault_upcoming_campaign_views_at(
        &self,
        owner_id: Option<&str>,
        now_ms: i64,
    ) -> Result<Vec<PromoCampaignView>, WorldError> {
        let mut views = Vec::new();
        for campaign in &self.vault.promo_campaigns {
            if self.vault_campaign_state(campaign, now_ms) == "upcoming" {
                views.push(self.vault_campaign_view_at(campaign, owner_id, now_ms)?);
            }
        }
        views.sort_by(|a, b| {
            a.starts_at_ms
                .cmp(&b.starts_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(views)
    }

    /// Returns upcoming hero campaign views at the stored world time.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    pub fn vault_upcoming_campaign_views(
        &self,
        owner_id: Option<&str>,
    ) -> Result<Vec<PromoCampaignView>, WorldError> {
        self.vault_upcoming_campaign_views_at(owner_id, self.world_time_ms)
    }

    /// Returns all campaign views evaluated at `now_ms`.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    pub fn vault_campaign_views_at(
        &self,
        include_ended: bool,
        owner_id: Option<&str>,
        now_ms: i64,
    ) -> Result<Vec<PromoCampaignView>, WorldError> {
        let mut campaigns: Vec<&PromoCampaign> = self
            .vault
            .promo_campaigns
            .iter()
            .filter(|campaign| {
                include_ended || self.vault_campaign_state(campaign, now_ms) != "ended"
            })
            .collect();
        campaigns.sort_by(|a, b| {
            let rank = |c: &PromoCampaign| match self.vault_campaign_state(c, now_ms) {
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
            views.push(self.vault_campaign_view_at(campaign, owner_id, now_ms)?);
        }
        Ok(views)
    }

    /// Returns all campaign views (active, upcoming, then ended) at stored time.
    ///
    /// # Errors
    ///
    /// Returns pricing errors for malformed world catalog state.
    pub fn vault_campaign_views(
        &self,
        include_ended: bool,
        owner_id: Option<&str>,
    ) -> Result<Vec<PromoCampaignView>, WorldError> {
        self.vault_campaign_views_at(include_ended, owner_id, self.world_time_ms)
    }

    /// Shell ticker summary evaluated at `now_ms`.
    #[must_use]
    pub fn vault_campaign_summary_at(&self, now_ms: i64) -> CampaignSummaryView {
        let mut active = 0usize;
        let mut upcoming = 0usize;
        let mut headline: Option<CampaignHeadlineView> = None;
        for campaign in &self.vault.promo_campaigns {
            match self.vault_campaign_state(campaign, now_ms) {
                "active" => {
                    active += 1;
                    if let Ok(view) = self.vault_campaign_view_at(campaign, None, now_ms) {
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
                        let better = headline.as_ref().is_none_or(|current| {
                            candidate
                                .discount_bps
                                .cmp(&current.discount_bps)
                                .then_with(|| candidate.id.cmp(&current.id))
                                .is_gt()
                        });
                        if better {
                            headline = Some(candidate);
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
                .filter(|promo| promo.is_active(now_ms) && self.is_sku_promo_eligible(&promo.sku))
                .count(),
            active_boom_kinds: self.active_boom_kinds_at(now_ms),
            headline,
        }
    }

    /// Shell ticker summary at the stored world time.
    #[must_use]
    pub fn vault_campaign_summary(&self) -> CampaignSummaryView {
        self.vault_campaign_summary_at(self.world_time_ms)
    }
}
