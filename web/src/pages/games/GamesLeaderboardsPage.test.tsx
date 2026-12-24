import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type {
  GameLeaderboardBoard,
  GameLeaderboardEntry,
  GameLeaderboardPage,
  GameLeaderboardScope,
} from '../../api/games'
import {
  GAME_NOW,
  envelope,
  errorResponse,
  jsonResponse,
  makeLeaderboardEntry,
  makeLeaderboardPage,
  makeSeasonInfo,
} from '../../test/gamesFixtures'
import { GamesLeaderboardsPage } from './GamesLeaderboardsPage'

vi.mock('../../hooks/useWorldNow', () => ({
  useWorldNow: () => GAME_NOW,
}))

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function entriesForBoard(board: GameLeaderboardBoard): GameLeaderboardEntry[] {
  if (board === 'battle_wins' || board === 'underdog_wins') {
    return [
      makeLeaderboardEntry({
        rank: 1,
        actor_id: 'bot_1',
        actor_kind: 'bot',
        display_name: 'Alpha Bot',
        avatar_initials: 'AB',
        avatar_color: '#22c55e',
        value: 7,
        value_unit: 'wins',
      }),
      makeLeaderboardEntry({
        rank: 2,
        actor_id: 'p_1',
        value: 4,
        value_unit: 'wins',
      }),
    ]
  }
  if (board === 'upgrader_multiplier') {
    return [
      makeLeaderboardEntry({ value: 25_000, value_unit: 'bps' }),
      makeLeaderboardEntry({
        rank: 2,
        actor_id: 'p_2',
        display_name: 'Bob Collector',
        avatar_initials: 'BC',
        value: 12_500,
        value_unit: 'bps',
      }),
    ]
  }
  if (board === 'season_xp') {
    return [
      makeLeaderboardEntry({ value: 450, value_unit: 'xp', season_index: 0 }),
    ]
  }
  return makeLeaderboardPage().entries
}

function pageFor(scope: GameLeaderboardScope, board: GameLeaderboardBoard): GameLeaderboardPage {
  return makeLeaderboardPage({
    scope,
    board,
    season: makeSeasonInfo(),
    entries: entriesForBoard(board),
  })
}

function setupLeaderboards(options: {
  handler?: (url: URL, callIndex: number) => Response | Promise<Response> | undefined
} = {}) {
  const urls: string[] = []
  const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
    const url = new URL(String(input), 'http://localhost')
    urls.push(`${url.pathname}${url.search}`)
    if (url.pathname === '/api/games/leaderboards') {
      const index = urls.filter((entry) => entry.startsWith('/api/games/leaderboards')).length
      const custom = options.handler?.(url, index)
      if (custom) {
        return custom
      }
      const scope = (url.searchParams.get('scope') ?? 'lifetime') as GameLeaderboardScope
      const board = (url.searchParams.get('board') ?? 'largest_pull') as GameLeaderboardBoard
      return jsonResponse(envelope(pageFor(scope, board)))
    }
    return errorResponse('not_found', `Unmocked ${url.pathname}`, 404)
  })
  vi.stubGlobal('fetch', fetchMock)
  return { fetchMock, urls }
}

function renderPage() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <MemoryRouter initialEntries={['/games/leaderboards']}>
      <QueryClientProvider client={client}>
        <GamesLeaderboardsPage />
      </QueryClientProvider>
    </MemoryRouter>,
  )
}

