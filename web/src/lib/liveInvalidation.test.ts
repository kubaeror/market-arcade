import { QueryClient } from '@tanstack/react-query'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { queryKeys } from '../api/queryKeys'

import {
  LIVE_INVALIDATION_DELAYS_MS,
  LiveInvalidationScheduler,
  SKIP_INVALIDATION_ROOTS,
  TICK_STATIC_ROOTS,
  invalidateForScope,
  shouldInvalidateQuery,
} from './liveInvalidation'

afterEach(() => {
  vi.useRealTimers()
  vi.restoreAllMocks()
})

describe('live query invalidation scope', () => {
  it('narrows tick invalidation to live roots and skips static lookups', () => {
    expect(shouldInvalidateQuery('tick', ['market', 'items', { page: 1 }])).toBe(true)
    expect(shouldInvalidateQuery('tick', ['vault', 'items'])).toBe(true)
    expect(shouldInvalidateQuery('tick', ['me'])).toBe(true)
    expect(shouldInvalidateQuery('tick', ['market', 'lookup', ['a']])).toBe(true)
    expect(shouldInvalidateQuery('tick', ['market', 'facets'])).toBe(false)
    expect(shouldInvalidateQuery('tick', ['bootstrap'])).toBe(false)
    expect(shouldInvalidateQuery('tick', ['screener'])).toBe(false)
    expect(shouldInvalidateQuery('tick', ['operator', 'world'])).toBe(false)
    expect(shouldInvalidateQuery('tick', ['trade-journal'])).toBe(false)
    expect(shouldInvalidateQuery('tick', queryKeys.actors)).toBe(false)
    expect(shouldInvalidateQuery('tick', ['quests'])).toBe(false)
    expect(shouldInvalidateQuery('tick', ['profiles'])).toBe(false)
    expect(shouldInvalidateQuery('tick', ['collections', 'list'])).toBe(false)
    expect(shouldInvalidateQuery('revision', ['collections', 'list'])).toBe(true)
    expect(shouldInvalidateQuery('tick', queryKeys.hallOfFame)).toBe(true)
    expect(shouldInvalidateQuery('revision', queryKeys.hallOfFame)).toBe(true)
    expect(shouldInvalidateQuery('tick', queryKeys.offlineReport)).toBe(false)
    expect(shouldInvalidateQuery('tick', ['world', 'status'])).toBe(false)
  })

  it('keeps revision invalidation broad except skip roots', () => {
    expect(shouldInvalidateQuery('revision', ['quests'])).toBe(true)
    expect(shouldInvalidateQuery('revision', queryKeys.offlineReport)).toBe(true)
    expect(shouldInvalidateQuery('revision', ['market', 'lookup', ['a']])).toBe(true)
    expect(shouldInvalidateQuery('revision', ['bootstrap'])).toBe(false)
    expect(shouldInvalidateQuery('revision', ['screener'])).toBe(false)
    expect(shouldInvalidateQuery('revision', ['operator', 'world'])).toBe(false)
    expect(shouldInvalidateQuery('revision', queryKeys.actors)).toBe(false)
    expect(shouldInvalidateQuery('revision', ['world', 'status'])).toBe(false)
    expect(shouldInvalidateQuery('session', ['bootstrap'])).toBe(true)
    expect(shouldInvalidateQuery('session', ['world', 'status'])).toBe(true)
    expect(shouldInvalidateQuery('session', queryKeys.actors)).toBe(true)
    expect(shouldInvalidateQuery('all', queryKeys.actors)).toBe(true)
    expect(shouldInvalidateQuery('all', ['bootstrap'])).toBe(true)
  })

  it('invalidates all queries only for session events', () => {
    const client = new QueryClient()
    const spy = vi.spyOn(client, 'invalidateQueries')
    invalidateForScope(client, 'all')
    expect(spy).toHaveBeenLastCalledWith()
    invalidateForScope(client, 'revision')
    expect(spy.mock.calls.at(-1)?.[0]).toMatchObject({ predicate: expect.any(Function) })
  })
})

