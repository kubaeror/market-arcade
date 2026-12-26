//! OTC block-trade desks: Liquidity Desk (Mara, Market Balance) and Whale
//! Desk (Viktor, Vault Balance). Trust-gated negotiated blocks around mid with
//! public `OTC` tape prints and finite desk books.

use domain::enums::{ContactId, TradePlatform, Wallet};
use domain::format_usd_cents;
use serde::{Deserialize, Serialize};

use super::state::OtcTradeRecord;
use crate::error::WorldError;
use crate::venues::contact_actor;

mod execute;

/// Liquidity Desk key.
pub const DESK_LIQUIDITY: &str = "liquidity";
/// Whale Desk key.
pub const DESK_WHALE: &str = "whale";

/// Resolved OTC desk configuration for a profile.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtcDeskInfo {
    /// Desk key.
    pub desk: String,
    /// Display name.
    pub name: String,
    /// Desk contact id.
    pub contact: String,
    /// Desk actor / tape id.
    pub actor_id: String,
    /// Settlement wallet key (`market` or `vault`).
    pub wallet: String,
    /// Perk name gating the desk.
    pub perk: String,
    /// Whether the contact is unlocked for the viewer.
    pub unlocked: bool,
    /// Current contact trust level.
    pub trust_level: u8,
    /// Required trust level.
    pub required_trust: u8,
    /// Commission in bps at current trust (0 when locked/unknown).
    pub commission_bps: i64,
    /// Minimum ticket notional in cents.
    pub min_ticket_cents: i64,
    /// Maximum ticket notional in cents.
    pub max_ticket_cents: i64,
    /// Desk wallet balance.
    pub desk_balance_cents: i64,
}

/// OTC quote request.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtcQuoteRequest {
    /// `liquidity` or `whale`.
    #[serde(default)]
    pub desk: String,
    /// Profile side: `buy` or `sell`.
    #[serde(default)]
    pub side: String,
    /// SKU id.
    #[serde(default)]
    pub sku: String,
    /// Units.
    #[serde(default)]
    pub qty: u64,
    /// Negotiated unit price (optional; defaults to the desk quote).
    #[serde(default)]
    pub unit_price_cents: Option<i64>,
}

/// OTC quote / preview response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtcQuote {
    /// Desk info.
    pub desk: OtcDeskInfo,
    /// Profile side (`buy` or `sell`).
    pub side: String,
    /// SKU.
    pub sku: String,
    /// Units.
    pub qty: u64,
    /// Mid price (book mid or FVM) in cents.
    pub mid_price_cents: i64,
    /// Desk quoted unit price in cents.
    pub quote_price_cents: i64,
    /// Minimum acceptable negotiated price in cents.
    pub min_unit_price_cents: i64,
    /// Maximum acceptable negotiated price in cents.
    pub max_unit_price_cents: i64,
    /// Effective unit price in cents.
    pub unit_price_cents: i64,
    /// Gross notional in cents.
    pub gross_cents: i64,
    /// Commission bps.
    pub fee_bps: i64,
    /// Commission cents.
    pub fee_cents: i64,
    /// Profile wallet balance.
    pub wallet_balance_cents: i64,
    /// Cash required from the profile when buying (`gross + fee`).
    pub buy_debit_cents: i64,
    /// Net cash credited to the profile when selling (`gross - fee`).
    pub sell_credit_cents: i64,
    /// Desk available inventory units for the SKU.
    pub desk_available_qty: u64,
    /// Profile available inventory units for the SKU.
    pub profile_available_qty: u64,
    /// Whether the trade can execute as-is.
    pub executable: bool,
    /// Human-readable validation reason when not executable.
    #[serde(default)]
    pub reason: Option<String>,
}

