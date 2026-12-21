import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { WorldStatusResponse } from '../../api/types'
import { CampaignBoomBadges } from './CampaignBoomBadges'

const { useWorldStatusMock } = vi.hoisted(() => ({
  useWorldStatusMock: vi.fn((): { data: WorldStatusResponse | undefined } => ({ data: undefined })),
}))

vi.mock('../../hooks/queries', () => ({
  useWorldStatus: useWorldStatusMock,
}))

beforeEach(() => {
  useWorldStatusMock.mockClear()
})

const NOW = 1_800_000_000_000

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
    macro_state: {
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
    },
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


function headlineSummaryFixture() {
  return {
    active_campaigns: 1,
    upcoming_campaigns: 0,
    active_promos: 4,
    active_boom_kinds: [],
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
  }
}

describe('CampaignBoomBadges', () => {
  it('renders the active campaign headline link and boom countdown from status', () => {
    const status = statusWith({
      campaign_summary: {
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
      },
      active_booms: [
        {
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
          promo_campaign_id: 'camp_1',
          is_bust: false,
          active: true,
        },
      ],
    })
    render(
      <MemoryRouter>
        <CampaignBoomBadges status={status} />
      </MemoryRouter>,
    )
    const link = screen.getByRole('link', { name: /Sticker Boom/i })
    expect(link).toHaveAttribute('href', '/vault?campaign=camp_1&promo_only=true')
    expect(screen.getByText('UP TO -50%')).toBeInTheDocument()
    expect(screen.getByText('Sticker Frenzy')).toBeInTheDocument()
    expect(useWorldStatusMock).not.toHaveBeenCalled()
  })

  it('renders nothing when no campaign or boom is active', () => {
    const { container } = render(
      <MemoryRouter>
        <CampaignBoomBadges status={statusWith()} />
      </MemoryRouter>,
    )
    expect(container).toBeEmptyDOMElement()
    expect(useWorldStatusMock).not.toHaveBeenCalled()
  })

  it('subscribes to world status only when no status prop is supplied', () => {
    useWorldStatusMock.mockReturnValue({
      data: statusWith({
        campaign_summary: headlineSummaryFixture(),
      }),
    })
    render(
      <MemoryRouter>
        <CampaignBoomBadges />
      </MemoryRouter>,
    )
    expect(useWorldStatusMock).toHaveBeenCalledTimes(1)
    expect(screen.getByRole('link', { name: /Sticker Boom/i })).toBeInTheDocument()
  })
})
