//! Bot-initiated participation in Task 7 secondary venues (Exchange, OTC,
//! Quiet Desk, Bundle/Collector/Liquidation lots) and Collector Circle
//! curation. Every action runs through the real engine operations with finite
//! venue accounts, budgets, locks, fees and limits.

use domain::Wallet;
use domain::enums::TradePlatform;

use super::BotFirm;
use crate::exchange::{ExchangeOfferRequest, OtcQuoteRequest, StackLine};
use crate::lots::{CreateAuctionRequest, CreateBundleRequest, Lot, LotKind, LotStatus};
use crate::quiet::QuietIndicationRequest;
use crate::valuation::mul_div_sat;
use crate::world::World;

impl World {
    fn bot_venue_eligible_firms(&self, venue: usize) -> Vec<String> {
        let archetypes: &[&str] = match venue {
            0 => &[
                "flipper",
                "sniper",
                "whale",
                "collector_fund",
                "market_maker",
                "unboxer_alchemist",
            ],
            1 => &["whale", "collector_fund", "market_maker", "flipper"],
            2 => &["whale", "collector_fund"],
            3 => &[
                "flipper",
                "collector_fund",
                "unboxer_alchemist",
                "casual_cohort",
            ],
            4 => &["whale", "collector_fund", "flipper", "sniper"],
            6 => &["collector_fund", "whale", "flipper", "sniper"],
            7 => &["whale", "collector_fund", "sniper", "flipper"],
            _ => &["collector_fund", "whale"],
        };
        self.bots
            .bots
            .values()
            .filter(|bot| bot.is_active() && archetypes.contains(&bot.archetype.as_str()))
            .map(|bot| bot.id.clone())
            .collect()
    }

    fn bot_unlocked_stack(&self, actor_id: &str, sku: Option<&str>) -> Option<(String, u64)> {
        let now = self.world_time_ms;
        let stacks: Vec<&crate::inventory::ItemStack> =
            if let Some(ids) = self.indexed_owned_stack_ids(actor_id) {
                ids.filter_map(|id| self.inventory.stacks.get(id)).collect()
            } else {
                self.inventory
                    .stacks
                    .values()
                    .filter(|stack| stack.owner_id == actor_id)
                    .collect()
            };
        stacks
            .into_iter()
            .filter(|stack| {
                stack.qty > 0
                    && !stack.is_locked_for(now, TradePlatform::NonMarket)
                    && !stack.is_collateral()
                    && self.is_sku_tradable(&stack.sku)
                    && sku.is_none_or(|wanted| stack.sku == wanted)
            })
            .min_by(|a, b| {
                a.sku
                    .cmp(&b.sku)
                    .then_with(|| a.qty.cmp(&b.qty))
                    .then_with(|| a.id.cmp(&b.id))
            })
            .map(|stack| (stack.sku.clone(), stack.qty))
    }

    fn bot_unlocked_instance(&self, actor_id: &str) -> Option<(String, String)> {
        let now = self.world_time_ms;
        let instances: Vec<&crate::inventory::ItemInstance> =
            if let Some(ids) = self.indexed_owned_instance_ids(actor_id) {
                ids.filter_map(|id| self.inventory.instances.get(id))
                    .collect()
            } else {
                self.inventory
                    .instances
                    .values()
                    .filter(|instance| instance.owner_id == actor_id)
                    .collect()
            };
        instances
            .into_iter()
            .filter(|instance| {
                !instance.is_escrowed()
                    && !instance.is_locked_for(now, TradePlatform::NonMarket)
                    && self.is_sku_tradable(&instance.sku)
            })
            .min_by(|a, b| a.sku.cmp(&b.sku).then_with(|| a.id.cmp(&b.id)))
            .map(|instance| (instance.id.clone(), instance.sku.clone()))
    }

    fn bot_curatable_instance(&self, actor_id: &str) -> Option<String> {
        let now = self.world_time_ms;
        let instances: Vec<&crate::inventory::ItemInstance> =
            if let Some(ids) = self.indexed_owned_instance_ids(actor_id) {
                ids.filter_map(|id| self.inventory.instances.get(id))
                    .collect()
            } else {
                self.inventory
                    .instances
                    .values()
                    .filter(|instance| instance.owner_id == actor_id)
                    .collect()
            };
        instances
            .into_iter()
            .filter(|instance| {
                !instance.is_escrowed()
                    && !instance.is_locked_for(now, TradePlatform::NonMarket)
                    && instance.provenance.certificate.is_none()
                    && self.sku_is_provenance_eligible(&instance.sku)
            })
            .min_by(|a, b| a.sku.cmp(&b.sku).then_with(|| a.id.cmp(&b.id)))
            .map(|instance| instance.id.clone())
    }

