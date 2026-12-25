import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { GameCaseCard as GameCaseCardType } from '../../api/games'
import {
  envelope,
  errorResponse,
  jsonResponse,
  makeCard,
  makeCasesOverview,
  makePreferences,
} from '../../test/gamesFixtures'
import { GamesCasesPage } from './GamesCasesPage'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

function LocationProbe() {
  const location = useLocation()
  return <output data-testid="location">{`${location.pathname}${location.search}`}</output>
}

function makeHundredCases(): GameCaseCardType[] {
  const cards = Array.from({ length: 100 }, (_, index) => {
    const id = `gcase_${String(index + 1).padStart(4, '0')}`
    if (index === 98) {
      return makeCard({
        id,
        name: 'Winter Archive Case',
        family: 'seasonal',
        rarity: 'epic',
        season_id: 'winter',
        available: false,
        unavailable_reason: 'season',
        price_cents: 4_000,
        top_chance_bps: 500,
      })
    }
    if (index === 99) {
      return makeCard({
        id,
        name: 'Boom Event Case',
        family: 'seasonal',
        rarity: 'mythic',
        season_id: 'spring',
        event_tag: 'boom:sticker_boom',
        available: false,
        unavailable_reason: 'event',
        price_cents: 7_500,
        top_chance_bps: 800,
      })
    }
    return makeCard({
      id,
      name: index === 0 ? 'Standard Alpha Case' : `Case ${index + 1}`,
      family: index % 7 === 1 ? 'chance_10' : 'standard',
      rarity: index % 6 === 2 ? 'epic' : 'common',
      price_cents: 2_500 + index * 10,
    })
  })
  return cards
}

function renderCases(initialEntry = '/games/cases') {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <MemoryRouter initialEntries={[initialEntry]}>
      <QueryClientProvider client={client}>
        <Routes>
          <Route
            path="/games/cases"
            element={
              <>
                <GamesCasesPage />
                <LocationProbe />
              </>
            }
          />
        </Routes>
      </QueryClientProvider>
    </MemoryRouter>,
  )
}

function mockGamesApi(options: {
  cards?: GameCaseCardType[]
  preferences?: ReturnType<typeof makePreferences> | null
  onOverview?: (url: URL) => void
} = {}) {
  const cards = options.cards ?? makeHundredCases()
  const overview = makeCasesOverview({
    cases: cards,
    case_count: cards.length,
    case_of_day: cards[0]?.id ?? null,
  })
  const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
    const url = new URL(String(input), 'http://localhost')
    if (url.pathname === '/api/games/overview') {
      options.onOverview?.(url)
      return jsonResponse(envelope(overview))
    }
    if (url.pathname === '/api/games/preferences') {
      if (options.preferences === null) {
        return errorResponse('session_required', 'No active session', 401)
      }
      return jsonResponse(envelope(options.preferences ?? makePreferences()))
    }
    if (url.pathname === '/api/catalog/lookup') {
      const skus = (url.searchParams.get('skus') ?? '').split(',').filter(Boolean)
      return jsonResponse(
        envelope({
          items: skus.map((sku) => ({ sku, image: `hero-${sku}.png` })),
          missing: [],
          revision: 3,
        }),
      )
    }
    return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
  })
  vi.stubGlobal('fetch', fetchMock)
  return { fetchMock, overview }
}