describe('query key roots and SSE scope', () => {
  it('exposes root entries with the legacy literal arrays', () => {
    expect(queryKeys.tapeRoot).toEqual(['tape'])
    expect(queryKeys.pedigreeRoot).toEqual(['pedigree'])
    expect(queryKeys.leaderboardRoot).toEqual(['leaderboard'])
    expect(queryKeys.operatorRoot).toEqual(['operator'])
    expect(queryKeys.market.itemsRoot).toEqual(['market', 'items'])
    expect(queryKeys.market.detailRoot).toEqual(['market', 'detail'])
    expect(queryKeys.market.bookRoot).toEqual(['market', 'book'])
    expect(queryKeys.market.tradesRoot).toEqual(['market', 'trades'])
    expect(queryKeys.market.candlesRoot).toEqual(['market', 'candles'])
    expect(queryKeys.market.orderProfile).toEqual(['market', 'order-profile'])
    expect(queryKeys.exchangeTradeRoot).toEqual(['exchange', 'trade'])
    expect(queryKeys.games.upgraderTargetsRoot).toEqual(['games', 'upgrader', 'targets'])
  })

  it('keeps parameterized keys prefixed by their root entries', () => {
    expect(queryKeys.tape({})[0]).toBe('tape')
    expect(queryKeys.tape({ sku: 'x' })).toEqual([...queryKeys.tapeRoot, { sku: 'x' }])
    expect(queryKeys.pedigree('inst_1')).toEqual([...queryKeys.pedigreeRoot, 'inst_1'])
    expect(queryKeys.leaderboard({ type: 'all', limit: 25 })).toEqual([
      ...queryKeys.leaderboardRoot,
      { type: 'all', limit: 25 },
    ])
    expect(queryKeys.operator('world')).toEqual([...queryKeys.operatorRoot, 'world'])
    expect(queryKeys.market.items({})).toEqual([...queryKeys.market.itemsRoot, {}])
    expect(queryKeys.market.detail('sku_1')).toEqual([...queryKeys.market.detailRoot, 'sku_1'])
    expect(queryKeys.market.book('sku_1')).toEqual([...queryKeys.market.bookRoot, 'sku_1'])
    expect(queryKeys.market.trades('sku_1')).toEqual([
      ...queryKeys.market.tradesRoot,
      'sku_1',
      {},
    ])
    expect(queryKeys.market.candles('sku_1', '5m')).toEqual([
      ...queryKeys.market.candlesRoot,
      'sku_1',
      '5m',
    ])
    expect(queryKeys.exchangeTrade({})).toEqual([...queryKeys.exchangeTradeRoot, {}])
    expect(queryKeys.games.targets({ q: 'x' })).toEqual([
      ...queryKeys.games.upgraderTargetsRoot,
      { q: 'x' },
    ])
  })

  it('preserves skip roots, tick-static roots and special cases', () => {
    expect([...SKIP_INVALIDATION_ROOTS].sort()).toEqual([
      'actors',
      'bootstrap',
      'operator',
      'screener',
      'trade-journal',
    ])
    expect([...TICK_STATIC_ROOTS].sort()).toEqual([
      'collections',
      'contacts',
      'journal',
      'offline-report',
      'paths',
      'pedigree',
      'profiles',
      'quests',
    ])
    expect(shouldInvalidateQuery('tick', queryKeys.tradeJournal)).toBe(false)
    expect(shouldInvalidateQuery('revision', queryKeys.tradeJournal)).toBe(false)
    expect(shouldInvalidateQuery('tick', queryKeys.operatorRoot)).toBe(false)
    expect(shouldInvalidateQuery('revision', queryKeys.operatorRoot)).toBe(false)
    expect(shouldInvalidateQuery('tick', queryKeys.bootstrap)).toBe(false)
    expect(shouldInvalidateQuery('revision', queryKeys.bootstrap)).toBe(false)
    expect(shouldInvalidateQuery('tick', queryKeys.screener)).toBe(false)
    expect(shouldInvalidateQuery('revision', queryKeys.screener)).toBe(false)
    expect(shouldInvalidateQuery('tick', queryKeys.actors)).toBe(false)
    expect(shouldInvalidateQuery('revision', queryKeys.actors)).toBe(false)
    expect(shouldInvalidateQuery('tick', ['market', 'facets'])).toBe(false)
    expect(shouldInvalidateQuery('revision', ['market', 'facets'])).toBe(true)
    for (const root of TICK_STATIC_ROOTS) {
      expect(shouldInvalidateQuery('tick', [root])).toBe(false)
      expect(shouldInvalidateQuery('revision', [root])).toBe(true)
    }
    expect(shouldInvalidateQuery('tick', queryKeys.tapeRoot)).toBe(true)
    expect(shouldInvalidateQuery('tick', queryKeys.market.itemsRoot)).toBe(true)
    expect(shouldInvalidateQuery('tick', queryKeys.market.orderProfile)).toBe(true)
    expect(shouldInvalidateQuery('session', queryKeys.operatorRoot)).toBe(true)
  })
})

