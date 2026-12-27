import { describe, expect, it } from 'vitest'

import type {
  ConsensusSnapshot,
  CreditRatesView,
  InventoryItem,
  LeaderboardItem,
  MarketItemSummary,
  OfficeLayout,
  NewsArticle,
  OrderView,
  QuietLedgerEntry,
  RivalryLedgerEntry,
  TapeEntry,
  TradeJournalAnnotation,
  VaultIntakeResponse,
} from '../api/types'
import {
  formatLtvPercent,
  ltvGaugePercent,
  ltvTone,
  creditErrorGuidance,
  creditGaugeMarkers,
  collateralRequestFromItems,
  eligibleCollateralItems,
} from './credit'
import {
  annotateEntries,
  annotationsById,
  buildJournalEntries,
  computeJournalStats,
  filterJournalEntries,
  journalEntriesToCsv,
} from './journal'
import {
  capitalConditionLabel,
  capitalConditionTone,
  formatDrawdownBps,
  leaderboardFilterItems,
  leagueStatusTone,
  rivalrySummary,
  uniqueArchetypes,
} from './league'
import { splitPlainTextParagraphs, tapeTimeRangeFromMs, topMovers } from './news'
import {
  applyThemeToLayout,
  clearSlot,
  placeDecorAt,
  placeDisplayAt,
  placeFurniture,
} from './office'
import {
  formatSharesMicro,
  formatPredictionPercent,
  predictionBuyPayoff,
  predictionOutcomeLabel,
  predictionSellProceeds,
  predictionStatusTone,
} from './predictions'
import {
  INITIAL_REPLAY_STATE,
  buildReplayEvents,
  replayReducer,
  replaySnapshot,
  replayTimelineBounds,
} from './replay'
import {
  DEFAULT_SCREENER_COLUMNS,
  buildScreenerRows,
  computeScreenAlerts,
  computeScreenAlertsFromMatches,
  evaluateScreen,
  screenMatchesFromResults,
  type SavedScreen,
} from './screener'

const rates: CreditRatesView = {
  difficulty: 'standard',
  base_daily_rate_bps: 100,
  effective_daily_rate_bps: 100,
  utilization_bps: 2000,
  utilization_tighten_threshold_bps: 7000,
  max_ltv_bps: 5000,
  effective_max_ltv_bps: 5000,
  margin_call_ltv_bps: 6500,
  liquidation_ltv_bps: 8000,
  grace_period_ms: 21_600_000,
  origination_fee_bps: 100,
  liquidation_discount_bps: 1500,
  house_credit_budget_cents: 10_000_000,
  house_outstanding_cents: 1_000_000,
  house_available_cents: 9_000_000,
}

describe('prediction helpers', () => {
  it('formats micro-shares and prediction percentages', () => {
    expect(formatSharesMicro(1_500_000)).toBe('1.5')
    expect(formatSharesMicro(12_345_678)).toBe('12.35')
    expect(formatSharesMicro(999_999)).toBe('1')
    expect(formatPredictionPercent(62)).toBe('62%')
    expect(predictionStatusTone('closed')).toBe('warn')
    expect(predictionOutcomeLabel('void', null)).toContain('configured payout')
    expect(predictionOutcomeLabel('void', null, 50)).toContain('50¢')
  })

  it('computes buy scenario payoff from server preview values', () => {
    const payoff = predictionBuyPayoff({
      market_id: 'm1',
      side: 'yes',
      action: 'buy',
      amount_cents: 500,
      shares_micro: 800_000,
      avg_price_cents: 62,
      fee_cents: 5,
      total_debit_cents: 505,
      net_credit_cents: 0,
      new_price_yes_cents: 64,
      max_payout_cents: 800,
      balance_after_cents: 9_495,
      position_cost_after_cents: 505,
      cap_cents: 100_000,
    })
    expect(payoff.costCents).toBe(505)
    expect(payoff.maxPayoutCents).toBe(800)
    expect(payoff.profitIfWinCents).toBe(295)
    expect(payoff.lossIfLoseCents).toBe(-505)
    expect(
      predictionSellProceeds({
        market_id: 'm1',
        side: 'yes',
        action: 'sell',
        amount_cents: 0,
        shares_micro: 500_000,
        avg_price_cents: 60,
        fee_cents: 3,
        total_debit_cents: 0,
        net_credit_cents: 297,
        new_price_yes_cents: 59,
        max_payout_cents: 0,
        balance_after_cents: 10_000,
        position_cost_after_cents: 0,
        cap_cents: 100_000,
      }),
    ).toBe(297)
  })
})

