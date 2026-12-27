import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { AgentPublicProfileView } from '../../api/types'
import { makeAgent, makeRival, makeRivalProfile } from '../../test/agentFixtures'

const hoisted = vi.hoisted(() => ({
  useAgentsDirectory: vi.fn(),
  useAgentProfile: vi.fn(),
  useRivalProfile: vi.fn(),
  useCatalogNames: vi.fn(),
}))

vi.mock('../../hooks/directoryQueries', () => ({
  useAgentsDirectory: hoisted.useAgentsDirectory,
  useAgentProfile: hoisted.useAgentProfile,
}))

vi.mock('../../hooks/portfolioQueries', () => ({
  useRivalProfile: hoisted.useRivalProfile,
}))

vi.mock('../../hooks/useCatalogNames', () => ({
  useCatalogNames: hoisted.useCatalogNames,
}))

import { ALL_PAGE_SHORTCUTS, SECONDARY_NAV } from '../../components/layout/nav'
import { pageKeyForPath } from '../../lib/routePrefetch'
import { AgentDirectoryPage } from './AgentDirectoryPage'

function directoryResponse(
  items: AgentPublicProfileView[],
  overrides: Partial<{
    total: number
    limit: number
    next_cursor: string | null
    revision: number
    world_time_ms: number
  }> = {},
) {
  return {
    items,
    total: overrides.total ?? items.length,
    limit: overrides.limit ?? 20,
    next_cursor: overrides.next_cursor ?? null,
    revision: overrides.revision ?? 4,
    world_time_ms: overrides.world_time_ms ?? 1_700_100_000_000,
  }
}

function renderDirectory(initialEntry = '/directory') {
  return render(
    <MemoryRouter initialEntries={[initialEntry]}>
      <Routes>
        <Route path="/directory" element={<AgentDirectoryPage />} />
        <Route path="/directory/:agentId" element={<AgentDirectoryPage />} />
      </Routes>
    </MemoryRouter>,
  )
}

function mockDirectoryQuery(overrides: Record<string, unknown> = {}) {
  hoisted.useAgentsDirectory.mockReturnValue({
    data: directoryResponse([makeAgent()]),
    isLoading: false,
    isError: false,
    isFetching: false,
    error: null,
    refetch: vi.fn(),
    ...overrides,
  })
}

