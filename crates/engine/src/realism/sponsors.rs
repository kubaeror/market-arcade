use domain::enums::Wallet;

use crate::economy::transfers::{post_transfer_cross, public_actor_label};
use crate::economy::{
    EXTERNAL_SECTOR_ACTOR, ExternalFundingKind, fund_external_contribution_with_ledger,
};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::progression::time::week_index;
use crate::world::World;

use super::truncate_chars;
use super::types::{
    MAX_SPONSOR_CONTRACTS, MAX_SPONSOR_PAYMENTS, MAX_SPONSOR_STORIES, RealismState,
    SponsorContract, SponsorContractView, SponsorPayment, SponsorStory, SponsorStoryView,
};

impl World {
    /// Whether T56 realism systems are enabled.
    #[must_use]
    pub fn realism_enabled(&self) -> bool {
        self.rules.simulation.realism.enabled
    }

    pub(super) fn clear_disabled_realism(&mut self) {
        if self.realism_enabled() {
            return;
        }
        if !self.realism.is_empty() {
            self.realism = RealismState::default().into();
            self.revision = self.revision.saturating_add(1);
        }
    }

    pub(super) fn realism_label(&self, id: &str) -> String {
        if id == "league_leader" {
            return "League leader".to_string();
        }
        if id == EXTERNAL_SECTOR_ACTOR {
            return "External sector".to_string();
        }
        if id.starts_with("investor:") {
            return "External investor".to_string();
        }
        if let Some(firm) = self.bots.bots.get(id) {
            return firm.name.clone();
        }
        if let Some(former) = self.bots.former_agents.get(id) {
            return former.name.clone();
        }
        if let Some(profile) = self.profile(id) {
            return profile.name.clone();
        }
        public_actor_label(self, id)
    }

    fn resolve_recipient_actor_for(&self, recipient_id: &str, now_ms: i64) -> Option<String> {
        if recipient_id == "league_leader" {
            return self.league_leader_actor(now_ms);
        }
        if self.profile(recipient_id).is_some() {
            return Some(recipient_id.to_string());
        }
        if let Some(actor) = self.firm_actor_id(recipient_id) {
            return Some(actor);
        }
        if self.venue_accounts.accounts.contains_key(recipient_id) {
            return Some(recipient_id.to_string());
        }
        None
    }

    fn resolve_sponsor_actor(&self, sponsor_id: &str) -> Option<String> {
        if self.profile(sponsor_id).is_some() {
            return Some(sponsor_id.to_string());
        }
        if let Some(actor) = self.firm_actor_id(sponsor_id) {
            return Some(actor);
        }
        if self.venue_accounts.accounts.contains_key(sponsor_id) {
            return Some(sponsor_id.to_string());
        }
        None
    }

    fn is_external_sponsor(sponsor_id: &str) -> bool {
        sponsor_id == EXTERNAL_SECTOR_ACTOR || sponsor_id.starts_with("investor:")
    }

    fn league_leader_actor(&self, now_ms: i64) -> Option<String> {
        let week = week_index(now_ms);
        let tables = self.league_current_tables(week, now_ms);
        let mut best: Option<(i64, String, String)> = None;
        for table in tables {
            for row in table.rows {
                if row.status != "active" {
                    continue;
                }
                let key = (
                    row.score_cents,
                    row.participant_id.clone(),
                    row.participant_type,
                );
                if best
                    .as_ref()
                    .is_none_or(|(score, id, _)| key.0 > *score || (key.0 == *score && key.1 < *id))
                {
                    best = Some(key);
                }
            }
        }
        let (_, participant_id, participant_type) = best?;
        if participant_type == "profile" {
            self.profile(&participant_id).map(|_| participant_id)
        } else {
            self.firm_actor_id(&participant_id)
        }
    }

