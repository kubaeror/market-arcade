import type {
  AchievementView,
  BattleBotView,
  BattleCaseInfo,
  BattleOutcomeWire,
  BattleQuote,
  BattleResult,
  BattleSeatResult,
  CompactOutcome,
  GameCaseCard,
  GameCaseDetail,
  GameCaseDropView,
  ClaimGameProgressionResult,
  EarnedTitleView,
  GameCasesOverview,
  GameFeedEntry,
  GameLeaderboardEntry,
  GameLeaderboardPage,
  GameProgressionView,
  MissionView,
  PassTierView,
  GameOutcomeWire,
  GameRecord,
  GameResultSellPreview,
  GameResultSellResult,
  GamesPreferences,
  GameStatsView,
  OpenGameCasesResult,
  SeasonInfo,
  UpgradeInputSummary,
  UpgradePreview,
  UpgradePreviewResult,
  UpgradeResult,
  UpgradeStepPreview,
  UpgradeStepResult,
  UpgraderTargetPage,
  UpgraderTargetView,
} from '../api/games'
import type { InventoryItem, MeResponse } from '../api/types'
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

export function makeBattleCaseInfo(
  overrides: Partial<BattleCaseInfo> = {},
): BattleCaseInfo {
  return {
    id: 'gcase_0001',
    name: 'Standard Alpha Case',
    price_cents: 2_500,
    rarity: 'common',
    pool_type: 'mixed',
    available: true,
    unavailable_reason: null,
    theme: {
      palette: 'violet',
      icon: 'sparkles',
      accent: '#80a0ff',
      hero_skus: ['skin-ak47-redline_ft_normal'],
    },
    ...overrides,
  }
}

export function makeBattleBot(overrides: Partial<BattleBotView> = {}): BattleBotView {
  return {
    firm_id: 'firm_1',
    actor_id: 'bot_1',
    name: 'Alpha Bot',
    archetype: 'momentum',
    initials: 'AB',
    avatar_color: '#806cf5',
    vault_balance_cents: 500_000,
    weekly_budget_remaining_cents: 100_000,
    ...overrides,
  }
}

export function makeBattleOutcomeWire(
  overrides: Partial<BattleOutcomeWire> = {},
): BattleOutcomeWire {
  return {
    case_index: 0,
    outcome: makeOutcome(),
    ...overrides,
  }
}

export function makeBattleSeatResult(
  overrides: Partial<BattleSeatResult> = {},
): BattleSeatResult {
  return {
    seat_index: 0,
    actor_id: 'p_1',
    actor_kind: 'profile',
    actor_name: 'Alice',
    is_winner: true,
    entry_fee_cents: 2_500,
    outcome_value_cents: 2_000,
    outcomes: [makeBattleOutcomeWire()],
    ...overrides,
  }
}

export function makeBattleQuote(overrides: Partial<BattleQuote> = {}): BattleQuote {
  const bot = makeBattleBot()
  return {
    valid: true,
    errors: [],
    mode: 'highest',
    case_ids: ['gcase_0001'],
    case_cards: [makeBattleCaseInfo()],
    entry_fee_cents: 2_500,
    opponents: 1,
    eligible_bots: [bot],
    selected_bots: [bot],
    can_execute: true,
    ...overrides,
  }
}