describe('GamesLeaderboardsPage', () => {
  it('loads the default lifetime/largest_pull board with limit 20 and renders rows', async () => {
    let resolveFirst: (response: Response) => void = () => undefined
    const first = new Promise<Response>((resolve) => {
      resolveFirst = resolve
    })
    const harness = setupLeaderboards({
      handler: (_url, index) => (index === 1 ? first : undefined),
    })
    const { container } = renderPage()
    expect(screen.getByText(/Loading leaderboards/i)).toBeInTheDocument()
    expect(harness.urls[0]).toBe(
      '/api/games/leaderboards?scope=lifetime&board=largest_pull&limit=20',
    )
    resolveFirst(jsonResponse(envelope(pageFor('lifetime', 'largest_pull'))))

    expect(
      await screen.findByRole('heading', { name: 'Leaderboards' }),
    ).toBeInTheDocument()
    const rows = await screen.findAllByTestId('leaderboard-row')
    expect(rows).toHaveLength(2)
    expect(rows[0]).toHaveTextContent('#1')
    expect(rows[0]).toHaveTextContent('Alice Trader')
    expect(rows[0]).toHaveTextContent('$1,250.00')
    expect(rows[1]).toHaveTextContent('Bob Collector')
    expect(rows[1]).toHaveTextContent('$750.00')
    expect(screen.getByText(/Players only/i)).toBeInTheDocument()
    expect(container.querySelector('.overflow-x-auto')).not.toBeNull()
    expect(screen.getByTestId('games-leaderboards-page')).toHaveClass('min-w-0')
  })

  it('fetches exact scope/board/limit params when switching scope and board tabs', async () => {
    const user = userEvent.setup()
    const harness = setupLeaderboards()
    renderPage()
    await screen.findByRole('heading', { name: 'Leaderboards' })
    await waitFor(() =>
      expect(harness.urls).toContain(
        '/api/games/leaderboards?scope=lifetime&board=largest_pull&limit=20',
      ),
    )

    const boardTabs = screen.getByRole('tablist', { name: 'Leaderboard board' })
    expect(boardTabs.querySelectorAll('[role="tab"]')).toHaveLength(6)

    await user.click(screen.getByRole('tab', { name: 'Season' }))
    await waitFor(() =>
      expect(harness.urls).toContain(
        '/api/games/leaderboards?scope=season&board=largest_pull&limit=20',
      ),
    )
    expect(screen.getByText('Spring')).toBeInTheDocument()
    expect(screen.getByTestId('leaderboard-season-countdown')).toHaveTextContent('2d 05h')

    await user.click(screen.getByRole('tab', { name: 'Battle wins' }))
    await waitFor(() =>
      expect(harness.urls).toContain(
        '/api/games/leaderboards?scope=season&board=battle_wins&limit=20',
      ),
    )
    const battleRows = await screen.findAllByTestId('leaderboard-row')
    expect(battleRows[0]).toHaveTextContent('Alpha Bot')
    expect(battleRows[0]).toHaveTextContent('Bot')
    expect(battleRows[0]).toHaveTextContent('7 wins')
    expect(screen.getByText(/Players and active bots/i)).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'Upgrader multiplier' }))
    await waitFor(() =>
      expect(harness.urls).toContain(
        '/api/games/leaderboards?scope=season&board=upgrader_multiplier&limit=20',
      ),
    )
    await waitFor(() =>
      expect(screen.getAllByTestId('leaderboard-row')[0]).toHaveTextContent('250.00%'),
    )
    expect(screen.getByText(/Players only/i)).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'Season XP' }))
    await waitFor(() =>
      expect(harness.urls).toContain(
        '/api/games/leaderboards?scope=season&board=season_xp&limit=20',
      ),
    )
    expect(await screen.findByText('450 XP')).toBeInTheDocument()
  })

  it('shows a retryable error state and an empty state', async () => {
    const user = userEvent.setup()
    const harness = setupLeaderboards({
      handler: (_url, index) => {
        if (index === 1) {
          return errorResponse('internal_error', 'Leaderboards exploded', 500)
        }
        return jsonResponse(
          envelope(makeLeaderboardPage({ scope: 'lifetime', board: 'largest_pull', entries: [] })),
        )
      },
    })
    renderPage()
    expect(await screen.findByText('Leaderboards exploded')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Try again' }))
    expect(await screen.findByText(/No leaderboard entries yet/i)).toBeInTheDocument()
    expect(harness.urls.length).toBeGreaterThanOrEqual(2)
  })

  it('uses shared tab semantics with roving tabIndex and arrow-key navigation', async () => {
    const harness = setupLeaderboards()
    renderPage()
    await screen.findAllByTestId('leaderboard-row')

    const lifetimeTab = screen.getByRole('tab', { name: 'Lifetime' })
    const seasonTab = screen.getByRole('tab', { name: 'Season' })
    expect(lifetimeTab).toHaveAttribute('tabindex', '0')
    expect(seasonTab).toHaveAttribute('tabindex', '-1')

    lifetimeTab.focus()
    fireEvent.keyDown(lifetimeTab, { key: 'ArrowRight' })
    await waitFor(() => expect(seasonTab).toHaveAttribute('aria-selected', 'true'))
    expect(document.activeElement).toBe(seasonTab)
    await waitFor(() =>
      expect(harness.urls).toContain(
        '/api/games/leaderboards?scope=season&board=largest_pull&limit=20',
      ),
    )

    const largestTab = screen.getByRole('tab', { name: 'Largest pull' })
    const upgraderTab = screen.getByRole('tab', { name: 'Upgrader value' })
    expect(largestTab).toHaveAttribute('tabindex', '0')
    expect(upgraderTab).toHaveAttribute('tabindex', '-1')
    largestTab.focus()
    fireEvent.keyDown(largestTab, { key: 'ArrowRight' })
    await waitFor(() => expect(upgraderTab).toHaveAttribute('aria-selected', 'true'))
    expect(document.activeElement).toBe(upgraderTab)
    await waitFor(() =>
      expect(harness.urls).toContain(
        '/api/games/leaderboards?scope=season&board=upgrader_value&limit=20',
      ),
    )
  })
})