beforeEach(() => {
  vi.clearAllMocks()
  mockDirectoryQuery()
  hoisted.useAgentProfile.mockReturnValue({
    data: { ...makeAgent(), revision: 4, world_time_ms: 1_700_100_000_000 },
    isLoading: false,
    isError: false,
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
  hoisted.useCatalogNames.mockReturnValue(
    new Map([
      ['crate-4090_stack', 'CS20 Case'],
      ['sticker-34_stack', 'Sticker | Banana'],
    ]),
  )
})

describe('AgentDirectoryPage', () => {
  it('renders loading, error and empty states accessibly', () => {
    hoisted.useAgentsDirectory.mockReturnValue({
      data: undefined,
      isLoading: true,
      isError: false,
      isFetching: true,
      error: null,
      refetch: vi.fn(),
    })
    const { rerender } = renderDirectory()
    expect(screen.getByRole('status')).toHaveTextContent('Loading agent directory…')

    const refetch = vi.fn()
    hoisted.useAgentsDirectory.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      isFetching: false,
      error: new Error('Directory exploded'),
      refetch,
    })
    rerender(
      <MemoryRouter initialEntries={['/directory']}>
        <Routes>
          <Route path="/directory" element={<AgentDirectoryPage />} />
        </Routes>
      </MemoryRouter>,
    )
    expect(screen.getByRole('alert')).toHaveTextContent('Agent directory unavailable')
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(refetch).toHaveBeenCalled()

    mockDirectoryQuery({ data: directoryResponse([], { total: 0 }) })
    rerender(
      <MemoryRouter initialEntries={['/directory']}>
        <Routes>
          <Route path="/directory" element={<AgentDirectoryPage />} />
        </Routes>
      </MemoryRouter>,
    )
    expect(screen.getByText('No agents match these filters')).toBeInTheDocument()
  })

  it('renders generated identity, status and activity without raw ids or primary cents', () => {
    mockDirectoryQuery({
      data: directoryResponse(
        [
          makeAgent({
            id: 'firm_xyz_internal',
            name: 'Aurora Capital',
            initials: 'AC',
            avatar_color: '#806cf5',
            status: 'retired',
            is_former: true,
            became_former_at_ms: 1_700_090_000_000,
          }),
        ],
        { total: 1 },
      ),
    })
    renderDirectory()
    expect(screen.getByText('Aurora Capital')).toBeInTheDocument()
    expect(screen.getByRole('img', { name: 'Aurora Capital avatar' })).toHaveTextContent('AC')
    expect(screen.getAllByText('Retired').length).toBeGreaterThan(0)
    expect(screen.getAllByText('Flipper').length).toBeGreaterThan(0)
    expect(screen.getByText(/\$12,345\.67/)).toBeInTheDocument()
    expect(screen.queryByText('firm_xyz_internal')).not.toBeInTheDocument()
    expect(screen.queryByText('1234567')).not.toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Aurora Capital' })).toHaveAttribute(
      'href',
      '/directory/firm_xyz_internal',
    )
  })

  it('bounds 1k/2k fixture render to the page limit and paginates with cursors', async () => {
    const huge = Array.from({ length: 2_000 }, (_, index) =>
      makeAgent({
        id: `firm_${String(index + 1).padStart(4, '0')}`,
        name: `Generated Firm ${index + 1}`,
        initials: `G${index % 10}`,
      }),
    )
    hoisted.useAgentsDirectory.mockImplementation((params: { cursor?: string }) => {
      if (params.cursor === 'firm_0020') {
        return {
          data: directoryResponse(
            Array.from({ length: 20 }, (_, index) =>
              makeAgent({
                id: `firm_${String(index + 21).padStart(4, '0')}`,
                name: `Page Two Firm ${index + 1}`,
              }),
            ),
            { total: 2_000, limit: 20, next_cursor: 'firm_0040' },
          ),
          isLoading: false,
          isError: false,
          isFetching: false,
          error: null,
          refetch: vi.fn(),
        }
      }
      return {
        data: directoryResponse(huge, {
          total: 2_000,
          limit: 20,
          next_cursor: 'firm_0020',
        }),
        isLoading: false,
        isError: false,
        isFetching: false,
        error: null,
        refetch: vi.fn(),
      }
    })
    renderDirectory()
    const rows = screen.getAllByRole('row')
    expect(rows).toHaveLength(21)
    expect(screen.queryByText('Generated Firm 1500')).not.toBeInTheDocument()
    expect(screen.getByText(/Page 1 of 100/)).toBeInTheDocument()

    const user = userEvent.setup()
    await user.click(screen.getByRole('button', { name: 'Next page' }))
    await waitFor(() => {
      expect(hoisted.useAgentsDirectory).toHaveBeenLastCalledWith(
        expect.objectContaining({ cursor: 'firm_0020', limit: 20 }),
      )
    })
    expect(screen.getByText('Page Two Firm 1')).toBeInTheDocument()
    expect(screen.getByText(/Page 2 of 100/)).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Previous page' }))
    await waitFor(() => {
      expect(hoisted.useAgentsDirectory).toHaveBeenLastCalledWith(
        expect.objectContaining({ limit: 20 }),
      )
    })
    expect(hoisted.useAgentsDirectory.mock.calls.at(-1)?.[0].cursor).toBeUndefined()
  })

  it('sends debounced search and archetype/status filters, resetting cursor to page one', async () => {
    mockDirectoryQuery()
    renderDirectory()
    const user = userEvent.setup()
    fireEvent.change(screen.getByLabelText('Search agents'), {
      target: { value: '  aurora  ' },
    })
    await user.selectOptions(screen.getByLabelText('Filter by archetype'), 'flipper')
    await user.selectOptions(screen.getByLabelText('Filter by status'), 'former')
    await waitFor(
      () => {
        expect(hoisted.useAgentsDirectory).toHaveBeenLastCalledWith(
          expect.objectContaining({
            query: 'aurora',
            archetype: 'flipper',
            status: 'former',
            limit: 20,
          }),
        )
      },
      { timeout: 1_500 },
    )
    expect(hoisted.useAgentsDirectory.mock.calls.at(-1)?.[0].cursor).toBeUndefined()
    await user.click(screen.getByRole('button', { name: 'Clear filters' }))
    await waitFor(() => {
      expect(hoisted.useAgentsDirectory).toHaveBeenLastCalledWith(
        expect.objectContaining({ limit: 20 }),
      )
    })
    expect(screen.getByLabelText('Search agents')).toHaveValue('')
  })

  it('is wired into lazy route mapping and secondary navigation', () => {
    expect(pageKeyForPath('/directory')).toBe('directory')
    expect(pageKeyForPath('/directory/firm_0001')).toBe('directory')
    expect(pageKeyForPath('/legacy-hall')).toBe('legacyHall')
    expect(SECONDARY_NAV.some((item) => item.to === '/directory')).toBe(true)
    expect(SECONDARY_NAV.some((item) => item.to === '/legacy-hall')).toBe(true)
    expect(ALL_PAGE_SHORTCUTS.some((item) => item.to === '/directory')).toBe(true)
    expect(ALL_PAGE_SHORTCUTS.some((item) => item.to === '/legacy-hall')).toBe(true)
  })

  it('renders directory section tabs linking to the legacy hall', () => {
    renderDirectory()
    expect(screen.getByRole('navigation', { name: 'Agent directory sections' })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Firm directory' })).toHaveAttribute(
      'aria-current',
      'page',
    )
    expect(screen.getByRole('link', { name: 'Legacy hall' })).toHaveAttribute(
      'href',
      '/legacy-hall',
    )
  })

  it('preserves directory search, filters and page when opening and closing a profile', async () => {
    hoisted.useAgentsDirectory.mockImplementation(() => ({
      data: directoryResponse(
        [
          makeAgent({ id: 'firm_0020', name: 'Filtered Firm' }),
        ],
        { total: 2_000, limit: 20, next_cursor: 'firm_0040' },
      ),
      isLoading: false,
      isError: false,
      isFetching: false,
      error: null,
      refetch: vi.fn(),
    }))
    renderDirectory()
    const user = userEvent.setup()
    fireEvent.change(screen.getByLabelText('Search agents'), {
      target: { value: 'aurora' },
    })
    await user.selectOptions(screen.getByLabelText('Filter by archetype'), 'flipper')
    await user.selectOptions(screen.getByLabelText('Filter by status'), 'former')
    await waitFor(
      () => {
        expect(hoisted.useAgentsDirectory).toHaveBeenLastCalledWith(
          expect.objectContaining({
            query: 'aurora',
            archetype: 'flipper',
            status: 'former',
            limit: 20,
          }),
        )
      },
      { timeout: 1_500 },
    )
    await user.click(screen.getByRole('button', { name: 'Next page' }))
    await waitFor(() => {
      expect(hoisted.useAgentsDirectory).toHaveBeenLastCalledWith(
        expect.objectContaining({ cursor: 'firm_0040', limit: 20 }),
      )
    })
    await user.click(screen.getByRole('link', { name: 'Filtered Firm' }))
    expect(await screen.findByRole('dialog')).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Close' }))
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument()
    })
    expect(screen.getByLabelText('Search agents')).toHaveValue('aurora')
    expect(screen.getByLabelText('Filter by archetype')).toHaveValue('flipper')
    expect(screen.getByLabelText('Filter by status')).toHaveValue('former')
    expect(screen.getByText(/Page 2 of 100/)).toBeInTheDocument()
    expect(hoisted.useAgentsDirectory).toHaveBeenLastCalledWith(
      expect.objectContaining({
        query: 'aurora',
        archetype: 'flipper',
        status: 'former',
        cursor: 'firm_0040',
        limit: 20,
      }),
    )
  })

  it('opens the generated agent profile route with full public details', async () => {
    renderDirectory('/directory/firm_0001')
    const dialog = await screen.findByRole('dialog')
    expect(within(dialog).getByText('Aurora Capital')).toBeInTheDocument()
    expect(within(dialog).getByText(/Fast flips, clean exits/)).toBeInTheDocument()
    expect(within(dialog).getByText('Patient')).toBeInTheDocument()
    expect(within(dialog).getAllByText('CS20 Case').length).toBeGreaterThan(0)
    expect(within(dialog).getByText('$12,345.67')).toBeInTheDocument()
    expect(within(dialog).getByRole('link', { name: /Open Global Tape/ })).toHaveAttribute(
      'href',
      '/news?tab=tape',
    )
  })
})
