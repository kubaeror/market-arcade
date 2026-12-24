//! Derived VAULT730 games leaderboards.
//!
//! Boards are computed on read from bounded per-profile stats and bounded bot
//! battle stats. No leaderboard cache or top-20 structure is persisted.

use serde::{Deserialize, Serialize};

use crate::error::WorldError;
use crate::games::catalog::SeasonInfoView;
use crate::games::progression::{current_season_number, effective_season_progress};
use crate::games::state::{BotGameStats, ProfileGameStats, SeasonProgress};
use crate::world::World;

/// Fixed default and maximum leaderboard page size.
const GAME_LEADERBOARD_DEFAULT_LIMIT: u32 = 20;
const GAME_LEADERBOARD_MAX_LIMIT: u32 = 20;

/// Leaderboard board selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameLeaderboardBoard {
    /// Largest single intrinsic outcome value (players only).
    #[default]
    LargestPull,
    /// Largest delivered Upgrader intrinsic value (players only).
    UpgraderValue,
    /// Best Upgrader delivered/initial stake multiplier in bps (players only).
    UpgraderMultiplier,
    /// Lifetime/season Case Battle wins (players and active bots).
    BattleWins,
    /// Lifetime/season Underdog case battle wins (players and active bots).
    UnderdogWins,
    /// Current-season Arcade Pass XP (players only).
    SeasonXp,
}

impl GameLeaderboardBoard {
    /// Documented value unit for this board.
    #[must_use]
    pub const fn value_unit(self) -> &'static str {
        match self {
            Self::LargestPull | Self::UpgraderValue => "cents",
            Self::UpgraderMultiplier => "bps",
            Self::BattleWins | Self::UnderdogWins => "wins",
            Self::SeasonXp => "xp",
        }
    }

    const fn includes_bots(self) -> bool {
        matches!(self, Self::BattleWins | Self::UnderdogWins)
    }
}

/// Leaderboard time scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GameLeaderboardScope {
    /// Lifetime bounded stats.
    #[default]
    Lifetime,
    /// Derived current-season progress.
    Season,
}

/// Leaderboard query request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GameLeaderboardQuery {
    /// Time scope (`lifetime` or `season`).
    pub scope: GameLeaderboardScope,
    /// Board selector.
    pub board: GameLeaderboardBoard,
    /// Page size (default 20, range 1..=20).
    #[serde(default)]
    pub limit: Option<u32>,
}

/// One derived leaderboard row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameLeaderboardEntry {
    /// One-based rank in the sorted page.
    pub rank: u32,
    /// Profile id or bot actor id.
    pub actor_id: String,
    /// `profile` or `bot`.
    pub actor_kind: String,
    /// Actor display name.
    pub display_name: String,
    /// Actor avatar initials when known.
    pub avatar_initials: Option<String>,
    /// Actor avatar color when known.
    pub avatar_color: Option<String>,
    /// Board value in [`Self::value_unit`] units.
    pub value: i64,
    /// Documented unit (`cents`, `bps`, `wins` or `xp`).
    pub value_unit: String,
    /// World time (ms) of the achievement (0 when never recorded).
    pub achieved_at_world_time_ms: i64,
    /// Current season cycle index for season scopes; `None` for lifetime.
    pub season_index: Option<u32>,
}

/// One derived leaderboard page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GameLeaderboardPage {
    /// Echoed time scope.
    pub scope: GameLeaderboardScope,
    /// Echoed board selector.
    pub board: GameLeaderboardBoard,
    /// Effective page size limit.
    pub limit: u32,
    /// Current season calendar info.
    pub season: Option<SeasonInfoView>,
    /// Ranked entries (at most `limit`).
    pub entries: Vec<GameLeaderboardEntry>,
}

