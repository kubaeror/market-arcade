//! Deterministic prediction market resolvers reading real world state.

use crate::progression::events::ProgressEvent;
use crate::world::World;
use domain::enums::ObjectiveKind;

use super::state::{PredictionMarket, PredictionMarketStatus, PredictionPosition};

/// Resolution outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Resolution {
    Yes,
    No,
    Void(String),
}

fn market_mid_cents(world: &World, sku: &str) -> Option<i64> {
    let (bid, ask) = crate::valuation::top_of_book(&world.market, sku, None);
    if let (Some((bid_price, _)), Some((ask_price, _))) = (bid, ask) {
        return Some((bid_price.saturating_add(ask_price)) / 2);
    }
    if let Some(state) = world.market.skus.get(sku) {
        if let Some(last) = state.last_price_cents {
            return Some(last);
        }
        return Some(state.fvm_cents);
    }
    world
        .market
        .seeds
        .get(sku)
        .map(|seed| seed.seed_price_cents.max(1))
}

impl World {
    fn resolver_intake_state(&self, market: &PredictionMarket) -> Resolution {
        let Some(category) = &market.params.category else {
            return Resolution::Void("missing category".to_string());
        };
        if !self.vault.skus.is_empty() {
            let state = self
                .vault
                .category_states
                .get(category)
                .copied()
                .unwrap_or_else(|| self.vault_category_state(category));
            let target = market.params.target_state.as_deref().unwrap_or("full");
            if market.observed_yes || state.as_str() == target {
                return Resolution::Yes;
            }
            return Resolution::No;
        }
        Resolution::Void("vault intake unavailable".to_string())
    }

    fn resolver_intake_reopen(market: &PredictionMarket) -> Resolution {
        if market.params.category.is_none() {
            return Resolution::Void("missing category".to_string());
        }
        if market.observed_yes {
            Resolution::Yes
        } else if market.saw_full {
            Resolution::No
        } else {
            // Never hit FULL during the window: the category never had to
            // reopen, so the event resolves NO deterministically.
            Resolution::No
        }
    }

    fn resolver_reference_above(&self, market: &PredictionMarket) -> Resolution {
        let (Some(sku), Some(threshold)) = (&market.params.sku, market.params.threshold_cents)
        else {
            return Resolution::Void("missing sku/threshold".to_string());
        };
        let reference = self
            .market
            .skus
            .get(sku)
            .map(|state| state.reference_price_cents)
            .or_else(|| self.market.seeds.get(sku).map(|seed| seed.seed_price_cents))
            .or_else(|| {
                self.quote(sku, None)
                    .ok()
                    .map(|quote| quote.reference_price_cents)
            });
        let Some(reference) = reference else {
            return Resolution::Void("sku state missing".to_string());
        };
        if reference > threshold {
            Resolution::Yes
        } else {
            Resolution::No
        }
    }

    fn resolver_mid_above(&self, market: &PredictionMarket) -> Resolution {
        let (Some(sku), Some(threshold)) = (&market.params.sku, market.params.threshold_cents)
        else {
            return Resolution::Void("missing sku/threshold".to_string());
        };
        let Some(mid) = market_mid_cents(self, sku) else {
            return Resolution::Void("no mid price".to_string());
        };
        if mid > threshold {
            Resolution::Yes
        } else {
            Resolution::No
        }
    }

    fn resolver_event_resolved(&self, market: &PredictionMarket) -> Resolution {
        let Some(kind) = market.params.event_kind.as_deref() else {
            return Resolution::Void("missing event kind".to_string());
        };
        let active = self
            .world_events
            .events
            .iter()
            .any(|event| event.kind == kind && event.start_at_ms >= market.created_at_ms);
        let scheduled = self
            .current_active_event_kinds(self.world_time_ms)
            .iter()
            .any(|value| value == kind);
        if active || scheduled || market.observed_yes {
            Resolution::Yes
        } else {
            Resolution::No
        }
    }

