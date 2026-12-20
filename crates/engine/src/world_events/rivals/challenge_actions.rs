//! Challenge offer/accept/decline/claim lifecycle and sponsor rewards.

use std::collections::BTreeMap;

use super::super::state::{ChallengeBaseline, MAX_RIVAL_CHALLENGES, RivalChallenge};
use super::{CHALLENGE_OFFER_WINDOW_MS, fnv1a};
use crate::error::WorldError;
use crate::ledger::LedgerKind;
use crate::progression::time::DAY_MS;
use crate::world::World;
use domain::enums::Wallet;
use domain::rng::splitmix64;

impl World {
    /// Creates a challenge offer from a rival (no entry fee). Deterministic
    /// limits: max 3 open/active challenges per profile and one open offer per
    /// rival; template cooldown is 7 days.
    ///
    /// # Errors
    ///
    /// Returns structured rival/challenge/profile errors or `challenge_limit`.
    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    pub fn offer_rival_challenge(
        &mut self,
        profile_id: &str,
        rival_id: &str,
        template_id: &str,
        now_ms: i64,
    ) -> Result<RivalChallenge, WorldError> {
        if self.profile(profile_id).is_none() {
            return Err(WorldError::ProfileNotFound);
        }
        if self.leagues.content.firm(rival_id).is_none() {
            return Err(WorldError::RivalNotFound(rival_id.to_string()));
        }
        let template = self
            .world_events
            .content
            .challenge_template(template_id)
            .cloned()
            .ok_or_else(|| WorldError::ChallengeNotFound(template_id.to_string()))?;
        let existing_open_rival = self.leagues.rival_challenges.iter().any(|challenge| {
            challenge.profile_id == profile_id
                && challenge.rival_id == rival_id
                && matches!(challenge.status.as_str(), "offered" | "active")
        });
        if existing_open_rival {
            return Err(WorldError::ChallengeLimit { max: 1 });
        }
        self.challenge_status_allowed(profile_id)?;
        let cooldown_cutoff = now_ms.saturating_sub(7 * DAY_MS);
        if self.leagues.rival_challenges.iter().any(|challenge| {
            challenge.profile_id == profile_id
                && challenge.template_id == template.id
                && challenge.created_at_ms > cooldown_cutoff
        }) {
            return Err(WorldError::ChallengeLimit { max: 1 });
        }
        let serial = self.leagues.next_challenge_serial;
        self.leagues.next_challenge_serial = serial.saturating_add(1);
        let id = format!("rch_{serial:06}");
        let challenge = RivalChallenge {
            id: id.clone(),
            profile_id: profile_id.to_string(),
            rival_id: rival_id.to_string(),
            template_id: template.id.clone(),
            name: template.name.clone(),
            description: template.description.clone(),
            objective: template.objective.clone(),
            sponsor: template.sponsor.clone(),
            rewards: template.rewards.clone(),
            status: "offered".to_string(),
            created_at_ms: now_ms,
            accepted_at_ms: None,
            ends_at_ms: None,
            completed_at_ms: None,
            claimed_at_ms: None,
            baseline: ChallengeBaseline::default(),
            rival_target: 0,
        };
        self.leagues.rival_challenges.push(challenge.clone());
        if self.leagues.rival_challenges.len() > MAX_RIVAL_CHALLENGES {
            let overflow = self.leagues.rival_challenges.len() - MAX_RIVAL_CHALLENGES;
            self.leagues.rival_challenges.drain(0..overflow);
        }
        let desc = self.render_challenge_description(&template.description, profile_id, rival_id);
        if let Some(stored) = self
            .leagues
            .rival_challenges
            .iter_mut()
            .find(|c| c.id == id)
        {
            stored.description.clone_from(&desc);
        }
        let rival_name = self
            .leagues
            .content
            .firm(rival_id)
            .map_or_else(|| rival_id.to_string(), |firm| firm.name.clone());
        let body = format!(
            "I'm putting up a 7-day {name}: {desc} No entry fee. Sponsor: {sponsor}. Accept if you're in.",
            name = template.name,
            sponsor = template.sponsor
        );
        self.push_rival_message(
            profile_id,
            rival_id,
            &format!("Challenge offer: {}", template.name),
            &body,
            now_ms,
        );
        self.record_rivalry_action(
            Some(profile_id),
            Some(rival_id),
            "challenge",
            None,
            0,
            &format!("Offered {}", template.name),
            now_ms,
        );
        self.revision = self.revision.saturating_add(1);
        let _ = rival_name;
        Ok(self
            .leagues
            .rival_challenges
            .iter()
            .find(|c| c.id == id)
            .cloned()
            .unwrap_or(challenge))
    }

    fn render_challenge_description(
        &self,
        template_desc: &str,
        profile_id: &str,
        rival_id: &str,
    ) -> String {
        let category = self
            .leagues
            .content
            .firm(rival_id)
            .and_then(|firm| firm.home_categories.first())
            .cloned()
            .unwrap_or_else(|| "skins".to_string());
        let mut ctx = BTreeMap::new();
        ctx.insert("category".to_string(), category);
        ctx.insert("rival".to_string(), rival_id.to_string());
        let _ = profile_id;
        Self::render_placeholders(template_desc, &ctx)
    }