describe('credit helpers', () => {
  it('formats LTV and classifies thresholds', () => {
    expect(formatLtvPercent(4200)).toBe('42.0%')
    expect(formatLtvPercent(null)).toBe('—')
    expect(ltvTone(4200, rates)).toBe('safe')
    expect(ltvTone(6500, rates)).toBe('warn')
    expect(ltvTone(8000, rates)).toBe('danger')
    expect(ltvGaugePercent(12_000)).toBe(100)
    expect(ltvGaugePercent(-100)).toBe(0)
    const markers = creditGaugeMarkers(rates)
    expect(markers.map((marker) => marker.id)).toEqual(['max', 'margin', 'liquidation'])
    expect(markers[0].positionPercent).toBe(50)
    expect(markers[2].positionPercent).toBe(80)
  })

  it('maps structured errors to user guidance', () => {
    expect(creditErrorGuidance('collateral_locked').title).toMatch(/locked/i)
    expect(creditErrorGuidance('ltv_exceeded', { ltv_bps: 6200, max_ltv_bps: 5000 }).guidance).toContain('62.0%')
    expect(creditErrorGuidance('ltv_exceeded', { max_ltv_bps: 5000 }).guidance).toContain('50.0%')
    expect(creditErrorGuidance('margin_grace_active').guidance).toMatch(/grace/i)
    expect(creditErrorGuidance('house_credit_budget_exceeded', { available_cents: 250 }).guidance).toContain('$2.50')
    expect(creditErrorGuidance('unknown_code').title).toMatch(/failed/i)
  })

  it('filters eligible collateral items', () => {
    const base: InventoryItem = {
      kind: 'instance',
      id: 'inst_1',
      instance_id: 'inst_1',
      stack_id: null,
      sku: 'sku',
      base_id: 'base',
      name: 'Item',
      base_name: 'Item',
      image: 'x.png',
      category: 'rifles',
      category_name: 'Rifles',
      rarity: 'rare',
      rarity_name: 'Rare',
      rarity_color: '#fff',
      collection: null,
      collection_name: null,
      qty: 1,
      float_micro: null,
      wear: null,
      wear_name: null,
      edition: null,
      pattern_label: null,
      pattern_tier: null,
      stickers: [],
      locked: false,
      lock_kind: null,
      unlock_at_ms: null,
      escrow_order_id: null,
      status: 'available',
      cost_basis_cents: 100,
      unit_cost_cents: 100,
      value_cents: 100,
      unit_value_cents: 100,
      pnl_cents: 0,
      acquired_at_ms: 0,
      source: 'market',
      locker_id: null,
      effective_locker_id: null,
      tags: [],
      provenance_eligible: false,
    }
    const pledged: InventoryItem = { ...base, id: 'inst_2' }
    const locked: InventoryItem = { ...base, id: 'inst_3', locked: true }
    const listed: InventoryItem = { ...base, id: 'inst_4', status: 'listed', escrow_order_id: 'ord_1' }
    const marketLocked: InventoryItem = {
      ...base,
      id: 'inst_market',
      locked: true,
      lock_scope: 'market',
      locked_market: true,
      locked_non_market: false,
      unlock_at_ms: 1_766_210_060_000,
      status: 'locked',
    }
    const vaultLocked: InventoryItem = {
      ...base,
      id: 'inst_vault',
      locked: true,
      lock_scope: 'non_market',
      locked_market: false,
      locked_non_market: true,
      unlock_at_ms: 1_766_210_060_000,
      status: 'locked',
    }
    const eligible = eligibleCollateralItems(
      [base, pledged, locked, listed, marketLocked, vaultLocked],
      ['inst_2'],
    )
    expect(eligible.map((item) => item.id)).toEqual(['inst_1', 'inst_market'])
    const key = { ...base, id: 'inst_key', sku: 'key-cs20_stack', tradable: false }
    expect(eligibleCollateralItems([base, key], []).map((item) => item.id)).toEqual(['inst_1'])
    expect(collateralRequestFromItems([base, key])).toEqual({
      instance_ids: ['inst_1'],
      stacks: [],
    })
  })
})