    fn lot_fvm_total(&self, lot: &Lot) -> i64 {
        lot.items
            .iter()
            .map(|item| {
                let unit = self.venue_unit_fvm_cents(&item.sku, item.instance_id.as_deref());
                if item.kind == "instance" {
                    unit
                } else {
                    unit.saturating_mul(i64::try_from(item.qty).unwrap_or(i64::MAX))
                }
            })
            .fold(0i64, i64::saturating_add)
    }

    /// Promo-aware maximum price a bot may pay for a whole lot at
    /// `multiplier_bps` of each component's FVM. Each item/stack line is
    /// capped through the shared per-SKU helper before summing, so a bundle
    /// of promo-bought items can never fetch more than their promo-aware value.
    pub(crate) fn bot_lot_max_buy_price(&self, lot: &Lot, multiplier_bps: i64) -> i64 {
        let base = mul_div_sat(self.lot_fvm_total(lot), multiplier_bps, 10_000).max(1);
        let mut promo_capped = 0i64;
        let mut any_capped = false;
        for item in &lot.items {
            let unit_fvm = self
                .venue_unit_fvm_cents(&item.sku, item.instance_id.as_deref())
                .max(1);
            let unit_desired = mul_div_sat(unit_fvm, multiplier_bps, 10_000).max(1);
            let mut unit_cap = self.bot_promo_aware_max_buy_price(&item.sku, unit_desired);
            let qty = if item.kind == "instance" {
                1
            } else {
                i64::try_from(item.qty).unwrap_or(i64::MAX)
            };
            if let Some(basis) = self.lot_item_promo_guard_basis(item) {
                let basis_cap = self.promo_purchase_guard_cap(basis) / qty.max(1);
                unit_cap = unit_cap.min(basis_cap);
            }
            if unit_cap < unit_desired {
                any_capped = true;
            }
            promo_capped = promo_capped.saturating_add(unit_cap.saturating_mul(qty));
        }
        if any_capped {
            promo_capped.max(1).min(base)
        } else {
            base
        }
    }

    /// Runs deterministic venue participation for one eligible bot every two
    /// ticks, cycling Exchange, OTC, Quiet, Bundle create/buy, Auction
    /// consign/bid, Liquidation bid and Collector Circle certification.
    pub(crate) fn bot_venue_activity_for_tick(&mut self, tick_index: u64, now_ms: i64) {
        if !tick_index.is_multiple_of(4) {
            return;
        }
        let round = tick_index / 4;
        let venue = usize::try_from(round % 9).unwrap_or(0);
        let eligible = self.bot_venue_eligible_firms(venue);
        if eligible.is_empty() {
            return;
        }
        let pick =
            usize::try_from((round / 9) % u64::try_from(eligible.len()).unwrap_or(1)).unwrap_or(0);
        let Some(firm_id) = eligible.get(pick).cloned() else {
            return;
        };
        let Some(firm) = self.bots.bots.get(&firm_id).cloned() else {
            return;
        };
        if !firm.is_active() {
            return;
        }
        let acted = match venue {
            0 => self.bot_exchange_activity(&firm, round, now_ms),
            1 => self.bot_otc_activity(&firm, round, now_ms),
            2 => self.bot_quiet_activity(&firm, round, now_ms),
            3 => self.bot_bundle_create_activity(&firm, now_ms),
            4 => self.bot_bundle_buy_activity(&firm, now_ms),
            5 => self.bot_auction_consign_activity(&firm, now_ms),
            6 => self.bot_auction_bid_activity(&firm, now_ms),
            7 => self.bot_liquidation_bid_activity(&firm, now_ms),
            _ => self.bot_circle_certify_activity(&firm, now_ms),
        };
        if acted {
            self.bot_note_action(&firm_id, now_ms);
        }
    }
}

mod exchange_otc;
mod quiet_lots;