fn u64_to_i64(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

fn profile_stats_entry(
    profile: &crate::profile::Profile,
    stats: &ProfileGameStats,
    board: GameLeaderboardBoard,
    season_index: Option<u32>,
) -> Option<GameLeaderboardEntry> {
    let (value, achieved_at) = match board {
        GameLeaderboardBoard::LargestPull => (
            stats.largest_single_pull_value_cents.max(0),
            stats.largest_single_pull_at_ms.max(0),
        ),
        GameLeaderboardBoard::UpgraderValue => (
            stats.largest_upgrade_value_cents.max(0),
            stats.largest_upgrade_value_at_ms.max(0),
        ),
        GameLeaderboardBoard::UpgraderMultiplier => {
            if stats.upgrade_staked_value_cents <= 0 {
                (0, 0)
            } else {
                (
                    stats.best_upgrade_multiplier_bps.max(0),
                    stats.best_upgrade_multiplier_at_ms.max(0),
                )
            }
        }
        GameLeaderboardBoard::BattleWins => (
            u64_to_i64(
                stats
                    .battles_won_highest
                    .saturating_add(stats.battles_won_underdog),
            ),
            stats.last_battle_win_at_ms.max(0),
        ),
        GameLeaderboardBoard::UnderdogWins => (
            u64_to_i64(stats.battles_won_underdog),
            stats.last_underdog_win_at_ms.max(0),
        ),
        GameLeaderboardBoard::SeasonXp => (0, 0),
    };
    if value <= 0 {
        return None;
    }
    Some(GameLeaderboardEntry {
        rank: 0,
        actor_id: profile.id.clone(),
        actor_kind: "profile".to_string(),
        display_name: profile.name.clone(),
        avatar_initials: Some(profile.avatar.initials.clone()),
        avatar_color: Some(profile.avatar.color.clone()),
        value,
        value_unit: board.value_unit().to_string(),
        achieved_at_world_time_ms: achieved_at,
        season_index,
    })
}

fn profile_season_entry(
    profile: &crate::profile::Profile,
    season: &SeasonProgress,
    board: GameLeaderboardBoard,
    season_index: u32,
) -> Option<GameLeaderboardEntry> {
    let (value, achieved_at) = match board {
        GameLeaderboardBoard::LargestPull => (
            season.largest_pull_value_cents.max(0),
            season.largest_pull_at_ms.max(0),
        ),
        GameLeaderboardBoard::UpgraderValue => (
            season.largest_upgrade_value_cents.max(0),
            season.largest_upgrade_at_ms.max(0),
        ),
        GameLeaderboardBoard::UpgraderMultiplier => (
            season.largest_upgrade_multiplier_bps.max(0),
            season.largest_upgrade_at_ms.max(0),
        ),
        GameLeaderboardBoard::BattleWins => (
            u64_to_i64(season.battle_wins),
            season.last_battle_win_at_ms.max(0),
        ),
        GameLeaderboardBoard::UnderdogWins => (
            u64_to_i64(season.underdog_wins),
            season.last_underdog_win_at_ms.max(0),
        ),
        GameLeaderboardBoard::SeasonXp => (u64_to_i64(season.xp), season.xp_at_ms.max(0)),
    };
    if value <= 0 {
        return None;
    }
    Some(GameLeaderboardEntry {
        rank: 0,
        actor_id: profile.id.clone(),
        actor_kind: "profile".to_string(),
        display_name: profile.name.clone(),
        avatar_initials: Some(profile.avatar.initials.clone()),
        avatar_color: Some(profile.avatar.color.clone()),
        value,
        value_unit: board.value_unit().to_string(),
        achieved_at_world_time_ms: achieved_at,
        season_index: Some(season_index),
    })
}

fn bot_entry(
    firm: &crate::sim::bots::BotFirm,
    stats: &BotGameStats,
    board: GameLeaderboardBoard,
    scope: GameLeaderboardScope,
    season_number: u64,
    season_index: Option<u32>,
) -> Option<GameLeaderboardEntry> {
    if !firm.is_active() || firm.is_analyst {
        return None;
    }
    let (value, achieved_at) = match (scope, board) {
        (GameLeaderboardScope::Lifetime, GameLeaderboardBoard::BattleWins) => {
            (u64_to_i64(stats.battle_wins), stats.last_battle_win_at_ms.max(0))
        }
        (GameLeaderboardScope::Lifetime, GameLeaderboardBoard::UnderdogWins) => (
            u64_to_i64(stats.underdog_wins),
            stats.last_underdog_win_at_ms.max(0),
        ),
        (GameLeaderboardScope::Season, GameLeaderboardBoard::BattleWins) => {
            if stats.season_number != season_number {
                (0, 0)
            } else {
                (
                    u64_to_i64(stats.season_battle_wins),
                    stats.season_last_battle_win_at_ms.max(0),
                )
            }
        }
        (GameLeaderboardScope::Season, GameLeaderboardBoard::UnderdogWins) => {
            if stats.season_number != season_number {
                (0, 0)
            } else {
                (
                    u64_to_i64(stats.season_underdog_wins),
                    stats.season_last_underdog_win_at_ms.max(0),
                )
            }
        }
        _ => return None,
    };
    if value <= 0 {
        return None;
    }
    let actor_id = if firm.actor_id.trim().is_empty() {
        firm.id.clone()
    } else {
        firm.actor_id.clone()
    };
    let display_name = if firm.name.trim().is_empty() {
        firm.id.clone()
    } else {
        firm.name.clone()
    };
    Some(GameLeaderboardEntry {
        rank: 0,
        actor_id,
        actor_kind: "bot".to_string(),
        display_name,
        avatar_initials: (!firm.initials.is_empty()).then(|| firm.initials.clone()),
        avatar_color: (!firm.avatar_color.is_empty()).then(|| firm.avatar_color.clone()),
        value,
        value_unit: board.value_unit().to_string(),
        achieved_at_world_time_ms: achieved_at,
        season_index,
    })
}

impl World {
    /// Derives one bounded leaderboard page from profile/bot stats without
    /// mutating world state, consuming RNG or bumping revision.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::GamesUnavailable`] without an attached games
    /// artifact/catalog, [`WorldError::InvalidGameRequest`] when `limit` is
    /// outside `1..=20`, and catalog season errors.
    pub fn game_leaderboards(
        &self,
        query: &GameLeaderboardQuery,
    ) -> Result<GameLeaderboardPage, WorldError> {
        if !self.games_catalog.is_available() {
            return Err(WorldError::GamesUnavailable);
        }
        let limit = query.limit.unwrap_or(GAME_LEADERBOARD_DEFAULT_LIMIT);
        if !(1..=GAME_LEADERBOARD_MAX_LIMIT).contains(&limit) {
            return Err(WorldError::InvalidGameRequest(format!(
                "limit must be in 1..={GAME_LEADERBOARD_MAX_LIMIT}, got {limit}"
            )));
        }
        let season_info = self.games_catalog.current_season(self.world_time_ms)?;
        let current_season_number = current_season_number(self.world_time_ms);
        let season_index = match query.scope {
            GameLeaderboardScope::Lifetime => None,
            GameLeaderboardScope::Season => Some(season_info.season_index),
        };

        let mut entries: Vec<GameLeaderboardEntry> = Vec::new();
        for profile in &self.profiles {
            if profile.retired {
                continue;
            }
            let Some(games) = self.games.profile(&profile.id) else {
                continue;
            };
            let entry = match query.scope {
                GameLeaderboardScope::Lifetime => profile_stats_entry(
                    profile,
                    &games.stats,
                    query.board,
                    None,
                ),
                GameLeaderboardScope::Season => {
                    let season = effective_season_progress(games, self.world_time_ms);
                    profile_season_entry(
                        profile,
                        &season,
                        query.board,
                        season_info.season_index,
                    )
                }
            };
            if let Some(entry) = entry {
                entries.push(entry);
            }
        }

        if query.board.includes_bots() {
            for (bot_id, stats) in &self.games.bot_stats {
                let Some(firm) = self.bots.bots.get(bot_id) else {
                    continue;
                };
                if let Some(entry) = bot_entry(
                    firm,
                    stats,
                    query.board,
                    query.scope,
                    current_season_number,
                    season_index,
                ) {
                    entries.push(entry);
                }
            }
        }

        entries.sort_by(|left, right| {
            right
                .value
                .cmp(&left.value)
                .then_with(|| {
                    left.achieved_at_world_time_ms
                        .cmp(&right.achieved_at_world_time_ms)
                })
                .then_with(|| left.actor_id.cmp(&right.actor_id))
                .then_with(|| left.actor_kind.cmp(&right.actor_kind))
        });
        entries.truncate(usize::try_from(limit).unwrap_or(usize::MAX));
        for (index, entry) in entries.iter_mut().enumerate() {
            entry.rank = u32::try_from(index + 1).unwrap_or(u32::MAX);
        }

        Ok(GameLeaderboardPage {
            scope: query.scope,
            board: query.board,
            limit,
            season: Some(season_info),
            entries,
        })
    }
}
