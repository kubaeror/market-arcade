use crate::world::World;

use super::types::{
    MAX_AUCTION_EVENTS, MAX_NEGOTIATION_RECORDS, MAX_NEGOTIATION_THREADS,
    MAX_PREDICTION_PARTICIPATION_RECORDS, MAX_RUMOR_CYCLES, MAX_SPONSOR_CONTRACTS,
    MAX_SPONSOR_PAYMENTS, MAX_SPONSOR_STORIES, NegotiationView, RealismOverviewView, RealismState,
};

impl World {
    /// Public realism overview for API/profile/league views. Disabled worlds
    /// return empty disabled views without touching state.
    #[must_use]
    pub fn realism_view(&self) -> RealismOverviewView {
        if !self.realism_enabled() {
            return RealismOverviewView::default();
        }
        let (sponsor_contracts, sponsor_stories) = self.sponsorship_view();
        let track_records = self.analyst_track_records_view();
        let negotiation_records: Vec<NegotiationView> = self
            .realism
            .negotiations
            .records
            .iter()
            .map(|record| NegotiationView {
                id: record.id.clone(),
                venue: record.venue.clone(),
                root_id: record.root_id.clone(),
                round: record.round,
                actor_label: self.realism_label(&record.actor_id),
                counterparty_label: self.realism_label(&record.counterparty_id),
                price_per_unit_cents: record.price_per_unit_cents,
                quantity: record.quantity,
                status: record.status.clone(),
                created_at_ms: record.created_at_ms,
                updated_at_ms: record.updated_at_ms,
            })
            .collect();
        let auction_events = self.auction_strategy_view().0;
        RealismOverviewView {
            enabled: true,
            sponsor_contracts,
            sponsor_stories,
            total_sponsor_paid_cents: self.realism.sponsorships.total_paid_cents,
            total_external_sponsor_cents: self.realism.sponsorships.total_external_paid_cents,
            track_records,
            rumor_cycles: self.realism.rumor_cycles.cycles.clone(),
            negotiations: negotiation_records,
            negotiation_rounds: self.realism.negotiations.total_rounds,
            auction_events,
            prediction_depth: self.prediction_depth_view(),
        }
    }

    /// Main deterministic T56 tick hook. Idempotent per tick index; disabled
    /// configs clear stale state deterministically and are otherwise no-ops.
    pub fn on_realism_tick(&mut self, now_ms: i64) {
        if !self.realism_enabled() {
            self.clear_disabled_realism();
            return;
        }
        let cfg = self.rules.simulation.realism.clone();
        let tick_ms = self.rules.tick_ms.max(1);
        let tick = u64::try_from(now_ms.div_euclid(tick_ms).max(0)).unwrap_or(0);
        if self.realism.last_tick == Some(tick) {
            return;
        }
        if cfg.sponsorships_enabled {
            let _ = self.settle_sponsor_contracts(now_ms);
        }
        if cfg.rumor_cycles_enabled {
            self.run_rumor_cycles_tick(now_ms);
        }
        if cfg.auction_strategy_enabled {
            let _ = self.run_auction_strategy_tick(now_ms);
        }
        // Only persist guards when meaningful state exists (guards themselves
        // are ignored by is_empty so idle-only ticks stay snapshot-omitted).
        if !self.realism.is_empty() {
            self.realism.last_tick = Some(tick);
        }
    }

