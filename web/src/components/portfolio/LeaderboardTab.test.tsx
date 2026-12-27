import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { makeLeaderboardItem, makeRival, makeRivalProfile } from '../../test/agentFixtures'

const hoisted = vi.hoisted(() => ({
  useLeaderboard: vi.fn(),
  useLeague: vi.fn(),
  useRivalProfile: vi.fn(),
  useMe: vi.fn(),
  useSkuLookup: vi.fn(),
}))

vi.mock('../../hooks/portfolioQueries', () => ({
  useLeaderboard: hoisted.useLeaderboard,
  useLeague: hoisted.useLeague,
  useRivalProfile: hoisted.useRivalProfile,
}))

vi.mock('../../hooks/queries', () => ({
  useMe: hoisted.useMe,
}))

vi.mock('../../hooks/useSkuLookup', () => ({
  useSkuLookup: hoisted.useSkuLookup,
}))

import { LeaderboardTab } from './LeaderboardTab'

function leaderboardResponse(
  items = [makeLeaderboardItem()],
  overrides: Partial<{
    total: number
    limit: number
    next_cursor: string | null
    profiles_count: number
    bots_count: number
  }> = {},
) {
  return {
    items,
    total: overrides.total ?? items.length,
    limit: overrides.limit ?? 25,
    next_cursor: overrides.next_cursor ?? null,
    profiles_count: overrides.profiles_count ?? items.filter((item) => item.participant_type === 'profile').length,
    bots_count: overrides.bots_count ?? items.filter((item) => item.participant_type !== 'profile').length,
    revision: 5,
    world_time_ms: 1_700_100_000_000,
  }
}

const league = {
  season_weeks: 8,
  season_index: 0,
  season_week: 1,
  weeks_remaining_in_season: 7,
  current_week_index: 0,
  week_start_ms: 1_700_000_000_000,
  week_ends_at_ms: 1_700_600_000_000,
  season_ends_at_ms: 1_705_000_000_000,
  divisions: [
    { id: 'bronze', name: 'Bronze', color: '#b08d57', order: 1, cohort_min: 20, cohort_max: 30, reward_table: [] },
    { id: 'gold', name: 'Gold', color: '#d4af37', order: 3, cohort_min: 20, cohort_max: 30, reward_table: [] },
  ],
  membership: null,
  current_tables: [],
  last_settled_week: null,
  seasons: [],
  trophies: [],
  joined: false,
}

function renderTab() {
  return render(
    <MemoryRouter>
      <LeaderboardTab />
    </MemoryRouter>,
  )
}

beforeEach(() => {
  vi.clearAllMocks()
  hoisted.useMe.mockReturnValue({ data: { id: 'p_me', name: 'Me' } })
  hoisted.useLeague.mockReturnValue({ data: league, isLoading: false, refetch: vi.fn() })
  hoisted.useLeaderboard.mockReturnValue({
    data: leaderboardResponse(),
    isLoading: false,
    isError: false,
    isFetching: false,
    error: null,
    refetch: vi.fn(),
  })
  hoisted.useRivalProfile.mockReturnValue({
    data: makeRivalProfile({ firm: makeRival() }),
    isLoading: false,
    isError: false,
    error: null,
    refetch: vi.fn(),
  })
  hoisted.useSkuLookup.mockReturnValue(new Map())
})

