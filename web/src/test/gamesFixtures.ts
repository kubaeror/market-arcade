import type {
  GameCaseCard,
  GameCaseDetail,
  GameCaseDropView,
  GameCasesOverview,
  GameOutcomeWire,
  GamesPreferences,
  GameStatsView,
  OpenGameCasesResult,
} from '../api/games'
import type { MeResponse } from '../api/types'
import { queryKeys } from '../api/queryKeys'

export const GAME_NOW = 1_766_210_000_000

export function makeCard(overrides: Partial<GameCaseCard> = {}): GameCaseCard {
  return {
    id: 'gcase_0001',
    name: 'Standard Alpha Case',
    description: 'A classic multi-tier standard case.',
    family: 'standard',
    rarity: 'common',
    pool_type: 'mixed',
    season_id: null,
    event_tag: null,
    price_cents: 2_500,
    top_chance_bps: 250,
    theme: {
      palette: 'violet',
      icon: 'sparkles',
      accent: '#80a0ff',
      hero_skus: ['skin-ak47-redline_ft_normal'],
    },
    tags: ['classic', 'starter'],
    available: true,
    unavailable_reason: null,
    reference_ev_cents: 2_250,
    reference_rtp_bps: 9_000,
    live_ev_cents: 2_300,
    live_rtp_bps: 9_200,
    drop_count: 2,
    pricing_source: 'pricebook_live_listing_median_price_cents',
    ...overrides,
  }
}

export function makeCasesOverview(
  overrides: Partial<GameCasesOverview> = {},
): GameCasesOverview {
  const first = makeCard()
  const seasonalLocked = makeCard({
    id: 'gcase_0099',
    name: 'Winter Archive Case',
    family: 'seasonal',
    rarity: 'epic',
    season_id: 'winter',
    available: false,
    unavailable_reason: 'season',
    price_cents: 4_000,
    top_chance_bps: 500,
  })
  const eventLocked = makeCard({
    id: 'gcase_0100',
    name: 'Boom Event Case',
    family: 'seasonal',
    rarity: 'mythic',
    season_id: 'spring',
    event_tag: 'boom:sticker_boom',
    available: false,
    unavailable_reason: 'event',
    price_cents: 7_500,
    top_chance_bps: 800,
  })
  return {
    available: true,
    games_version: '1.0.0',
    case_count: 100,
    current_season: {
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
    },
    case_of_day: first.id,
    cases: [first, seasonalLocked, eventLocked],
    upgrader_rules: {
      house_edge_bps: 500,
      max_chance_bps: 8_000,
      min_raw_chance_bps: 100,
      max_stake_units: 20,
      max_plan_steps: 5,
      presets: ['×1.5', '×2', '×5', '×10', '50/50'],
    },
    battle_rules: {
      modes: ['highest', 'underdog'],
      min_cases: 1,
      max_cases: 5,
      min_opponents: 1,
      max_opponents: 3,
    },
    ...overrides,
  }
}

export function makeDropEntries(): GameCaseDropView[] {
  return [
    {
      sku: 'skin-ak47-redline_ft_normal',
      name: 'AK-47 | Redline',
      image: 'skin-ak47-redline.png',
      category: 'rifles',
      rarity: 'rarity_legendary_weapon',
      stackable: false,
      probability_bps: 9_750,
      is_top_tier: false,
      expected_intrinsic_value_cents: 1_900,
      live_intrinsic_value_cents: 2_000,
    },
    {
      sku: 'skin-awp-dragon-lore_fn_normal',
      name: 'AWP | Dragon Lore',
      image: 'skin-awp-dragon-lore.png',
      category: 'rifles',
      rarity: 'rarity_ancient_weapon',
      stackable: false,
      probability_bps: 250,
      is_top_tier: true,
      expected_intrinsic_value_cents: 120_000,
      live_intrinsic_value_cents: 125_000,
    },
  ]
}

export function makeCaseDetail(
  overrides: Partial<GameCaseDetail> = {},
): GameCaseDetail {
  return {
    card: makeCard(),
    drop_table: makeDropEntries(),
    ...overrides,
  }
}

export function makePreferences(
  overrides: Partial<GamesPreferences> = {},
): GamesPreferences {
  return {
    favorite_case_ids: [],
    favorite_target_skus: [],
    instant_resolve: false,
    default_battle_mode: 'highest',
    auto_sell_threshold_cents: null,
    ...overrides,
  }
}

export function makeOutcome(overrides: Partial<GameOutcomeWire> = {}): GameOutcomeWire {
  return {
    kind: 'instance',
    item_id: 'inst_1',
    sku: 'skin-ak47-redline_ft_normal',
    estimated_value_cents: 2_000,
    roll_bps: 4_200,
    float_micro: 123_456,
    pattern_tier: 'normal',
    pattern_seed: 42,
    ...overrides,
  }
}

export function makeOpenResult(
  overrides: Partial<OpenGameCasesResult> = {},
): OpenGameCasesResult {
  return {
    record_id: 'game_000001',
    serial: 1,
    case_id: 'gcase_0001',
    qty: 1,
    price_per_open_cents: 2_500,
    total_cost_cents: 2_500,
    outcomes: [makeOutcome()],
    total_estimated_value_cents: 2_000,
    best_value_cents: 2_000,
    big_pull_count: 0,
    message: 'Opened 1 x gcase_0001 for 2500 cents',
    ...overrides,
  }
}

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

export function makeMe(overrides: Partial<MeResponse> = {}): MeResponse {
  return {
    id: 'p_1',
    name: 'Alice',
    avatar: { initials: 'AL', color: '#a34d7a' },
    difficulty: 'standard',
    created_at_ms: GAME_NOW,
    last_played_at_ms: null,
    retired: false,
    balances: { market_cents: 50_000, vault_cents: 100_000 },
    escrow: { market_cents: 0, vault_cents: 0 },
    net_worth_cents: 150_000,
    external_inflow_cents: 100_000,
    inventory_fvm_cents: 0,
    inventory_cost_basis_cents: 0,
    unrealized_pnl_cents: 0,
    realized_profit_cents: 0,
    debt_cents: 0,
    settings: {},
    flags: [],
    titles: [],
    achievements: [],
    lockers: [],
    auto_file_rules: [],
    lock_rules: {
      purchase_lock_ms: 0,
      reward_lock_ms: 0,
      offer_expiry_ms: 0,
      trade_lock_multiplier_default_bps: 10_000,
    },
    contacts: {},
    recent_notifications: [],
    recent_journal: [],
    ...overrides,
  }
}

export function jsonResponse(body: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => JSON.stringify(body),
  } as Response
}

export function errorResponse(
  code: string,
  message: string,
  status: number,
  extra: Record<string, unknown> = {},
) {
  return jsonResponse({ error: { code, message, ...extra } }, status)
}

export function envelope<T extends object>(data: T, revision = 3) {
  return { revision, world_time_ms: GAME_NOW, ...data }
}

export const gamesQueryKeys = queryKeys.games