    /// Hydrates/clamps T56 state on snapshot load. Disabled configs clear
    /// stale state so snapshots stay clean.
    #[allow(clippy::too_many_lines)]
    pub fn hydrate_realism(&mut self) {
        if !self.realism_enabled() {
            self.realism = RealismState::default().into();
            return;
        }
        let cfg = self.rules.simulation.realism.clone();
        let sponsor_cap = usize::try_from(cfg.max_sponsor_contracts)
            .unwrap_or(MAX_SPONSOR_CONTRACTS)
            .min(MAX_SPONSOR_CONTRACTS);
        if self.realism.sponsorships.contracts.len() > sponsor_cap {
            let overflow = self.realism.sponsorships.contracts.len() - sponsor_cap;
            self.realism.sponsorships.contracts.drain(0..overflow);
        }
        let payment_cap = usize::try_from(cfg.max_sponsor_payments)
            .unwrap_or(MAX_SPONSOR_PAYMENTS)
            .min(MAX_SPONSOR_PAYMENTS);
        if self.realism.sponsorships.payments.len() > payment_cap {
            let overflow = self.realism.sponsorships.payments.len() - payment_cap;
            self.realism.sponsorships.payments.drain(0..overflow);
        }
        let story_cap = usize::try_from(cfg.max_sponsor_stories)
            .unwrap_or(MAX_SPONSOR_STORIES)
            .min(MAX_SPONSOR_STORIES);
        if self.realism.sponsorships.stories.len() > story_cap {
            let overflow = self.realism.sponsorships.stories.len() - story_cap;
            self.realism.sponsorships.stories.drain(0..overflow);
        }
        for contract in &mut self.realism.sponsorships.contracts {
            if contract.amount_cents < 0 {
                contract.amount_cents = 0;
            }
            contract.payments_made = contract.payments_made.min(contract.payments_total.max(1));
            contract.total_paid_cents = contract.total_paid_cents.clamp(
                0,
                contract
                    .amount_cents
                    .saturating_mul(i64::from(contract.payments_made)),
            );
            if !matches!(
                contract.status.as_str(),
                "active" | "completed" | "expired" | "defaulted"
            ) {
                contract.status = "completed".to_string();
            }
        }
        let cycle_cap = usize::try_from(cfg.max_rumor_cycles)
            .unwrap_or(MAX_RUMOR_CYCLES)
            .min(MAX_RUMOR_CYCLES);
        if self.realism.rumor_cycles.cycles.len() > cycle_cap {
            let overflow = self.realism.rumor_cycles.cycles.len() - cycle_cap;
            self.realism.rumor_cycles.cycles.drain(0..overflow);
        }
        for cycle in &mut self.realism.rumor_cycles.cycles {
            cycle.credibility_bps = cycle.credibility_bps.clamp(0, 10_000);
            cycle.outcome_bps = cycle.outcome_bps.clamp(-2_000, 2_000);
            if !matches!(
                cycle.status.as_str(),
                "open" | "confirmed" | "denied" | "expired"
            ) {
                cycle.status = "expired".to_string();
            }
        }
        let neg_cap = usize::try_from(cfg.max_negotiation_records)
            .unwrap_or(MAX_NEGOTIATION_RECORDS)
            .min(MAX_NEGOTIATION_RECORDS);
        if self.realism.negotiations.records.len() > neg_cap {
            let overflow = self.realism.negotiations.records.len() - neg_cap;
            self.realism.negotiations.records.drain(0..overflow);
        }
        for record in &mut self.realism.negotiations.records {
            if !matches!(
                record.status.as_str(),
                "open" | "accepted" | "declined" | "settled" | "cancelled" | "expired"
            ) {
                record.status = "expired".to_string();
            }
        }
        let max_rounds = u32::from(cfg.max_negotiation_rounds.max(1));
        for round in self.realism.negotiations.wanted_rounds.values_mut() {
            *round = (*round).clamp(1, max_rounds);
        }
        while self.realism.negotiations.wanted_rounds.len() > MAX_NEGOTIATION_THREADS {
            let Some(victim) = self
                .realism
                .negotiations
                .wanted_rounds
                .keys()
                .next()
                .cloned()
            else {
                break;
            };
            self.realism.negotiations.wanted_rounds.remove(&victim);
        }
        let auction_cap = usize::try_from(cfg.max_auction_events)
            .unwrap_or(MAX_AUCTION_EVENTS)
            .min(MAX_AUCTION_EVENTS);
        if self.realism.auction.events.len() > auction_cap {
            let overflow = self.realism.auction.events.len() - auction_cap;
            self.realism.auction.events.drain(0..overflow);
        }
        let prediction_cap = usize::try_from(cfg.max_prediction_participation_records)
            .unwrap_or(MAX_PREDICTION_PARTICIPATION_RECORDS)
            .min(MAX_PREDICTION_PARTICIPATION_RECORDS);
        if self.realism.prediction_depth.records.len() > prediction_cap {
            let overflow = self.realism.prediction_depth.records.len() - prediction_cap;
            self.realism.prediction_depth.records.drain(0..overflow);
        }
        for record in &mut self.realism.prediction_depth.records {
            record.information_score_bps = record.information_score_bps.clamp(0, 10_000);
            record.actor_ids.truncate(32);
            if record.actor_ids.iter().any(|id| id == "missing") {
                record.actor_ids.retain(|id| id != "missing");
            }
            record.unique_actors = record
                .unique_actors
                .max(u32::try_from(record.actor_ids.len()).unwrap_or(0));
        }
    }
}