describe('league helpers', () => {
  const items: LeaderboardItem[] = [
    {
      rank: 1,
      participant_id: 'p_1',
      participant_type: 'profile',
      name: 'Alice',
      initials: 'A',
      avatar_color: '#fff',
      archetype: null,
      difficulty: 'standard',
      division_id: 'silver',
      titles: [],
      net_worth_cents: 100_000,
      change_7d_cents: 500,
      week_score_cents: null,
      external_inflow_cents: 70_000,
    },
    {
      rank: 2,
      participant_id: 'firm_whale',
      participant_type: 'bot',
      name: 'Maelstrom Capital',
      initials: 'MC',
      avatar_color: '#000',
      archetype: 'whale',
      difficulty: null,
      division_id: 'silver',
      titles: ['Corner King'],
      net_worth_cents: 900_000,
      change_7d_cents: -200,
      week_score_cents: 100,
      external_inflow_cents: 0,
    },
  ]

  it('labels capital conditions and statuses', () => {
    expect(capitalConditionLabel('deep')).toBe('Deep')
    expect(capitalConditionLabel('stretching')).toBe('Stretching')
    expect(capitalConditionLabel('thin')).toBe('Thin')
    expect(capitalConditionTone('stretching')).toBe('warn')
    expect(formatDrawdownBps(1250)).toBe('12.5%')
    expect(leagueStatusTone('inactive')).toBe('neutral')
    expect(leagueStatusTone('promoted')).toBe('profit')
  })

  it('filters leaderboard by type and archetype', () => {
    expect(leaderboardFilterItems(items, 'all', 'all')).toHaveLength(2)
    expect(leaderboardFilterItems(items, 'profiles', 'all').map((i) => i.participant_id)).toEqual(['p_1'])
    expect(leaderboardFilterItems(items, 'bots', 'whale')).toHaveLength(1)
    expect(leaderboardFilterItems(items, 'bots', 'unboxer')).toHaveLength(0)
    expect(uniqueArchetypes(items)).toEqual(['whale'])
  })

  it('summarizes rivalry ledger from server stats', () => {
    const ledger: RivalryLedgerEntry = {
      rival_id: 'firm_whale',
      shared_skus: ['sku_a'],
      profile_volume_cents: 50_000,
      rival_volume_cents: 80_000,
      profile_public_pnl_cents: 4_000,
      rival_public_pnl_cents: 1_000,
      profile_auction_wins: 1,
      rival_auction_wins: 0,
      profile_wanted_posts: 0,
      rival_wanted_posts: 1,
      first_shared_move: 'profile',
      rivalry_score: 40,
      rivalry_label: 'Fierce',
      challenges_played: 3,
      challenges_won: 2,
    }
    const summary = rivalrySummary(ledger)
    expect(summary.leader).toBe('profile')
    expect(summary.contests).toBe(3)
    expect(summary.profileWins).toBe(2)
    expect(summary.rivalWins).toBe(1)
    expect(summary.pnlEdgeCents).toBe(3_000)
  })
})

