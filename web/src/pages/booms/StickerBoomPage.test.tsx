import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it, vi } from 'vitest'

import type { BoomsOverviewResponse } from '../../api/types'
import { StickerBoomPage } from './StickerBoomPage'

const hoisted = vi.hoisted(() => ({
  data: undefined as BoomsOverviewResponse | undefined,
  error: null as unknown,
  isLoading: false,
}))

vi.mock('../../hooks/venueQueries', () => ({
  useBooms: () => ({
    data: hoisted.data,
    error: hoisted.error,
    isLoading: hoisted.isLoading,
    isError: Boolean(hoisted.error),
    refetch: vi.fn(),
  }),
}))

vi.mock('../../hooks/useWorldNow', () => ({
  useWorldNow: () => 1_000_000,
}))

function fixture(): BoomsOverviewResponse {
  return {
    revision: 10,
    world_time_ms: 1_000_000,
    active: [
      {
        id: 'boom_000001',
        template_id: 'boom_sticker_boom',
        kind: 'sticker_boom',
        title: 'Sticker Boom',
        description: 'Sticker demand surges across the market.',
        target_mode: 'category',
        categories: ['stickers'],
        collections: [],
        targets: ['sticker-34_stack'],
        phase: 'rise',
        started_at_ms: 900_000,
        ends_at_ms: 1_900_000,
        countdown_ms: 900_000,
        progress_bps: 2_000,
        reference_rise_bps: 1_500,
        demand_rise_bps: 900,
        reference_applied_bps: 300,
        demand_applied_bps: 180,
        attention_bps: 1_200,
        supply_wave_qty: 100,
        supply_injected_qty: 25,
        promo_campaign_id: 'camp_sticker_boom',
        is_bust: false,
        active: true,
      },
    ],
    upcoming: [
      {
        scheduled_at_ms: 2_000_000,
        countdown_ms: 1_000_000,
        title: 'Next boom wave',
        description: 'The scheduler opens the next wave automatically.',
      },
    ],
    next_boom_due_ms: 2_000_000,
    history: [
      {
        id: 'boom_000000',
        template_id: 'boom_capsule_container',
        kind: 'capsule_boom',
        title: 'Capsule Frenzy',
        started_at_ms: 100_000,
        ended_at_ms: 800_000,
        categories: ['cases_capsules'],
        collections: [],
        targets: ['case-1_stack'],
        reference_applied_bps: 1_200,
        demand_applied_bps: 800,
        supply_injected_qty: 40,
        promo_campaign_id: null,
        is_bust: false,
      },
    ],
    gainers: [
      {
        sku: 'sticker-34_stack',
        name: 'Sticker | Banana',
        category: 'stickers',
        rarity: 'rarity_common',
        image: 'sticker-34.png',
        price_cents: 42,
        last_price_cents: 42,
        fvm_cents: 41,
        reference_price_cents: 45,
        change_24h_bps: 1_250,
        change_7d_bps: 2_100,
        volume_24h_qty: 120,
        sparkline: [30, 34, 38, 42],
        in_active_boom: true,
      },
    ],
    sticker_gainers: [],
  }
}

function renderPage() {
  return render(
    <MemoryRouter>
      <StickerBoomPage />
    </MemoryRouter>,
  )
}

describe('StickerBoomPage', () => {
  it('renders active/upcoming booms, real gainers, history and trade CTAs', () => {
    hoisted.data = fixture()
    hoisted.error = null
    hoisted.isLoading = false
    renderPage()
    expect(screen.getByRole('heading', { name: 'Sticker Boom', level: 1 })).toBeInTheDocument()
    expect(screen.getByTestId('boom-card')).toHaveTextContent('Sticker Boom')
    expect(screen.getByTestId('boom-card')).toHaveTextContent('Reference +15%')
    expect(screen.getByTestId('boom-upcoming-card')).toHaveTextContent('Next boom wave')
    expect(screen.getByTestId('boom-gainers')).toHaveTextContent('Sticker | Banana')
    expect(screen.getByTestId('boom-gainers')).toHaveTextContent('+12.5%')
    expect(screen.getByTestId('boom-gainers')).toHaveTextContent('+21.0%')
    expect(screen.getByTestId('boom-history')).toHaveTextContent('Capsule Frenzy')
    expect(screen.getByTestId('boom-history')).toHaveTextContent('+12%')
    const stickerCta = screen.getByRole('link', { name: /Trade stickers below Steam/ })
    expect(stickerCta).toHaveAttribute('href', '/trade?category=stickers&only_below_steam=1')
    const belowCta = screen.getByRole('link', { name: /Trade below Steam/ })
    expect(belowCta).toHaveAttribute('href', '/trade?only_below_steam=1')
  })

  it('handles empty booms and gainers gracefully', () => {
    hoisted.data = {
      ...fixture(),
      active: [],
      upcoming: [],
      history: [],
      gainers: [],
      sticker_gainers: [],
      next_boom_due_ms: null,
    }
    hoisted.error = null
    renderPage()
    expect(screen.getByText(/No boom wave is active right now/)).toBeInTheDocument()
    expect(screen.getByText(/No positive 24h movers/)).toBeInTheDocument()
    expect(screen.getByText(/No completed boom waves are archived yet/)).toBeInTheDocument()
  })

  it('shows an error state with retry when loading fails', () => {
    hoisted.data = undefined
    hoisted.error = new Error('Booms unavailable')
    hoisted.isLoading = false
    renderPage()
    expect(screen.getByText('Booms unavailable')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument()
  })
})
