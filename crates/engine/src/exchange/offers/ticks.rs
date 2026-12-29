//! Deterministic Exchange offer tick hooks: autonomous incoming offers and
//! expiry/desk recapitalization.

use super::super::partners::{list_partners, partner_stack_offer_values};
use super::super::state::{ExchangeOfferRequest, OfferInitiator, OfferStatus};
use crate::progression::time::day_index;
use crate::util::fnv1a;
use crate::venues::{StackLine, TRADE_DESK_PARTNER_ID};
use domain::Wallet;
use domain::rng::StreamRng;

impl crate::world::World {
    /// Deterministic autonomous incoming-offer hook: once per game day at
    /// midday, a bounded set of non-retired profiles with Vault balance and no
    /// recent incoming offer receives one valid partner offer (partner gives a
    /// stack, profile pays the Vault top-up). Bounded to one per profile/day,
    /// at most 8 offers per tick and idempotent per tick index; the profile
    /// scan starts at a day-rotated offset so all profiles are served fairly
    /// over time. Safe on catch-up and legacy hydration.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn autonomous_incoming_offers_tick(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if tick_index % 288 != 144
            || self.exchange.last_incoming_offer_tick_index == Some(tick_index)
        {
            return;
        }
        self.exchange.last_incoming_offer_tick_index = Some(tick_index);
        let now = self.world_time_ms.max(tick_end_ms);
        let day = day_index(now);
        let mut profile_ids: Vec<String> = self
            .profiles
            .iter()
            .filter(|profile| !profile.retired)
            .map(|profile| profile.id.clone())
            .collect();
        profile_ids.sort();
        if profile_ids.is_empty() {
            return;
        }
        let profile_count = u64::try_from(profile_ids.len()).unwrap_or(1).max(1);
        let start = usize::try_from(day.wrapping_mul(8) % profile_count).unwrap_or(0);
        profile_ids.rotate_left(start);
        let mut recent_offer_profiles: std::collections::HashSet<String> = self
            .exchange
            .offers
            .values()
            .filter(|offer| {
                offer.initiator == OfferInitiator::Partner
                    && (offer.status.is_open()
                        || offer.created_at_ms.saturating_add(43_200_000) > now)
            })
            .map(|offer| offer.profile_id.clone())
            .collect();
        let mut created_total = 0usize;
        for profile_id in profile_ids {
            if created_total >= 8 {
                break;
            }
            if recent_offer_profiles.contains(&profile_id) {
                continue;
            }
            let vault_balance = self.venue_balance(&profile_id, Wallet::Vault).max(0);
            if vault_balance < 100 {
                continue;
            }
            let mut partners: Vec<_> = list_partners(self, Some(&profile_id))
                .into_iter()
                .filter(|info| {
                    !info.partner.is_profile()
                        && info.partner.unlocked
                        && info.partner.id != TRADE_DESK_PARTNER_ID
                        && info.inventory_positions > 0
                })
                .collect();
            partners.sort_by(|a, b| a.partner.id.cmp(&b.partner.id));
            if partners.is_empty() {
                continue;
            }
            let salt = day
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(fnv1a(profile_id.as_bytes()));
            let mut rng = StreamRng::derive(self.seed, "exchange_incoming_offer", salt);
            rng.shuffle(&mut partners);
            for info in partners.into_iter().take(4) {
                let mut options: Vec<(i64, String)> =
                    partner_stack_offer_values(self, &info.partner)
                        .into_iter()
                        .map(|(sku, unit_value)| (unit_value, sku))
                        .collect();
                options.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
                let margin = info.partner.model.margin_bps().max(0);
                let commission_bps = self.exchange_commission_bps();
                let chosen = options.into_iter().find_map(|(unit_value, sku)| {
                    let topup =
                        crate::valuation::mul_div_sat(unit_value, 10_000 + margin, 10_000).max(1);
                    let commission =
                        crate::valuation::mul_div_sat(unit_value, commission_bps, 10_000).max(0);
                    (topup.saturating_add(commission) <= vault_balance).then_some((sku, topup))
                });
                let Some((sku, topup)) = chosen else {
                    continue;
                };
                let request = ExchangeOfferRequest {
                    partner_id: info.partner.id.clone(),
                    receive_stacks: vec![StackLine { sku, qty: 1 }],
                    profile_topup_cents: topup,
                    message: "Unsolicited Exchange offer".to_string(),
                    ..ExchangeOfferRequest::default()
                };
                if let Ok(offer) = self.create_incoming_exchange_offer(&profile_id, &request, now)
                    && offer.status.is_open()
                {
                    recent_offer_profiles.insert(profile_id.clone());
                    created_total += 1;
                    break;
                }
            }
        }
    }

    /// Tick hook: expires open Exchange offers past their 12 game-hour window
    /// and recapitalizes the Trade Desk sub-wallet from the House Treasury
    /// when it drops below its operating floor (internal transfer, no money
    /// creation).
    pub(crate) fn expire_exchange_offers(&mut self, tick_end_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.exchange.last_tick_index == Some(tick_index) {
            return;
        }
        self.exchange.last_tick_index = Some(tick_index);
        let now = self.world_time_ms.max(tick_end_ms);
        let mut changed = false;
        let start = self.venue_expiry_cursors.exchange_offers.clone();
        let lower = start
            .as_deref()
            .map_or(std::ops::Bound::Unbounded, std::ops::Bound::Included);
        let mut expired_ids: Vec<String> = Vec::new();
        let mut first_open: Option<String> = None;
        let mut last_seen: Option<&str> = None;
        for (id, offer) in self
            .exchange
            .offers
            .range::<str, _>((lower, std::ops::Bound::Unbounded))
        {
            last_seen = Some(id.as_str());
            if offer.status.is_open() {
                if offer.expires_at_ms <= now {
                    expired_ids.push(id.clone());
                } else if first_open.is_none() {
                    first_open = Some(id.clone());
                }
            }
        }
        self.venue_expiry_cursors.exchange_offers =
            first_open.or_else(|| last_seen.map(str::to_owned));
        for id in expired_ids {
            if let Some(offer) = self.exchange.offers.get_mut(id.as_str()) {
                offer.status = OfferStatus::Expired;
                offer.decline_reason = Some("offer expired".to_string());
                changed = true;
            }
        }
        let target = self.vault.house.treasury.target_cents.max(0);
        let floor = target / 25;
        let treasury = &self.vault.house.treasury;
        if self.vault.house.trade_desk.cash_cents < floor
            && treasury.reserve_cents > treasury.min_operating_cents
        {
            let shortfall = floor - self.vault.house.trade_desk.cash_cents;
            let spare = treasury.reserve_cents - treasury.min_operating_cents;
            let transfer = shortfall.min(spare).max(0);
            if transfer > 0 {
                self.vault.house.treasury.reserve_cents -= transfer;
                self.vault.house.trade_desk.cash_cents += transfer;
                self.vault.house.trade_desk.pnl_cents =
                    self.vault.house.trade_desk.pnl_cents.saturating_sub(0);
                changed = true;
            }
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
    }
}