describe('screener helpers', () => {
  const marketItems: MarketItemSummary[] = [
    {
      sku: 'sku_a',
      base_id: 'base_a',
      name: 'AK Redline',
      base_name: 'AK Redline',
      category: 'rifles',
      category_name: 'Rifles',
      rarity: 'rare',
      rarity_name: 'Rare',
      rarity_color: '#fff',
      collection: null,
      collection_name: null,
      wear: null,
      wear_name: null,
      edition: null,
      kind: 'unique',
      stackable: false,
      image: 'a.png',
      liquidity_tier: 'high',
      tags: [],
      provenance_class: 'none',
      provenance_eligible: false,
      min_float_micro: null,
      max_float_micro: null,
      seed_price_cents: 1000,
      reference_price_cents: 1000,
      fvm_cents: 990,
      confidence_bps: 8000,
      last_price_cents: null,
      best_bid_cents: 900,
      best_ask_cents: 800,
      mid_cents: 850,
      spread_bps: 1000,
      change_24h_bps: 300,
      change_7d_bps: null,
      volume_24h_qty: 3,
      volume_24h_gross_cents: 2400,
      sparkline: [],
      discount_vs_reference_bps: 2000,
      demand: { score_bps: 12_000, label: 'heating' },
    },
  ]
  const consensus: ConsensusSnapshot[] = [
    {
      sku: 'sku_a',
      day: 1,
      current_price_cents: 1000,
      median_target_cents: 1200,
      low_target_cents: 900,
      high_target_cents: 1400,
      expected_change_bps: 2000,
      bullish_bps: 6200,
      bearish_bps: 2300,
      neutral_bps: 1500,
      confidence_bps: 5500,
      analyst_count: 6,
      estimates: [],
      updated_at_ms: 0,
    },
  ]
  const intake: VaultIntakeResponse = {
    categories: [],
    items: [
      {
        sku: 'sku_a',
        category: 'rifles',
        stock_units: 2,
        target_units_micro: 1_000_000,
        soft_cap_units: 4,
        hard_cap_units: 6,
        intake_state: 'open',
        category_state: 'open',
        demand_score_bps: 12_000,
        demand_label: 'heating',
        days_of_supply: 1,
      },
    ],
    total: 1,
    page: 1,
    per_page: 100,
    total_pages: 1,
    user_quota: null,
    quota_reset_at_ms: null,
    window_ms: 86_400_000,
    revision: 1,
    world_time_ms: 0,
  }

  it('builds screener rows joining consensus and intake', () => {
    const rows = buildScreenerRows(marketItems, consensus, intake)
    expect(rows).toHaveLength(1)
    expect(rows[0].intake_state).toBe('open')
    expect(rows[0].consensus_expected_change_bps).toBe(2000)
    expect(DEFAULT_SCREENER_COLUMNS).toContain('consensus_expected')
  })

  it('evaluates AND/OR conditions and alerts newly matching SKUs', () => {
    const rows = buildScreenerRows(marketItems, consensus, intake)
    const andConfig = {
      logic: 'and' as const,
      columns: [...DEFAULT_SCREENER_COLUMNS],
      conditions: [
        { id: 'c1', field: 'spread_bps' as const, op: 'gte' as const, value: '800' },
        { id: 'c2', field: 'intake_state' as const, op: 'eq' as const, value: 'open' },
      ],
    }
    expect(evaluateScreen(rows, andConfig)).toHaveLength(1)
    const orConfig = {
      ...andConfig,
      logic: 'or' as const,
      conditions: [
        { id: 'c1', field: 'spread_bps' as const, op: 'gte' as const, value: '9999' },
        { id: 'c2', field: 'demand_label' as const, op: 'contains' as const, value: 'heat' },
      ],
    }
    expect(evaluateScreen(rows, orConfig)).toHaveLength(1)
    const failing = {
      ...andConfig,
      conditions: [{ id: 'c1', field: 'spread_bps' as const, op: 'lte' as const, value: '100' }],
    }
    expect(evaluateScreen(rows, failing)).toHaveLength(0)

    const screens: SavedScreen[] = [
      {
        id: 's1',
        name: 'Discounts',
        config: andConfig,
        alertEnabled: true,
        createdAt: 0,
        updatedAt: 0,
      },
    ]
    const first = computeScreenAlerts(rows, screens, { seenByScreen: {} })
    expect(first.alerts).toHaveLength(0)
    expect(first.nextState.seenByScreen.s1).toEqual(['sku_a'])
    const second = computeScreenAlerts(rows, screens, first.nextState)
    expect(second.alerts).toHaveLength(0)
    const third = computeScreenAlerts(rows, screens, { seenByScreen: { s1: [] } })
    expect(third.alerts).toEqual([
      { screenId: 's1', screenName: 'Discounts', newSkus: ['sku_a'] },
    ])
  })

  it('does not treat placeholder screen summaries without skus as seen or as new matches', () => {
    const screens: SavedScreen[] = [
      {
        id: 's1',
        name: 'Discounts',
        config: {
          logic: 'and',
          columns: [...DEFAULT_SCREENER_COLUMNS],
          conditions: [],
        },
        alertEnabled: true,
        createdAt: 0,
        updatedAt: 0,
      },
    ]
    const placeholderMatches = screenMatchesFromResults([
      { id: 's1', total: 0 },
      { id: 'other', total: 2, skus: ['sku_x'] },
    ])
    expect(placeholderMatches).toEqual({ other: ['sku_x'] })
    const afterPlaceholder = computeScreenAlertsFromMatches(
      placeholderMatches,
      screens,
      { seenByScreen: { s1: ['sku_a'] } },
    )
    expect(afterPlaceholder.alerts).toEqual([])
    expect(afterPlaceholder.nextState.seenByScreen.s1).toEqual(['sku_a'])

    const realMatches = screenMatchesFromResults([
      { id: 's1', total: 2, skus: ['sku_a', 'sku_b'] },
    ])
    const afterReal = computeScreenAlertsFromMatches(
      realMatches,
      screens,
      afterPlaceholder.nextState,
    )
    expect(afterReal.alerts).toEqual([
      { screenId: 's1', screenName: 'Discounts', newSkus: ['sku_b'] },
    ])
  })

  it('ignores truncated screen summaries so seen state is preserved and no false alerts fire', () => {
    const screens: SavedScreen[] = [
      {
        id: 's1',
        name: 'Broad screen',
        config: {
          logic: 'and',
          columns: [...DEFAULT_SCREENER_COLUMNS],
          conditions: [],
        },
        alertEnabled: true,
        createdAt: 0,
        updatedAt: 0,
      },
    ]
    const previousSeen = { seenByScreen: { s1: ['sku_a', 'sku_b'] } }
    for (const truncated of [
      { id: 's1', total: 6000, skus: ['sku_a', 'sku_c'], skus_truncated: true },
      { id: 's1', total: 6000, skus: [], skus_truncated: true },
    ]) {
      const matches = screenMatchesFromResults([truncated])
      expect(matches).toEqual({})
      const result = computeScreenAlertsFromMatches(matches, screens, previousSeen)
      expect(result.alerts).toEqual([])
      expect(result.nextState.seenByScreen.s1).toEqual(['sku_a', 'sku_b'])
    }

    const completeMatches = screenMatchesFromResults([
      { id: 's1', total: 3, skus: ['sku_a', 'sku_b', 'sku_d'] },
    ])
    expect(completeMatches).toEqual({ s1: ['sku_a', 'sku_b', 'sku_d'] })
    const complete = computeScreenAlertsFromMatches(
      completeMatches,
      screens,
      previousSeen,
    )
    expect(complete.alerts).toEqual([
      { screenId: 's1', screenName: 'Broad screen', newSkus: ['sku_d'] },
    ])
    expect(complete.nextState.seenByScreen.s1).toEqual(['sku_a', 'sku_b', 'sku_d'])
  })

  it('detects alerts from server matched-sku summaries and preserves missing screens', () => {
    const screens: SavedScreen[] = [
      {
        id: 's1',
        name: 'Discounts',
        config: {
          logic: 'and',
          columns: [...DEFAULT_SCREENER_COLUMNS],
          conditions: [],
        },
        alertEnabled: true,
        createdAt: 0,
        updatedAt: 0,
      },
      {
        id: 's2',
        name: 'Muted',
        config: {
          logic: 'and',
          columns: [...DEFAULT_SCREENER_COLUMNS],
          conditions: [],
        },
        alertEnabled: false,
        createdAt: 0,
        updatedAt: 0,
      },
    ]
    const first = computeScreenAlertsFromMatches(
      { s1: ['sku_b', 'sku_a'], s2: ['sku_x'] },
      screens,
      { seenByScreen: {} },
    )
    expect(first.alerts).toEqual([])
    expect(first.nextState.seenByScreen.s1).toEqual(['sku_b', 'sku_a'])
    expect(first.nextState.seenByScreen.s2).toBeUndefined()
    const second = computeScreenAlertsFromMatches(
      { s1: ['sku_b', 'sku_a', 'sku_c'] },
      screens,
      { seenByScreen: { s1: ['sku_a'], s2: ['old'] } },
    )
    expect(second.alerts).toEqual([
      { screenId: 's1', screenName: 'Discounts', newSkus: ['sku_b', 'sku_c'] },
    ])
    expect(second.nextState.seenByScreen.s2).toEqual(['old'])
    const stalePlaceholder = computeScreenAlertsFromMatches(
      {},
      screens,
      { seenByScreen: { s1: ['sku_a'], s2: ['old'] } },
    )
    expect(stalePlaceholder.alerts).toEqual([])
    expect(stalePlaceholder.nextState.seenByScreen.s1).toEqual(['sku_a'])
  })
})

