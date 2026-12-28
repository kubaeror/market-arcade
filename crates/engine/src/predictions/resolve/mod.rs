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
        let week = market
            .params
            .league_week_index
            .unwrap_or_else(|| crate::progression::time::week_index(self.world_time_ms));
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
        let rotation = market
            .params
            .armory_rotation_index
            .unwrap_or_else(|| crate::progression::armory::current_rotation_index(self));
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
            return Resolution::No;
        }
        let week = market
            .params
            .league_week_index
            .unwrap_or_else(|| crate::progression::time::week_index(self.world_time_ms));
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
        let actual = if market.params.regime_source.as_deref() == Some("sim_regime") {
            self.sim_regime_label()
        } else {
            self.market_regime_label().to_string()
        };
        if actual == expected {
            Resolution::Yes
        } else {
            Resolution::No
        }
    }

    fn resolver_market_event_outcome(&self, market: &PredictionMarket) -> Resolution {
        let Some(family) = market.params.event_kind.as_deref() else {
            return Resolution::Void("missing event kind".to_string());
        };
        let as_of = market.resolve_at_ms.max(self.world_time_ms);
        match self.market_event_family_outcome(family, market.created_at_ms, as_of) {
            Some(true) => Resolution::Yes,
            Some(false) => Resolution::No,
            None => Resolution::Void("no resolved event-market outcome in window".to_string()),
        }
    }

    /// Computes the deterministic outcome for `market` at the current world
    /// state (does not mutate).
    #[must_use]
    pub fn resolve_prediction_outcome(&self, market: &PredictionMarket) -> Resolution {
        match market.resolve_kind.as_str() {
            "market_event_outcome" => self.resolver_market_event_outcome(market),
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
}

mod settle;
