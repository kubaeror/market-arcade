import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { useState } from 'react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { GamesPreferences } from '../../api/games'
import {
  envelope,
  errorResponse,
  jsonResponse,
  makeCard,
  makeCasesOverview,
  makePreferences,
} from '../../test/gamesFixtures'
import { BattleCasePicker } from './BattleCasePicker'

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

const alpha = makeCard({ id: 'gcase_0001', name: 'Alpha Case', price_cents: 2_500 })
const favorite = makeCard({
  id: 'gcase_0002',
  name: 'Favorite Rare Case',
  rarity: 'rare',
  family: 'seasonal',
  pool_type: 'knife_only',
  season_id: 'spring',
  price_cents: 4_000,
  top_chance_bps: 400,
})
const epic = makeCard({
  id: 'gcase_0003',
  name: 'Epic Case',
  rarity: 'epic',
  family: 'chance_10',
  pool_type: 'glove_only',
  price_cents: 1_000,
  top_chance_bps: 1_000,
})

function Harness({ initial = [] as string[] }) {
  const [sequence, setSequence] = useState<string[]>(initial)
  const [client] = useState(
    () =>
      new QueryClient({
        defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
      }),
  )
  return (
    <MemoryRouter initialEntries={['/games/battles']}>
      <QueryClientProvider client={client}>
        <BattleCasePicker sequence={sequence} onSequenceChange={setSequence} />
        <output data-testid="sequence-state">{sequence.join(',')}</output>
      </QueryClientProvider>
    </MemoryRouter>
  )
}

function setupApi(options: { preferences?: GamesPreferences | null } = {}) {
  let preferences: GamesPreferences | null =
    options.preferences === undefined ? makePreferences({ favorite_case_ids: ['gcase_0002'] }) : options.preferences
  const overviewRequests: URL[] = []
  const preferencePatches: Array<{ key: string | null; body: Record<string, unknown> }> = []
  const fetchMock = vi.fn(async (input: RequestInfo | URL, rawInit?: RequestInit) => {
    const init = rawInit ?? {}
    const url = new URL(String(input), 'http://localhost')
    const method = init.method ?? 'GET'
    const headers = (init.headers ?? {}) as Record<string, string>
    const body = init.body ? JSON.parse(String(init.body)) : null
    if (url.pathname === '/api/games/overview' && method === 'GET') {
      overviewRequests.push(url)
      const filtered = url.searchParams.has('family')
      const cards = filtered ? [alpha] : [alpha, favorite, epic]
      return jsonResponse(
        envelope(
          makeCasesOverview({
            case_count: 100,
            case_of_day: 'gcase_0001',
            cases: cards,
          }),
        ),
      )
    }
    if (url.pathname === '/api/games/preferences' && method === 'GET') {
      if (preferences === null) {
        return errorResponse('session_required', 'No active session', 401)
      }
      return jsonResponse(envelope(preferences))
    }
    if (url.pathname === '/api/games/preferences' && method === 'PATCH') {
      preferencePatches.push({ key: headers['X-Idempotency-Key'] ?? null, body })
      preferences = { ...preferences, ...body } as GamesPreferences
      return jsonResponse(envelope(preferences))
    }
    return errorResponse('not_found', `unmocked ${method} ${url.pathname}`, 404)
  })
  vi.stubGlobal('fetch', fetchMock)
  return { fetchMock, overviewRequests, preferencePatches }
}