describe('journal helpers', () => {
  const tape: TapeEntry[] = [
    {
      id: 11,
      world_time_ms: 1_000_000,
      sku: 'sku_a',
      qty: 2,
      unit_price_cents: 500,
      gross_cents: 1000,
      venue: 'market',
      buyer_id: 'p_1',
      seller_id: 'bot_1',
      side: 'buy',
      big_print: false,
      fee_cents: 0,
    },
    {
      id: 12,
      world_time_ms: 2_000_000,
      sku: 'sku_b',
      qty: 1,
      unit_price_cents: 700,
      gross_cents: 700,
      venue: 'vault_retail',
      buyer_id: 'p_1',
      seller_id: 'vault',
      side: 'buy',
      big_print: false,
    },
    {
      id: 13,
      world_time_ms: 2_500_000,
      sku: 'sku_c',
      qty: 4,
      unit_price_cents: 100,
      gross_cents: 400,
      venue: 'market',
      buyer_id: 'bot_2',
      seller_id: 'p_2',
      side: 'buy',
      big_print: false,
    },
  ]
  const quiet: QuietLedgerEntry[] = [
    {
      id: 'qled_000001',
      deal_id: 'qdeal_1',
      profile_id: 'p_1',
      counterparty_id: 'bot_q',
      label: 'Collector',
      archetype: 'discreet_collector',
      initiator: 'profile',
      give_instances: [],
      give_stacks: [{ sku: 'sku_a', qty: 1 }],
      receive_instances: [],
      receive_stacks: [{ sku: 'sku_b', qty: 1 }],
      give_fvm_cents: 1000,
      receive_fvm_cents: 1300,
      give_value_cents: 1000,
      receive_value_cents: 1300,
      give_pct_bps: 10_000,
      receive_pct_bps: 10_000,
      cut_bps: 300,
      cut_cents: 30,
      profile_topup_cents: 0,
      counterparty_topup_cents: 0,
      realized_pnl_cents: 300,
      cash_income_cents: 300,
      received_cost_basis_cents: 1000,
      exposure_before: 0,
      exposure_after: 1,
      leaked: false,
      leak_tier: null,
      leaked_at_ms: null,
      at_ms: 3_000_000,
    },
  ]
  const annotations: TradeJournalAnnotation[] = [
    {
      entry_id: 'quiet-qled_000001',
      tags: ['Flip', 'Quiet exit'],
      note: 'Clean exit, "no leak"',
      thesis: 'Thin float',
      updated_at_ms: 1,
    },
    {
      entry_id: 'tape-11',
      tags: ['Flip'],
      note: '',
      thesis: '',
      updated_at_ms: 1,
    },
  ]

  it('builds entries from involved tape prints and quiet deals', () => {
    const entries = buildJournalEntries('p_1', tape, quiet)
    expect(entries.map((entry) => entry.id)).toEqual([
      'quiet-qled_000001',
      'tape-12',
      'tape-11',
    ])
    const view = annotateEntries(entries, annotationsById(annotations))
    expect(view[0].tags).toEqual(['Flip', 'Quiet exit'])
    expect(view[2].tags).toEqual(['Flip'])
  })

  it('filters by tag, venue, search and date range', () => {
    const view = annotateEntries(
      buildJournalEntries('p_1', tape, quiet),
      annotationsById(annotations),
    )
    expect(filterJournalEntries(view, { tag: 'flip' }).map((e) => e.id)).toEqual([
      'quiet-qled_000001',
      'tape-11',
    ])
    expect(filterJournalEntries(view, { tag: 'untagged' }).map((e) => e.id)).toEqual(['tape-12'])
    expect(filterJournalEntries(view, { venue: 'quiet' })).toHaveLength(1)
    expect(filterJournalEntries(view, { search: 'supreme' })).toHaveLength(0)
    expect(filterJournalEntries(view, { range: '24h', nowMs: 3_000_000 })).toHaveLength(3)
    expect(filterJournalEntries(view, { range: '24h', nowMs: 90_000_000 })).toHaveLength(0)
  })

  it('computes per-tag stats and CSV export', () => {
    const view = annotateEntries(
      buildJournalEntries('p_1', tape, quiet),
      annotationsById(annotations),
    )
    const stats = computeJournalStats(view)
    expect(stats.overall.count).toBe(3)
    expect(stats.overall.resolvedCount).toBe(1)
    expect(stats.overall.winRateBps).toBe(10_000)
    expect(stats.overall.pnlCents).toBe(300)
    expect(stats.overall.roiBps).toBe(3_000)
    const flip = stats.byTag.find((tag) => tag.tag.toLowerCase() === 'flip')
    expect(flip?.count).toBe(2)
    expect(flip?.pnlCents).toBe(300)
    expect(stats.byTag.some((tag) => tag.tag === 'untagged' && tag.count === 1)).toBe(true)

    const csv = journalEntriesToCsv(view)
    const lines = csv.split('\r\n')
    expect(lines[0]).toContain('entry_id,venue,item_name,sku,side')
    expect(lines[1]).toContain('quiet-qled_000001')
    expect(lines[1]).toContain('"Clean exit, ""no leak"""')
    expect(lines[1]).toContain('5.00')
    expect(lines[1]).toContain('3.00')
  })

  it('formats journal summaries with readable item names instead of raw SKU slugs', () => {
    const entries = buildJournalEntries(
      'p_1',
      [
        {
          id: 21,
          world_time_ms: 4_000_000,
          sku: 'skin-ak47-redline_ft_normal',
          qty: 1,
          unit_price_cents: 1_500,
          gross_cents: 1_500,
          venue: 'market',
          buyer_id: 'p_1',
          seller_id: 'bot_1',
          side: 'buy',
          big_print: false,
        },
      ],
      [],
    )
    expect(entries).toHaveLength(1)
    expect(entries[0].summary).toBe('Bought 1 × AK-47 | Redline (Field-Tested) on market')
    expect(entries[0].summary).not.toContain('skin-ak47')
  })

  it('exports exact plain-dollar cents in CSV cells', () => {
    const csv = journalEntriesToCsv([
      {
        id: 'j1',
        atMs: 1000,
        venue: 'market',
        sku: 'sku-x',
        itemName: 'Catalog Item X',
        side: 'buy',
        qty: 2,
        priceCents: 123_450,
        valueCents: 246_900,
        feeCents: 5,
        pnlCents: -50,
        costCents: 246_900,
        summary: 's',
        isPrivate: false,
        tags: [],
        note: '',
        thesis: '',
      },
    ])
    const lines = csv.split('\r\n')
    expect(lines[0]).toBe(
      'world_or_event_time_ms,entry_id,venue,item_name,sku,side,qty,price_usd,value_usd,fee_usd,pnl_usd,tags,note,thesis',
    )
    expect(lines[1]).toBe('1000,j1,market,Catalog Item X,sku-x,buy,2,1234.50,2469.00,0.05,-0.50,,,')
  })

  it('guards user-entered CSV cells against formula injection', () => {
    const entries = annotateEntries(
      buildJournalEntries('p_1', [], [
        {
          ...quiet[0],
          id: 'qled_000002',
          label: '=HYPERLINK("http://evil")',
          realized_pnl_cents: -50,
          at_ms: 3_100_000,
        },
      ]),
      new Map([
        [
          'quiet-qled_000002',
          {
            entry_id: 'quiet-qled_000002',
            tags: ['+cmd', '-flip'],
            note: '=SUM(A1:A2)',
            thesis: '@import',
            updated_at_ms: 1,
          },
        ],
      ]),
    )
    const csv = journalEntriesToCsv(entries)
    const dataLine = csv.split('\r\n')[1]
    expect(dataLine).toContain("'+cmd; -flip")
    expect(dataLine).toContain("'=SUM(A1:A2)")
    expect(dataLine).toContain("'@import")
    expect(dataLine).not.toMatch(/(^|,)=SUM/)
  })

  it('guards leading minus cells in CSV export', () => {
    const entries = annotateEntries(
      buildJournalEntries('p_1', [], [
        {
          ...quiet[0],
          id: 'qled_000003',
          label: 'profit',
          at_ms: 3_200_000,
        },
      ]),
      new Map([
        [
          'quiet-qled_000003',
          {
            entry_id: 'quiet-qled_000003',
            tags: ['-cmd'],
            note: '-2+3',
            thesis: '-thesis',
            updated_at_ms: 2,
          },
        ],
      ]),
    )
    const csv = journalEntriesToCsv(entries)
    const dataLine = csv.split('\r\n')[1]
    expect(dataLine).toContain("'-cmd")
    expect(dataLine).toContain("'-2+3")
    expect(dataLine).toContain("'-thesis")
    expect(dataLine).not.toMatch(/,-2\+3/)
    expect(dataLine).not.toMatch(/,-thesis/)
  })
})