export function makeBattleResult(overrides: Partial<BattleResult> = {}): BattleResult {
  const playerSeat = makeBattleSeatResult()
  const botSeat = makeBattleSeatResult({
    seat_index: 1,
    actor_id: 'bot_1',
    actor_kind: 'bot',
    actor_name: 'Alpha Bot',
    is_winner: false,
    outcome_value_cents: 1_500,
    outcomes: [
      makeBattleOutcomeWire({
        outcome: makeOutcome({
          item_id: 'inst_bot',
          sku: 'skin-target',
          estimated_value_cents: 1_500,
          roll_bps: 5_000,
        }),
      }),
    ],
  })
  const seats = [playerSeat, botSeat]
  const total = seats.reduce((sum, seat) => sum + seat.outcome_value_cents, 0)
  return {
    record_id: 'game_000020',
    serial: 20,
    mode: 'highest',
    case_ids: ['gcase_0001'],
    case_cards: [makeBattleCaseInfo()],
    entry_fee_cents: 2_500,
    seats,
    winner_seat: 0,
    tie_break: null,
    player_net_cents: total - 2_500,
    player_outcome_value_cents: total,
    total_outcome_value_cents: total,
    message: 'Alice won the Highest case battle',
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
    message: 'Opened 1 x Case for $25.00',
    auto_sell: null,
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

export function makeCaseOpenRecord(
  overrides: Partial<Extract<GameRecord, { kind: 'case_open' }>> = {},
): Extract<GameRecord, { kind: 'case_open' }> {
  return {
    kind: 'case_open',
    id: 'game_000007',
    serial: 7,
    at_ms: GAME_NOW,
    world_time_ms: GAME_NOW,
    case_id: 'gcase_0001',
    family: 'standard',
    rarity: 'common',
    pool_type: 'mixed',
    qty: 2,
    price_per_open_cents: 2_500,
    total_cost_cents: 5_000,
    outcomes: [
      ['i', 'inst_1', 'skin-ak47-redline_ft_normal', 2_000, 4_200, 123_456, 'normal', 42],
      ['s', 'stk_1', 'sticker-mystery', 600, 9_000, null, null, null],
    ] as CompactOutcome[],
    total_estimated_value_cents: 2_600,
    best_value_cents: 2_000,
    big_pull_count: 0,
    ...overrides,
  }
}

export function makeUpgradeRecord(
  overrides: Partial<Extract<GameRecord, { kind: 'upgrade' }>> = {},
): Extract<GameRecord, { kind: 'upgrade' }> {
  return {
    kind: 'upgrade',
    id: 'game_000008',
    serial: 8,
    at_ms: GAME_NOW,
    world_time_ms: GAME_NOW,
    input_summaries: [
      {
        kind: 'instance',
        item_id: 'inst_old',
        sku: 'skin-input',
        qty: 1,
        total_intrinsic_value_cents: 1_000,
        cost_basis_cents: 900,
      },
    ],
    stake_value_cents: 1_000,
    consumed_basis_cents: 900,
    steps: [
      {
        step: 1,
        target_sku: 'skin-target',
        stake_value_cents: 1_000,
        target_expected_value_cents: 2_400,
        raw_chance_bps: 3_958,
        chance_bps: 3_958,
        roll_bps: 1_200,
        won: true,
      },
    ],
    won: true,
    terminal_step: 1,
    delivered: ['i', 'inst_new', 'skin-target', 5_000, 1_200, 222_222, 'doppler', 7],
    delivered_expected_value_cents: 5_000,
    delivered_actual_value_cents: 5_100,
    ...overrides,
  }
}

export function makeBattleRecord(
  overrides: Partial<Extract<GameRecord, { kind: 'battle' }>> = {},
): Extract<GameRecord, { kind: 'battle' }> {
  return {
    kind: 'battle',
    id: 'game_000009',
    serial: 9,
    at_ms: GAME_NOW,
    world_time_ms: GAME_NOW,
    mode: 'underdog',
    case_ids: ['gcase_0001'],
    entry_fee_cents: 2_500,
    seats: [
      {
        seat_index: 0,
        actor_id: 'p_1',
        actor_kind: 'profile',
        actor_name: 'Alice',
        outcome_value_cents: 2_000,
        outcomes: [
          {
            case_index: 0,
            roll_bps: 4_200,
            outcome: ['i', 'inst_b1', 'skin-ak47-redline_ft_normal', 2_000, 4_200, null, null, null],
          },
        ],
      },
      {
        seat_index: 1,
        actor_id: 'bot_1',
        actor_kind: 'bot',
        actor_name: 'Bot One',
        outcome_value_cents: 3_000,
        outcomes: [
          {
            case_index: 0,
            roll_bps: 5_000,
            outcome: ['i', 'inst_b2', 'skin-target', 3_000, 5_000, null, null, null],
          },
        ],
      },
    ],
    winner_seat: 0,
    tie_break: null,
    player_net_cents: -500,
    player_outcome_value_cents: 2_000,
    ...overrides,
  }
}

export function makeFeedEntry(overrides: Partial<GameFeedEntry> = {}): GameFeedEntry {
  return {
    id: 'feed_1',
    at_ms: GAME_NOW,
    world_time_ms: GAME_NOW,
    kind: 'battle_win',
    actor_id: 'bot_1',
    actor_kind: 'bot',
    actor_name: 'Bot One',
    case_id: 'gcase_0001',
    case_rarity: 'common',
    pool_type: 'mixed',
    sku: 'skin-target',
    value_cents: 3_000,
    mode: 'underdog',
    big_pull: true,
    ...overrides,
  }
}

export function makeSellPreview(
  overrides: Partial<GameResultSellPreview> = {},
): GameResultSellPreview {
  return {
    lines: [
      {
        kind: 'instance',
        item_id: 'inst_1',
        sku: 'skin-ak47-redline_ft_normal',
        qty: 1,
        current_intrinsic_value_cents: 2_000,
        selected: true,
        skip_reason: null,
        buyback_unit_cents: 1_500,
        buyback_total_cents: 1_500,
        error: null,
      },
      {
        kind: 'instance',
        item_id: 'inst_2',
        sku: 'skin-target',
        qty: 1,
        current_intrinsic_value_cents: 8_000,
        selected: false,
        skip_reason: 'threshold_not_met',
        buyback_unit_cents: null,
        buyback_total_cents: null,
        error: null,
      },
    ],
    selected_count: 1,
    total_proceeds_cents: 1_500,
    wallet_vault_cents: 100_000,
    can_execute: true,
    ...overrides,
  }
}

export function makeInventoryItem(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return {
    kind: 'instance',
    id: 'inst_1',
    instance_id: 'inst_1',
    stack_id: null,
    sku: 'skin-ak47-redline_ft_normal',
    base_id: 'skin-ak47-redline',
    name: 'AK-47 | Redline',
    base_name: 'AK-47 | Redline',
    image: 'skin-ak47-redline.png',
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_classified',
    rarity_name: 'Classified',
    rarity_color: '#d32ce6',
    collection: null,
    collection_name: null,
    qty: 1,
    float_micro: 123_456,
    wear: 'ft',
    wear_name: 'Field-Tested',
    edition: 'normal',
    pattern_label: null,
    pattern_tier: null,
    stickers: [],
    locked: false,
    lock_kind: null,
    unlock_at_ms: null,
    escrow_order_id: null,
    status: 'available',
    cost_basis_cents: 1_000,
    unit_cost_cents: 1_000,
    value_cents: 1_000,
    unit_value_cents: 1_000,
    pnl_cents: 0,
    acquired_at_ms: 1,
    source: 'market',
    locker_id: null,
    effective_locker_id: null,
    tags: [],
    provenance_eligible: false,
    promo_purchase: false,
    ...overrides,
  }
}

export function makeStackInventoryItem(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return makeInventoryItem({
    kind: 'stack',
    id: 'stk_1',
    instance_id: null,
    stack_id: 'stk_1',
    sku: 'sticker-34_stack',
    base_id: 'sticker-34',
    name: 'Sticker | Mystery',
    base_name: 'Sticker | Mystery',
    image: 'sticker-34.png',
    category: 'stickers',
    category_name: 'Stickers',
    rarity: 'rarity_rare',
    rarity_name: 'High Grade',
    rarity_color: '#4b69ff',
    qty: 5,
    float_micro: null,
    wear: null,
    wear_name: null,
    edition: null,
    value_cents: 500,
    unit_value_cents: 100,
    cost_basis_cents: 250,
    unit_cost_cents: 50,
    ...overrides,
  })
}

export function makeUpgraderTarget(
  overrides: Partial<UpgraderTargetView> = {},
): UpgraderTargetView {
  return {
    sku: 'skin-awp-dragon-lore_fn_normal',
    name: 'AWP | Dragon Lore',
    category: 'rifles',
    rarity: 'rarity_ancient_weapon',
    image: 'skin-awp-dragon-lore.png',
    stackable: false,
    expected_value_cents: 20_000,
    advisory_chance_bps: 4_750,
    favorite: false,
    ...overrides,
  }
}

export function makeUpgraderTargetPage(
  overrides: Partial<UpgraderTargetPage> = {},
): UpgraderTargetPage {
  return {
    items: [makeUpgraderTarget()],
    total: 1,
    next_cursor: null,
    ...overrides,
  }
}

export function makeUpgradeInputSummary(
  overrides: Partial<UpgradeInputSummary> = {},
): UpgradeInputSummary {
  return {
    kind: 'instance',
    item_id: 'inst_1',
    sku: 'skin-ak47-redline_ft_normal',
    qty: 1,
    unit_intrinsic_value_cents: 10_000,
    total_intrinsic_value_cents: 10_000,
    cost_basis_cents: 9_000,
    ...overrides,
  }
}

export function makeUpgradeStepPreview(
  overrides: Partial<UpgradeStepPreview> = {},
): UpgradeStepPreview {
  return {
    step: 1,
    target_sku: 'skin-awp-dragon-lore_fn_normal',
    target_name: 'AWP | Dragon Lore',
    target_category: 'rifles',
    target_rarity: 'rarity_ancient_weapon',
    target_image: 'skin-awp-dragon-lore.png',
    target_expected_value_cents: 20_000,
    stake_value_cents: 10_000,
    raw_chance_bps: 4_750,
    chance_bps: 4_750,
    capped: false,
    expected_prize_value_cents: 9_500,
    ...overrides,
  }
}

export function makeUpgradePreview(overrides: Partial<UpgradePreview> = {}): UpgradePreview {
  return {
    input_summaries: [makeUpgradeInputSummary()],
    stake_value_cents: 10_000,
    expected_basis_cents: 9_000,
    eligible_units: 1,
    requested_units: 1,
    steps: [makeUpgradeStepPreview()],
    cumulative_success_bps: 4_750,
    cumulative_expected_prize_value_cents: 9_500,
    ...overrides,
  }
}

export function makeUpgradePreviewResult(
  overrides: Partial<UpgradePreviewResult> = {},
): UpgradePreviewResult {
  return {
    valid: true,
    errors: [],
    preview: makeUpgradePreview(),
    ...overrides,
  }
}

export function makeUpgradeStepResult(
  overrides: Partial<UpgradeStepResult> = {},
): UpgradeStepResult {
  return {
    step: 1,
    target_sku: 'skin-awp-dragon-lore_fn_normal',
    stake_value_cents: 10_000,
    target_expected_value_cents: 20_000,
    raw_chance_bps: 4_750,
    chance_bps: 4_750,
    expected_prize_value_cents: 9_500,
    roll_bps: 1_200,
    won: true,
    ...overrides,
  }
}

export function makeUpgradeResult(overrides: Partial<UpgradeResult> = {}): UpgradeResult {
  return {
    record_id: 'game_000010',
    serial: 10,
    won: true,
    input_summaries: [makeUpgradeInputSummary()],
    stake_value_cents: 10_000,
    expected_basis_cents: 9_000,
    consumed_basis_cents: 9_000,
    steps: [makeUpgradeStepResult()],
    terminal_step: 1,
    delivered: makeOutcome({
      item_id: 'inst_new',
      sku: 'skin-awp-dragon-lore_fn_normal',
      estimated_value_cents: 21_000,
      roll_bps: 1_200,
    }),
    delivered_expected_value_cents: 20_000,
    delivered_actual_intrinsic_value_cents: 21_000,
    message: 'Upgrade won: AWP | Dragon Lore',
    ...overrides,
  }
}

export function makeSellResult(
  overrides: Partial<GameResultSellResult> = {},
): GameResultSellResult {
  return {
    sold: [
      {
        kind: 'instance',
        item_id: 'inst_1',
        sku: 'skin-ak47-redline_ft_normal',
        qty: 1,
        current_intrinsic_value_cents: 2_000,
        proceeds_cents: 1_500,
        ledger_entry_id: 77,
      },
    ],
    skipped: [
      {
        kind: 'instance',
        item_id: 'inst_2',
        sku: 'skin-target',
        qty: 1,
        current_intrinsic_value_cents: 8_000,
        selected: false,
        skip_reason: 'threshold_not_met',
        buyback_unit_cents: null,
        buyback_total_cents: null,
        error: null,
      },
    ],
    total_proceeds_cents: 1_500,
    wallet_vault_after_cents: 101_500,
    sold_groups: [
      {
        sku: 'skin-ak47-redline_ft_normal',
        display_name: 'AK-47 | Redline (Field-Tested)',
        qty: 1,
        proceeds_cents: 1_500,
      },
    ],
    skipped_groups: [
      {
        sku: 'skin-target',
        display_name: 'AK-47 | Target',
        qty: 1,
        reason: 'threshold_not_met',
      },
    ],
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