describe('BattleCasePicker', () => {
  it('battleCasePickerSharesFiltersSortingBadgesAndFavorites', async () => {
    const user = userEvent.setup()
    const { overviewRequests, preferencePatches } = setupApi()
    render(<Harness />)

    const options = await screen.findAllByTestId('battle-case-option')
    expect(options).toHaveLength(3)
    const alphaOption = options.find(
      (node) => node.getAttribute('data-case-id') === 'gcase_0001',
    )!
    expect(alphaOption).toHaveTextContent('Alpha Case')
    expect(alphaOption).toHaveTextContent('Common')
    expect(alphaOption).toHaveTextContent('Standard')
    expect(alphaOption).toHaveTextContent('Mixed')
    expect(alphaOption).toHaveTextContent('Top 2.50%')
    expect(alphaOption).toHaveTextContent('$25.00')

    const favoriteCard = screen
      .getAllByTestId('game-case-card')
      .find((node) => node.getAttribute('data-case-id') === 'gcase_0002')!
    expect(favoriteCard).toHaveAttribute('data-favorite', 'true')
    expect(favoriteCard).toHaveTextContent('Rare')
    expect(favoriteCard).toHaveTextContent('Knife only')

    const pinned = screen.getByTestId('battle-pinned-favorites')
    expect(pinned).toHaveTextContent('Favorite Rare Case')
    expect(
      within(pinned).getByRole('button', { name: /^Add to battle.*Favorite Rare Case/i }),
    ).toBeInTheDocument()

    const favoriteButton = screen
      .getAllByTestId('game-case-favorite')
      .find((node) => node.getAttribute('aria-label')?.includes('Alpha Case'))!
    await user.click(favoriteButton)
    await waitFor(() => expect(preferencePatches).toHaveLength(1))
    expect(preferencePatches[0].key).toBeTruthy()
    expect(preferencePatches[0].body).toEqual({
      favorite_case_ids: ['gcase_0002', 'gcase_0001'],
    })

    expect(
      overviewRequests.some(
        (url) => url.searchParams.get('sort') === 'rarity' && url.searchParams.get('order') === 'asc',
      ),
    ).toBe(true)
    const requestsBeforeFilter = overviewRequests.length
    await user.selectOptions(screen.getByLabelText('Family'), 'chance_10')
    await waitFor(() => expect(overviewRequests.length).toBeGreaterThan(requestsBeforeFilter))
    let last = overviewRequests[overviewRequests.length - 1]
    expect(last.searchParams.get('family')).toBe('chance_10')

    await user.selectOptions(screen.getByLabelText('Rarity'), 'mythic')
    await user.selectOptions(screen.getByLabelText('Pool type'), 'knife_only')
    await user.selectOptions(screen.getByLabelText('Availability'), 'true')
    await user.selectOptions(screen.getByLabelText('Season'), 'spring')
    await user.type(screen.getByLabelText('Event tag'), 'boom:sticker_boom')
    await user.selectOptions(screen.getByLabelText('Sort'), 'top_chance')
    await user.selectOptions(screen.getByLabelText('Order'), 'desc')

    await waitFor(() => {
      last = overviewRequests[overviewRequests.length - 1]
      expect(last.searchParams.get('sort')).toBe('top_chance')
      expect(last.searchParams.get('order')).toBe('desc')
      expect([...last.searchParams.keys()]).toEqual(
        expect.arrayContaining([
          'family',
          'season',
          'available',
          'rarity',
          'pool_type',
          'event_tag',
          'sort',
          'order',
        ]),
      )
      expect(last.searchParams.get('family')).toBe('chance_10')
      expect(last.searchParams.get('rarity')).toBe('mythic')
      expect(last.searchParams.get('pool_type')).toBe('knife_only')
      expect(last.searchParams.get('available')).toBe('true')
      expect(last.searchParams.get('season')).toBe('spring')
      expect(last.searchParams.get('event_tag')).toBe('boom:sticker_boom')
      expect(last.searchParams.get('sort')).toBe('top_chance')
      expect(last.searchParams.get('order')).toBe('desc')
    })

    expect(screen.getByTestId('battle-pinned-favorites')).toHaveTextContent(
      'Favorite Rare Case',
    )
  })

  it('favoritesOnlyFilterHidesNonFavoriteCases', async () => {
    const user = userEvent.setup()
    setupApi()
    render(<Harness />)

    expect(await screen.findAllByTestId('battle-case-option')).toHaveLength(3)
    await user.click(screen.getByLabelText('Favorites only'))

    await waitFor(() => {
      const options = screen.getAllByTestId('battle-case-option')
      expect(options).toHaveLength(1)
      expect(options[0]).toHaveAttribute('data-case-id', 'gcase_0002')
    })
    expect(screen.queryByText('Alpha Case')).not.toBeInTheDocument()
    expect(screen.queryByText('Epic Case')).not.toBeInTheDocument()
    expect(screen.getAllByText('Favorite Rare Case').length).toBeGreaterThan(0)

    await user.click(screen.getByLabelText('Favorites only'))
    await waitFor(() => {
      expect(screen.getAllByTestId('battle-case-option')).toHaveLength(3)
    })
  })

  it('shows sequence order, remove, reorder, repetition and fee total', async () => {
    const user = userEvent.setup()
    setupApi()
    render(<Harness initial={['gcase_0001', 'gcase_0002']} />)

    await screen.findAllByTestId('battle-case-option')
    const sequence = screen.getByTestId('battle-case-sequence')
    const items = within(sequence).getAllByTestId('battle-sequence-item')
    expect(items).toHaveLength(2)
    expect(items[0]).toHaveAttribute('data-order', '1')
    expect(items[0]).toHaveTextContent('Alpha Case')
    expect(items[1]).toHaveTextContent('Favorite Rare Case')
    expect(screen.getByTestId('battle-fee-total')).toHaveTextContent('$65.00')

    await user.click(within(items[0]).getByRole('button', { name: /Move Alpha Case later/i }))
    expect(screen.getByTestId('sequence-state')).toHaveTextContent('gcase_0002,gcase_0001')

    await user.click(screen.getByRole('button', { name: /Remove Alpha Case from battle/i }))
    expect(screen.getByTestId('sequence-state')).toHaveTextContent('gcase_0002')

    const addAlpha = screen
      .getAllByTestId('battle-case-option')
      .find((node) => node.getAttribute('data-case-id') === 'gcase_0001')!
    await user.click(within(addAlpha).getByRole('button', { name: /^Add to battle.*Alpha Case/i }))
    await user.click(within(addAlpha).getByRole('button', { name: /^Add to battle.*Alpha Case/i }))
    expect(screen.getByTestId('sequence-state')).toHaveTextContent(
      'gcase_0002,gcase_0001,gcase_0001',
    )
    expect(screen.getByTestId('battle-fee-total')).toHaveTextContent('$90.00')
  })
})
