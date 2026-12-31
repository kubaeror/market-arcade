import type {
  GameOutcomeWire,
  GamesPreferences,
} from '../../api/games'
import type { MeResponse } from '../../api/types'
import { queryKeys } from '../../api/queryKeys'

export const GAME_NOW = 1_766_210_000_000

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