/// OTC execution result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtcExecution {
    /// Trade record.
    pub trade: OtcTradeRecord,
    /// Realized P&L for profile sells (`net proceeds − cost basis`).
    pub realized_pnl_cents: i64,
    /// Profile wallet balance after settlement.
    pub balance_after_cents: i64,
    /// Desk wallet balance after settlement.
    pub desk_balance_after_cents: i64,
    /// Received instance ids when buying unique items.
    #[serde(default)]
    pub received_instance_ids: Vec<String>,
    /// Human-readable message.
    pub message: String,
}

struct ResolvedDesk {
    info: OtcDeskInfo,
    contact: ContactId,
    perk: &'static str,
    wallet: Wallet,
}

fn resolve_desk(
    world: &crate::world::World,
    profile_id: &str,
    desk_key: &str,
) -> Result<ResolvedDesk, WorldError> {
    let (contact, actor_name, name, perk, wallet) =
        match desk_key.trim().to_ascii_lowercase().as_str() {
            DESK_LIQUIDITY | "liquidity_desk" | "mara" => (
                ContactId::MaraVoss,
                contact_actor(ContactId::MaraVoss),
                "Liquidity Desk".to_string(),
                "Liquidity Desk",
                Wallet::Market,
            ),
            DESK_WHALE | "whale_desk" | "viktor" => (
                ContactId::ViktorOrlov,
                contact_actor(ContactId::ViktorOrlov),
                "Whale Desk".to_string(),
                "Whale Desk",
                Wallet::Vault,
            ),
            other => return Err(WorldError::OtcDeskNotFound(other.to_string())),
        };
    let actor_mode = world.profile(profile_id).is_none();
    if actor_mode && !world.venue_accounts.accounts.contains_key(profile_id) {
        return Err(WorldError::ProfileNotFound);
    }
    let fee_range = &world.rules.fees.otc_commission_range_bps;
    let min_bps = i64::try_from(fee_range.first().copied().unwrap_or(100)).unwrap_or(100);
    let max_bps = i64::try_from(fee_range.last().copied().unwrap_or(500)).unwrap_or(500);
    let fallback_bps = i64::midpoint(min_bps, max_bps);
    let default_min = if contact == ContactId::MaraVoss {
        20_000
    } else {
        50_000
    };
    let (trust_level, unlocked, required_trust, commission_bps, min_ticket_cents) = if actor_mode {
        // Bots share the same finite desk books and negotiated band under a
        // deterministic synthetic L4 desk relationship.
        (
            4,
            true,
            3,
            fallback_bps.clamp(min_bps, max_bps),
            default_min,
        )
    } else {
        let (trust_level, unlocked) = world.contact_level(profile_id, contact);
        let required_trust = world.contact_service_requirement(contact, perk);
        let commission_bps = world
            .contact_perk_param(contact, trust_level, "commission_bps")
            .unwrap_or(fallback_bps)
            .clamp(min_bps, max_bps);
        let min_ticket_cents = world
            .contact_perk_param(contact, trust_level, "min_volume_cents")
            .unwrap_or(default_min)
            .max(1);
        (
            trust_level,
            unlocked,
            required_trust,
            commission_bps,
            min_ticket_cents,
        )
    };
    let max_ticket_cents = min_ticket_cents.saturating_mul(100);
    let desk_balance_cents = world.venue_balance(&actor_name, wallet);
    let info = OtcDeskInfo {
        desk: if contact == ContactId::MaraVoss {
            DESK_LIQUIDITY.to_string()
        } else {
            DESK_WHALE.to_string()
        },
        name,
        contact: contact.as_str().to_string(),
        actor_id: actor_name,
        wallet: wallet.as_str().to_string(),
        perk: perk.to_string(),
        unlocked,
        trust_level,
        required_trust,
        commission_bps: if unlocked && trust_level >= required_trust {
            commission_bps
        } else {
            0
        },
        min_ticket_cents,
        max_ticket_cents,
        desk_balance_cents,
    };
    Ok(ResolvedDesk {
        info,
        contact,
        perk,
        wallet,
    })
}

