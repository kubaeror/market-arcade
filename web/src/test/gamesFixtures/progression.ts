import type {
  AchievementView,
  ClaimGameProgressionResult,
  EarnedTitleView,
  GameLeaderboardEntry,
  GameLeaderboardPage,
  GameProgressionView,
  GameStatsView,
  MissionView,
  PassTierView,
  SeasonInfo,
} from '../../api/games'
import { GAME_NOW } from './shared'

export function makeStats(overrides: Partial<GameStatsView> = {}): GameStatsView {
  return {
    lifetime: {
      cases_opened: 42,
      case_open_requests: 10,
      case_spend_cents: 105_000,
      case_prize_value_cents: 97_500,
      upgrade_attempts: 4,
      upgrade_wins: 1,
      upgrade_plan_wins: 0,
      upgrade_staked_value_cents: 20_000,
      upgrade_target_expected_value_cents: 60_000,
      upgrade_delivered_value_cents: 55_000,
      battles_played_highest: 5,
      battles_played_underdog: 2,
      battles_won_highest: 2,
      battles_won_underdog: 1,
      battle_entry_spend_cents: 35_000,
      battle_prize_value_cents: 40_000,
      largest_single_pull_value_cents: 125_000,
      largest_single_pull_at_ms: GAME_NOW,
      largest_upgrade_value_cents: 55_000,
      largest_upgrade_value_at_ms: GAME_NOW,
      best_upgrade_multiplier_bps: 5_500,
      best_upgrade_multiplier_at_ms: GAME_NOW,
      last_battle_win_at_ms: GAME_NOW,
      last_underdog_win_at_ms: GAME_NOW,
      knife_only_cases_opened: 8,
      family_counts: { standard: 20, seasonal: 5, chance_1: 5, chance_5: 4, chance_10: 3, coinflip_50_50: 3, ultra_0_1: 2 },
      pool_type_counts: { knife_only: 8, glove_only: 3, sticker_only: 4, agent_only: 2, charm_only: 1, weapon_only: 18, mixed: 6 },
    },
    season: {
      season_number: 12,
      season_index: 0,
      xp: 123,
      cases_opened: 12,
      knife_only_cases_opened: 3,
      upgrade_wins: 1,
      battle_wins: 2,
      underdog_wins: 1,
      largest_pull_value_cents: 125_000,
      largest_pull_at_ms: GAME_NOW,
      largest_upgrade_value_cents: 55_000,
      largest_upgrade_multiplier_bps: 5_500,
      largest_upgrade_at_ms: GAME_NOW,
      claimed_tier_count: 1,
      claimed_mission_count: 2,
      xp_at_ms: GAME_NOW,
      last_battle_win_at_ms: GAME_NOW,
      last_underdog_win_at_ms: GAME_NOW,
      last_upgrade_win_at_ms: GAME_NOW,
    },
    history_limit: 50,
    ...overrides,
  }
}

export function makeSeasonInfo(overrides: Partial<SeasonInfo> = {}): SeasonInfo {
  return {
    season_index: 0,
    season_number: 12,
    id: 'spring',
    name: 'Spring',
    theme: { palette: 'spring', icon: 'flower', accent: '#34d399' },
    started_at_ms: GAME_NOW - 86_400_000,
    ends_at_ms: GAME_NOW + 2 * 86_400_000 + 5 * 3_600_000,
    remaining_ms: 2 * 86_400_000 + 5 * 3_600_000,
    next_season_id: 'summer',
    day_index: 360,
    ...overrides,
  }
}

const PASS_THRESHOLDS = [100, 250, 450, 700, 1000, 1400, 1900, 2500, 3200, 4000]

export function makePassTier(overrides: Partial<PassTierView> = {}): PassTierView {
  const tier = overrides.tier ?? 1
  return {
    tier,
    xp_required: PASS_THRESHOLDS[tier - 1] ?? tier * 100,
    title_id: `game_title_tier_${tier}`,
    title_name: `Pass Title ${tier}`,
    unlocked: tier <= 3,
    claimed: tier === 1,
    ...overrides,
  }
}

export function makeMission(overrides: Partial<MissionView> = {}): MissionView {
  const index = overrides.id?.includes('upgrade')
    ? 2
    : overrides.id?.includes('battle')
      ? 3
      : overrides.id?.includes('underdog')
        ? 4
        : 0
  const counters = [
    'cases_opened',
    'knife_only_cases_opened',
    'upgrade_wins',
    'battle_wins',
    'underdog_wins',
  ] as const
  const targets = [25, 3, 3, 3, 1]
  const xpRewards = [200, 300, 300, 400, 500]
  return {
    id: `game_mission_spring_${counters[index]}`,
    season_id: 'spring',
    counter: counters[index],
    target: targets[index],
    progress: index === 0 ? 25 : 1,
    xp_reward: xpRewards[index],
    title_id: `game_badge_${counters[index]}`,
    title_name: `Mission Badge ${index + 1}`,
    complete: index === 0,
    claimed: false,
    ...overrides,
  }
}

