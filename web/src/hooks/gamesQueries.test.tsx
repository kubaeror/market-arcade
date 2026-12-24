import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { renderHook, waitFor } from '@testing-library/react'
import type { ReactNode } from 'react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { queryKeys } from '../api/queryKeys'
import {
  envelope,
  jsonResponse,
  makeBattleQuote,
  makeBattleResult,
  makeCasesOverview,
  makeClaimResult,
  makeLeaderboardPage,
  makeProgressionView,
  makeOpenResult,
  makeUpgradePreviewResult,
  makeUpgradeResult,
  makeUpgraderTargetPage,
} from '../test/gamesFixtures'
import { invalidateGames } from '../lib/invalidation'
import {
  useBattleQuote,
  useClaimGameProgression,
  useExecuteBattle,
  useExecuteUpgrade,
  useGameFeed,
  useGameHistory,
  useGameLeaderboards,
  useGamePreferences,
  useGameProgression,
  useGameStats,
  useGamesOverview,
  useGameCase,
  useOpenGameCase,
  useUpdateGamePreferences,
  useUpgraderPreview,
  useUpgraderTargets,
} from './gamesQueries'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function wrapperFor(client: QueryClient) {
  return function Wrapper({ children }: { children: ReactNode }) {
    return <QueryClientProvider client={client}>{children}</QueryClientProvider>
  }
}

describe('gamesQueryKeys', () => {
  it('uses the games root and careful function key shapes', () => {
    expect(queryKeys.games.all).toEqual(['games'])
    expect(queryKeys.games.overview({ family: 'standard' })).toEqual([
      'games',
      'overview',
      { family: 'standard' },
    ])
    expect(queryKeys.games.case('gcase_0001')).toEqual(['games', 'case', 'gcase_0001'])
    expect(queryKeys.games.history({ cursor: 'o:20' })).toEqual([
      'games',
      'history',
      { cursor: 'o:20' },
    ])
    expect(queryKeys.games.stats).toEqual(['games', 'stats'])
    expect(queryKeys.games.preferences).toEqual(['games', 'preferences'])
    expect(queryKeys.games.feed(10)).toEqual(['games', 'feed', 10])
    expect(queryKeys.games.targets({ q: 'dragon' })).toEqual([
      'games',
      'upgrader',
      'targets',
      { q: 'dragon' },
    ])
    expect(queryKeys.games.upgraderPreview('{"target_sku":"a"}')).toEqual([
      'games',
      'upgrader',
      'preview',
      '{"target_sku":"a"}',
    ])
    expect(queryKeys.games.battleQuote('{"opponents":1}')).toEqual([
      'games',
      'battles',
      'quote',
      '{"opponents":1}',
    ])
    expect(queryKeys.games.progression).toEqual(['games', 'progression'])
    expect(
      queryKeys.games.leaderboards({
        scope: 'season',
        board: 'battle_wins',
        limit: 20,
      }),
    ).toEqual([
      'games',
      'leaderboards',
      { scope: 'season', board: 'battle_wins', limit: 20 },
    ])
  })
})