fn available_instances(world: &crate::world::World, owner_id: &str, sku: &str) -> Vec<String> {
    let now = world.world_time_ms;
    let mut ids: Vec<String> = if let Some(by_sku) = world
        .inventory
        .owner_index
        .as_ref()
        .and_then(|index| index.instances.get(owner_id))
    {
        by_sku.get(sku).map_or_else(Vec::new, |ids| {
            ids.iter()
                .filter_map(|id| world.inventory.instances.get(id))
                .filter(|instance| {
                    !instance.is_escrowed()
                        && !instance.is_locked_for(now, TradePlatform::NonMarket)
                })
                .map(|instance| instance.id.clone())
                .collect()
        })
    } else {
        world
            .inventory
            .instances
            .values()
            .filter(|instance| {
                instance.owner_id == owner_id
                    && instance.sku == sku
                    && !instance.is_escrowed()
                    && !instance.is_locked_for(now, TradePlatform::NonMarket)
            })
            .map(|instance| instance.id.clone())
            .collect()
    };
    ids.sort();
    ids
}

fn unit_available(world: &crate::world::World, owner_id: &str, sku: &str, stackable: bool) -> u64 {
    if stackable {
        world.available_units_for(TradePlatform::NonMarket, owner_id, sku, true)
    } else {
        u64::try_from(available_instances(world, owner_id, sku).len()).unwrap_or(u64::MAX)
    }
}

fn spread_bps(desk: &str, qty: u64) -> i64 {
    let base = if desk == DESK_WHALE { 75 } else { 50 };
    let size = i64::try_from(qty)
        .unwrap_or(i64::MAX)
        .saturating_mul(10)
        .clamp(0, 200);
    base + size
}

impl crate::world::World {
    /// Desk descriptors for a viewer.
    ///
    /// # Errors
    ///
    /// Returns structured desk errors.
    #[must_use]
    pub fn otc_desks(&self, profile_id: Option<&str>) -> Vec<OtcDeskInfo> {
        let mut desks = Vec::new();
        for key in [DESK_LIQUIDITY, DESK_WHALE] {
            if let Some(profile_id) = profile_id {
                if let Ok(resolved) = resolve_desk(self, profile_id, key) {
                    desks.push(resolved.info);
                }
            } else {
                let contact = if key == DESK_LIQUIDITY {
                    ContactId::MaraVoss
                } else {
                    ContactId::ViktorOrlov
                };
                let actor = contact_actor(contact);
                let wallet = if key == DESK_LIQUIDITY {
                    Wallet::Market
                } else {
                    Wallet::Vault
                };
                let perk = if key == DESK_LIQUIDITY {
                    "Liquidity Desk"
                } else {
                    "Whale Desk"
                };
                let range = &self.rules.fees.otc_commission_range_bps;
                let min_bps = i64::try_from(range.first().copied().unwrap_or(100)).unwrap_or(100);
                let max_bps = i64::try_from(range.last().copied().unwrap_or(500)).unwrap_or(500);
                let fallback = i64::midpoint(min_bps, max_bps);
                let required_trust = self.contact_service_requirement(contact, perk);
                let min_ticket_cents = if key == DESK_LIQUIDITY {
                    20_000
                } else {
                    50_000
                };
                desks.push(OtcDeskInfo {
                    desk: key.to_string(),
                    name: if key == DESK_LIQUIDITY {
                        "Liquidity Desk".to_string()
                    } else {
                        "Whale Desk".to_string()
                    },
                    contact: contact.as_str().to_string(),
                    actor_id: actor.clone(),
                    wallet: wallet.as_str().to_string(),
                    perk: perk.to_string(),
                    unlocked: false,
                    trust_level: 0,
                    required_trust,
                    commission_bps: fallback.clamp(min_bps, max_bps),
                    min_ticket_cents,
                    max_ticket_cents: min_ticket_cents * 100,
                    desk_balance_cents: self.venue_balance(&actor, wallet),
                });
            }
        }
        desks
    }