describe('LeaderboardTab', () => {
  it('renders loading, empty and error states', () => {
    hoisted.useLeaderboard.mockReturnValue({
      data: undefined,
      isLoading: true,
      isError: false,
      isFetching: true,
      error: null,
      refetch: vi.fn(),
    })
    const { rerender } = renderTab()
    expect(screen.getByRole('status')).toHaveTextContent('Loading leaderboard…')

    const refetch = vi.fn()
    hoisted.useLeaderboard.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      isFetching: false,
      error: new Error('Leaderboard failed'),
      refetch,
    })
    rerender(
      <MemoryRouter>
        <LeaderboardTab />
      </MemoryRouter>,
    )
    expect(screen.getByRole('alert')).toHaveTextContent('Leaderboard unavailable')
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(refetch).toHaveBeenCalled()

    hoisted.useLeaderboard.mockReturnValue({
      data: leaderboardResponse([], { total: 0 }),
      isLoading: false,
      isError: false,
      isFetching: false,
      error: null,
      refetch: vi.fn(),
    })
    rerender(
      <MemoryRouter>
        <LeaderboardTab />
      </MemoryRouter>,
    )
    expect(screen.getByText('No ranked participants match these filters')).toBeInTheDocument()
  })

  it('bounds a 1k fixture to one page, shows status/division and pages with server cursors', async () => {
    const huge = Array.from({ length: 1_000 }, (_, index) =>
      makeLeaderboardItem({
        rank: index + 1,
        participant_id: `firm_${String(index + 1).padStart(4, '0')}`,
        name: `Firm ${index + 1}`,
        net_worth_cents: 1_000_000 - index,
        division_id: 'gold',
        status: index === 1 ? 'active' : 'active',
      }),
    )
    hoisted.useLeaderboard.mockImplementation((params: { cursor?: string }) => {
      if (params.cursor === '998999:bot:firm_0025') {
        return {
          data: leaderboardResponse([makeLeaderboardItem({ rank: 26, participant_id: 'firm_0026', name: 'Firm 26' })], {
            total: 1_000,
            limit: 25,
            next_cursor: '999974:bot:firm_0050',
          }),
          isLoading: false,
          isError: false,
          isFetching: false,
          error: null,
          refetch: vi.fn(),
        }
      }
      return {
        data: leaderboardResponse(huge, {
          total: 1_000,
          limit: 25,
          next_cursor: '998999:bot:firm_0025',
        }),
        isLoading: false,
        isError: false,
        isFetching: false,
        error: null,
        refetch: vi.fn(),
      }
    })
    renderTab()
    expect(screen.getAllByRole('row')).toHaveLength(26)
    expect(screen.queryByText('Firm 900')).not.toBeInTheDocument()
    expect(screen.queryByText('firm_0001')).not.toBeInTheDocument()
    expect(screen.getByText('$10,000.00')).toBeInTheDocument()
    expect(screen.getAllByText('Gold').length).toBeGreaterThan(0)
    expect(screen.getAllByText('Active').length).toBeGreaterThan(0)
    expect(screen.getByText(/Page 1 of 40/)).toBeInTheDocument()

    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Next page' }))
    await waitFor(() => {
      expect(hoisted.useLeaderboard).toHaveBeenLastCalledWith(
        expect.objectContaining({ cursor: '998999:bot:firm_0025', limit: 25 }),
      )
    })
    expect(screen.getByText('Firm 26')).toBeInTheDocument()
    expect(screen.getByText(/Page 2 of 40/)).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Previous page' }))
    await waitFor(() => {
      expect(hoisted.useLeaderboard.mock.calls.at(-1)?.[0].cursor).toBeUndefined()
    })
  })

  it('sends search, archetype, status and division filters and resets cursor on filter changes', async () => {
    hoisted.useLeaderboard.mockReturnValue({
      data: leaderboardResponse([makeLeaderboardItem()], {
        total: 1,
        next_cursor: '100:bot:firm_0001',
      }),
      isLoading: false,
      isError: false,
      isFetching: false,
      error: null,
      refetch: vi.fn(),
    })
    renderTab()
    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Next page' }))
    expect(hoisted.useLeaderboard.mock.calls.at(-1)?.[0]).toEqual(
      expect.objectContaining({ cursor: '100:bot:firm_0001' }),
    )

    fireEvent.change(screen.getByLabelText('Search leaderboard'), {
      target: { value: '  aurora  ' },
    })
    await user.selectOptions(screen.getByLabelText('Filter bot firms by archetype'), 'flipper')
    await user.selectOptions(screen.getByLabelText('Filter by status'), 'former')
    await user.selectOptions(screen.getByLabelText('Filter by division'), 'gold')
    await waitFor(
      () => {
        const last = hoisted.useLeaderboard.mock.calls.at(-1)?.[0]
        expect(last).toEqual(
          expect.objectContaining({
            query: 'aurora',
            archetype: 'flipper',
            status: 'former',
            division: 'gold',
            limit: 25,
          }),
        )
        expect(last.cursor).toBeUndefined()
      },
      { timeout: 1_500 },
    )
  })

  it('opens profile preview with generated agent link and no raw ids', async () => {
    renderTab()
    const user = userEvent.setup()
    const nameButton = screen.getByRole('button', { name: 'Aurora Capital' })
    await user.click(nameButton)
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByText('Aurora Capital')).toBeInTheDocument()
    expect(within(dialog).getByRole('link', { name: /Open agent profile/ })).toHaveAttribute(
      'href',
      '/directory/firm_0001',
    )
    expect(within(dialog).getByText('$7,654.32')).toBeInTheDocument()
    expect(within(dialog).queryByText('firm_0001')).not.toBeInTheDocument()
  })
})
