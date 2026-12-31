//! Bounded VAULT730 games state, persisted records and preferences.
//!
//! [`GamesState`] is serialized into the world snapshot only when non-empty
//! (`World::games` uses `skip_serializing_if`), so legacy and empty-scenario
//! snapshots stay byte-identical. All records use compact wire/page fields and
//! are validated structurally and by byte budget on snapshot load.

mod codec;
mod model;
mod validate;

pub use codec::{CompactOutcome, GameOutcomeWire};
pub use model::{
    BattleOutcomeRecord, BattleSeatRecord, BattleTieBreakRecord, BotGameStats, GAME_NPC_ACTORS_MAX,
    GAME_NPC_HISTORY_LIMIT, GameFeedEntry, GamePreferencesPatch, GameRecord, GameValidationIssue,
    GamesPreferences, GamesState, NpcGameActorState, ProfileGameStats, ProfileGamesState,
    SeasonProgress, UpgradeInputRecord, UpgradeStepRecord,
};
pub use validate::validate_preferences_shape;