    fn challenge_baseline(&self, profile_id: &str) -> ChallengeBaseline {
        let stats = self
            .player_progression(profile_id)
            .map(|p| p.stats.clone())
            .unwrap_or_default();
        let live = crate::progression::contacts::profile_max_float_share_bps(self, profile_id);
        ChallengeBaseline {
            realized_profit_cents: stats.realized_profit_cents,
            vault_purchase_count: stats.vault_purchase_count,
            quiet_trade_count: stats.quiet_trade_count,
            auction_win_count: stats.auction_win_count,
            max_float_share_bps: stats.max_float_share_bps.max(live),
        }
    }

    fn rival_target_for(&self, challenge: &RivalChallenge, profile_id: &str) -> i64 {
        let tier = self.profile_rival_tier(profile_id);
        let mixed = splitmix64(
            self.seed ^ fnv1a(challenge.id.as_bytes()) ^ fnv1a(challenge.rival_id.as_bytes()),
        );
        let span = |low: i64, high: i64| -> i64 {
            let low = low.max(0);
            let high = high.max(low);
            low + i64::try_from(mixed % u64::try_from(high - low + 1).unwrap_or(1)).unwrap_or(0)
        };
        match challenge.objective.kind.as_str() {
            "realized_profit" => span(100, 800 + i64::from(tier) * 300),
            "vault_purchase" | "quiet_trade" => span(
                1,
                i64::try_from(challenge.objective.count.max(1)).unwrap_or(1),
            ),
            "hold_float_percent" => span(300, 800),
            _ => 0,
        }
    }

    /// Accepts an offered challenge; the 7-day window starts at acceptance.
    ///
    /// # Errors
    ///
    /// Returns `challenge_not_found` or `challenge_not_available`.
    pub fn accept_rival_challenge(
        &mut self,
        profile_id: &str,
        challenge_id: &str,
        now_ms: i64,
    ) -> Result<RivalChallenge, WorldError> {
        let profile_owned = self
            .leagues
            .rival_challenges
            .iter()
            .find(|challenge| challenge.id == challenge_id)
            .cloned()
            .ok_or(WorldError::ChallengeNotFound(challenge_id.to_string()))?;
        if profile_owned.profile_id != profile_id {
            return Err(WorldError::ChallengeNotFound(challenge_id.to_string()));
        }
        if profile_owned.status != "offered" {
            return Err(WorldError::ChallengeNotAvailable(
                profile_owned.status.clone(),
            ));
        }
        if now_ms
            >= profile_owned
                .created_at_ms
                .saturating_add(CHALLENGE_OFFER_WINDOW_MS)
        {
            if let Some(stored) = self
                .leagues
                .rival_challenges
                .iter_mut()
                .find(|c| c.id == challenge_id)
            {
                stored.status = "expired".to_string();
            }
            return Err(WorldError::ChallengeNotAvailable("expired".to_string()));
        }
        let baseline = self.challenge_baseline(profile_id);
        let rival_target = self.rival_target_for(&profile_owned, profile_id);
        let duration_days = self
            .world_events
            .content
            .challenge_template(&profile_owned.template_id)
            .map_or(7, |template| template.duration_days.max(1));
        if let Some(stored) = self
            .leagues
            .rival_challenges
            .iter_mut()
            .find(|c| c.id == challenge_id)
        {
            stored.status = "active".to_string();
            stored.accepted_at_ms = Some(now_ms);
            stored.ends_at_ms = Some(now_ms.saturating_add(duration_days.saturating_mul(DAY_MS)));
            stored.baseline = baseline;
            stored.rival_target = rival_target;
        }
        self.record_rivalry_action(
            Some(profile_id),
            Some(&profile_owned.rival_id),
            "challenge",
            None,
            0,
            &format!("Accepted {}", profile_owned.name),
            now_ms,
        );
        self.revision = self.revision.saturating_add(1);
        self.leagues
            .rival_challenges
            .iter()
            .find(|c| c.id == challenge_id)
            .cloned()
            .ok_or(WorldError::ChallengeNotFound(challenge_id.to_string()))
    }