describe('replay helpers', () => {
  const tape: TapeEntry[] = [
    {
      id: 1,
      world_time_ms: 1_000,
      sku: 'sku_a',
      qty: 1,
      unit_price_cents: 100,
      gross_cents: 100,
      venue: 'market',
      buyer_id: 'p_1',
      seller_id: 'bot',
      side: 'buy',
      big_print: false,
    },
    {
      id: 2,
      world_time_ms: 2_000,
      sku: 'sku_a',
      qty: 10,
      unit_price_cents: 150,
      gross_cents: 1500,
      venue: 'market',
      buyer_id: 'p_1',
      seller_id: 'bot',
      side: 'buy',
      big_print: true,
    },
  ]
  const news: NewsArticle[] = [
    {
      id: 'news_1',
      category: 'quiet_desk',
      channel: 'newsroom_headlines',
      section: null,
      headline: 'Quiet leak hits',
      lead: '',
      body: '',
      author: 'Desk',
      author_initials: 'D',
      author_color: '#fff',
      world_time_ms: 3_000,
      related_skus: ['sku_a'],
      event_id: null,
      rumor_id: null,
      credibility: null,
      credibility_bps: null,
      featured_items: [],
      wire_id: null,
      gazette_issue: null,
      is_rumor: false,
      tone: 'calm',
    },
  ]

  it('discovers replay events and builds a reducer timeline', () => {
    const events = buildReplayEvents({
      tape,
      ownTape: tape,
      news,
      profileId: 'p_1',
    })
    const kinds = events.map((event) => event.kind)
    expect(kinds).toContain('big_print')
    expect(kinds).toContain('quiet_leak')
    expect(kinds).toContain('own_trade')
    expect(new Set(events.map((event) => event.id)).size).toBe(events.length)

    const event = events.find((item) => item.kind === 'big_print')!
    let state = replayReducer(INITIAL_REPLAY_STATE, {
      type: 'select_event',
      event,
      window: { startMs: 0, endMs: 2_500 },
    })
    expect(state.cursorMs).toBe(2_000)
    state = replayReducer(state, { type: 'scrub', cursorMs: -50 })
    expect(state.cursorMs).toBe(0)
    state = replayReducer(state, { type: 'play' })
    state = replayReducer(state, { type: 'set_speed', speed: 4 })
    state = replayReducer(state, { type: 'tick', deltaMs: 200 })
    expect(state.cursorMs).toBe(800)
    state = replayReducer(state, { type: 'tick', deltaMs: 10_000 })
    expect(state.cursorMs).toBe(2_500)
    expect(state.playing).toBe(false)
    state = replayReducer(state, { type: 'reset' })
    expect(state).toEqual(INITIAL_REPLAY_STATE)
  })

  it('formats big print, auction and own-fill labels with readable item names', () => {
    const rawSku = 'skin-ak47-redline_ft_normal'
    const baseTape: TapeEntry = {
      id: 31,
      world_time_ms: 5_000,
      sku: rawSku,
      qty: 1,
      unit_price_cents: 1_500,
      gross_cents: 1_500,
      venue: 'market',
      buyer_id: 'p_1',
      seller_id: 'bot_1',
      side: 'buy',
      big_print: true,
    }
    const events = buildReplayEvents({
      tape: [
        { ...baseTape, id: 31, big_print: true },
        { ...baseTape, id: 32, big_print: false, venue: 'auction' },
      ],
      ownTape: [{ ...baseTape, id: 33, big_print: false }],
      profileId: 'p_1',
    })
    expect(events.find((event) => event.kind === 'big_print')?.label).toBe(
      'Big print · AK-47 | Redline (Field-Tested)',
    )
    expect(events.find((event) => event.kind === 'auction')?.label).toBe(
      'Lot settlement · AK-47 | Redline (Field-Tested)',
    )
    expect(events.find((event) => event.kind === 'own_trade')?.label).toBe(
      'Your fill · AK-47 | Redline (Field-Tested)',
    )
    expect(events.map((event) => event.label).join(' ')).not.toContain('skin-ak47')
  })

  it('projects stored history up to the cursor and computes bounds', () => {
    const state = {
      ...INITIAL_REPLAY_STATE,
      eventId: 'big-2',
      sku: 'sku_a',
      atMs: 2_000,
      windowStartMs: 0,
      windowEndMs: 2_500,
      cursorMs: 2_000,
    }
    const order = {
      id: 'ord_1',
      owner_id: 'p_1',
      sku: 'sku_a',
      side: 'buy',
      kind: 'limit',
      price_cents: 100,
      qty: 1,
      filled_qty: 0,
      remaining_qty: 1,
      status: 'open',
      created_at_ms: 1_500,
      updated_at_ms: 1_500,
      ladder_id: null,
      iceberg_id: null,
      escrow_cash_cents: 100,
      escrow_units: 0,
      filled_notional_cents: 0,
      average_fill_price_cents: null,
    } as OrderView
    const snapshot = replaySnapshot(state, {
      prints: tape,
      headlines: news,
      orders: [order],
      candles: [
        {
          tick: 1,
          start_ms: 500,
          open_cents: 100,
          high_cents: 110,
          low_cents: 90,
          close_cents: 105,
          volume_qty: 1,
          volume_gross_cents: 100,
          trades: 1,
        },
        {
          tick: 2,
          start_ms: 2_100,
          open_cents: 105,
          high_cents: 120,
          low_cents: 100,
          close_cents: 115,
          volume_qty: 1,
          volume_gross_cents: 110,
          trades: 1,
        },
      ],
    })
    expect(snapshot.prints.map((entry) => entry.id)).toEqual([2, 1])
    expect(snapshot.headlines).toHaveLength(0)
    expect(snapshot.orders).toHaveLength(1)
    expect(snapshot.candles).toHaveLength(1)
    expect(snapshot.progressBps).toBe(8_000)

    const bounds = replayTimelineBounds(
      [
        {
          tick: 1,
          start_ms: 1_000_000,
          open_cents: 100,
          high_cents: 110,
          low_cents: 90,
          close_cents: 105,
          volume_qty: 1,
          volume_gross_cents: 100,
          trades: 1,
        },
        {
          tick: 2,
          start_ms: 2_000_000,
          open_cents: 105,
          high_cents: 120,
          low_cents: 100,
          close_cents: 115,
          volume_qty: 1,
          volume_gross_cents: 110,
          trades: 1,
        },
      ],
      3_000_000,
    )
    expect(bounds.endMs).toBe(2_300_000)
    expect(bounds.startMs).toBeLessThan(2_000_000)
  })
})