    fn resolver_league_rank_top(&self, market: &PredictionMarket) -> Resolution {
        let Some(firm_id) = &market.params.rival_firm_id else {
            return Resolution::Void("missing rival".to_string());
        };
        let rank = market.params.rank.unwrap_or(5);
        let week = crate::progression::time::week_index(self.world_time_ms);
        let tables = if let Some(record) = self.leagues.league.weeks.get(&week) {
            record
                .divisions
                .values()
                .flat_map(|division| division.rows.iter())
                .filter(|row| row.participant_type == "bot")
                .map(|row| (row.participant_id.clone(), row.rank))
                .collect::<Vec<_>>()
        } else {
            self.league_current_tables(week, self.world_time_ms)
                .into_iter()
                .flat_map(|table| table.rows)
                .filter(|row| row.participant_type == "bot")
                .map(|row| (row.participant_id.clone(), row.rank))
                .collect::<Vec<_>>()
        };
        if tables.is_empty() {
            return Resolution::Void("league table unavailable".to_string());
        }
        let found = tables
            .iter()
            .find(|(id, _)| id == firm_id)
            .map(|(_, row_rank)| *row_rank <= rank);
        match found {
            Some(true) => Resolution::Yes,
            Some(false) | None => Resolution::No,
        }
    }

    fn resolver_armory_rotation_contains(&self, market: &PredictionMarket) -> Resolution {
        let Some(category) = &market.params.category else {
            return Resolution::Void("missing category".to_string());
        };
        let rotation = crate::progression::armory::current_rotation_index(self);
        let offers = crate::progression::armory::armory_offers(self, rotation);
        if offers.is_empty() {
            return Resolution::Void("armory offers unavailable".to_string());
        }
        if offers
            .iter()
            .any(|offer| offer.category == *category || offer.theme.eq_ignore_ascii_case(category))
        {
            Resolution::Yes
        } else {
            Resolution::No
        }
    }

    fn resolver_profile_upper_half(&self, market: &PredictionMarket) -> Resolution {
        let Some(profile_id) = &market.params.profile_id else {
            return Resolution::Void("missing profile".to_string());
        };
        if self.profile(profile_id).is_none() {
            return Resolution::Void("profile missing".to_string());
        }
        let week = crate::progression::time::week_index(self.world_time_ms);
        let tables = self.league_current_tables(week, self.world_time_ms);
        let mut rank = None;
        let mut total = 0usize;
        for table in tables {
            let active: Vec<_> = table
                .rows
                .iter()
                .filter(|row| row.status == "active")
                .collect();
            if let Some(row) = active.iter().find(|row| row.participant_id == *profile_id) {
                rank = Some(row.rank);
                total = active.len();
                break;
            }
        }
        match rank {
            Some(row_rank) if total > 0 => {
                let cutoff = u32::try_from(total.div_ceil(2)).unwrap_or(0);
                if row_rank <= cutoff {
                    Resolution::Yes
                } else {
                    Resolution::No
                }
            }
            _ => Resolution::No,
        }
    }

    fn resolver_regime_equals(&self, market: &PredictionMarket) -> Resolution {
        let Some(expected) = market.params.regime.as_deref() else {
            return Resolution::Void("missing regime".to_string());
        };
        let actual = self.market_regime_label();
        if actual == expected {
            Resolution::Yes
        } else {
            Resolution::No
        }
    }

    /// Computes the deterministic outcome for `market` at the current world
    /// state (does not mutate).
    #[must_use]
    pub fn resolve_prediction_outcome(&self, market: &PredictionMarket) -> Resolution {
        match market.resolve_kind.as_str() {
            "category_intake_state" => self.resolver_intake_state(market),
            "intake_reopen_before" => Self::resolver_intake_reopen(market),
            "reference_price_above" => self.resolver_reference_above(market),
            "market_mid_above" => self.resolver_mid_above(market),
            "event_resolved" => self.resolver_event_resolved(market),
            "league_rank_top" => self.resolver_league_rank_top(market),
            "armory_rotation_contains" => self.resolver_armory_rotation_contains(market),
            "profile_upper_half" => self.resolver_profile_upper_half(market),
            "regime_equals" => self.resolver_regime_equals(market),
            other => Resolution::Void(format!("unknown resolver `{other}`")),
        }
    }

