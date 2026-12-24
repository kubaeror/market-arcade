import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { GameRecord } from '../../api/games'
import {
  envelope,
  errorResponse,
  jsonResponse,
  makeBattleRecord,
  makeCard,
  makeCaseOpenRecord,
  makeCasesOverview,
  makeFeedEntry,
  makeStats,
  makeUpgradeRecord,
} from '../../test/gamesFixtures'
import { GamesHistoryPage } from './GamesHistoryPage'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function renderHistory() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <MemoryRouter initialEntries={['/games/history']}>
      <QueryClientProvider client={client}>
        <GamesHistoryPage />
      </QueryClientProvider>
    </MemoryRouter>,
  )
}

function catalogResponse(url: URL) {
  const skus = (url.searchParams.get('skus') ?? '').split(',').filter(Boolean)
  const known: Record<string, string> = {
    'skin-ak47-redline_ft_normal': 'AK-47 | Redline',
    'skin-target': 'AK-47 | Target',
  }
  return jsonResponse({
    items: skus
      .filter((sku) => known[sku])
      .map((sku) => ({
        sku,
        base_id: `base-${sku}`,
        name: known[sku],
        base_name: known[sku],
        category: 'rifles',
        category_name: 'Rifles',
        rarity: 'rarity_rare',
        rarity_name: 'Rare',
        rarity_color: '#4b69ff',
        collection: null,
        collection_name: null,
        wear: null,
        wear_name: null,
        edition: null,
        kind: 'unique_skin_variant',
        stackable: false,
        image: `${sku}.png`,
        liquidity_tier: 'high',
        tags: [],
        provenance_class: 'none',
        provenance_eligible: false,
        min_float_micro: null,
        max_float_micro: null,
        seed_price_cents: 1_000,
        reference_price_cents: 1_000,
        fvm_cents: 1_000,
        confidence_bps: 9_000,
        last_price_cents: null,
        best_bid_cents: null,
        best_ask_cents: null,
        mid_cents: null,
        spread_bps: null,
        change_24h_bps: null,
        change_7d_bps: null,
        volume_24h_qty: 0,
        volume_24h_gross_cents: 0,
        sparkline: [],
        discount_vs_reference_bps: null,
        demand: { score_bps: 10_000, label: 'steady' },
      })),
    missing: skus.filter((sku) => !known[sku]),
    revision: 3,
    world_time_ms: 1_766_210_000_000,
  })
}

function mockApi(options: {
  historyPages?: Record<string, { items: GameRecord[]; next_cursor: string | null; total: number }>
  historyError?: (callIndex: number) => Response | null
  stats?: ReturnType<typeof makeStats> | null
  feedItems?: ReturnType<typeof makeFeedEntry>[]
  feedError?: () => Response | null
  overviewError?: boolean
  catalogFails?: boolean
  onRequest?: (url: URL, init?: RequestInit) => void
}) {
  let historyCalls = 0
  const pages = options.historyPages ?? {
    default: {
      items: [makeCaseOpenRecord(), makeUpgradeRecord(), makeBattleRecord()],
      next_cursor: null,
      total: 3,
    },
  }
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), 'http://localhost')
    options.onRequest?.(url, init)
    if (url.pathname === '/api/games/overview') {
      if (options.overviewError) {
        return errorResponse('games_unavailable', 'overview unavailable', 503)
      }
      return jsonResponse(
        envelope({
          ...makeCasesOverview(),
          cases: [makeCard({ id: 'gcase_0001', name: 'Standard Alpha Case' })],
          case_count: 1,
          case_of_day: 'gcase_0001',
        }),
      )
    }
    if (url.pathname === '/api/games/history') {
      historyCalls += 1
      const failure = options.historyError?.(historyCalls)
      if (failure) {
        return failure
      }
      const cursor = url.searchParams.get('cursor')
      const page = cursor ? pages[cursor] : pages.default
      return jsonResponse(
        envelope(page ?? { items: [], next_cursor: null, total: 0 }),
      )
    }
    if (url.pathname === '/api/games/stats') {
      if (options.stats === null) {
        return errorResponse('session_required', 'No active session', 401)
      }
      return jsonResponse(envelope(options.stats ?? makeStats()))
    }
    if (url.pathname === '/api/games/feed') {
      const feedFailure = options.feedError?.()
      if (feedFailure) {
        return feedFailure
      }
      const items = options.feedItems ?? [
        makeFeedEntry({ id: 'feed_new', at_ms: 1_766_210_200_000, actor_name: 'Bot One', value_cents: 3_000 }),
        makeFeedEntry({
          id: 'feed_old',
          at_ms: 1_766_210_100_000,
          kind: 'case_open',
          actor_name: 'Alice',
          actor_kind: 'profile',
          case_rarity: 'rare',
          pool_type: 'knife_only',
          sku: 'skin-ak47-redline_ft_normal',
          value_cents: 1_500,
          mode: null,
          big_pull: false,
        }),
      ]
      return jsonResponse(envelope({ items, total: items.length }))
    }
    if (url.pathname === '/api/catalog/lookup') {
      if (options.catalogFails) {
        return errorResponse('games_unavailable', 'catalog unavailable', 503)
      }
      return catalogResponse(url)
    }
    return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
  })
  vi.stubGlobal('fetch', fetchMock)
  return fetchMock
}

