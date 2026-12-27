//! Challenge progress, templates and rival/challenge read views.

use super::super::state::RivalChallenge;
use super::types::{
    ChallengeProgressView, RivalChallengeTemplateView, RivalMessageView, RivalsResponse,
};
use super::{CHALLENGE_OFFER_WINDOW_MS, MAX_ACTIVE_CHALLENGES_PER_PROFILE};
use crate::error::WorldError;
use crate::world::World;

impl World {
    /// Current challenge progress view (pure).
    #[must_use]
    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    pub fn challenge_progress_view(
        &self,
        challenge: &RivalChallenge,
        now_ms: i64,
    ) -> ChallengeProgressView {
        let baseline = &challenge.baseline;
        let (current_value, required_value, rival_progress_value, progress_bps) =
            match challenge.objective.kind.as_str() {
                "realized_profit" => {
                    let stats = self
                        .player_progression(&challenge.profile_id)
                        .map(|p| p.stats.clone())
                        .unwrap_or_default();
                    let delta = stats
                        .realized_profit_cents
                        .saturating_sub(baseline.realized_profit_cents);
                    let min = challenge.objective.min_value_cents.unwrap_or(0);
                    let required = min.max(challenge.rival_target).max(1);
                    let progress =
                        crate::valuation::mul_div_sat(delta.max(0), 10_000, required.max(1))
                            .clamp(0, 10_000);
                    (delta, required, challenge.rival_target.max(0), progress)
                }
                "vault_purchase" => {
                    let stats = self
                        .player_progression(&challenge.profile_id)
                        .map(|p| p.stats.clone())
                        .unwrap_or_default();
                    let delta = stats
                        .vault_purchase_count
                        .saturating_sub(baseline.vault_purchase_count)
                        .cast_signed();
                    let required = i64::try_from(challenge.objective.count.max(1))
                        .unwrap_or(1)
                        .max(challenge.rival_target)
                        .max(1);
                    let progress = crate::valuation::mul_div_sat(delta.max(0), 10_000, required)
                        .clamp(0, 10_000);
                    (delta, required, challenge.rival_target.max(0), progress)
                }
                "quiet_trade" => {
                    let stats = self
                        .player_progression(&challenge.profile_id)
                        .map(|p| p.stats.clone())
                        .unwrap_or_default();
                    let delta = stats
                        .quiet_trade_count
                        .saturating_sub(baseline.quiet_trade_count)
                        .cast_signed();
                    let required = i64::try_from(challenge.objective.count.max(1))
                        .unwrap_or(1)
                        .max(challenge.rival_target)
                        .max(1);
                    let progress = crate::valuation::mul_div_sat(delta.max(0), 10_000, required)
                        .clamp(0, 10_000);
                    (delta, required, challenge.rival_target.max(0), progress)
                }
                "auction_win" => {
                    let stats = self
                        .player_progression(&challenge.profile_id)
                        .map(|p| p.stats.clone())
                        .unwrap_or_default();
                    let delta = stats
                        .auction_win_count
                        .saturating_sub(baseline.auction_win_count)
                        .cast_signed();
                    let required = i64::try_from(challenge.objective.count.max(1))
                        .unwrap_or(1)
                        .max(challenge.rival_target)
                        .max(1);
                    let progress = crate::valuation::mul_div_sat(delta.max(0), 10_000, required)
                        .clamp(0, 10_000);
                    (delta, required, challenge.rival_target.max(0), progress)
                }
                "hold_float_percent" => {
                    let stats = self
                        .player_progression(&challenge.profile_id)
                        .map(|p| p.stats.clone())
                        .unwrap_or_default();
                    let live = crate::progression::contacts::profile_max_float_share_bps(
                        self,
                        &challenge.profile_id,
                    );
                    let current = stats
                        .max_float_share_bps
                        .max(live)
                        .max(baseline.max_float_share_bps);
                    let objective_bps = i64::try_from(challenge.objective.count.max(1))
                        .unwrap_or(10)
                        .saturating_mul(100);
                    let required = objective_bps.max(challenge.rival_target).max(1);
                    let progress = crate::valuation::mul_div_sat(current.max(0), 10_000, required)
                        .clamp(0, 10_000);
                    (current, required, challenge.rival_target.max(0), progress)
                }
                "read_article" | "armory_pass" => {
                    let stats = self
                        .player_progression(&challenge.profile_id)
                        .map(|p| p.stats.clone())
                        .unwrap_or_default();
                    let (total, baseline_count) = if challenge.objective.kind == "read_article" {
                        (stats.read_article_count, baseline.read_article_count)
                    } else {
                        (stats.armory_pass_count, baseline.armory_pass_count)
                    };
                    let delta = total.saturating_sub(baseline_count).cast_signed();
                    let required = i64::try_from(challenge.objective.count.max(1))
                        .unwrap_or(1)
                        .max(challenge.rival_target)
                        .max(1);
                    let progress = crate::valuation::mul_div_sat(delta.max(0), 10_000, required)
                        .clamp(0, 10_000);
                    (delta, required, challenge.rival_target.max(0), progress)
                }
                _ => (0, 1, 0, 0),
            };
        let objective_met = current_value >= required_value;
        let offer_expired = challenge.status == "offered"
            && now_ms
                >= challenge
                    .created_at_ms
                    .saturating_add(CHALLENGE_OFFER_WINDOW_MS);
        let window_ended = challenge.ends_at_ms.is_some_and(|ends| now_ms >= ends);
        let status = if challenge.status == "offered" && offer_expired {
            "expired"
        } else if challenge.status == "active" && window_ended {
            if objective_met {
                "completed"
            } else {
                "expired"
            }
        } else {
            challenge.status.as_str()
        };
        let can_accept = status == "offered" && !offer_expired;
        let can_claim = matches!(status, "completed") || (status == "active" && objective_met);
        ChallengeProgressView {
            id: challenge.id.clone(),
            rival_id: challenge.rival_id.clone(),
            template_id: challenge.template_id.clone(),
            name: challenge.name.clone(),
            description: challenge.description.clone(),
            status: status.to_string(),
            objective_kind: challenge.objective.kind.clone(),
            target_count: challenge.objective.count,
            current_value,
            required_value,
            rival_progress_value,
            sponsor: challenge.sponsor.clone(),
            rewards: challenge.rewards.clone(),
            created_at_ms: challenge.created_at_ms,
            accepted_at_ms: challenge.accepted_at_ms,
            ends_at_ms: challenge.ends_at_ms,
            can_accept,
            can_claim,
            progress_bps,
        }
    }

