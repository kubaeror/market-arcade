import type {
  AgentPublicProfileView,
  FactionView,
  LegacyHallResponse,
  LeaderboardItem,
  NarrativeArcView,
  NarrativesResponse,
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
    strategy_style: 'momentum',
    risk_tolerance_bps: 5_400,
    horizon_ticks: 96,
    career_tier: 1,
    promotions: 0,
    demotions: 0,
    reputation: 120,
    trust_bps: 6_400,
    parent_firm_id: null,
    lineage_root_id: id,
    aliases: [],
    rebrand_history: [],
    career_history: [],
    npc_rivalries: [],
    npc_challenges: [],
    faction_id: null,
    faction_name: null,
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
    strategy_style: 'momentum',
    risk_tolerance_bps: 5_400,
    horizon_ticks: 96,
    career_tier: 1,
    reputation: 120,
    trust_bps: 6_400,
    parent_firm_id: null,
    aliases: [],
    faction_id: null,
    faction_name: null,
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
      first_shared_move: 'profile',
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
    npc_challenges: [],
    revision: 3,
    world_time_ms: 1_700_086_400_000,
    ...overrides,
    firm,
  }
}

export function makeFaction(overrides: Partial<FactionView> = {}): FactionView {
  return {
    id: 'faction_obsidian',
    name: 'Obsidian Cartel',
    kind: 'syndicate',
    motto: 'Liquidity is leverage.',
    alignment_traits: ['liquidity', 'contrarian'],
    member_ids: ['firm_0001', 'firm_0002'],
    archived_member_ids: [],
    member_count: 2,
    active_member_count: 2,
    archived_member_count: 0,
    member_accounts: 2,
    leader_id: 'firm_0001',
    public_volume_cents: 765_432,
    public_prints: 12,
    trade_count: 12,
    influence_bps: 6_000,
    created_at_ms: 1_700_000_000_000,
    updated_at_ms: 1_700_086_400_000,
    ...overrides,
  }
}

export function makeNarrativeArc(overrides: Partial<NarrativeArcView> = {}): NarrativeArcView {
  return {
    id: 'arc_12',
    season_index: 12,
    title: 'Season 13: Rotating Rotation',
    theme: 'Liquidity Tide',
    rotation: 'Rotation',
    campaign: 'Season 13 Campaign',
    leader_faction_id: 'faction_obsidian',
    leader_faction_name: 'Obsidian Cartel',
    summary: 'Season 13 — Obsidian Cartel leads the season book.',
    started_at_ms: 1_700_000_000_000,
    updated_at_ms: 1_700_086_400_000,
    ...overrides,
  }
}

export function makeNarratives(overrides: Partial<NarrativesResponse> = {}): NarrativesResponse {
  return {
    enabled: true,
    factions: [makeFaction()],
    inter_faction_flows: [],
    arcs: [makeNarrativeArc()],
    legacy_entry_count: 1,
    revision: 4,
    world_time_ms: 1_700_086_400_000,
    ...overrides,
  }
}

export function makeLegacyHall(overrides: Partial<LegacyHallResponse> = {}): LegacyHallResponse {
  return {
    enabled: true,
    entries: [
      {
        firm_id: 'firm_0002',
        slug: 'old-aurora-capital',
        name: 'Aurora Capital',
        archetype: 'flipper',
        status: 'retired',
        career_tier: 2,
        reputation: 240,
        trust_bps: 6_500,
        public_volume_cents: 123_456,
        public_prints: 7,
        aliases: ['Old Aurora Capital', 'old-aurora'],
        parent_firm_id: null,
        archived_at_ms: 1_700_090_000_000,
        obituary: 'Aurora Capital retired from active trading.',
        faction_id: 'faction_obsidian',
        faction_name: 'Obsidian Cartel',
      },
    ],
    obituaries: [],
    seasonal_arcs: [makeNarrativeArc()],
    season_champions: [],
    narrative_event_history: [],
    generated_at_ms: 1_700_100_000_000,
    revision: 5,
    world_time_ms: 1_700_100_000_000,
    ...overrides,
  }
}
