import { describe, expect, it } from 'vitest'

import type { PredictionMarketItem } from '../../api/types'
import {
  activePredictionMarkets,
  countOpenPredictionMarkets,
  filterPredictionMarkets,
  marketPhase,
  parsePredictionTab,
  settledPredictionMarkets,
} from './predictionPageModel'

function market(overrides: Partial<PredictionMarketItem>): PredictionMarketItem {
  return {
    market_id: 'm1',
    question: 'Will it happen?',
    status: 'open',
    category: 'event',
    close_at_ms: 1000,
    resolve_at_ms: 2000,
    ...overrides,
  } as PredictionMarketItem
}

describe('predictionPageModel', () => {
  it('parses tabs with a safe default', () => {
    expect(parsePredictionTab('positions')).toBe('positions')
    expect(parsePredictionTab('resolved')).toBe('resolved')
    expect(parsePredictionTab('bogus')).toBe('markets')
    expect(parsePredictionTab(null)).toBe('markets')
  })

  it('classifies open, closed and settled phases', () => {
    expect(marketPhase(market({ status: 'resolved' }), 0)).toBe('settled')
    expect(marketPhase(market({ status: 'void' }), 0)).toBe('settled')
    expect(marketPhase(market({ status: 'closed' }), 0)).toBe('closed')
    expect(marketPhase(market({ close_at_ms: 100 }), 100)).toBe('closed')
    expect(marketPhase(market({ close_at_ms: 101 }), 100)).toBe('open')
  })

  it('splits active and settled markets and sorts settled newest first', () => {
    const items = [
      market({ market_id: 'open', status: 'open', resolve_at_ms: 100 }),
      market({ market_id: 'resolved-old', status: 'resolved', resolve_at_ms: 200 }),
      market({ market_id: 'resolved-new', status: 'resolved', resolve_at_ms: 400 }),
    ]
    const worldNow = 50
    expect(activePredictionMarkets(items, worldNow).map((item) => item.market_id)).toEqual(['open'])
    expect(settledPredictionMarkets(items, worldNow).map((item) => item.market_id)).toEqual([
      'resolved-new',
      'resolved-old',
    ])
  })

  it('filters by status and ranks open markets before closed by close time then id', () => {
    const items = [
      market({ market_id: 'closed-2', close_at_ms: 50 }),
      market({ market_id: 'open-b', close_at_ms: 150 }),
      market({ market_id: 'open-a', close_at_ms: 150 }),
      market({ market_id: 'closed-1', close_at_ms: 40 }),
      market({ market_id: 'open-early', close_at_ms: 120 }),
    ]
    const worldNow = 100
    const active = activePredictionMarkets(items, worldNow)
    expect(filterPredictionMarkets(active, 'all', worldNow).map((item) => item.market_id)).toEqual([
      'open-early',
      'open-a',
      'open-b',
      'closed-1',
      'closed-2',
    ])
    const openOnly = filterPredictionMarkets(
      [market({ market_id: 'open', close_at_ms: 200 }), market({ market_id: 'closed', close_at_ms: 50 })],
      'open',
      100,
    )
    expect(openOnly.map((item) => item.market_id)).toEqual(['open'])
    expect(countOpenPredictionMarkets(active, worldNow)).toBe(3)
  })
})