describe('GamesCasesPage', () => {
  it('applies the scoped games-theme visual layer while keeping case testids', async () => {
    mockGamesApi({ cards: makeHundredCases().slice(0, 3) })
    const { container } = renderCases()
    await waitFor(() => expect(screen.getAllByTestId('game-case-card')).toHaveLength(3))
    const root = container.firstElementChild
    expect(root).toHaveClass('games-theme')
    expect(screen.getByTestId('case-of-day')).toHaveClass('games-card', 'games-card-accent')
    expect(screen.getAllByTestId('game-case-card')[0]).toHaveClass(
      'games-card',
      'games-card-accent',
    )
    expect(screen.getAllByTestId('game-case-card')[0]).toHaveAttribute('style')
    expect(screen.getByTestId('game-case-filters')).toHaveClass('games-panel')
    expect(screen.getByTestId('game-cases-grid')).toBeInTheDocument()
  })

  it('resolves Case of the Day catalog art from the card theme hero SKUs when available', async () => {
    mockGamesApi({ cards: makeHundredCases().slice(0, 3) })
    renderCases()
    const spotlight = await screen.findByTestId('case-of-day')
    await waitFor(() => {
      expect(
        spotlight.querySelector(
          'img[src="/images/hero-skin-ak47-redline_ft_normal.png"]',
        ),
      ).toBeTruthy()
    })
    expect(spotlight.querySelector('img')?.getAttribute('class')).toContain(
      'games-spotlight-image',
    )
  })

  it('renders all 100 case cards with badges, lock reasons and Case of the Day spotlight', async () => {
    const { overview } = mockGamesApi()
    expect(JSON.stringify(overview)).not.toMatch(/"favorite/)
    renderCases()
    await waitFor(() => {
      expect(screen.getAllByTestId('game-case-card')).toHaveLength(100)
    })
    expect(screen.getByRole('link', { name: /Standard Alpha Case/ })).toHaveAttribute(
      'href',
      '/games/cases/gcase_0001',
    )
    expect(screen.getByText('Locked · Off-season rotation')).toBeInTheDocument()
    expect(screen.getByText('Locked · Event inactive')).toBeInTheDocument()
    expect(screen.getByText(/boom:sticker_boom/)).toBeInTheDocument()

    const spotlight = screen.getByTestId('case-of-day')
    expect(spotlight).toHaveTextContent('Standard Alpha Case')
    expect(spotlight).toHaveTextContent('$25.00')
    expect(spotlight).toHaveTextContent('$22.50')
    expect(spotlight).toHaveTextContent('$23.00')
    expect(spotlight).toHaveTextContent('90.00%')
    expect(spotlight).toHaveTextContent('92.00%')
    expect(spotlight).not.toHaveTextContent(/discount/i)
    expect(screen.getByText('Showing 100 of 100 cases')).toBeInTheDocument()
  })

  it('updates URL/local state and calls server query with exact filter and sort params', async () => {
    const user = userEvent.setup({ delay: null })
    const seen: string[] = []
    mockGamesApi({ cards: makeHundredCases().slice(0, 3), onOverview: (url) => seen.push(url.search) })
    renderCases()
    await screen.findByText('Showing 3 of 3 cases')
    expect(seen[0]).toBe('?sort=rarity&order=asc')

    await user.selectOptions(screen.getByLabelText('Family'), 'chance_10')
    await waitFor(() =>
      expect(seen.some((search) => search.includes('family=chance_10'))).toBe(true),
    )
    await user.selectOptions(screen.getByLabelText('Rarity'), 'epic')
    await user.selectOptions(screen.getByLabelText('Pool type'), 'knife_only')
    await user.selectOptions(screen.getByLabelText('Season'), 'spring')
    await user.selectOptions(screen.getByLabelText('Availability'), 'true')
    await user.selectOptions(screen.getByLabelText('Sort'), 'price')
    await user.selectOptions(screen.getByLabelText('Order'), 'desc')

    await waitFor(() => {
      const last = seen[seen.length - 1]
      expect(last).toContain('family=chance_10')
      expect(last).toContain('rarity=epic')
      expect(last).toContain('pool_type=knife_only')
      expect(last).toContain('season=spring')
      expect(last).toContain('available=true')
      expect(last).toContain('sort=price')
      expect(last).toContain('order=desc')
    })
    const location = screen.getByTestId('location').textContent ?? ''
    expect(location).toContain('/games/cases?')
    expect(location).toContain('family=chance_10')
    expect(location).not.toContain('sort=rarity')
  })

  it('parses URL filters/view and merges client-side favorites markers from preferences', async () => {
    const user = userEvent.setup()
    const seen: string[] = []
    mockGamesApi({
      preferences: makePreferences({ favorite_case_ids: ['gcase_0001'] }),
      onOverview: (url) => seen.push(url.search),
    })
    renderCases(
      '/games/cases?family=chance_5&season=summer&available=false&rarity=legendary&pool_type=glove_only&event_tag=world_event:major&sort=name&order=desc&view=list',
    )
    await waitFor(() => {
      expect(seen[0]).toContain('family=chance_5')
    })
    const first = seen[0]
    expect(first).toContain('season=summer')
    expect(first).toContain('available=false')
    expect(first).toContain('rarity=legendary')
    expect(first).toContain('pool_type=glove_only')
    expect(first).toContain('event_tag=world_event%3Amajor')
    expect(first).toContain('sort=name')
    expect(first).toContain('order=desc')
    expect(first).not.toContain('view=')
    await waitFor(() => {
      expect(screen.getAllByTestId('game-case-card')[0]).toHaveAttribute('data-layout', 'list')
    })
    const favoriteCard = screen
      .getAllByTestId('game-case-card')
      .find((node) => node.getAttribute('data-case-id') === 'gcase_0001')
    expect(favoriteCard).toHaveAttribute('data-favorite', 'true')
    expect(within(favoriteCard!).getByTestId('game-case-favorite')).toBeInTheDocument()
    const other = screen
      .getAllByTestId('game-case-card')
      .find((node) => node.getAttribute('data-case-id') === 'gcase_0002')
    expect(other).toHaveAttribute('data-favorite', 'false')

    await user.click(screen.getByLabelText('Favorites only'))
    await waitFor(() => {
      expect(screen.getAllByTestId('game-case-card')).toHaveLength(1)
    })
    expect(screen.getByText('Showing 1 of 100 cases')).toBeInTheDocument()
    expect(screen.getByTestId('location').textContent).toContain('favorites=1')
  })

  it('renders without favorite markers when preferences are unavailable', async () => {
    mockGamesApi({ preferences: null })
    renderCases()
    await waitFor(() => expect(screen.getAllByTestId('game-case-card')).toHaveLength(100))
    expect(screen.queryByTestId('game-case-favorite')).not.toBeInTheDocument()
    expect(screen.getAllByTestId('game-case-card')[0]).toHaveAttribute('data-favorite', 'false')
  })

  it('toggles client-side favorite case via preferences patch with a fresh key per toggle', async () => {
    const user = userEvent.setup()
    const overview = makeCasesOverview({
      cases: makeHundredCases(),
      case_count: 100,
      case_of_day: 'gcase_0001',
    })
    let storedPreferences = makePreferences({ favorite_case_ids: [] })
    const patches: Array<{ key: string | null; body: Record<string, unknown> }> = []
    let overviewCalls = 0
    const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = new URL(String(input), 'http://localhost')
      if (url.pathname === '/api/games/overview') {
        overviewCalls += 1
        return jsonResponse(envelope(overview))
      }
      if (url.pathname === '/api/games/preferences' && (init?.method ?? 'GET') === 'GET') {
        return jsonResponse(envelope(storedPreferences))
      }
      if (url.pathname === '/api/games/preferences' && init?.method === 'PATCH') {
        const headers = (init.headers ?? {}) as Record<string, string>
        const body = JSON.parse(String(init.body)) as Record<string, unknown>
        patches.push({ key: headers['X-Idempotency-Key'] ?? null, body })
        if (Array.isArray(body.favorite_case_ids)) {
          storedPreferences = {
            ...storedPreferences,
            favorite_case_ids: body.favorite_case_ids as string[],
          }
        }
        return jsonResponse(envelope(storedPreferences))
      }
      return errorResponse('not_found', `unmocked ${url.pathname}`, 404)
    })
    vi.stubGlobal('fetch', fetchMock)
    renderCases()
    await waitFor(() => expect(screen.getAllByTestId('game-case-card')).toHaveLength(100))
    const firstCard = () =>
      screen
        .getAllByTestId('game-case-card')
        .find((node) => node.getAttribute('data-case-id') === 'gcase_0001')!
    expect(firstCard()).toHaveAttribute('data-favorite', 'false')
    await waitFor(() => {
      expect(
        within(firstCard()).getByRole('button', {
          name: /Add Standard Alpha Case to favorites/i,
        }),
      ).toBeInTheDocument()
    })
    await user.click(within(firstCard()).getByRole('button', { name: /Add Standard Alpha Case to favorites/i }))
    await waitFor(() => expect(patches).toHaveLength(1))
    expect(patches[0].key).toBeTruthy()
    expect(patches[0].body).toEqual({ favorite_case_ids: ['gcase_0001'] })
    await waitFor(() => {
      expect(firstCard()).toHaveAttribute('data-favorite', 'true')
    })
    await user.click(
      within(firstCard()).getByRole('button', { name: /Remove Standard Alpha Case from favorites/i }),
    )
    await waitFor(() => expect(patches).toHaveLength(2))
    expect(patches[1].key).toBeTruthy()
    expect(patches[1].key).not.toBe(patches[0].key)
    expect(patches[1].body).toEqual({ favorite_case_ids: [] })
    await waitFor(() => {
      expect(firstCard()).toHaveAttribute('data-favorite', 'false')
    })
    expect(overviewCalls).toBe(1)
  })

  it('keeps typed event-tag input in URL state and applies only complete tags to the server query', async () => {
    const user = userEvent.setup({ delay: null })
    const seen: string[] = []
    mockGamesApi({ cards: makeHundredCases().slice(0, 3), onOverview: (url) => seen.push(url.search) })
    renderCases()
    await screen.findByText('Showing 3 of 3 cases')
    const input = screen.getByLabelText('Event tag')

    await user.type(input, 'w')
    expect(input).toHaveValue('w')
    expect(screen.getByTestId('location').textContent).toContain('event_tag=w')
    expect(seen.some((search) => search.includes('event_tag='))).toBe(false)

    await user.type(input, 'orld_event:')
    expect(input).toHaveValue('world_event:')
    expect(screen.getByTestId('location').textContent).toContain('event_tag=world_event%3A')
    expect(seen.some((search) => search.includes('event_tag='))).toBe(false)

    await user.type(input, 'major')
    expect(input).toHaveValue('world_event:major')
    expect(screen.getByTestId('location').textContent).toContain(
      'event_tag=world_event%3Amajor',
    )
    await waitFor(() => {
      expect(seen.some((search) => search.includes('event_tag=world_event%3Amajor'))).toBe(true)
    })
    expect(seen.some((search) => search.includes('event_tag=w&'))).toBe(false)
    expect(seen.some((search) => search.endsWith('event_tag=w'))).toBe(false)
    expect(
      seen.some((search) => search.includes('event_tag=world_event%3A&')),
    ).toBe(false)
  })

  it('shows unavailable state when the games artifact is absent', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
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
        return jsonResponse(envelope(makePreferences()))
      }),
    )
    renderCases()
    expect(await screen.findByText('Games are unavailable')).toBeInTheDocument()
  })
})
