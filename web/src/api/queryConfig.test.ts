import { QueryClient } from '@tanstack/react-query'
import { describe, expect, it, vi } from 'vitest'

import {
  invalidateGames,
  invalidateItemSystems,
  invalidateShopTrade,
  invalidateVaultCommerce,
  invalidateVenues,
} from '../lib/invalidation'
import { ApiError } from './client'
import { createQueryClient, QUERY_STALE_MS, shouldRetryQuery } from './queryConfig'
import { queryKeys } from './queryKeys'

describe('query client tuning', () => {
  it('keeps live defaults while avoiding window-focus refetches', () => {
    const client = createQueryClient()
    const defaults = client.getDefaultOptions()
    expect(defaults.queries?.refetchOnWindowFocus).toBe(false)
    expect(defaults.queries?.staleTime).toBe(QUERY_STALE_MS.live)
    expect(defaults.mutations?.retry).toBe(false)
    expect(typeof defaults.queries?.retry).toBe('function')
  })

  it('retries transient failures at most twice and never retries 4xx errors', () => {
    expect(shouldRetryQuery(0, new ApiError(404, 'not_found', 'missing'))).toBe(false)
    expect(shouldRetryQuery(0, new ApiError(409, 'session_active', 'busy'))).toBe(false)
    expect(shouldRetryQuery(0, new ApiError(500, 'server_error', 'boom'))).toBe(true)
    expect(shouldRetryQuery(1, new ApiError(502, 'bad_gateway', 'down'))).toBe(true)
    expect(shouldRetryQuery(2, new ApiError(503, 'unavailable', 'down'))).toBe(false)
    expect(shouldRetryQuery(0, new Error('network'))).toBe(true)
  })

  it('keeps static catalog/content freshness well above live data', () => {
    expect(QUERY_STALE_MS.catalog).toBeGreaterThanOrEqual(60_000)
    expect(QUERY_STALE_MS.staticContent).toBeGreaterThanOrEqual(QUERY_STALE_MS.reference)
    expect(QUERY_STALE_MS.reference).toBeGreaterThan(QUERY_STALE_MS.live)
    expect(QUERY_STALE_MS.profile).toBeGreaterThan(QUERY_STALE_MS.live)
  })
})

describe('query keys registry and invalidation helpers', () => {
  it('keeps root constants identical to legacy literal values', () => {
    expect(queryKeys.vault.all).toEqual(['vault'])
    expect(queryKeys.inventoryRoot).toEqual(['inventory'])
    expect(queryKeys.status).toEqual(['world', 'status'])
    expect(queryKeys.exchange).toEqual(['exchange'])
    expect(queryKeys.wanted).toEqual(['wanted'])
    expect(queryKeys.quiet).toEqual(['quiet'])
    expect(queryKeys.lots).toEqual(['lots'])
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

  it('keeps root entries unique across the registry', () => {
    const roots = [
      queryKeys.bootstrap,
      queryKeys.status,
      queryKeys.actors,
      queryKeys.profiles,
      queryKeys.me,
      queryKeys.exchange,
      queryKeys.exchangeTradeRoot,
      queryKeys.exchangeShopRoot,
      queryKeys.booms,
      queryKeys.wanted,
      queryKeys.quiet,
      queryKeys.lots,
      queryKeys.quests,
      queryKeys.paths,
      queryKeys.journal,
      queryKeys.armory,
      queryKeys.watchlist,
      queryKeys.priceAlerts,
      queryKeys.games.all,
      queryKeys.games.upgraderTargetsRoot,
      queryKeys.market.all,
      queryKeys.market.itemsRoot,
      queryKeys.market.detailRoot,
      queryKeys.market.bookRoot,
      queryKeys.market.tradesRoot,
      queryKeys.market.candlesRoot,
      queryKeys.market.orderProfile,
      queryKeys.market.facets,
      queryKeys.tapeRoot,
      queryKeys.inventoryRoot,
      queryKeys.vault.all,
      queryKeys.pedigreeRoot,
      queryKeys.predictions,
      queryKeys.credit,
      queryKeys.office,
      queryKeys.news,
      queryKeys.gazette,
      queryKeys.wires,
      queryKeys.regime,
      queryKeys.rivals,
      queryKeys.challenges,
      queryKeys.league,
      queryKeys.leaderboardRoot,
      queryKeys.tradeJournal,
      queryKeys.operatorRoot,
      queryKeys.screener,
    ]
    const serialized = roots.map((root) => JSON.stringify(root))
    expect(new Set(serialized).size).toBe(serialized.length)
  })

  it('invalidates the legacy query key arrays for each helper', () => {
    const client = new QueryClient()
    const spy = vi.spyOn(client, 'invalidateQueries')
    const invalidatedKeys = () =>
      spy.mock.calls.map((call) => (call[0] as { queryKey?: unknown } | undefined)?.queryKey)

    invalidateVaultCommerce(client)
    expect(invalidatedKeys()).toEqual([
      ['vault'],
      ['inventory'],
      ['me'],
      ['portfolio', 'history'],
      ['world', 'status'],
      ['tape'],
    ])

    spy.mockClear()
    invalidateVenues(client)
    expect(invalidatedKeys()).toEqual([
      ['exchange'],
      ['wanted'],
      ['quiet'],
      ['lots'],
      ['inventory'],
      ['me'],
      ['portfolio', 'history'],
      ['world', 'status'],
      ['tape'],
      ['quests'],
    ])

    spy.mockClear()
    invalidateItemSystems(client)
    expect(invalidatedKeys()).toEqual([
      ['inventory'],
      ['me'],
      ['portfolio', 'history'],
      ['world', 'status'],
      ['market'],
      ['vault'],
      ['pedigree'],
      ['tape'],
    ])

    spy.mockClear()
    invalidateShopTrade(client)
    expect(invalidatedKeys()).toEqual([
      ['exchange', 'shop'],
      ['exchange'],
      ['inventory'],
      ['me'],
      ['vault'],
      ['portfolio', 'history'],
      ['world', 'status'],
      ['tape'],
      ['pedigree'],
    ])

    spy.mockClear()
    invalidateGames(client)
    expect(invalidatedKeys()).toEqual([
      ['games'],
      ['inventory'],
      ['me'],
      ['vault'],
      ['market'],
      ['portfolio', 'history'],
      ['world', 'status'],
      ['tape'],
      ['wanted'],
    ])
  })
})