    /// Declines an offered challenge.
    ///
    /// # Errors
    ///
    /// Returns `challenge_not_found` or `challenge_not_available`.
    pub fn decline_rival_challenge(
        &mut self,
        profile_id: &str,
        challenge_id: &str,
        now_ms: i64,
    ) -> Result<RivalChallenge, WorldError> {
        let Some(challenge) = self
            .leagues
            .rival_challenges
            .iter()
            .find(|challenge| challenge.id == challenge_id && challenge.profile_id == profile_id)
            .cloned()
        else {
            return Err(WorldError::ChallengeNotFound(challenge_id.to_string()));
        };
        if challenge.status != "offered" {
            return Err(WorldError::ChallengeNotAvailable(challenge.status));
        }
        if let Some(stored) = self
            .leagues
            .rival_challenges
            .iter_mut()
            .find(|c| c.id == challenge_id)
        {
            stored.status = "declined".to_string();
        }
        self.record_rivalry_action(
            Some(profile_id),
            Some(&challenge.rival_id),
            "challenge",
            None,
            0,
            &format!("Declined {}", challenge.name),
            now_ms,
        );
        let body = "Offer declined. No hard feelings — the floor is open when you want a rematch.";
        self.push_rival_message(
            profile_id,
            &challenge.rival_id,
            "Challenge declined",
            body,
            now_ms,
        );
        self.revision = self.revision.saturating_add(1);
        self.leagues
            .rival_challenges
            .iter()
            .find(|c| c.id == challenge_id)
            .cloned()
            .ok_or(WorldError::ChallengeNotFound(challenge_id.to_string()))
    }

    /// Claims a completed challenge. Sponsor rewards are applied exactly once
    /// (cash rewards count as external inflows; titles use `award_title`).
    ///
    /// # Errors
    ///
    /// Returns `challenge_not_found` or `challenge_not_available`.
    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    pub fn claim_rival_challenge(
        &mut self,
        profile_id: &str,
        challenge_id: &str,
        now_ms: i64,
    ) -> Result<RivalChallenge, WorldError> {
        let Some(challenge) = self
            .leagues
            .rival_challenges
            .iter()
            .find(|challenge| challenge.id == challenge_id && challenge.profile_id == profile_id)
            .cloned()
        else {
            return Err(WorldError::ChallengeNotFound(challenge_id.to_string()));
        };
        if challenge.status == "claimed" {
            return Err(WorldError::ChallengeNotAvailable("claimed".to_string()));
        }
        if !matches!(challenge.status.as_str(), "active" | "completed") {
            return Err(WorldError::ChallengeNotAvailable(challenge.status));
        }
        let view = self.challenge_progress_view(&challenge, now_ms);
        if !(view.current_value >= view.required_value && view.can_claim) {
            if challenge.ends_at_ms.is_some_and(|ends| now_ms >= ends) {
                if let Some(stored) = self
                    .leagues
                    .rival_challenges
                    .iter_mut()
                    .find(|c| c.id == challenge_id)
                {
                    stored.status = "expired".to_string();
                }
                self.revision = self.revision.saturating_add(1);
            }
            return Err(WorldError::ChallengeNotAvailable("incomplete".to_string()));
        }
        let rewards = challenge.rewards.clone();
        for reward in &rewards {
            match reward.kind.as_str() {
                "cash" => {
                    let amount = reward.amount_cents.unwrap_or(0).max(0);
                    if amount == 0 {
                        continue;
                    }
                    let wallet = match reward.wallet.as_deref() {
                        Some("market") => Wallet::Market,
                        _ => Wallet::Vault,
                    };
                    let balance_after = {
                        let Some(profile) = self.profile_mut(profile_id) else {
                            continue;
                        };
                        let slot = profile.balances.get_mut(wallet);
                        *slot = slot.saturating_add(amount);
                        profile.external_inflow_cents =
                            profile.external_inflow_cents.saturating_add(amount);
                        *slot
                    };
                    self.push_ledger(
                        profile_id,
                        wallet,
                        amount,
                        balance_after,
                        LedgerKind::ExternalFlow,
                        Some(challenge.id.clone()),
                        "Rivalry challenge sponsor reward",
                        now_ms,
                    );
                    self.emit_mib(crate::mib::MibSignal::ExternalFlow {
                        profile_id: Some(profile_id.to_string()),
                        sku: None,
                        amount_cents: amount,
                        delta_bps: 0,
                        source: "rival_challenge_reward".to_string(),
                    });
                }
                "title" => {
                    if let Some(title_id) = &reward.title_id
                        && !title_id.is_empty()
                    {
                        let _ = self.award_title(profile_id, title_id, now_ms);
                    }
                }
                _ => {}
            }
        }
        if let Some(stored) = self
            .leagues
            .rival_challenges
            .iter_mut()
            .find(|c| c.id == challenge_id)
        {
            stored.status = "claimed".to_string();
            stored.completed_at_ms.get_or_insert(now_ms);
            stored.claimed_at_ms = Some(now_ms);
        }
        let world_time_ms = self.world_time_ms;
        if let Some(profile) = self.profile_mut(profile_id) {
            profile.push_notification(
                now_ms,
                world_time_ms,
                "rival_challenge_claimed",
                &format!("Challenge won: {}", challenge.name),
                &format!(
                    "Sponsor rewards from {} have been credited.",
                    challenge.sponsor
                ),
            );
        }
        self.record_rivalry_action(
            Some(profile_id),
            Some(&challenge.rival_id),
            "challenge",
            None,
            0,
            &format!("Won {}", challenge.name),
            now_ms,
        );
        self.revision = self.revision.saturating_add(1);
        self.leagues
            .rival_challenges
            .iter()
            .find(|c| c.id == challenge_id)
            .cloned()
            .ok_or(WorldError::ChallengeNotFound(challenge_id.to_string()))
    }
}