    /// Template views for the challenge offer UI.
    #[must_use]
    pub fn rival_challenge_templates(&self) -> Vec<RivalChallengeTemplateView> {
        self.world_events
            .content
            .rival_challenges
            .iter()
            .map(|template| RivalChallengeTemplateView {
                id: template.id.clone(),
                name: template.name.clone(),
                description: template.description.clone(),
                duration_days: template.duration_days.max(1),
                objective_kind: template.objective.kind.clone(),
                target_count: template.objective.count,
                sponsor: template.sponsor.clone(),
            })
            .collect()
    }

    /// Rivals and challenge view for a profile (or public templates when no
    /// profile is supplied). Pure read: never mutates stored state.
    #[must_use]
    #[allow(clippy::too_many_lines, clippy::too_many_arguments)]
    pub fn rivals_view(&self, profile_id: Option<&str>, now_ms: i64) -> RivalsResponse {
        let Some(profile_id) = profile_id.filter(|id| self.profile(id).is_some()) else {
            return RivalsResponse {
                templates: self.rival_challenge_templates(),
                npc_rivalries: self.npc_rivalries_view(12),
                npc_rivalry_stats: self.npc_rivalry_stats(),
                npc_challenges: self.npc_challenges_view(12),
                ..RivalsResponse::default()
            };
        };
        let path = self.profile_rival_path(profile_id);
        let tier = self.profile_rival_tier(profile_id);
        let assignments = self
            .leagues
            .rival_assignments
            .get(profile_id)
            .cloned()
            .filter(|list| !list.is_empty())
            .unwrap_or_else(|| self.compute_rival_assignment(profile_id, &path, tier, now_ms));
        let all_challenges: Vec<ChallengeProgressView> = self
            .leagues
            .rival_challenges
            .iter()
            .filter(|challenge| challenge.profile_id == profile_id)
            .map(|challenge| self.challenge_progress_view(challenge, now_ms))
            .collect();
        let inbox: Vec<RivalMessageView> = self
            .leagues
            .rival_messages
            .iter()
            .filter(|message| message.profile_id == profile_id)
            .rev()
            .take(50)
            .map(|message| RivalMessageView {
                id: message.id,
                rival_id: message.rival_id.clone(),
                subject: message.subject.clone(),
                body: message.body.clone(),
                at_ms: message.at_ms,
                read: message.read,
            })
            .collect();
        let mut rivals = Vec::new();
        for assignment in &assignments {
            let Some(firm) = self.firm_profile(&assignment.firm_id) else {
                continue;
            };
            let stats = self.rival_public_tape_stats(&assignment.firm_id);
            let mut ledger = self.compute_rivalry_ledger(profile_id, &assignment.firm_id);
            let profile_stats = self.public_tape_stats(profile_id);
            let rival_stats = self.rival_public_tape_stats(&assignment.firm_id);
            ledger.profile_volume_cents = profile_stats.volume_cents;
            ledger.rival_volume_cents = rival_stats.volume_cents;
            let challenges = all_challenges
                .iter()
                .filter(|challenge| challenge.rival_id == assignment.firm_id)
                .cloned()
                .collect();
            let messages = inbox
                .iter()
                .filter(|message| message.rival_id == assignment.firm_id)
                .cloned()
                .collect();
            let mut view = self.rival_view(&firm, &stats, now_ms, challenges, messages);
            view.assigned_at_ms = assignment.assigned_at_ms;
            view.path.clone_from(&assignment.path);
            view.ledger = ledger;
            rivals.push(view);
        }
        RivalsResponse {
            profile_id: Some(profile_id.to_string()),
            path: Some(path),
            tier: Some(tier),
            rivals,
            challenges: all_challenges,
            templates: self.rival_challenge_templates(),
            inbox,
            npc_rivalries: self.npc_rivalries_view(12),
            npc_rivalry_stats: self.npc_rivalry_stats(),
            npc_challenges: self.npc_challenges_view(12),
        }
    }

    /// Validates active challenge limits.
    ///
    /// # Errors
    ///
    /// Returns `challenge_limit` when too many challenges are open.
    pub(super) fn challenge_status_allowed(&self, profile_id: &str) -> Result<(), WorldError> {
        let open_count = self
            .leagues
            .rival_challenges
            .iter()
            .filter(|challenge| {
                challenge.profile_id == profile_id
                    && matches!(challenge.status.as_str(), "offered" | "active")
            })
            .count();
        if open_count >= MAX_ACTIVE_CHALLENGES_PER_PROFILE {
            return Err(WorldError::ChallengeLimit {
                max: u32::try_from(MAX_ACTIVE_CHALLENGES_PER_PROFILE).unwrap_or(u32::MAX),
            });
        }
        Ok(())
    }
}
