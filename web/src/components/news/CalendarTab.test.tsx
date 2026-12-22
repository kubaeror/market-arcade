import { render, screen, within } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type {
  BoomView,
  CalendarResponse,
  CampaignSummary,
  WorldStatusResponse,
} from '../../api/types'
import { CalendarTab } from './CalendarTab'

const NOW = 1_800_000_000_000

const { useCalendarMock, useWorldStatusMock } = vi.hoisted(() => ({
  useCalendarMock: vi.fn(),
  useWorldStatusMock: vi.fn(),
}))

vi.mock('../../hooks/queries', () => ({
  useCalendar: useCalendarMock,
  useWorldStatus: useWorldStatusMock,
}))

vi.mock('../../hooks/portfolioQueries', () => ({
  useLeague: () => ({ data: undefined, isLoading: false }),
}))

vi.mock('../../hooks/useWorldNow', () => ({
  useWorldNow: () => 1_800_000_000_000,
}))

vi.mock('../../hooks/useSkuLookup', () => ({
  useSkuLookup: () => new Map(),
}))

const macroState = {
  external_demand_multiplier_bps: 10_000,
  supply_multiplier_bps: 10_000,
  trade_lock_multiplier_bps: 10_000,
  market_fee_cut_bps: 0,
  exchange_fee_cut_bps: 0,
  intake_quota_multiplier_bps: 10_000,
  bot_quote_multiplier_bps: 10_000,
  sentiment_shift_bps: 0,
  liquidity_condition: 'normal',
  season: 'standard',
  active_macro_ids: [],
}

function calendarFixture(overrides: Partial<CalendarResponse> = {}): CalendarResponse {
  return {
    revision: 1,
    world_time_ms: NOW,
    current_week_index: 0,
    current_week_number: 1,
    current_day_index: 0,
    day_of_week: 1,
    armory_rotation_index: 0,
    next_day_ms: NOW + 3_600_000,
    next_week_ms: NOW + 7_200_000,
    next_armory_rotation_ms: NOW + 10_800_000,
    next_operation_ms: NOW + 14_400_000,
    next_major_ms: NOW + 18_000_000,
    known_events: [],
    active_events: [],
    active_event_kinds: [],
    macro_state: macroState,
    macro_modifiers: {},
    rumors: [],
    ...overrides,
  }
}

function boomFixture(overrides: Partial<BoomView> = {}): BoomView {
  return {
    id: 'boom_1',
    template_id: 'tpl',
    kind: 'sticker_boom',
    title: 'Sticker Frenzy',
    description: 'Sticker demand surges.',
    target_mode: 'category',
    categories: ['stickers'],
    collections: [],
    targets: [],
    phase: 'growth',
    started_at_ms: NOW - 1_000,
    ends_at_ms: NOW + 7_200_000,
    countdown_ms: 7_200_000,
    progress_bps: 3000,
    reference_rise_bps: 1200,
    demand_rise_bps: 800,
    reference_applied_bps: 400,
    demand_applied_bps: 300,
    attention_bps: 500,
    supply_wave_qty: 10,
    supply_injected_qty: 2,
    promo_campaign_id: null,
    is_bust: false,
    active: true,
    ...overrides,
  }
}

function headlineSummary(overrides: Partial<CampaignSummary> = {}): CampaignSummary {
  return {
    active_campaigns: 1,
    upcoming_campaigns: 0,
    active_promos: 4,
    active_boom_kinds: ['sticker_boom'],
    headline: {
      id: 'camp_1',
      kind: 'sticker_boom',
      title: 'Sticker Boom',
      badge: 'UP TO -50%',
      theme: 'sticker_boom',
      accent: '#38bdf8',
      discount_bps: 5000,
      ends_at_ms: NOW + 3_600_000,
      countdown_ms: 3_600_000,
    },
    ...overrides,
  }
}

function statusWith(overrides: Partial<WorldStatusResponse> = {}): WorldStatusResponse {
  return {
    world_time_ms: NOW,
    revision: 1,
    server_time_ms: NOW,
    active_session: null,
    active_profile_id: null,
    active_profile_name: null,
    speed: 1,
    session_ended_at_ms: null,
    catching_up: false,
    ticks_processed: 0,
    catalog_version: '1',
    content_version: '1',
    last_catchup: null,
    week_index: 1,
    day_index: 1,
    active_event_kinds: [],
    active_events: [],
    macro_state: macroState,
    macro_modifiers: {},
    catchup_progress: null,
    regime: 'calm',
    regime_probabilities_bps: {},
    index_summary: {
      index_value_micros: 1_000_000_000,
      change_24h_bps: 0,
      change_7d_bps: 0,
      breadth_bps: 5000,
      volume_gross_cents: 0,
      regime: 'calm',
    },
    ...overrides,
  }
}

function renderTab() {
  return render(
    <MemoryRouter>
      <CalendarTab />
    </MemoryRouter>,
  )
}

beforeEach(() => {
  useCalendarMock.mockReset()
  useWorldStatusMock.mockReset()
  useCalendarMock.mockReturnValue({
    data: calendarFixture(),
    isLoading: false,
    isError: false,
    error: null,
    refetch: vi.fn(),
  })
})

describe('CalendarTab live booms', () => {
  it('renders boom cards from world status even though the calendar response has no active_booms', () => {
    useWorldStatusMock.mockReturnValue({
      data: statusWith({ active_booms: [boomFixture()], active_boom_kinds: ['sticker_boom'] }),
    })
    renderTab()
    const panel = screen.getByTestId('calendar-booms-panel')
    expect(panel).toBeInTheDocument()
    expect(within(panel).getAllByText('Sticker Frenzy').length).toBeGreaterThanOrEqual(2)
    expect(within(panel).getByText('Boom progress')).toBeInTheDocument()
    expect(within(panel).getByText('Stickers')).toBeInTheDocument()
    expect(within(panel).getByText(/Supply wave 2\/10/)).toBeInTheDocument()
    expect(within(panel).getByText(/Reference/)).toBeInTheDocument()
    expect(within(panel).getByText(/Demand/)).toBeInTheDocument()
    expect(within(panel).queryByText(/No boom supply\/demand wave/)).not.toBeInTheDocument()
  })

  it('renders the panel for a boom even when there is no campaign headline', () => {
    useWorldStatusMock.mockReturnValue({
      data: statusWith({ active_booms: [boomFixture()] }),
    })
    renderTab()
    const panel = screen.getByTestId('calendar-booms-panel')
    expect(panel).toBeInTheDocument()
    expect(within(panel).getByText('Boom progress')).toBeInTheDocument()
    expect(screen.queryByRole('link', { name: /Sticker Boom/i })).not.toBeInTheDocument()
  })

  it('renders nothing when no boom or campaign is active', () => {
    useWorldStatusMock.mockReturnValue({
      data: statusWith({ active_booms: [], active_boom_kinds: [] }),
    })
    renderTab()
    expect(screen.queryByTestId('calendar-booms-panel')).not.toBeInTheDocument()
  })

  it('does not claim there are no booms when only a boom kind signal is present', () => {
    useWorldStatusMock.mockReturnValue({
      data: statusWith({
        campaign_summary: headlineSummary(),
        active_booms: [],
        active_boom_kinds: ['sticker_boom'],
      }),
    })
    renderTab()
    const panel = screen.getByTestId('calendar-booms-panel')
    expect(panel).toBeInTheDocument()
    expect(within(panel).getByText(/Boom signal active \(Sticker boom\)/)).toBeInTheDocument()
    expect(within(panel).queryByText(/No boom supply\/demand wave is active right now/)).not.toBeInTheDocument()
  })
})
