import type {
  BattleBotView,
  BattleCaseInfo,
  BattleOutcomeWire,
  BattleQuote,
  BattleResult,
  BattleSeatResult,
  GameRecord,
} from '../../api/games'
import { GAME_NOW, makeOutcome } from './shared'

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