    /// Updates rolling window observations for a market at the current state.
    pub(crate) fn observe_prediction_market(&mut self, market_id: &str) {
        let Some(snapshot) = self.predictions.markets.get(market_id).cloned() else {
            return;
        };
        if !matches!(
            snapshot.status,
            PredictionMarketStatus::Open | PredictionMarketStatus::Closed
        ) {
            return;
        }
        let mut observed_yes = snapshot.observed_yes;
        let mut saw_full = snapshot.saw_full;
        match snapshot.resolve_kind.as_str() {
            "category_intake_state" => {
                if let Some(category) = &snapshot.params.category {
                    let state = self
                        .vault
                        .category_states
                        .get(category)
                        .copied()
                        .unwrap_or_else(|| self.vault_category_state(category));
                    let target = snapshot.params.target_state.as_deref().unwrap_or("full");
                    if state.as_str() == target {
                        observed_yes = true;
                    }
                }
            }
            "intake_reopen_before" => {
                if let Some(category) = &snapshot.params.category {
                    let state = self
                        .vault
                        .category_states
                        .get(category)
                        .copied()
                        .unwrap_or_else(|| self.vault_category_state(category));
                    if state.as_str() == "full" {
                        saw_full = true;
                    } else if saw_full {
                        observed_yes = true;
                    }
                }
            }
            "event_resolved" => {
                if let Some(kind) = &snapshot.params.event_kind
                    && self
                        .current_active_event_kinds(self.world_time_ms)
                        .iter()
                        .any(|value| value == kind)
                {
                    observed_yes = true;
                }
            }
            _ => {}
        }
        if let Some(market) = self.predictions.markets.get_mut(market_id) {
            market.observed_yes = observed_yes;
            market.saw_full = saw_full;
        }
    }

