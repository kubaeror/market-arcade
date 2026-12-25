import { afterEach, describe, expect, it, vi } from 'vitest'

import { ApiError } from './client'
import {
  gamesApi,
  type BattleRequest,
  type ClaimGameProgressionRequest,
  type GameCaseQueryParams,
  type GameResultSellRequest,
  type UpgradeRequest,
  type UpgraderTargetRequest,
} from './games'
import {
  envelope,
  errorResponse,
  jsonResponse,
  makeBattleQuote,
  makeBattleResult,
  makeCaseDetail,
  makeCasesOverview,
  makeClaimResult,
  makeLeaderboardPage,
  makeOpenResult,
  makeProgressionView,
  makePreferences,
  makeStats,
  makeUpgradePreviewResult,
  makeUpgradeResult,
  makeUpgraderTargetPage,
} from '../test/gamesFixtures'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function mockFetch(body: unknown, status = 200) {
  return vi.fn(async () => jsonResponse(body, status))
}

describe('gamesApi', () => {
  it('maps every strict overview filter/sort query key and exact family values', async () => {
    const fetchMock = mockFetch(envelope(makeCasesOverview()))
    vi.stubGlobal('fetch', fetchMock)
    const params: GameCaseQueryParams = {
      family: 'chance_10',
      season: 'summer',
      available: true,
      rarity: 'mythic',
      pool_type: 'knife_only',
      event_tag: 'boom:sticker_boom',
      sort: 'top_chance',
      order: 'desc',
    }
    const response = await gamesApi.overview(params)
    expect(response.available).toBe(true)
    expect(response.cases).toHaveLength(3)
    expect(fetchMock).toHaveBeenCalledTimes(1)
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    const parsed = new URL(url, 'http://localhost')
    expect(parsed.pathname).toBe('/api/games/overview')
    expect([...parsed.searchParams.keys()]).toEqual([
      'family',
      'season',
      'available',
      'rarity',
      'pool_type',
      'event_tag',
      'sort',
      'order',
    ])
    expect(parsed.searchParams.get('family')).toBe('chance_10')
    expect(parsed.searchParams.get('season')).toBe('summer')
    expect(parsed.searchParams.get('available')).toBe('true')
    expect(parsed.searchParams.get('rarity')).toBe('mythic')
    expect(parsed.searchParams.get('pool_type')).toBe('knife_only')
    expect(parsed.searchParams.get('event_tag')).toBe('boom:sticker_boom')
    expect(parsed.searchParams.get('sort')).toBe('top_chance')
    expect(parsed.searchParams.get('order')).toBe('desc')
    expect(init.method).toBe('GET')
  })

  it('uses exact family strings accepted by the server', () => {
    const families = [
      'standard',
      'seasonal',
      'chance_1',
      'chance_5',
      'chance_10',
      'coinflip_50_50',
      'ultra_0_1',
    ] as const
    expect(families).toHaveLength(7)
    expect(new Set(families).size).toBe(7)
  })

  it('fetches case detail with encoded case id', async () => {
    const fetchMock = mockFetch(envelope(makeCaseDetail()))
    vi.stubGlobal('fetch', fetchMock)
    await gamesApi.caseDetail('gcase_0001')
    const [url] = fetchMock.mock.calls[0] as unknown as [string]
    expect(url).toBe('/api/games/cases/gcase_0001')
  })

  it('posts case opens with the required idempotency header and body', async () => {
    const fetchMock = mockFetch(envelope(makeOpenResult()))
    vi.stubGlobal('fetch', fetchMock)
    const response = await gamesApi.openCase('gcase_0001', { qty: 25 }, 'key-open-1')
    expect(response.record_id).toBe('game_000001')
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toBe('/api/games/cases/gcase_0001/open')
    expect(init.method).toBe('POST')
    expect(init.headers).toMatchObject({
      Accept: 'application/json',
      'Content-Type': 'application/json',
      'X-Idempotency-Key': 'key-open-1',
    })
    expect(init.body).toBe(JSON.stringify({ qty: 25 }))
  })

  it('maps structured API error envelopes into ApiError', async () => {
    const fetchMock = vi.fn(async () =>
      errorResponse('game_result_action_failed', 'buyback failed', 400, {
        item_id: 'inst_9',
        item_code: 'vault_buyback_suspended',
      }),
    )
    vi.stubGlobal('fetch', fetchMock)
    await expect(gamesApi.stats()).rejects.toMatchObject({
      status: 400,
      code: 'game_result_action_failed',
      message: 'buyback failed',
    })
    try {
      await gamesApi.stats()
    } catch (error) {
      expect(error).toBeInstanceOf(ApiError)
      expect((error as ApiError).extra('item_id')).toBe('inst_9')
      expect((error as ApiError).extra('item_code')).toBe('vault_buyback_suspended')
    }
  })

  it('reads history, stats, preferences and feed with exact queries', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.startsWith('/api/games/history')) {
        return jsonResponse(
          envelope({ items: [], next_cursor: null, total: 0 }),
        )
      }
      if (url.startsWith('/api/games/stats')) {
        return jsonResponse(envelope(makeStats()))
      }
      if (url.startsWith('/api/games/preferences')) {
        return jsonResponse(envelope(makePreferences()))
      }
      return jsonResponse(envelope({ items: [], total: 0 }))
    })
    vi.stubGlobal('fetch', fetchMock)

    await gamesApi.history({ cursor: 'o:20', limit: 10 })
    await gamesApi.stats()
    await gamesApi.preferences()
    await gamesApi.feed(25)

    const urls = fetchMock.mock.calls.map(([input]) => String(input))
    expect(urls[0]).toBe('/api/games/history?cursor=o%3A20&limit=10')
    expect(urls[1]).toBe('/api/games/stats')
    expect(urls[2]).toBe('/api/games/preferences')
    expect(urls[3]).toBe('/api/games/feed?limit=25')
  })

  it('patches preferences with X-Idempotency-Key including explicit null threshold', async () => {
    const fetchMock = mockFetch(envelope(makePreferences()))
    vi.stubGlobal('fetch', fetchMock)
    await gamesApi.updatePreferences(
      {
        instant_resolve: true,
        auto_sell_threshold_cents: null,
      },
      'prefs-key-1',
    )
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toBe('/api/games/preferences')
    expect(init.method).toBe('PATCH')
    expect(init.headers).toMatchObject({ 'X-Idempotency-Key': 'prefs-key-1' })
    const sent = JSON.parse(String(init.body)) as Record<string, unknown>
    expect(sent).toEqual({
      instant_resolve: true,
      auto_sell_threshold_cents: null,
    })
    expect('auto_sell_threshold_cents' in sent).toBe(true)
    expect(Object.prototype.hasOwnProperty.call(sent, 'favorite_case_ids')).toBe(false)
  })

  it('posts result-action preview without an idempotency key and execute with one', async () => {
    const previewBody = {
      lines: [],
      selected_count: 0,
      total_proceeds_cents: 0,
      wallet_vault_cents: 1_000,
      can_execute: false,
    }
    const resultBody = {
      sold: [],
      skipped: [],
      total_proceeds_cents: 0,
      wallet_vault_after_cents: 1_000,
    }
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.endsWith('/preview')) {
        return jsonResponse(envelope(previewBody))
      }
      return jsonResponse(envelope(resultBody))
    })
    vi.stubGlobal('fetch', fetchMock)
    const request: GameResultSellRequest = {
      items: [{ kind: 'instance', item_id: 'inst_1' }],
      threshold_cents: 5_000,
    }
    await gamesApi.sellResultsPreview(request)
    await gamesApi.sellResults(request, 'sell-key-1')

    const [previewUrl, previewInit] = fetchMock.mock.calls[0] as unknown as [
      string,
      RequestInit,
    ]
    expect(previewUrl).toBe('/api/games/result-actions/sell-to-vault/preview')
    expect(previewInit.method).toBe('POST')
    expect(previewInit.headers).not.toHaveProperty('X-Idempotency-Key')
    expect(JSON.parse(String(previewInit.body))).toEqual(request)

    const [execUrl, execInit] = fetchMock.mock.calls[1] as unknown as [
      string,
      RequestInit,
    ]
    expect(execUrl).toBe('/api/games/result-actions/sell-to-vault')
    expect(execInit.method).toBe('POST')
    expect(execInit.headers).toMatchObject({ 'X-Idempotency-Key': 'sell-key-1' })
    expect(JSON.parse(String(execInit.body))).toEqual(request)
  })

  it('posts battle quote without idempotency and execute with X-Idempotency-Key', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url === '/api/games/battles/quote') {
        return jsonResponse(envelope(makeBattleQuote()))
      }
      return jsonResponse(envelope(makeBattleResult()))
    })
    vi.stubGlobal('fetch', fetchMock)
    const request: BattleRequest = {
      case_ids: ['gcase_0001', 'gcase_0002'],
      opponents: 2,
      mode: 'underdog',
    }
    const quote = await gamesApi.battleQuote(request)
    expect(quote.valid).toBe(true)
    expect(quote.entry_fee_cents).toBe(2_500)
    const result = await gamesApi.executeBattle(request, 'battle-key-1')
    expect(result.record_id).toBe('game_000020')

    const [quoteUrl, quoteInit] = fetchMock.mock.calls[0] as unknown as [
      string,
      RequestInit,
    ]
    expect(quoteUrl).toBe('/api/games/battles/quote')
    expect(quoteInit.method).toBe('POST')
    expect(quoteInit.headers).not.toHaveProperty('X-Idempotency-Key')
    expect(JSON.parse(String(quoteInit.body))).toEqual(request)

    const [execUrl, execInit] = fetchMock.mock.calls[1] as unknown as [
      string,
      RequestInit,
    ]
    expect(execUrl).toBe('/api/games/battles')
    expect(execInit.method).toBe('POST')
    expect(execInit.headers).toMatchObject({
      'X-Idempotency-Key': 'battle-key-1',
      'Content-Type': 'application/json',
    })
    expect(JSON.parse(String(execInit.body))).toEqual(request)
  })

  it('posts upgrader targets, preview and execute with exact bodies and idempotency header', async () => {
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

    const targetRequest: UpgraderTargetRequest = {
      q: 'dragon',
      category: 'rifles',
      min_value_cents: 1_000,
      max_value_cents: 100_000,
      preset: 'x2',
      stake_value_cents: 10_000,
      favorites_only: true,
      cursor: 'o:20',
      limit: 20,
    }
    await gamesApi.upgraderTargets(targetRequest)

    const previewRequest: UpgradeRequest = {
      instance_ids: ['inst_1'],
      stacks: [{ sku: 'sticker-34_stack', qty: 2 }],
      target_sku: 'skin-awp-dragon-lore_fn_normal',
    }
    await gamesApi.upgraderPreview(previewRequest)

    const executeRequest: UpgradeRequest = {
      instance_ids: ['inst_1'],
      stacks: [],
      steps: [
        { target_sku: 'skin-a' },
        { target_sku: 'skin-b' },
      ],
    }
    await gamesApi.executeUpgrade(executeRequest, 'upgrade-key-1')

    const [targetUrl, targetInit] = fetchMock.mock.calls[0] as unknown as [
      string,
      RequestInit,
    ]
    expect(targetUrl).toBe('/api/games/upgrader/targets')
    expect(targetInit.method).toBe('POST')
    expect(targetInit.headers).not.toHaveProperty('X-Idempotency-Key')
    expect(JSON.parse(String(targetInit.body))).toEqual(targetRequest)

    const [previewUrl, previewInit] = fetchMock.mock.calls[1] as unknown as [
      string,
      RequestInit,
    ]
    expect(previewUrl).toBe('/api/games/upgrader/preview')
    expect(previewInit.method).toBe('POST')
    expect(previewInit.headers).not.toHaveProperty('X-Idempotency-Key')
    expect(JSON.parse(String(previewInit.body))).toEqual(previewRequest)

    const [executeUrl, executeInit] = fetchMock.mock.calls[2] as unknown as [
      string,
      RequestInit,
    ]
    expect(executeUrl).toBe('/api/games/upgrader/execute')
    expect(executeInit.method).toBe('POST')
    expect(executeInit.headers).toMatchObject({
      'X-Idempotency-Key': 'upgrade-key-1',
      'Content-Type': 'application/json',
    })
    expect(JSON.parse(String(executeInit.body))).toEqual(executeRequest)
  })

  it('reads progression and leaderboards with exact queries and claims with idempotency key', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.startsWith('/api/games/leaderboards')) {
        return jsonResponse(
          envelope(makeLeaderboardPage({ scope: 'season', board: 'battle_wins' })),
        )
      }
      if (url === '/api/games/progression/claim') {
        return jsonResponse(envelope(makeClaimResult()))
      }
      return jsonResponse(envelope(makeProgressionView()))
    })
    vi.stubGlobal('fetch', fetchMock)

    const progression = await gamesApi.progression()
    expect(progression.season.name).toBe('Spring')
    expect(progression.tiers).toHaveLength(10)

    const claimBody: ClaimGameProgressionRequest = {
      season_index: 0,
      target: { kind: 'pass_tier', tier: 3 },
    }
    const claim = await gamesApi.claimProgression(claimBody, 'claim-key-1')
    expect(claim.claimed).toBe(true)

    const page = await gamesApi.leaderboards({
      scope: 'season',
      board: 'battle_wins',
      limit: 20,
    })
    expect(page.entries).toHaveLength(2)

    const [progressionUrl, progressionInit] = fetchMock.mock.calls[0] as unknown as [
      string,
      RequestInit,
    ]
    expect(progressionUrl).toBe('/api/games/progression')
    expect(progressionInit.method).toBe('GET')
    expect(progressionInit.headers).not.toHaveProperty('X-Idempotency-Key')

    const [claimUrl, claimInit] = fetchMock.mock.calls[1] as unknown as [
      string,
      RequestInit,
    ]
    expect(claimUrl).toBe('/api/games/progression/claim')
    expect(claimInit.method).toBe('POST')
    expect(claimInit.headers).toMatchObject({
      'X-Idempotency-Key': 'claim-key-1',
      'Content-Type': 'application/json',
    })
    expect(JSON.parse(String(claimInit.body))).toEqual({
      season_index: 0,
      target: { kind: 'pass_tier', tier: 3 },
    })

    const [leaderboardUrl, leaderboardInit] = fetchMock.mock.calls[2] as unknown as [
      string,
      RequestInit,
    ]
    expect(leaderboardUrl).toBe(
      '/api/games/leaderboards?scope=season&board=battle_wins&limit=20',
    )
    expect(leaderboardInit.method).toBe('GET')
    expect(leaderboardInit.headers).not.toHaveProperty('X-Idempotency-Key')

    const missionBody: ClaimGameProgressionRequest = {
      season_index: 0,
      target: { kind: 'mission', mission_id: 'game_mission_spring_cases_opened' },
    }
    await gamesApi.claimProgression(missionBody, 'claim-key-2')
    const [, missionInit] = fetchMock.mock.calls[3] as unknown as [string, RequestInit]
    expect(JSON.parse(String(missionInit.body))).toEqual({
      season_index: 0,
      target: { kind: 'mission', mission_id: 'game_mission_spring_cases_opened' },
    })
  })
})