describe('GamesHistoryPage', () => {
  it('renders history records, stats cards and public feed newest-first without mutations', async () => {
    const requests: Array<{ path: string; method: string; url: URL }> = []
    const fetchMock = mockApi({
      onRequest: (url, init) =>
        requests.push({ path: url.pathname, method: init?.method ?? 'GET', url }),
    })
    renderHistory()
    const records = await screen.findAllByTestId('game-history-record')
    expect(records).toHaveLength(3)
    expect(records[0]).toHaveAttribute('data-record-id', 'game_000007')
    expect(records[0]).toHaveTextContent('Case open')
    expect(records[0]).toHaveTextContent('gcase_0001')
    expect(records[0]).toHaveTextContent('serial 7')
    expect(records[0]).toHaveTextContent('$26.00')
    await waitFor(() => {
      expect(records[0]).toHaveTextContent('2 × Standard Alpha Case')
      expect(records[2]).toHaveTextContent('Cases Standard Alpha Case')
    })
    expect(records[1]).toHaveTextContent('Upgrader')
    expect(records[1]).toHaveTextContent('Won')
    expect(records[1]).toHaveTextContent('3958 bps')
    expect(records[2]).toHaveTextContent('Case battle')
    expect(records[2]).toHaveTextContent('Underdog')
    expect(records[2]).toHaveTextContent('Seat 0')

    expect(screen.getByTestId('game-stats-panel')).toHaveTextContent('42')
    expect(screen.getByTestId('game-stats-panel')).toHaveTextContent('123 XP')
    expect(screen.getByTestId('game-stats-panel')).toHaveTextContent(/Lifetime/i)
    expect(screen.getByTestId('game-stats-panel')).toHaveTextContent(/Season/i)

    const feedRows = await screen.findAllByTestId('game-feed-entry')
    expect(feedRows).toHaveLength(2)
    expect(feedRows[0]).toHaveAttribute('data-feed-id', 'feed_new')
    expect(feedRows[0]).toHaveTextContent('Bot One')
    expect(feedRows[0]).toHaveTextContent('Underdog')
    expect(feedRows[0]).toHaveTextContent('Common')
    expect(feedRows[0]).toHaveTextContent('Mixed')
    expect(feedRows[0]).toHaveTextContent('$30.00')
    expect(feedRows[1]).toHaveAttribute('data-feed-id', 'feed_old')
    expect(feedRows[1]).toHaveTextContent('Alice')
    await waitFor(() => expect(fetchMock).toHaveBeenCalled())
    expect(requests.every((request) => request.method === 'GET')).toBe(true)
    expect(requests.some((request) => request.path === '/api/games/history')).toBe(true)
    expect(requests.some((request) => request.path === '/api/games/stats')).toBe(true)
    expect(requests.some((request) => request.path === '/api/games/feed')).toBe(true)
  })

  it('loads more history with the returned cursor and appends records', async () => {
    const seenCursors: Array<string | null> = []
    mockApi({
      historyPages: {
        default: {
          items: [makeCaseOpenRecord()],
          next_cursor: 'o:2',
          total: 2,
        },
        'o:2': {
          items: [makeCaseOpenRecord({ id: 'game_000010', serial: 10 })],
          next_cursor: null,
          total: 2,
        },
      },
      onRequest: (url) => {
        if (url.pathname === '/api/games/history') {
          seenCursors.push(url.searchParams.get('cursor'))
        }
      },
    })
    renderHistory()
    await screen.findByText(/game_000007/)
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Load more/i }))
    await waitFor(() => {
      expect(screen.getAllByTestId('game-history-record')).toHaveLength(2)
    })
    expect(screen.getByText(/game_000010/)).toBeInTheDocument()
    expect(seenCursors).toEqual([null, 'o:2'])
    expect(screen.queryByRole('button', { name: /Load more/i })).not.toBeInTheDocument()
  })

  it('opens a replay dialog from a record on demand without mutation calls', async () => {
    mockApi({
      historyPages: {
        default: { items: [makeCaseOpenRecord()], next_cursor: null, total: 1 },
      },
    })
    renderHistory()
    await screen.findByTestId('game-history-record')
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Replay/i }))
    const dialog = await screen.findByRole('dialog', { name: /Replay game record/i })
    expect(dialog).toHaveTextContent('game_000007')
    expect(within(dialog).getByTestId('game-replay-panel')).toBeInTheDocument()
    expect(requestsNoMutation()).toBe(true)
  })

  it('opens a battle replay dialog from stored compact seats without mutation calls', async () => {
    mockApi({
      historyPages: {
        default: { items: [makeBattleRecord()], next_cursor: null, total: 1 },
      },
    })
    renderHistory()
    const record = await screen.findByTestId('game-history-record')
    expect(record).toHaveTextContent('Underdog')
    const user = userEvent.setup()
    await user.click(within(record).getByRole('button', { name: /Replay/i }))
    const dialog = await screen.findByRole('dialog', { name: /Replay game record/i })
    const panel = within(dialog).getByTestId('game-replay-panel')
    expect(panel).toHaveAttribute('data-kind', 'battle')
    expect(panel).toHaveTextContent('Underdog')
    expect(panel).toHaveTextContent('Seat 0')
    expect(panel).toHaveTextContent('Alice')
    await waitFor(() => {
      expect(within(panel).getByText('AK-47 | Target')).toBeInTheDocument()
    })
    expect(requestsNoMutation()).toBe(true)
  })

  it('falls back to raw case ids when the overview catalog is unavailable', async () => {
    mockApi({
      overviewError: true,
      historyPages: {
        default: { items: [makeCaseOpenRecord()], next_cursor: null, total: 1 },
      },
      feedItems: [],
    })
    renderHistory()
    const record = await screen.findByTestId('game-history-record')
    await waitFor(() => {
      expect(record).toHaveTextContent('2 × gcase_0001')
    })
    expect(record).not.toHaveTextContent('Standard Alpha Case')
  })

  it('shows a sign-in state when history is unauthorized', async () => {
    mockApi({
      historyError: () => errorResponse('session_required', 'No active session', 401),
      stats: null,
    })
    renderHistory()
    expect(await screen.findByText('Sign in to view game history')).toBeInTheDocument()
  })

  it('shows empty history and feed states', async () => {
    mockApi({
      historyPages: { default: { items: [], next_cursor: null, total: 0 } },
      feedItems: [],
    })
    renderHistory()
    expect(await screen.findByText('No games played yet')).toBeInTheDocument()
    expect(await screen.findByText('No live drops yet')).toBeInTheDocument()
  })

  it('shows feed unavailable error with retry', async () => {
    let fail = true
    const fetchMock = vi.fn(async (input: RequestInfo | URL, _init?: RequestInit) => {
      const url = new URL(String(input), 'http://localhost')
      if (url.pathname === '/api/games/feed') {
        if (fail) {
          fail = false
          return errorResponse('games_unavailable', 'feed unavailable', 503)
        }
        return jsonResponse(envelope({ items: [makeFeedEntry()], total: 1 }))
      }
      if (url.pathname === '/api/games/history') {
        return jsonResponse(envelope({ items: [], next_cursor: null, total: 0 }))
      }
      if (url.pathname === '/api/games/stats') {
        return jsonResponse(envelope(makeStats()))
      }
      if (url.pathname === '/api/catalog/lookup') {
        return catalogResponse(url)
      }
      return errorResponse('not_found', 'unmocked', 404)
    })
    vi.stubGlobal('fetch', fetchMock)
    renderHistory()
    expect(await screen.findByText(/feed unavailable/)).toBeInTheDocument()
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Try again/i }))
    expect(await screen.findByTestId('game-feed-entry')).toHaveTextContent('Bot One')
  })

  it('shows retry on history failure and resolves SKU fallbacks when catalog lookup is unavailable', async () => {
    let fail = true
    const fetchMock = vi.fn(async (input: RequestInfo | URL, _init?: RequestInit) => {
      const url = new URL(String(input), 'http://localhost')
      if (url.pathname === '/api/games/history') {
        if (fail) {
          fail = false
          return errorResponse('internal_error', 'history exploded', 500)
        }
        return jsonResponse(
          envelope({
            items: [makeCaseOpenRecord()],
            next_cursor: null,
            total: 1,
          }),
        )
      }
      if (url.pathname === '/api/games/stats') {
        return jsonResponse(envelope(makeStats()))
      }
      if (url.pathname === '/api/games/feed') {
        return jsonResponse(envelope({ items: [], total: 0 }))
      }
      if (url.pathname === '/api/catalog/lookup') {
        return errorResponse('games_unavailable', 'catalog unavailable', 503)
      }
      return errorResponse('not_found', 'unmocked', 404)
    })
    vi.stubGlobal('fetch', fetchMock)
    renderHistory()
    expect(await screen.findByText(/history exploded/)).toBeInTheDocument()
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: /Try again/i }))
    const record = await screen.findByTestId('game-history-record')
    await waitFor(() => {
      expect(record).toHaveTextContent('Sticker | Mystery')
    })
    expect(initMethods(fetchMock).every((method) => method === 'GET')).toBe(true)
  })
})

function initMethods(fetchMock: ReturnType<typeof vi.fn>) {
  return fetchMock.mock.calls.map(([, init]) => (init as RequestInit | undefined)?.method ?? 'GET')
}

function requestsNoMutation() {
  const fetchMock = globalThis.fetch as ReturnType<typeof vi.fn>
  return initMethods(fetchMock).every((method) => method === 'GET')
}
