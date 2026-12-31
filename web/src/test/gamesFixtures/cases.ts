import type {
  CompactOutcome,
  GameCaseCard,
  GameCaseDetail,
  GameCaseDropView,
  GameCasesOverview,
  GameFeedEntry,
  GameRecord,
  OpenGameCasesResult,
} from '../../api/games'
import { GAME_NOW, makeOutcome } from './shared'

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