describe('gamesQueries hooks', () => {
  it('fetches overview, case detail, stats, history, feed and preferences', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.startsWith('/api/games/cases/')) {
        return jsonResponse(envelope({ card: makeCasesOverview().cases[0], drop_table: [] }))
      }
      if (url.startsWith('/api/games/overview')) {
        return jsonResponse(envelope(makeCasesOverview()))
      }
      if (url.startsWith('/api/games/history')) {
        return jsonResponse(envelope({ items: [], next_cursor: null, total: 0 }))
      }
      if (url.startsWith('/api/games/stats')) {
        return jsonResponse(envelope({ lifetime: {}, season: {}, history_limit: 50 }))
      }
      if (url.startsWith('/api/games/preferences')) {
        return jsonResponse(envelope({ favorite_case_ids: [], favorite_target_skus: [], instant_resolve: false, default_battle_mode: 'highest', auto_sell_threshold_cents: null }))
      }
      return jsonResponse(envelope({ items: [], total: 0 }))
    })
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const wrapper = wrapperFor(client)
    const overview = renderHook(() => useGamesOverview({ sort: 'price', order: 'desc' }), { wrapper })
    await waitFor(() => expect(overview.result.current.isSuccess).toBe(true))
    expect(overview.result.current.data?.available).toBe(true)

    const detail = renderHook(() => useGameCase('gcase_0001'), { wrapper })
    await waitFor(() => expect(detail.result.current.isSuccess).toBe(true))
    const stats = renderHook(() => useGameStats(), { wrapper })
    await waitFor(() => expect(stats.result.current.isSuccess).toBe(true))
    const history = renderHook(() => useGameHistory({ cursor: 'o:20', limit: 10 }), { wrapper })
    await waitFor(() => expect(history.result.current.isSuccess).toBe(true))
    const prefs = renderHook(() => useGamePreferences(), { wrapper })
    await waitFor(() => expect(prefs.result.current.isSuccess).toBe(true))
    const feed = renderHook(() => useGameFeed(5), { wrapper })
    await waitFor(() => expect(feed.result.current.isSuccess).toBe(true))

    const urls = fetchMock.mock.calls.map(([input]) => String(input))
    expect(urls).toContain('/api/games/overview?sort=price&order=desc')
    expect(urls).toContain('/api/games/cases/gcase_0001')
    expect(urls).toContain('/api/games/history?cursor=o%3A20&limit=10')
    expect(urls).toContain('/api/games/feed?limit=5')
  })

  it('opens a case with provided key and invalidates all related query roots', async () => {
    const fetchMock = vi.fn(async () => jsonResponse(envelope(makeOpenResult())))
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const invalidateSpy = vi.spyOn(client, 'invalidateQueries')
    const { result } = renderHook(() => useOpenGameCase(), { wrapper: wrapperFor(client) })
    result.current.mutate({
      caseId: 'gcase_0001',
      body: { qty: 2 },
      idempotencyKey: 'open-key-1',
    })
    await waitFor(() => expect(result.current.isSuccess).toBe(true))
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toBe('/api/games/cases/gcase_0001/open')
    expect(init.headers).toMatchObject({ 'X-Idempotency-Key': 'open-key-1' })
    const invalidated = invalidateSpy.mock.calls.map(([filters]) => filters?.queryKey)
    expect(invalidated).toEqual(
      expect.arrayContaining([
        ['games'],
        queryKeys.inventoryRoot,
        queryKeys.me,
        queryKeys.vault.all,
        queryKeys.market.all,
        queryKeys.portfolioHistory,
        queryKeys.status,
        ['tape'],
        ['wanted'],
      ]),
    )
  })

  it('updates preferences with provided idempotency key and exposes invalidateGames', async () => {
    const fetchMock = vi.fn(async () =>
      jsonResponse(
        envelope({
          favorite_case_ids: ['gcase_0001'],
          favorite_target_skus: [],
          instant_resolve: true,
          default_battle_mode: 'underdog',
          auto_sell_threshold_cents: null,
        }),
      ),
    )
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const { result } = renderHook(() => useUpdateGamePreferences(), {
      wrapper: wrapperFor(client),
    })
    result.current.mutate({
      body: { instant_resolve: true },
      idempotencyKey: 'prefs-key-1',
    })
    await waitFor(() => expect(result.current.isSuccess).toBe(true))
    const [, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    expect(init.method).toBe('PATCH')
    expect(init.headers).toMatchObject({ 'X-Idempotency-Key': 'prefs-key-1' })
    expect(client.getQueryData(queryKeys.games.preferences)).toMatchObject({
      instant_resolve: true,
    })

    const spy = vi.spyOn(client, 'invalidateQueries')
    invalidateGames(client)
    expect(spy.mock.calls.map(([filters]) => filters?.queryKey)).toEqual(
      expect.arrayContaining([
        ['games'],
        queryKeys.inventoryRoot,
        queryKeys.me,
        queryKeys.vault.all,
        queryKeys.market.all,
        queryKeys.portfolioHistory,
        queryKeys.status,
        ['tape'],
        ['wanted'],
      ]),
    )
  })

  it('runs read-only upgrader targets/preview queries and executes with idempotency key', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url === '/api/games/upgrader/targets') {
        return jsonResponse(envelope(makeUpgraderTargetPage()))
      }
      if (url === '/api/games/upgrader/preview') {
        return jsonResponse(envelope(makeUpgradePreviewResult()))
      }
      return jsonResponse(envelope(makeUpgradeResult()))
    })
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const wrapper = wrapperFor(client)

    const targets = renderHook(
      () => useUpgraderTargets({ q: 'dragon', stake_value_cents: 10_000 }),
      { wrapper },
    )
    await waitFor(() => expect(targets.result.current.isSuccess).toBe(true))
    expect(fetchMock).toHaveBeenLastCalledWith(
      '/api/games/upgrader/targets',
      expect.objectContaining({ method: 'POST' }),
    )

    const disabledPreview = renderHook(
      () => useUpgraderPreview({ instance_ids: ['inst_1'], stacks: [], target_sku: 'sku' }, false),
      { wrapper },
    )
    await new Promise((resolve) => setTimeout(resolve, 20))
    expect(disabledPreview.result.current.fetchStatus).toBe('idle')
    expect(fetchMock).toHaveBeenCalledTimes(1)

    const request = {
      instance_ids: ['inst_1'],
      stacks: [],
      target_sku: 'skin-awp-dragon-lore_fn_normal',
    }
    const preview = renderHook(() => useUpgraderPreview(request, true), { wrapper })
    await waitFor(() => expect(preview.result.current.isSuccess).toBe(true))
    expect(preview.result.current.data?.valid).toBe(true)

    const execute = renderHook(() => useExecuteUpgrade(), { wrapper })
    const invalidateSpy = vi.spyOn(client, 'invalidateQueries')
    execute.result.current.mutate({ body: request, idempotencyKey: 'up-key-1' })
    await waitFor(() => expect(execute.result.current.isSuccess).toBe(true))
    const executeCall = fetchMock.mock.calls.find(([url]) =>
      String(url).endsWith('/upgrader/execute'),
    ) as unknown as [string, RequestInit] | undefined
    expect(executeCall?.[1]).toEqual(
      expect.objectContaining({
        method: 'POST',
        headers: expect.objectContaining({ 'X-Idempotency-Key': 'up-key-1' }),
      }),
    )
    expect(invalidateSpy).toHaveBeenCalled()
  })

  it('runs read-only battle quote and executes battle with idempotency key', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url === '/api/games/battles/quote') {
        return jsonResponse(envelope(makeBattleQuote()))
      }
      return jsonResponse(envelope(makeBattleResult()))
    })
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const wrapper = wrapperFor(client)
    const request = { case_ids: ['gcase_0001'], opponents: 1, mode: 'highest' as const }

    const disabledQuote = renderHook(() => useBattleQuote(request, false), { wrapper })
    await new Promise((resolve) => setTimeout(resolve, 20))
    expect(disabledQuote.result.current.fetchStatus).toBe('idle')
    expect(fetchMock).not.toHaveBeenCalled()

    const invalidQuote = renderHook(
      () => useBattleQuote({ case_ids: [], opponents: 1, mode: 'highest' }, true),
      { wrapper },
    )
    await new Promise((resolve) => setTimeout(resolve, 20))
    expect(invalidQuote.result.current.fetchStatus).toBe('idle')
    expect(fetchMock).not.toHaveBeenCalled()

    const quote = renderHook(() => useBattleQuote(request, true), { wrapper })
    await waitFor(() => expect(quote.result.current.isSuccess).toBe(true))
    expect(quote.result.current.data?.entry_fee_cents).toBe(2_500)
    expect(fetchMock).toHaveBeenLastCalledWith(
      '/api/games/battles/quote',
      expect.objectContaining({ method: 'POST' }),
    )

    const execute = renderHook(() => useExecuteBattle(), { wrapper })
    const invalidateSpy = vi.spyOn(client, 'invalidateQueries')
    execute.result.current.mutate({ body: request, idempotencyKey: 'battle-key-1' })
    await waitFor(() => expect(execute.result.current.isSuccess).toBe(true))
    const executeCall = fetchMock.mock.calls.find(
      ([url]) => String(url) === '/api/games/battles',
    ) as unknown as [string, RequestInit] | undefined
    expect(executeCall?.[1]).toEqual(
      expect.objectContaining({
        method: 'POST',
        headers: expect.objectContaining({ 'X-Idempotency-Key': 'battle-key-1' }),
      }),
    )
    expect(invalidateSpy).toHaveBeenCalled()
  })

  it('reads progression and leaderboards and invalidates games plus me on claim', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.startsWith('/api/games/leaderboards')) {
        return jsonResponse(
          envelope(makeLeaderboardPage({ scope: 'season', board: 'season_xp' })),
        )
      }
      if (url === '/api/games/progression/claim') {
        return jsonResponse(envelope(makeClaimResult()))
      }
      return jsonResponse(envelope(makeProgressionView()))
    })
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } })
    const wrapper = wrapperFor(client)
    const invalidateSpy = vi.spyOn(client, 'invalidateQueries')

    const progression = renderHook(() => useGameProgression(), { wrapper })
    await waitFor(() => expect(progression.result.current.isSuccess).toBe(true))
    expect(progression.result.current.data?.xp).toBe(450)

    const leaderboards = renderHook(
      () => useGameLeaderboards({ scope: 'season', board: 'season_xp', limit: 20 }),
      { wrapper },
    )
    await waitFor(() => expect(leaderboards.result.current.isSuccess).toBe(true))
    expect(leaderboards.result.current.data?.entries).toHaveLength(2)
    const urls = fetchMock.mock.calls.map(([input]) => String(input))
    expect(urls).toContain('/api/games/progression')
    expect(urls).toContain(
      '/api/games/leaderboards?scope=season&board=season_xp&limit=20',
    )

    const claim = renderHook(() => useClaimGameProgression(), { wrapper })
    claim.result.current.mutate({
      body: { season_index: 0, target: { kind: 'pass_tier', tier: 3 } },
      idempotencyKey: 'claim-key-1',
    })
    await waitFor(() => expect(claim.result.current.isSuccess).toBe(true))
    const claimCall = fetchMock.mock.calls.find(
      ([url]) => String(url) === '/api/games/progression/claim',
    ) as unknown as [string, RequestInit] | undefined
    expect(claimCall?.[1]).toEqual(
      expect.objectContaining({
        method: 'POST',
        headers: expect.objectContaining({ 'X-Idempotency-Key': 'claim-key-1' }),
      }),
    )
    expect(JSON.parse(String(claimCall?.[1].body))).toEqual({
      season_index: 0,
      target: { kind: 'pass_tier', tier: 3 },
    })
    const keys = invalidateSpy.mock.calls.map(([filters]) => filters?.queryKey)
    expect(keys).toEqual(
      expect.arrayContaining([queryKeys.games.all, queryKeys.me]),
    )
  })
})