    fn push_sponsor_story(
        &mut self,
        contract: &SponsorContract,
        sponsor_label: &str,
        recipient_label: &str,
        summary: &str,
        now_ms: i64,
    ) {
        let cfg = self.rules.simulation.realism.clone();
        let id = self.realism.sponsorships.next_story_id.max(1);
        self.realism.sponsorships.next_story_id = id.saturating_add(1);
        self.realism.sponsorships.stories.push(SponsorStory {
            id,
            contract_id: contract.id.clone(),
            kind: contract.kind.clone(),
            sponsor_label: sponsor_label.to_string(),
            recipient_label: recipient_label.to_string(),
            summary: truncate_chars(summary, 240),
            season_index: contract.season_index,
            at_ms: now_ms,
        });
        let cap = usize::try_from(cfg.max_sponsor_stories)
            .unwrap_or(MAX_SPONSOR_STORIES)
            .min(MAX_SPONSOR_STORIES);
        if self.realism.sponsorships.stories.len() > cap {
            let overflow = self.realism.sponsorships.stories.len() - cap;
            self.realism.sponsorships.stories.drain(0..overflow);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn execute_sponsor_payment(
        &mut self,
        contract: &SponsorContract,
        recipient_actor: &str,
        now_ms: i64,
    ) -> Result<(), WorldError> {
        let amount = contract.amount_cents;
        if amount <= 0 {
            return Err(WorldError::RealismRuleViolation(
                "sponsor payment amount must be positive".to_string(),
            ));
        }
        let sponsor = contract.sponsor_id.trim();
        if Self::is_external_sponsor(sponsor) {
            let note = match contract.kind.as_str() {
                "league_prize" => "External league prize funding",
                "ownership_stake" => "External ownership stake funding",
                _ => "External sponsorship payment",
            };
            fund_external_contribution_with_ledger(
                self,
                recipient_actor,
                Wallet::Vault,
                amount,
                ExternalFundingKind::Sponsorship,
                LedgerKind::ExternalFlow,
                Some(format!("{}:{}", contract.kind, contract.id)),
                note,
                now_ms,
            )?;
            return Ok(());
        }
        let Some(sponsor_actor) = self.resolve_sponsor_actor(sponsor) else {
            return Err(WorldError::ProfileNotFound);
        };
        if sponsor_actor == recipient_actor {
            return Err(WorldError::RealismRuleViolation(
                "sponsor and recipient must be distinct accounts".to_string(),
            ));
        }
        let (ledger_kind, note) = match contract.kind.as_str() {
            "league_prize" => (LedgerKind::LeaguePrize, "League prize payment"),
            "ownership_stake" => (LedgerKind::OwnershipStake, "Ownership stake funding"),
            _ => (LedgerKind::Sponsorship, "Sponsorship payment"),
        };
        let reference = Some(format!("{}:{}", contract.kind, contract.id));
        let mut remaining = amount;
        let available = self
            .venue_balance(&sponsor_actor, Wallet::Vault)
            .saturating_add(self.venue_balance(&sponsor_actor, Wallet::Market));
        if available < amount {
            return Err(WorldError::InsufficientFunds {
                required_cents: amount,
                available_cents: available.max(0),
            });
        }
        for wallet in [Wallet::Vault, Wallet::Market] {
            if remaining <= 0 {
                break;
            }
            let balance = self.venue_balance(&sponsor_actor, wallet).max(0);
            let take = remaining.min(balance);
            if take <= 0 {
                continue;
            }
            post_transfer_cross(
                self,
                &sponsor_actor,
                wallet,
                recipient_actor,
                Wallet::Vault,
                take,
                ledger_kind,
                reference.clone(),
                note,
                now_ms,
            )?;
            remaining -= take;
        }
        if remaining > 0 {
            return Err(WorldError::InsufficientFunds {
                required_cents: amount,
                available_cents: available.max(0),
            });
        }
        Ok(())
    }

    fn record_sponsor_payment(
        &mut self,
        contract: &mut SponsorContract,
        recipient_actor: &str,
        now_ms: i64,
    ) {
        let cfg = self.rules.simulation.realism.clone();
        let id = self.realism.sponsorships.next_payment_id.max(1);
        self.realism.sponsorships.next_payment_id = id.saturating_add(1);
        let external = Self::is_external_sponsor(&contract.sponsor_id);
        self.realism.sponsorships.payments.push(SponsorPayment {
            id,
            contract_id: contract.id.clone(),
            sponsor_id: contract.sponsor_id.clone(),
            recipient_actor_id: recipient_actor.to_string(),
            amount_cents: contract.amount_cents,
            external,
            kind: contract.kind.clone(),
            at_ms: now_ms,
        });
        let payment_cap = usize::try_from(cfg.max_sponsor_payments)
            .unwrap_or(MAX_SPONSOR_PAYMENTS)
            .min(MAX_SPONSOR_PAYMENTS);
        if self.realism.sponsorships.payments.len() > payment_cap {
            let overflow = self.realism.sponsorships.payments.len() - payment_cap;
            self.realism.sponsorships.payments.drain(0..overflow);
        }
        contract.payments_made = contract.payments_made.saturating_add(1);
        contract.total_paid_cents = contract
            .total_paid_cents
            .saturating_add(contract.amount_cents);
        contract.last_payment_at_ms = Some(now_ms);
        self.realism.sponsorships.total_paid_cents = self
            .realism
            .sponsorships
            .total_paid_cents
            .saturating_add(contract.amount_cents);
        if external {
            self.realism.sponsorships.total_external_paid_cents = self
                .realism
                .sponsorships
                .total_external_paid_cents
                .saturating_add(contract.amount_cents);
        }
        self.realism.sponsorships.total_payments =
            self.realism.sponsorships.total_payments.saturating_add(1);
    }

    /// Creates a sponsor/ownership/league-prize contract. The first
    /// installment is paid immediately for sponsorship/ownership contracts;
    /// league prizes settle once at contract expiry to the league leader (or
    /// an explicit recipient). All cash moves through real accounts or tracked
    /// external funding with ledger entries.
    ///
    /// # Errors
    ///
    /// Returns disabled, validation/cap, missing-account or insufficient-funds
    /// errors without mutating state.
    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub fn create_sponsor_contract(
        &mut self,
        sponsor_id: &str,
        recipient_id: &str,
        kind: &str,
        amount_cents: i64,
        interval_ticks: u64,
        duration_ticks: u64,
        now_ms: i64,
    ) -> Result<SponsorContract, WorldError> {
        if !self.realism_enabled() || !self.rules.simulation.realism.sponsorships_enabled {
            return Err(WorldError::RealismDisabled);
        }
        let cfg = self.rules.simulation.realism.clone();
        let kind = kind.trim().to_ascii_lowercase();
        if !matches!(
            kind.as_str(),
            "sponsorship" | "ownership_stake" | "league_prize"
        ) {
            return Err(WorldError::RealismRuleViolation(
                "kind must be sponsorship, ownership_stake or league_prize".to_string(),
            ));
        }
        if amount_cents <= 0 || amount_cents > cfg.max_sponsor_payment_cents {
            return Err(WorldError::RealismRuleViolation(format!(
                "amount must be within 1..={} cents",
                cfg.max_sponsor_payment_cents
            )));
        }
        if duration_ticks == 0 || duration_ticks > cfg.max_sponsor_duration_ticks {
            return Err(WorldError::RealismRuleViolation(format!(
                "duration_ticks must be within 1..={}",
                cfg.max_sponsor_duration_ticks
            )));
        }
        if interval_ticks == 0 {
            return Err(WorldError::RealismRuleViolation(
                "interval_ticks must be positive".to_string(),
            ));
        }
        let sponsor_id = sponsor_id.trim();
        let recipient_id = recipient_id.trim();
        if sponsor_id.is_empty() || recipient_id.is_empty() {
            return Err(WorldError::RealismRuleViolation(
                "sponsor and recipient must be non-empty".to_string(),
            ));
        }
        if !Self::is_external_sponsor(sponsor_id)
            && self.resolve_sponsor_actor(sponsor_id).is_none()
        {
            return Err(WorldError::ProfileNotFound);
        }
        if recipient_id == "league_leader" {
            if kind != "league_prize" {
                return Err(WorldError::RealismRuleViolation(
                    "league_leader recipient requires a league_prize contract".to_string(),
                ));
            }
        } else if self
            .resolve_recipient_actor_for(recipient_id, now_ms)
            .is_none()
        {
            return Err(WorldError::ProfileNotFound);
        }
        let contract_cap = usize::try_from(cfg.max_sponsor_contracts)
            .unwrap_or(MAX_SPONSOR_CONTRACTS)
            .min(MAX_SPONSOR_CONTRACTS);
        let prune_index = if self.realism.sponsorships.contracts.len() >= contract_cap {
            // Choose a finished contract to prune, but defer the mutation until
            // after any initial payment succeeds so errors leave state unchanged.
            if let Some(index) = self
                .realism
                .sponsorships
                .contracts
                .iter()
                .position(|contract| contract.status != "active")
            {
                Some(index)
            } else {
                return Err(WorldError::RealismRuleViolation(
                    "sponsor contract cap reached".to_string(),
                ));
            }
        } else {
            None
        };
        let tick_ms = self.rules.tick_ms.max(1);
        let series = if kind == "league_prize" {
            1u32
        } else {
            let count = duration_ticks / interval_ticks;
            u32::try_from(count.max(1)).unwrap_or(1)
        };
        let start_ms = now_ms.max(self.world_time_ms);
        let ends_at_ms = start_ms.saturating_add(
            i64::try_from(duration_ticks)
                .unwrap_or(i64::MAX / 2)
                .saturating_mul(tick_ms),
        );
        let interval_ms = i64::try_from(interval_ticks)
            .unwrap_or(i64::MAX / 2)
            .saturating_mul(tick_ms);
        let season_weeks = u64::from(self.rules.leagues.season_weeks.max(1));
        let season_index = Some(week_index(start_ms) / season_weeks);
        let serial = self.realism.sponsorships.next_contract_serial.max(1);
        let is_league_prize = kind == "league_prize";
        let mut contract = SponsorContract {
            id: format!("sponsor_{serial:06}"),
            serial,
            sponsor_id: sponsor_id.to_string(),
            recipient_id: recipient_id.to_string(),
            resolved_recipient_id: None,
            kind,
            amount_cents,
            interval_ticks,
            duration_ticks,
            payments_total: series,
            payments_made: 0,
            total_paid_cents: 0,
            started_at_ms: start_ms,
            next_payment_at_ms: if is_league_prize {
                ends_at_ms
            } else {
                start_ms.saturating_add(interval_ms)
            },
            ends_at_ms,
            status: "active".to_string(),
            season_index,
            last_payment_at_ms: None,
        };
        let sponsor_label = self.realism_label(&contract.sponsor_id);
        let recipient_label = if contract.recipient_id == "league_leader" {
            "League leader".to_string()
        } else {
            self.realism_label(&contract.recipient_id)
        };
        if contract.kind == "league_prize" {
            // Deferred single payment at expiry.
        } else {
            let recipient_actor = self
                .resolve_recipient_actor_for(&contract.recipient_id, start_ms)
                .ok_or(WorldError::ProfileNotFound)?;
            self.execute_sponsor_payment(&contract, &recipient_actor, start_ms)?;
            contract.resolved_recipient_id = Some(recipient_actor.clone());
            self.record_sponsor_payment(&mut contract, &recipient_actor, start_ms);
            if contract.payments_made >= contract.payments_total {
                contract.status = "completed".to_string();
            }
            self.push_sponsor_story(
                &contract,
                &sponsor_label,
                &recipient_label,
                &format!(
                    "{} contracted {} with {} — {} per installment, {} total.",
                    sponsor_label,
                    recipient_label,
                    contract.kind.replace('_', " "),
                    domain::format_usd_cents(contract.amount_cents),
                    domain::format_usd_cents(
                        contract
                            .amount_cents
                            .saturating_mul(i64::from(contract.payments_total))
                    )
                ),
                start_ms,
            );
        }
        if let Some(index) = prune_index
            && index < self.realism.sponsorships.contracts.len()
        {
            self.realism.sponsorships.contracts.remove(index);
        }
        self.realism.sponsorships.next_contract_serial = serial.saturating_add(1);
        let stored = contract.clone();
        self.realism.sponsorships.contracts.push(contract);
        self.revision = self.revision.saturating_add(1);
        Ok(stored)
    }

    /// Settles all due sponsor/ownership/league-prize installments. Returns
    /// the number of payments executed. Deterministic and safe to call on
    /// every tick or explicitly.
    #[allow(clippy::too_many_lines)]
    pub fn settle_sponsor_contracts(&mut self, now_ms: i64) -> usize {
        if !self.realism_enabled() || !self.rules.simulation.realism.sponsorships_enabled {
            return 0;
        }
        let cfg = self.rules.simulation.realism.clone();
        let mut due: Vec<SponsorContract> = self
            .realism
            .sponsorships
            .contracts
            .iter()
            .filter(|contract| {
                contract.status == "active"
                    && if contract.kind == "league_prize" {
                        now_ms >= contract.ends_at_ms
                    } else {
                        now_ms >= contract.next_payment_at_ms
                    }
            })
            .cloned()
            .collect();
        due.sort_by_key(|contract| contract.serial);
        let mut paid = 0usize;
        let mut changed = false;
        for mut contract in due {
            let Some(recipient_actor) =
                self.resolve_recipient_actor_for(&contract.recipient_id, now_ms)
            else {
                contract.status = "expired".to_string();
                let sponsor_label = self.realism_label(&contract.sponsor_id);
                let recipient_label = self.realism_label(&contract.recipient_id);
                self.push_sponsor_story(
                    &contract,
                    &sponsor_label,
                    &recipient_label,
                    &format!(
                        "League prize contract {} expired with no eligible recipient.",
                        contract.id
                    ),
                    now_ms,
                );
                self.replace_sponsor_contract(contract);
                changed = true;
                continue;
            };
            let tick_ms = self.rules.tick_ms.max(1);
            let interval_ms = i64::try_from(contract.interval_ticks)
                .unwrap_or(i64::MAX / 2)
                .saturating_mul(tick_ms);
            let mut payments_this_call = 0u32;
            loop {
                if contract.status != "active" {
                    break;
                }
                let due_now = if contract.kind == "league_prize" {
                    now_ms >= contract.ends_at_ms
                } else {
                    now_ms >= contract.next_payment_at_ms
                };
                if !due_now || payments_this_call >= 64 {
                    break;
                }
                match self.execute_sponsor_payment(&contract, &recipient_actor, now_ms) {
                    Ok(()) => {
                        let sponsor_label = self.realism_label(&contract.sponsor_id);
                        let recipient_label = self.realism_label(&recipient_actor);
                        contract.resolved_recipient_id = Some(recipient_actor.clone());
                        self.record_sponsor_payment(&mut contract, &recipient_actor, now_ms);
                        paid += 1;
                        changed = true;
                        payments_this_call += 1;
                        if contract.kind == "league_prize"
                            || contract.payments_made >= contract.payments_total
                        {
                            contract.status = "completed".to_string();
                            let summary = if contract.kind == "league_prize" {
                                format!(
                                    "{} awarded the {} league prize from {}.",
                                    recipient_label,
                                    domain::format_usd_cents(contract.amount_cents),
                                    sponsor_label
                                )
                            } else {
                                format!(
                                    "{} completed {} with {} ({} paid).",
                                    recipient_label,
                                    contract.kind.replace('_', " "),
                                    sponsor_label,
                                    domain::format_usd_cents(contract.total_paid_cents)
                                )
                            };
                            self.push_sponsor_story(
                                &contract,
                                &sponsor_label,
                                &recipient_label,
                                &summary,
                                now_ms,
                            );
                        } else {
                            contract.next_payment_at_ms =
                                contract.next_payment_at_ms.saturating_add(interval_ms);
                        }
                    }
                    Err(WorldError::InsufficientFunds { .. }) => {
                        contract.status = "defaulted".to_string();
                        let sponsor_label = self.realism_label(&contract.sponsor_id);
                        let recipient_label = self.realism_label(&recipient_actor);
                        self.push_sponsor_story(
                            &contract,
                            &sponsor_label,
                            &recipient_label,
                            &format!(
                                "Sponsor {} could not cover the next {} payment to {}.",
                                sponsor_label,
                                contract.kind.replace('_', " "),
                                recipient_label
                            ),
                            now_ms,
                        );
                        changed = true;
                        break;
                    }
                    Err(_) => {
                        contract.status = "defaulted".to_string();
                        changed = true;
                        break;
                    }
                }
            }
            if changed {
                self.replace_sponsor_contract(contract);
            }
        }
        if changed {
            self.revision = self.revision.saturating_add(1);
        }
        // Prune contracts beyond the configured cap deterministically.
        let cap = usize::try_from(cfg.max_sponsor_contracts)
            .unwrap_or(MAX_SPONSOR_CONTRACTS)
            .min(MAX_SPONSOR_CONTRACTS);
        while self.realism.sponsorships.contracts.len() > cap {
            let victim = self
                .realism
                .sponsorships
                .contracts
                .iter()
                .position(|contract| contract.status != "active")
                .unwrap_or(0);
            self.realism.sponsorships.contracts.remove(victim);
        }
        paid
    }

    fn replace_sponsor_contract(&mut self, contract: SponsorContract) {
        if let Some(existing) = self
            .realism
            .sponsorships
            .contracts
            .iter_mut()
            .find(|item| item.id == contract.id)
        {
            *existing = contract;
        }
    }

    /// Public sponsorship view.
    #[must_use]
    pub fn sponsorship_view(&self) -> (Vec<SponsorContractView>, Vec<SponsorStoryView>) {
        if !self.realism_enabled() {
            return (Vec::new(), Vec::new());
        }
        let contracts = self
            .realism
            .sponsorships
            .contracts
            .iter()
            .map(|contract| SponsorContractView {
                id: contract.id.clone(),
                sponsor_label: self.realism_label(&contract.sponsor_id),
                recipient_label: contract.resolved_recipient_id.as_deref().map_or_else(
                    || self.realism_label(&contract.recipient_id),
                    |actor| self.realism_label(actor),
                ),
                kind: contract.kind.clone(),
                amount_cents: contract.amount_cents,
                payments_total: contract.payments_total,
                payments_made: contract.payments_made,
                total_paid_cents: contract.total_paid_cents,
                started_at_ms: contract.started_at_ms,
                next_payment_at_ms: contract.next_payment_at_ms,
                ends_at_ms: contract.ends_at_ms,
                status: contract.status.clone(),
                season_index: contract.season_index,
            })
            .collect();
        let stories = self
            .realism
            .sponsorships
            .stories
            .iter()
            .map(|story| SponsorStoryView {
                id: story.id,
                contract_id: story.contract_id.clone(),
                kind: story.kind.clone(),
                sponsor_label: story.sponsor_label.clone(),
                recipient_label: story.recipient_label.clone(),
                summary: story.summary.clone(),
                season_index: story.season_index,
                at_ms: story.at_ms,
            })
            .collect();
        (contracts, stories)
    }

    /// Sponsor contracts involving a firm (recipient or resolved recipient).
    #[must_use]
    pub fn sponsor_contracts_for_firm(&self, firm_id: &str) -> Vec<SponsorContractView> {
        if !self.realism_enabled() {
            return Vec::new();
        }
        let canonical = self.canonical_firm_id(firm_id);
        let actor = self.firm_actor_id(&canonical);
        let (contracts, _) = self.sponsorship_view();
        contracts
            .into_iter()
            .filter(|view| {
                let contract = self
                    .realism
                    .sponsorships
                    .contracts
                    .iter()
                    .find(|item| item.id == view.id);
                contract.is_some_and(|item| {
                    item.recipient_id == canonical
                        || item.recipient_id == firm_id
                        || item.sponsor_id == canonical
                        || item.sponsor_id == firm_id
                        || actor.as_deref().is_some_and(|actor| {
                            item.resolved_recipient_id.as_deref() == Some(actor)
                        })
                })
            })
            .collect()
    }
}
