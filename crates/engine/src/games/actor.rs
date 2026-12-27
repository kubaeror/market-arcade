//! Actor resolution for actor-generic VAULT730 game execution (T54a).
//!
//! Player profiles and autonomous agent actors share the exact same game
//! rules, odds, EV/RTP, limits, escrow, promo, lock, idempotency and atomicity
//! contracts. Player-authored state (profile games history/stats/quests/
//! preferences/leaderboards/feed) stays isolated from autonomous agents, whose
//! bounded records live in `GamesState::npc_actors`.

use crate::error::WorldError;
use crate::world::World;

/// Kind of actor executing a game action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameActorKind {
    /// A player profile.
    Profile,
    /// An autonomous agent firm actor (non-profile venue account).
    Agent,
}

/// Resolved game actor context used by routes and engine bot paths alike.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameActor {
    /// Canonical actor id (profile id or agent actor id).
    pub id: String,
    /// Actor kind.
    pub kind: GameActorKind,
    /// Bounded display name.
    pub name: String,
    /// Active bot firm id for agent actors.
    pub firm_id: Option<String>,
}

impl GameActor {
    /// Whether this actor is a player profile.
    #[must_use]
    pub const fn is_profile(&self) -> bool {
        matches!(self.kind, GameActorKind::Profile)
    }

    /// Wire actor kind string used by records/feed/leaderboards.
    #[must_use]
    pub const fn actor_kind_str(&self) -> &'static str {
        match self.kind {
            GameActorKind::Profile => "profile",
            GameActorKind::Agent => "bot",
        }
    }

    /// Whether prize minting should skip profile-only auto-filing side effects.
    #[must_use]
    pub const fn bot_safe(&self) -> bool {
        !self.is_profile()
    }
}

impl World {
    /// Resolves a game actor id to an active player profile or an active
    /// autonomous agent firm actor.
    ///
    /// Unknown actors and inactive/retired/bankrupt agents fail structured
    /// (`ProfileNotFound` / `ProfileRetired`) without mutating state.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileNotFound`] for unknown ids and
    /// [`WorldError::ProfileRetired`] for retired profiles or inactive agents.
    pub fn resolve_game_actor(&self, actor_id: &str) -> Result<GameActor, WorldError> {
        if let Some(profile) = self.profile(actor_id) {
            if profile.retired {
                return Err(WorldError::ProfileRetired);
            }
            return Ok(GameActor {
                id: profile.id.clone(),
                kind: GameActorKind::Profile,
                name: profile.name.clone(),
                firm_id: None,
            });
        }
        let firm_id = self.firm_id_for_actor_alias(actor_id).or_else(|| {
            self.bots
                .bots
                .contains_key(actor_id)
                .then(|| actor_id.to_string())
        });
        let Some(firm_id) = firm_id else {
            if self.firm_actor_is_inactive(actor_id) {
                return Err(WorldError::ProfileRetired);
            }
            return Err(WorldError::ProfileNotFound);
        };
        let Some(bot) = self.bots.bots.get(&firm_id) else {
            return Err(WorldError::ProfileRetired);
        };
        if !bot.is_active() || self.firm_actor_is_inactive(&bot.actor_id) {
            return Err(WorldError::ProfileRetired);
        }
        let canonical = if bot.actor_id.trim().is_empty() {
            bot.id.clone()
        } else {
            bot.actor_id.trim().to_string()
        };
        let name = if bot.name.trim().is_empty() {
            bot.id.clone()
        } else {
            bot.name.clone()
        };
        Ok(GameActor {
            id: canonical,
            kind: GameActorKind::Agent,
            name,
            firm_id: Some(firm_id),
        })
    }
}
