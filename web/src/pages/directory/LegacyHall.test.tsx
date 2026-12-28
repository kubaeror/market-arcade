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

  it('renders additive season champions and narrative event market history', () => {
    hoisted.useLegacyHall.mockReturnValue({
      data: makeLegacyHall({
        season_champions: [
          {
            season_index: 7,
            season_title: 'Season 8 Rotation',
            rotation: 'Winter Circuit',
            theme: 'Storm',
            division_id: 'bronze',
            participant_id: 'firm_aurora',
            participant_type: 'bot',
            name: 'Aurora Capital',
            points_cents: 123456,
          },
        ],
        narrative_event_history: [
          {
            id: 'mevent_000001',
            template_id: 'tpl_esports_major_final',
            family: 'tournament',
            name: 'Esports Major Final',
            description: 'An esports major reaches its final.',
            outcome_event_kind: 'esports_major_final_resolved',
            linked_prediction_template: 'pred_tournament_outcome',
            target_categories: ['stickers'],
            targets: ['sticker-1_stack'],
            target_names: ['Sticker | Basilisk (Foil)'],
            starts_at_ms: 1_700_006_400_000,
            resolves_at_ms: 1_700_007_400_000,
            duration_ticks: 4,
            demand_shock_bps: 300,
            supply_shock_bps: 100,
            attention_bps: 500,
            effects_applied: true,
            status: 'resolved',
            outcome_yes: true,
            resolved_at_ms: 1_700_007_400_000,
            season_index: 7,
          },
        ],
      }),
      isLoading: false,
      isError: false,
      error: null,
      refetch: vi.fn(),
    })
    renderLegacyHall()
    expect(screen.getByText('League season champions')).toBeInTheDocument()
    expect(screen.getAllByText(/Season 8 Rotation/).length).toBeGreaterThan(0)
    expect(screen.getByText(/\$1,234\.56 points/)).toBeInTheDocument()
    expect(screen.getByText('Esports Major Final')).toBeInTheDocument()
    expect(screen.getByText('YES')).toBeInTheDocument()
    expect(screen.getByText(/Sticker \| Basilisk \(Foil\)/)).toBeInTheDocument()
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