describe('news / office helpers', () => {
  it('splits plain text into paragraphs without HTML parsing', () => {
    expect(splitPlainTextParagraphs('Lead line.\n\nSecond <b>plain</b> paragraph.\nThird')).toEqual([
      'Lead line.',
      'Second <b>plain</b> paragraph.',
      'Third',
    ])
  })

  it('computes time range cutoffs', () => {
    expect(tapeTimeRangeFromMs('all', 10_000_000)).toBeUndefined()
    expect(tapeTimeRangeFromMs('1h', 10_000_000)).toBe(10_000_000 - 3_600_000)
  })

  it('splits top movers into gainers and losers', () => {
    const items = [
      { sku: 'a', change_24h_bps: 500 },
      { sku: 'b', change_24h_bps: -300 },
      { sku: 'c', change_24h_bps: null },
      { sku: 'd', change_24h_bps: 100 },
    ] as MarketItemSummary[]
    const movers = topMovers(items, 5)
    expect(movers.gainers.map((item) => item.sku)).toEqual(['a', 'd'])
    expect(movers.losers.map((item) => item.sku)).toEqual(['b'])
  })

  it('places and clears office layout pieces', () => {
    let layout: OfficeLayout = {
      theme: 'theme_default',
      furniture: {},
      wall: [null, null, null, null],
      floor: [null, null, null, null],
      trophies: Array.from({ length: 12 }, () => null),
      display: Array.from({ length: 12 }, () => null),
    }
    layout = applyThemeToLayout(layout, 'theme_curator')
    expect(layout.theme).toBe('theme_curator')
    layout = placeFurniture(layout, { id: 'desk_oak', slot: 'desk' })
    expect(layout.furniture.desk).toBe('desk_oak')
    layout = placeDecorAt(layout, 'wall', 1, 'wall_path_banner')
    expect(layout.wall[1]).toBe('wall_path_banner')
    layout = placeDisplayAt(layout, 0, { kind: 'instance', id: 'inst_1', sku: 'sku_a' })
    expect(layout.display[0]?.id).toBe('inst_1')
    layout = clearSlot(layout, { kind: 'furniture', slot: 'desk' })
    expect(layout.furniture.desk).toBeUndefined()
    layout = clearSlot(layout, { kind: 'display', index: 0 })
    expect(layout.display[0]).toBeNull()
  })
})
