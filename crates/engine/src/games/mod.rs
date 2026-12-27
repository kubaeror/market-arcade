//! VAULT730 Games Arcade engine primitives: shared intrinsic valuation,
//! exact-SKU prize minting, runtime catalog and bounded persisted state.

pub mod actor;
pub(crate) mod alerts;
pub mod battles;
pub mod cases;
pub mod catalog;
pub mod leaderboards;
pub mod prizes;
pub mod progression;
pub mod read_models;
pub mod results;
pub mod state;
pub mod upgrader;
pub(crate) mod validation;
pub mod value;

pub use actor::{GameActor, GameActorKind};
pub use battles::{
    BattleBotView, BattleCaseInfo, BattleOutcomeWire, BattleQuote, BattleRequest, BattleResult,
    BattleSeatResult, BattleTieBreakWire,
};
pub use cases::{OpenGameCasesRequest, OpenGameCasesResult, select_case_drop_entry};
pub use catalog::{
    BattleRulesView, CaseAvailability, CaseUnavailableReason, GameCaseCard, GameCaseDetail,
    GameCaseDropView, GameCaseLiveEconomics, GameCaseQuery, GameCaseSort, GameCasesOverview,
    GamesCatalog, SeasonInfoView, SortOrder, UpgraderRulesView,
};
pub use leaderboards::{
    GameLeaderboardBoard, GameLeaderboardEntry, GameLeaderboardPage, GameLeaderboardQuery,
    GameLeaderboardScope,
};
pub use prizes::{
    GamePrizeOutcome, OutcomeKind, RolledPrizeAttrs, UniqueCollisionSet, mint_exact_sku_prize,
    mint_exact_sku_prize_prepared, roll_exact_sku_prize_attrs,
};
pub use progression::{
    AchievementView, ClaimGameProgressionRequest, ClaimGameProgressionResult, EarnedTitleView,
    GameProgressionView, MissionView, PassTierView, ProgressionClaimTarget,
};
pub use read_models::{
    GameFeedPage, GameHistoryPage, GameStatsView, ProfileGameStatsView, SeasonProgressView,
};
pub use results::{
    GameAutoSellResult, GameResultItemError, GameResultItemKind, GameResultItemRef,
    GameResultSellLine, GameResultSellPreview, GameResultSellRequest, GameResultSellResult,
    GameResultSkippedGroup, GameResultSoldGroup, GameResultSoldLine,
};
pub use state::{
    BattleOutcomeRecord, BattleSeatRecord, BattleTieBreakRecord, BotGameStats, CompactOutcome,
    GAME_NPC_ACTORS_MAX, GAME_NPC_HISTORY_LIMIT, GameFeedEntry, GameOutcomeWire,
    GamePreferencesPatch, GameRecord, GameValidationIssue, GamesPreferences, GamesState,
    NpcGameActorState, ProfileGameStats, ProfileGamesState, SeasonProgress, UpgradeInputRecord,
    UpgradeStepRecord, validate_preferences_shape,
};
pub use upgrader::{
    UpgradeInputSummary, UpgradePreset, UpgradePreview, UpgradePreviewResult, UpgradeRequest,
    UpgradeResult, UpgradeStackInput, UpgradeStepPreview, UpgradeStepRequest, UpgradeStepResult,
    UpgraderTargetPage, UpgraderTargetRequest, UpgraderTargetView,
};
pub use value::{
    expected_float_premium_bps_exact, expected_intrinsic_sku_value_cents,
    expected_pattern_premium_bps_exact, intrinsic_instance_value_cents,
    intrinsic_instance_value_cents_for_meta, is_games_eligible_sku,
    usable_pricebook_reference_cents, world_expected_sku_value_cents,
    world_intrinsic_instance_value_cents, world_usable_reference_price_cents,
};

pub use domain::games::BattleMode;
