import type {
  AgentPublicProfileView,
  LeaderboardItem,
  RivalProfileResponse,
  RivalView,
  RivalryLedgerEntry,
} from '../api/types'

export function makeAgent(overrides: Partial<AgentPublicProfileView> = {}): AgentPublicProfileView {
  const id = overrides.id ?? 'firm_0001'
  const name = overrides.name ?? 'Aurora Capital'
  return {
    id,
    slug: id,
    name,
    archetype: 'flipper',
    archetype_label: 'Flipper',
    initials: 'AC',
    avatar_color: '#806cf5',
    tagline: 'Fast flips, clean exits.',
    bio: 'A generated firm competing on momentum and spread capture.',
    strategy_traits: ['patient', 'spread_aware'],
    home_categories: ['rifles', 'cases'],
    risk_profile: 'balanced',
    capital_tier: 2,
    status: 'active',
    is_former: false,
    is_analyst: false,
    joined_at_ms: 1_700_000_000_000,
    became_former_at_ms: null,
    tenure_ms: 86_400_000,
    public_stats: {
      prints: 12,
      volume_cents: 1_234_567,
      buy_cents: 700_000,
      sell_cents: 534_567,
      last_print_ms: 1_700_086_400_000,
      skus: ['crate-4090_stack', 'sticker-34_stack'],
    },
    recent_prints: [
      {
        tape_id: 42,
        world_time_ms: 1_700_086_400_000,
        sku: 'crate-4090_stack',
        item_name: 'CS20 Case',
        qty: 2,
        unit_price_cents: 5_000,
        gross_cents: 10_000,
        venue: 'market',
        role: 'buyer',
        counterparty_name: 'VAULT730 Store',
      },
    ],
    ...overrides,
  }
}

export function makeLeaderboardItem(overrides: Partial<LeaderboardItem> = {}): LeaderboardItem {
  const id = overrides.participant_id ?? 'firm_0001'
  const name = overrides.name ?? 'Aurora Capital'
  return {
    rank: 1,
    participant_id: id,
    participant_type: 'bot',
    name,
    initials: 'AC',
    avatar_color: '#806cf5',
    archetype: 'flipper',
    difficulty: null,
    division_id: 'gold',
    titles: [],
    net_worth_cents: 2_450_000,
    change_7d_cents: 120_000,
    week_score_cents: 95_000,
    external_inflow_cents: 1_000_000,
    status: 'active',
    ...overrides,
  }
}

export function makeRival(overrides: Partial<RivalView> = {}): RivalView {
  const firmId = overrides.firm_id ?? 'firm_0001'
  const name = overrides.name ?? 'Aurora Capital'
  return {
    firm_id: firmId,
    name,
    spokesperson: 'Ava Sterling',
    archetype: 'flipper',
    archetype_label: 'Flipper',
    initials: 'AC',
    avatar_color: '#806cf5',
    tagline: 'Fast flips, clean exits.',
    bio: 'A generated firm competing on momentum and spread capture.',
    home_categories: ['rifles', 'cases'],
    risk_profile: 'balanced',
    capital_tier: 2,
    capital_condition: 'deep',
    public_volume_cents: 765_432,
    public_prints: 12,
    net_worth_cents: 2_450_000,
    realized_pnl_cents: 145_000,
    unrealized_pnl_cents: 20_000,
    fees_cents: 12_500,
    weekly_budget_cents: 300_000,
    status: 'active',
    assigned_at_ms: 1_700_000_000_000,
    path: 'syndicate',
    ledger: {
      rival_id: firmId,
      shared_skus: ['crate-4090_stack'],
      profile_volume_cents: 500_000,
      rival_volume_cents: 765_432,
      profile_public_pnl_cents: 40_000,
      rival_public_pnl_cents: 85_000,
      profile_auction_wins: 1,
      rival_auction_wins: 2,
      profile_wanted_posts: 1,
      rival_wanted_posts: 2,
      first_shared_move: 'crate-4090_stack',
      rivalry_score: 140,
      rivalry_label: 'Tense',
      challenges_played: 2,
      challenges_won: 1,
    },
    challenges: [],
    messages: [
      {
        id: 1,
        rival_id: firmId,
        subject: 'Bought 4 cases',
        body: 'Aurora Capital added cases.',
        at_ms: 1_700_001_000_000,
        read: false,
      },
    ],
    ...overrides,
  }
}

/**
 * Firm-level public ledger summary matching `/api/rivals/{firm_id}`:
 * profile-relative fields are zero; firm public stats are real-derived.
 */
export function makePublicRivalLedger(
  firm: RivalView,
  overrides: Partial<RivalryLedgerEntry> = {},
): RivalryLedgerEntry {
  const hasActivity = firm.public_prints > 0 || firm.public_volume_cents > 0
  return {
    rival_id: firm.firm_id,
    shared_skus: hasActivity ? ['crate-4090_stack', 'sticker-34_stack'] : [],
    profile_volume_cents: 0,
    rival_volume_cents: firm.public_volume_cents,
    profile_public_pnl_cents: 0,
    rival_public_pnl_cents: hasActivity ? 85_000 : 0,
    profile_auction_wins: 0,
    rival_auction_wins: hasActivity ? 2 : 0,
    profile_wanted_posts: 0,
    rival_wanted_posts: hasActivity ? 2 : 0,
    first_shared_move: 'none',
    rivalry_score: 0,
    rivalry_label: 'Neutral',
    challenges_played: hasActivity ? 2 : 0,
    challenges_won: hasActivity ? 1 : 0,
    ...overrides,
  }
}

export function makeRivalProfile(overrides: Partial<RivalProfileResponse> = {}): RivalProfileResponse {
  const baseFirm = overrides.firm ?? makeRival()
  const firm: RivalView = {
    ...baseFirm,
    ledger: makePublicRivalLedger(baseFirm),
  }
  const hasActivity = firm.public_prints > 0
  return {
    recent_public_prints:
      overrides.recent_public_prints ??
      (hasActivity
        ? [
            {
              id: 1,
              world_time_ms: 1_700_086_400_000,
              sku: 'crate-4090_stack',
              qty: 2,
              unit_price_cents: 5_000,
              gross_cents: 10_000,
              venue: 'market',
              buyer_id: firm.firm_id,
              seller_id: 'vault_retail',
              side: 'buy',
              related_ids: [],
              big_print: false,
            },
          ]
        : []),
    ledger_with_profiles: [],
    npc_rivalries: [],
    revision: 3,
    world_time_ms: 1_700_086_400_000,
    ...overrides,
    firm,
  }
}