export function makeAchievement(
  overrides: Partial<AchievementView> = {},
): AchievementView {
  return {
    id: 'game_achievement_first_case',
    name: 'First open',
    description: 'Open your first game case.',
    title_id: 'game_badge_first_open',
    title_name: 'First Opener',
    threshold: 1,
    progress: 1,
    earned: true,
    earned_at_ms: GAME_NOW - 60_000,
    ...overrides,
  }
}

export function makeEarnedTitle(overrides: Partial<EarnedTitleView> = {}): EarnedTitleView {
  return {
    id: 'game_title_tier_1',
    name: 'Pass Title 1',
    kind: 'title',
    earned_at_ms: GAME_NOW - 30_000,
    season_id: 'spring',
    ...overrides,
  }
}

export function makeProgressionView(
  overrides: Partial<GameProgressionView> = {},
): GameProgressionView {
  const achievements = Array.from({ length: 12 }, (_, index) =>
    makeAchievement({
      id: index === 0 ? 'game_achievement_first_case' : `game_achievement_${index + 1}`,
      name: index === 0 ? 'First open' : `Achievement ${index + 1}`,
      description: index === 0 ? 'Open your first game case.' : `Reach milestone ${index + 1}.`,
      title_id: `game_badge_${index + 1}`,
      title_name: `Achievement Badge ${index + 1}`,
      threshold: index === 0 ? 1 : index * 100,
      progress: index === 0 ? 1 : Math.min(index * 100, index * 50),
      earned: index === 0,
      earned_at_ms: index === 0 ? GAME_NOW - 60_000 : null,
    }),
  )
  const missions = Array.from({ length: 5 }, (_, index) => {
    const counters = [
      'cases_opened',
      'knife_only_cases_opened',
      'upgrade_wins',
      'battle_wins',
      'underdog_wins',
    ] as const
    const targets = [25, 3, 3, 3, 1]
    const xpRewards = [200, 300, 300, 400, 500]
    return makeMission({
      id: `game_mission_spring_${counters[index]}`,
      counter: counters[index],
      target: targets[index],
      progress: index === 0 ? 25 : 1,
      xp_reward: xpRewards[index],
      title_id: `game_badge_${counters[index]}`,
      title_name: `Mission Badge ${index + 1}`,
      complete: index === 0,
    })
  })
  return {
    season: makeSeasonInfo(),
    xp: 450,
    current_tier: 3,
    tiers: PASS_THRESHOLDS.map((_, index) => makePassTier({ tier: index + 1 })),
    missions,
    achievements,
    titles: [
      makeEarnedTitle(),
      makeEarnedTitle({
        id: 'game_badge_first_open',
        name: 'First Opener',
        kind: 'badge',
        earned_at_ms: GAME_NOW - 60_000,
        season_id: null,
      }),
    ],
    forfeiting_unclaimed_tiers: 2,
    forfeiting_unclaimed_missions: 1,
    forfeit_warning: '2 unlocked tiers and 1 completed mission forfeit at season rollover.',
    ...overrides,
  }
}

export function makeClaimResult(
  overrides: Partial<ClaimGameProgressionResult> = {},
): ClaimGameProgressionResult {
  return {
    claimed: true,
    target: { kind: 'pass_tier', tier: 3 },
    season_index: 0,
    title_id: 'game_title_tier_3',
    xp_awarded: 0,
    xp_total: 450,
    ...overrides,
  }
}

export function makeLeaderboardEntry(
  overrides: Partial<GameLeaderboardEntry> = {},
): GameLeaderboardEntry {
  return {
    rank: 1,
    actor_id: 'p_1',
    actor_kind: 'profile',
    display_name: 'Alice Trader',
    avatar_initials: 'AT',
    avatar_color: '#806cf5',
    value: 125_000,
    value_unit: 'cents',
    achieved_at_world_time_ms: GAME_NOW - 120_000,
    season_index: null,
    ...overrides,
  }
}

export function makeLeaderboardPage(
  overrides: Partial<GameLeaderboardPage> = {},
): GameLeaderboardPage {
  return {
    scope: 'lifetime',
    board: 'largest_pull',
    limit: 20,
    season: makeSeasonInfo(),
    entries: [
      makeLeaderboardEntry(),
      makeLeaderboardEntry({
        rank: 2,
        actor_id: 'p_2',
        display_name: 'Bob Collector',
        avatar_initials: 'BC',
        avatar_color: '#22c55e',
        value: 75_000,
        achieved_at_world_time_ms: GAME_NOW - 240_000,
      }),
    ],
    ...overrides,
  }
}
