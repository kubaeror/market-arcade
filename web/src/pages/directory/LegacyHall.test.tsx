import { fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import { makeFaction, makeLegacyHall, makeNarratives } from '../../test/agentFixtures'

const hoisted = vi.hoisted(() => ({
  useLegacyHall: vi.fn(),
  useNarratives: vi.fn(),
}))

vi.mock('../../hooks/directoryQueries', () => ({
  useLegacyHall: hoisted.useLegacyHall,
  useNarratives: hoisted.useNarratives,
}))

import { LegacyHall } from './LegacyHall'

function renderLegacyHall() {
  return render(
    <MemoryRouter initialEntries={['/legacy-hall']}>
      <LegacyHall />
    </MemoryRouter>,
  )
}

beforeEach(() => {
  vi.clearAllMocks()
  hoisted.useLegacyHall.mockReturnValue({
    data: makeLegacyHall(),
    isLoading: false,
    isError: false,
    error: null,
    refetch: vi.fn(),
  })
  hoisted.useNarratives.mockReturnValue({
    data: makeNarratives(),
    isLoading: false,
    isError: false,
    error: null,
    refetch: vi.fn(),
  })
})

describe('LegacyHall', () => {
  it('renders archived firms, aliases, arcs and faction metadata with separate-account copy', () => {
    renderLegacyHall()
    expect(screen.getByRole('heading', { name: 'Legacy hall' })).toBeInTheDocument()
    expect(screen.getByText('Aurora Capital')).toBeInTheDocument()
    expect(screen.getByText(/Formerly/)).toBeInTheDocument()
    expect(screen.getByText('Retired')).toBeInTheDocument()
    expect(screen.getByText(/7 prints/)).toBeInTheDocument()
    expect(screen.getByText(/\$1,234\.56 volume/)).toBeInTheDocument()
    expect(screen.getByText(/Career tier 2/)).toBeInTheDocument()
    expect(screen.getByText(/Season 13:/)).toBeInTheDocument()
    expect(screen.getAllByText('Obsidian Cartel').length).toBeGreaterThan(0)
    expect(screen.getByText(/no pooled faction wallet/)).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Legacy hall' })).toHaveAttribute(
      'aria-current',
      'page',
    )
    expect(screen.getByRole('link', { name: 'Aurora Capital' })).toHaveAttribute(
      'href',
      '/directory/firm_0002',
    )
  })

  it('shows accessible loading, error and disabled/empty states', () => {
    hoisted.useLegacyHall.mockReturnValue({
      data: undefined,
      isLoading: true,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    const { rerender } = renderLegacyHall()
    expect(screen.getByRole('status')).toHaveTextContent('Loading legacy hall…')

    const refetch = vi.fn()
    hoisted.useLegacyHall.mockReturnValue({
      data: undefined,
      isLoading: false,
      isError: true,
      error: new Error('Hall unavailable'),
      refetch,
    })
    rerender(
      <MemoryRouter initialEntries={['/legacy-hall']}>
        <LegacyHall />
      </MemoryRouter>,
    )
    expect(screen.getByRole('alert')).toHaveTextContent('Legacy hall unavailable')
    fireEvent.click(screen.getByRole('button', { name: 'Try again' }))
    expect(refetch).toHaveBeenCalled()

    hoisted.useLegacyHall.mockReturnValue({
      data: makeLegacyHall({ enabled: false, entries: [], seasonal_arcs: [], obituaries: [] }),
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    hoisted.useNarratives.mockReturnValue({
      data: makeNarratives({ enabled: false, factions: [], arcs: [] }),
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    rerender(
      <MemoryRouter initialEntries={['/legacy-hall']}>
        <LegacyHall />
      </MemoryRouter>,
    )
    expect(screen.getByText('Legacy hall disabled')).toBeInTheDocument()

    hoisted.useLegacyHall.mockReturnValue({
      data: makeLegacyHall({ enabled: true, entries: [], seasonal_arcs: [], obituaries: [] }),
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    hoisted.useNarratives.mockReturnValue({
      data: makeNarratives({ enabled: true, factions: [], arcs: [] }),
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    rerender(
      <MemoryRouter initialEntries={['/legacy-hall']}>
        <LegacyHall />
      </MemoryRouter>,
    )
    expect(screen.getByText('No archived firms yet')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: 'Browse active firms' })).toBeInTheDocument()

    // Faction-only legacy worlds still render faction metadata instead of the
    // empty state.
    hoisted.useNarratives.mockReturnValue({
      data: makeNarratives({ enabled: true, factions: [makeFaction({ member_count: 0 })], arcs: [] }),
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    rerender(
      <MemoryRouter initialEntries={['/legacy-hall']}>
        <LegacyHall />
      </MemoryRouter>,
    )
    expect(screen.queryByText('No archived firms yet')).not.toBeInTheDocument()
    expect(screen.getAllByText('Obsidian Cartel').length).toBeGreaterThan(0)
  })
})