describe('LiveInvalidationScheduler', () => {
  it('coalesces rapid tick events to the slower cadence', () => {
    vi.useFakeTimers()
    const client = new QueryClient()
    const spy = vi.spyOn(client, 'invalidateQueries')
    const scheduler = new LiveInvalidationScheduler(client)
    scheduler.schedule('tick')
    vi.advanceTimersByTime(LIVE_INVALIDATION_DELAYS_MS.tick - 1)
    scheduler.schedule('tick')
    expect(spy).not.toHaveBeenCalled()
    vi.advanceTimersByTime(1)
    expect(spy).toHaveBeenCalledTimes(1)
    scheduler.schedule('tick')
    vi.advanceTimersByTime(LIVE_INVALIDATION_DELAYS_MS.tick - 1)
    scheduler.schedule('tick')
    expect(spy).toHaveBeenCalledTimes(1)
    vi.advanceTimersByTime(1)
    expect(spy).toHaveBeenCalledTimes(2)
    const options = spy.mock.calls[0]?.[0]
    expect(options).toBeDefined()
    const predicate = options?.predicate as unknown as (query: {
      queryKey: unknown[]
    }) => boolean
    expect(predicate({ queryKey: ['market', 'items', {}] })).toBe(true)
    expect(predicate({ queryKey: ['market', 'lookup', ['a']] })).toBe(true)
    expect(predicate({ queryKey: ['market', 'facets'] })).toBe(false)
    expect(predicate({ queryKey: ['offline-report'] })).toBe(false)
    expect(predicate({ queryKey: ['world', 'status'] })).toBe(false)
    expect(predicate({ queryKey: ['operator', 'world'] })).toBe(false)
    scheduler.dispose()
  })

  it('prioritizes revision/session events and shortens the pending timer', () => {
    vi.useFakeTimers()
    const client = new QueryClient()
    const spy = vi.spyOn(client, 'invalidateQueries')
    const scheduler = new LiveInvalidationScheduler(client)
    scheduler.schedule('tick')
    vi.advanceTimersByTime(100)
    scheduler.schedule('revision')
    expect(spy).not.toHaveBeenCalled()
    vi.advanceTimersByTime(LIVE_INVALIDATION_DELAYS_MS.revision - 1)
    expect(spy).not.toHaveBeenCalled()
    vi.advanceTimersByTime(1)
    expect(spy).toHaveBeenCalledTimes(1)
    const revisionPredicate = spy.mock.calls[0]?.[0]?.predicate as unknown as (query: {
      queryKey: unknown[]
    }) => boolean
    expect(revisionPredicate({ queryKey: ['quests'] })).toBe(true)
    expect(revisionPredicate({ queryKey: ['bootstrap'] })).toBe(false)
    expect(revisionPredicate({ queryKey: ['actors'] })).toBe(false)

    scheduler.schedule('session')
    vi.advanceTimersByTime(LIVE_INVALIDATION_DELAYS_MS.session)
    expect(spy).toHaveBeenCalledTimes(2)
    expect(spy.mock.calls[1]?.[0]).toBeUndefined()
    scheduler.dispose()
  })

  it('immediately invalidates all active queries and cancels pending timers on resync', () => {
    vi.useFakeTimers()
    const client = new QueryClient()
    const spy = vi.spyOn(client, 'invalidateQueries')
    const scheduler = new LiveInvalidationScheduler(client)
    scheduler.schedule('tick')
    vi.advanceTimersByTime(100)
    expect(spy).not.toHaveBeenCalled()
    scheduler.resync()
    expect(spy).toHaveBeenCalledTimes(1)
    expect(spy.mock.calls[0]).toEqual([])
    vi.advanceTimersByTime(10_000)
    expect(spy).toHaveBeenCalledTimes(1)
    scheduler.schedule('revision')
    vi.advanceTimersByTime(LIVE_INVALIDATION_DELAYS_MS.revision)
    expect(spy).toHaveBeenCalledTimes(2)
    expect(spy.mock.calls[1]?.[0]).toMatchObject({ predicate: expect.any(Function) })
    scheduler.dispose()
  })

  it('cancels pending invalidation on dispose', () => {
    vi.useFakeTimers()
    const client = new QueryClient()
    const spy = vi.spyOn(client, 'invalidateQueries')
    const scheduler = new LiveInvalidationScheduler(client)
    scheduler.schedule('revision')
    scheduler.dispose()
    vi.advanceTimersByTime(10_000)
    scheduler.schedule('tick')
    vi.advanceTimersByTime(10_000)
    expect(spy).not.toHaveBeenCalled()
  })
})
