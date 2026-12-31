import { describe, expect, it } from 'vitest'

import type {
  ConsensusSnapshot,
  MarketItemSummary,
  VaultIntakeResponse,
} from '../api/types'
import {
  DEFAULT_SCREENER_COLUMNS,
  buildScreenerRows,
  computeScreenAlerts,
  computeScreenAlertsFromMatches,
  evaluateScreen,
  screenMatchesFromResults,
  type SavedScreen,
} from './screener'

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
