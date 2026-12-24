import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import {
  envelope,
  errorResponse,
  jsonResponse,
  makeCasesOverview,
} from '../../test/gamesFixtures'
import { GamesHubPage } from './GamesHubPage'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function renderHub() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <MemoryRouter initialEntries={['/games']}>
      <QueryClientProvider client={client}>
        <GamesHubPage />
      </QueryClientProvider>
    </MemoryRouter>,
  )
}

describe('GamesHubPage', () => {
  it('renders season countdown, Case of the Day without discount and games version/count', async () => {
    const overview = makeCasesOverview()
    vi.stubGlobal(
      'fetch',
      vi.fn(async () => jsonResponse(envelope(overview))),
    )
    renderHub()
    expect(await screen.findByRole('heading', { name: /Games Arcade/i })).toBeInTheDocument()
    expect(screen.getByText(/1\.0\.0/)).toBeInTheDocument()
    expect(screen.getByText(/100 cases/i)).toBeInTheDocument()
    expect(screen.getByText('Spring')).toBeInTheDocument()
    expect(screen.getByText('2d 05h')).toBeInTheDocument()

    const spotlight = screen.getByTestId('case-of-day')
    expect(spotlight).toHaveAttribute('data-case-id', 'gcase_0001')
    expect(spotlight).toHaveTextContent('Standard Alpha Case')
    expect(spotlight).toHaveTextContent('$25.00')
    expect(spotlight).toHaveTextContent('$22.50')
    expect(spotlight).toHaveTextContent('$23.00')
    expect(spotlight).toHaveTextContent('90.00%')
    expect(spotlight).toHaveTextContent('92.00%')
    expect(spotlight).toHaveTextContent('2.50%')
    expect(spotlight).not.toHaveTextContent(/discount/i)
    expect(screen.getByRole('link', { name: /Browse all cases/i })).toHaveAttribute(
      'href',
      '/games/cases',
    )
    expect(screen.getByRole('link', { name: /History, stats & live feed/i })).toHaveAttribute(
      'href',
      '/games/history',
    )
    expect(screen.getByRole('link', { name: /Upgrader/i })).toHaveAttribute(
      'href',
      '/games/upgrader',
    )
    expect(screen.getByRole('link', { name: /Case Battles/i })).toHaveAttribute(
      'href',
      '/games/battles',
    )
    expect(screen.getByRole('link', { name: /Arcade Pass/i })).toHaveAttribute(
      'href',
      '/games/progression',
    )
    expect(screen.getByRole('link', { name: /Leaderboards/i })).toHaveAttribute(
      'href',
      '/games/leaderboards',
    )
  })

  it('shows an unavailable explanation when the games artifact is not loaded', async () => {
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      if (String(input).startsWith('/api/games/overview')) {
        return jsonResponse(
          envelope({
            ...makeCasesOverview(),
            available: false,
            games_version: null,
            case_count: 0,
            current_season: null,
            case_of_day: null,
            cases: [],
          }),
        )
      }
      return errorResponse('not_found', 'unmocked', 404)
    })
    vi.stubGlobal('fetch', fetchMock)
    renderHub()
    expect(await screen.findByText('Games are unavailable')).toBeInTheDocument()
    expect(screen.getByText(/game cases artifact is not loaded/i)).toBeInTheDocument()
    expect(screen.getByRole('link', { name: /Browse cases/i })).toBeInTheDocument()
  })

  it('shows an error state with retry when overview fails', async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce(errorResponse('internal_error', 'overview exploded', 500))
      .mockResolvedValueOnce(jsonResponse(envelope(makeCasesOverview())))
    vi.stubGlobal('fetch', fetchMock)
    renderHub()
    expect(await screen.findByText(/overview exploded/)).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Try again/i })).toBeInTheDocument()
  })
})