    #[allow(clippy::too_many_lines)]
    fn compute_otc_quote(
        &self,
        profile_id: &str,
        request: &OtcQuoteRequest,
    ) -> Result<(ResolvedDesk, OtcQuote), WorldError> {
        let resolved = resolve_desk(self, profile_id, &request.desk)?;
        if self.profile(profile_id).is_some() {
            if !resolved.info.unlocked {
                return Err(WorldError::ContactLocked {
                    contact: resolved.contact.as_str().to_string(),
                });
            }
            self.require_contact_service(profile_id, resolved.contact, resolved.perk)?;
        }
        let side = request.side.trim().to_ascii_lowercase();
        if side != "buy" && side != "sell" {
            return Err(WorldError::InvalidSide(request.side.clone()));
        }
        let Some(meta) = self.catalog.sku(&request.sku) else {
            return Err(WorldError::InvalidSku(request.sku.clone()));
        };
        self.ensure_sku_tradable(&request.sku)?;
        if request.qty == 0 {
            return Err(WorldError::InvalidQty(
                "quantity must be positive".to_string(),
            ));
        }
        if request.qty > self.rules.max_order_units {
            return Err(WorldError::OtcLimit(format!(
                "quantity exceeds max order units {}",
                self.rules.max_order_units
            )));
        }
        let seed_price = self
            .market
            .seeds
            .get(&request.sku)
            .map_or(1, |seed| seed.seed_price_cents.max(1));
        let (best_bid, best_ask) = crate::valuation::top_of_book(&self.market, &request.sku, None);
        let mid = match (best_bid, best_ask) {
            (Some((bid, _)), Some((ask, _))) => {
                crate::valuation::mul_div_sat(bid.saturating_add(ask), 1, 2).max(1)
            }
            (Some((bid, _)), None) => bid.max(1),
            (None, Some((ask, _))) => ask.max(1),
            (None, None) => self.sku_fvm_cents(&request.sku).max(seed_price),
        };
        let spread = spread_bps(&resolved.info.desk, request.qty);
        let quote_base = if side == "buy" {
            crate::valuation::mul_div_sat(mid, 10_000 + spread, 10_000).max(1)
        } else {
            crate::valuation::mul_div_sat(mid, 10_000 - spread, 10_000).max(1)
        };
        let mut quote_price = quote_base;
        // When the profile sells to the desk, the desk is the final buyer:
        // cap its bid at the shared promo-aware bot max buy price (active promo
        // sale or post-promo cooling ramp) plus the permanent A-1 promo
        // purchase cost-basis guard.
        let promo_basis_cap = if side == "sell" {
            if meta.stackable {
                self.promo_purchase_sale_unit_cap(profile_id, &request.sku, request.qty)
            } else {
                // Match execution selection exactly: OTC unique sells pick the
                // lowest instance ids, so the guard must consider those ids
                // rather than plan_sell's non-promo-first ordering.
                let selected: Vec<String> = available_instances(self, profile_id, &request.sku)
                    .into_iter()
                    .take(usize::try_from(request.qty).unwrap_or(usize::MAX))
                    .collect();
                self.promo_purchase_unit_cap_for_instances(&selected)
            }
        } else {
            None
        };
        if side == "sell" {
            quote_price = self
                .promo_aware_max_buy_price(&request.sku, quote_price)
                .max(1);
            if let Some(cap) = promo_basis_cap {
                quote_price = quote_price.min(cap);
            }
        }
        let band = 500i64;
        let min_unit = crate::valuation::mul_div_sat(quote_price, 10_000 - band, 10_000).max(1);
        let band_max =
            crate::valuation::mul_div_sat(quote_base, 10_000 + band, 10_000).max(min_unit);
        // A negotiated sell price must never exceed the promo-aware desk bid
        // (or the permanent promo-purchase basis guard) either, otherwise the
        // +5% negotiation band lets promo stock bypass the cap enforced on
        // `quote_price`. Compute the normal band edge from the uncapped quote
        // and apply the promo-aware ramp once so cooling keeps a proportional
        // slice of the band headroom instead of double-ramping an already
        // cooled quote.
        let max_unit = if side == "sell" {
            let capped = self
                .promo_aware_max_buy_price(&request.sku, band_max)
                .max(quote_price);
            let capped = promo_basis_cap.map_or(capped, |cap| capped.min(cap));
            capped.max(min_unit)
        } else {
            band_max
        };
        let unit_price = request.unit_price_cents.unwrap_or(quote_price);
        if unit_price <= 0 {
            return Err(WorldError::InvalidPrice(
                "unit price must be positive".to_string(),
            ));
        }
        let gross = unit_price
            .checked_mul(i64::try_from(request.qty).unwrap_or(i64::MAX))
            .ok_or_else(|| WorldError::InvalidAmount("OTC notional overflow".to_string()))?;
        let fee_bps = resolved.info.commission_bps;
        let fee_cents = crate::valuation::mul_div_sat(gross, fee_bps, 10_000).max(0);
        let wallet = resolved.wallet;
        let wallet_balance = self.venue_balance(profile_id, wallet);
        let desk_available =
            unit_available(self, &resolved.info.actor_id, &request.sku, meta.stackable);
        let profile_available = unit_available(self, profile_id, &request.sku, meta.stackable);
        let mut reason = None;
        let item_name = self.player_item_name(&request.sku);
        if gross < resolved.info.min_ticket_cents {
            reason = Some(format!(
                "ticket below minimum {}",
                format_usd_cents(resolved.info.min_ticket_cents)
            ));
        } else if gross > resolved.info.max_ticket_cents {
            reason = Some(format!(
                "ticket above maximum {}",
                format_usd_cents(resolved.info.max_ticket_cents)
            ));
        } else if unit_price < min_unit || unit_price > max_unit {
            reason = Some(format!(
                "price outside negotiated band {}..={}",
                format_usd_cents(min_unit),
                format_usd_cents(max_unit)
            ));
        } else if side == "buy" && desk_available < request.qty {
            reason = Some(format!(
                "desk has only {desk_available} units of {item_name} available"
            ));
        } else if side == "sell" && profile_available < request.qty {
            reason = Some(format!(
                "profile has only {profile_available} unlocked units of {item_name}"
            ));
        } else if side == "buy" && wallet_balance < gross.saturating_add(fee_cents) {
            reason = Some("insufficient funds for notional plus commission".to_string());
        } else if side == "sell" && self.venue_balance(&resolved.info.actor_id, wallet) < gross {
            reason = Some("desk liquidity is temporarily insufficient".to_string());
        }
        let quote = OtcQuote {
            desk: resolved.info.clone(),
            side: side.clone(),
            sku: request.sku.clone(),
            qty: request.qty,
            mid_price_cents: mid,
            quote_price_cents: quote_price,
            min_unit_price_cents: min_unit,
            max_unit_price_cents: max_unit,
            unit_price_cents: unit_price,
            gross_cents: gross,
            fee_bps,
            fee_cents,
            wallet_balance_cents: wallet_balance,
            buy_debit_cents: gross.saturating_add(fee_cents),
            sell_credit_cents: gross.saturating_sub(fee_cents),
            desk_available_qty: desk_available,
            profile_available_qty: profile_available,
            executable: reason.is_none(),
            reason,
        };
        Ok((resolved, quote))
    }

    /// Quotes an OTC block trade around mid with trust-based fee and limits.
    ///
    /// # Errors
    ///
    /// Returns structured contact/desk/limit errors.
    pub fn quote_otc(
        &self,
        profile_id: &str,
        request: &OtcQuoteRequest,
    ) -> Result<OtcQuote, WorldError> {
        Ok(self.compute_otc_quote(profile_id, request)?.1)
    }
}