    /// Pays out every open position of `market_id` exactly once.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn settle_prediction_market(&mut self, market_id: &str, now_ms: i64) {
        let Some(market) = self.predictions.markets.get(market_id).cloned() else {
            return;
        };
        if !matches!(
            market.status,
            PredictionMarketStatus::Open | PredictionMarketStatus::Closed
        ) {
            return;
        }
        let resolution = self.resolve_prediction_outcome(&market);
        let (status, outcome, detail) = match resolution {
            Resolution::Yes => (
                PredictionMarketStatus::Resolved,
                Some(true),
                "Resolved YES".to_string(),
            ),
            Resolution::No => (
                PredictionMarketStatus::Resolved,
                Some(false),
                "Resolved NO".to_string(),
            ),
            Resolution::Void(reason) => (
                PredictionMarketStatus::Void,
                None,
                format!("Void: {reason}"),
            ),
        };
        let void_payout = self.rules.predictions.void_payout_cents.max(0);
        let mut total_payout = 0i64;
        let mut actor_entries: Vec<(String, PredictionPosition)> = Vec::new();
        for (actor_id, position) in &market.positions {
            if position.is_empty() {
                continue;
            }
            let per_share = match outcome {
                Some(true) => {
                    if position.yes_micro > 0 {
                        100
                    } else {
                        0
                    }
                }
                Some(false) => {
                    if position.no_micro > 0 {
                        100
                    } else {
                        0
                    }
                }
                None => void_payout,
            };
            let shares = match outcome {
                Some(true) => position.yes_micro,
                Some(false) => position.no_micro,
                None => position.yes_micro.saturating_add(position.no_micro),
            };
            let payout = super::cpmm::micro_to_cents(shares, per_share);
            let basis = position
                .yes_cost_cents
                .saturating_add(position.no_cost_cents);
            let realized = payout.saturating_sub(basis);
            total_payout = total_payout.saturating_add(payout);
            if payout > 0 {
                self.credit_venue_wallet(
                    actor_id,
                    domain::enums::Wallet::Vault,
                    payout,
                    crate::ledger::LedgerKind::PredictionPayout,
                    Some(market_id.to_string()),
                    "Prediction settlement payout",
                    now_ms,
                );
            }
            if realized != 0 {
                self.record_prediction_realized(actor_id, &market, realized, now_ms);
            }
            let position_after = PredictionPosition {
                yes_micro: 0,
                no_micro: 0,
                yes_cost_cents: 0,
                no_cost_cents: 0,
                realized_pnl_cents: position.realized_pnl_cents.saturating_add(realized),
            };
            actor_entries.push((actor_id.clone(), position_after));
        }
        let tape_id = self.predictions.next_tape_id;
        self.predictions.next_tape_id = tape_id.saturating_add(1);
        let price_yes = match outcome {
            Some(true) => 100,
            Some(false) => 0,
            None => 50,
        };
        self.predictions
            .tape
            .push(super::state::PredictionTapeEntry {
                id: tape_id,
                at_ms: now_ms,
                market_id: market_id.to_string(),
                actor_id: "house".to_string(),
                kind: "resolution".to_string(),
                side: None,
                action: status.as_str().to_string(),
                shares_micro: 0,
                amount_cents: total_payout,
                fee_cents: 0,
                price_cents: price_yes,
                price_yes_cents: price_yes,
                outcome,
                note: detail.clone(),
            });
        if self.predictions.tape.len() > super::state::MAX_PREDICTION_TAPE {
            let overflow = self.predictions.tape.len() - super::state::MAX_PREDICTION_TAPE;
            self.predictions.tape.drain(0..overflow);
        }
        if let Some(stored) = self.predictions.markets.get_mut(market_id) {
            stored.status = status;
            stored.resolved_outcome = outcome;
            stored.resolved_at_ms = Some(now_ms);
            stored.resolution_detail.clone_from(&detail);
            stored.total_payout_cents = total_payout;
            stored.last_price_cents = price_yes;
            stored.price_yes_cents = price_yes.clamp(1, 99);
            for (actor_id, position) in actor_entries {
                stored.positions.insert(actor_id, position);
            }
        }
        // Update House outcomes.
        if total_payout > 0 {
            let from_pool = total_payout.min(market.pool_cash_cents);
            if let Some(stored) = self.predictions.markets.get_mut(market_id) {
                stored.pool_cash_cents = stored.pool_cash_cents.saturating_sub(from_pool);
                let rest = total_payout.saturating_sub(from_pool);
                if rest > 0 {
                    self.vault.house.treasury.reserve_cents = self
                        .vault
                        .house
                        .treasury
                        .reserve_cents
                        .saturating_sub(rest)
                        .max(0);
                }
            }
        }
        self.predictions.total_payouts_cents = self
            .predictions
            .total_payouts_cents
            .saturating_add(total_payout);
        self.predictions.resolved_markets = self.predictions.resolved_markets.saturating_add(1);
        if outcome.is_none() {
            self.predictions.void_markets = self.predictions.void_markets.saturating_add(1);
        }
        // Notify profile holders.
        let holders: Vec<String> = market
            .positions
            .keys()
            .filter(|actor| self.profile(actor).is_some())
            .cloned()
            .collect();
        let world_time_ms = self.world_time_ms;
        for profile_id in holders {
            if let Some(profile) = self.profile_mut(&profile_id) {
                profile.push_notification(
                    now_ms,
                    world_time_ms,
                    "prediction_resolved",
                    "Prediction market resolved",
                    &format!("{} — {}", market.question, detail),
                );
            }
        }
        self.refresh_all_prediction_marks();
        self.revision = self.revision.saturating_add(1);
    }

    pub(crate) fn record_prediction_realized(
        &mut self,
        actor_id: &str,
        market: &PredictionMarket,
        realized: i64,
        now_ms: i64,
    ) {
        if self.profile(actor_id).is_none() {
            return;
        }
        let mut event = ProgressEvent::new(ObjectiveKind::RealizedProfit, 1);
        event.venue = Some("prediction".to_string());
        event.source = Some("prediction".to_string());
        event.realized_cents = realized;
        event.value_cents = realized.abs();
        event.at_ms = Some(now_ms);
        let _ = market;
        self.record_progress_event(actor_id, event);
    }
}
