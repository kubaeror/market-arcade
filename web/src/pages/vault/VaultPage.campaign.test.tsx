import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type {
  BootstrapResponse,
  CampaignsResponse,
  DealsResponse,
  WorldStatusResponse,
} from '../../api/types'
import { VaultCartProvider } from '../../context/VaultCartContext'
import { ToastProvider } from '../../components/ui/ToastProvider'
import { VaultPage } from './VaultPage'

const bootstrap: BootstrapResponse = {
  catalog_version: '1.0.0',
  content_version: '1.0.0',
  catalog_counts: {
    categories: 10,
    rarities: 13,
    collections: 19,
    base_items: 550,
    skus: 4108,
    containers: 29,
  },
  content_counts: {
    contacts: 12,
    quests: 271,
    titles: 28,
    world_events: 5,
    flash_events: 19,
    macro_events: 6,
    predictions: 9,
    rival_challenges: 8,
    firms: 28,
    office_items: 28,
  },
  categories: [
    { id: 'knives', name: 'Knives', slug: 'knives', order: 1 },
    { id: 'gloves', name: 'Gloves', slug: 'gloves', order: 2 },
    { id: 'stickers', name: 'Stickers', slug: 'stickers', order: 7 },
  ],
  difficulties: [],
  clock: {
    tick_ms: 300_000,
    speed_presets: [1, 5, 10, 25, 100, 250, 1000],
    offline_catchup_speed: 1,
    heartbeat_seconds: 10,
    inactive_end_seconds: 30,
  },
  active_session: null,
  server_time_ms: 1_700_000_000_000,
}

const status: WorldStatusResponse = {
  world_time_ms: 1_700_000_000_000,
  revision: 5,
  server_time_ms: 1_700_000_000_000,
  active_session: null,
  active_profile_id: null,
  active_profile_name: null,
  speed: 1,
  session_ended_at_ms: null,
  catching_up: false,
  ticks_processed: 2,
  catalog_version: '1.0.0',
  content_version: '1.0.0',
  last_catchup: null,
  week_index: 1,
  day_index: 1,
  active_event_kinds: [],
  active_events: [],
  macro_state: {
    external_demand_multiplier_bps: 10000,
    supply_multiplier_bps: 10000,
    trade_lock_multiplier_bps: 10000,
    market_fee_cut_bps: 0,
    exchange_fee_cut_bps: 0,
    intake_quota_multiplier_bps: 10000,
    bot_quote_multiplier_bps: 10000,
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
}

const campaigns: CampaignsResponse = {
  active: [
    {
      id: 'camp_1',
      template_id: 'camp_sticker_boom',
      kind: 'sticker_boom',
      state: 'active',
      title: 'Sticker Boom',
      subtitle: 'Up to -50% on stickers across the Vault.',
      eyebrow: 'LIVE BOOM',
      badge: 'UP TO -50%',
      cta: {
        label: 'Shop stickers',
        link: '/vault?campaign=camp_1&promo_only=true',
        filter: {
          categories: ['stickers'],
          category: 'stickers',
          collection: null,
          promo_only: true,
          max_price_cents: 500,
          sort: 'discount',
        },
      },
      discount_bps: { min_bps: 3000, max_bps: 5500, actual_bps: 5120 },
      starts_at_ms: 1_600_000_000_000,
      ends_at_ms: 1_800_000_000_000,
      countdown_ms: 100_000_000,
      theme: 'sticker_boom',
      accent: '#38bdf8',
      gradient: 'linear-gradient(135deg,#0ea5e9,#6366f1)',
      banner_art: 'campaigns/sticker-boom',
      category: 'stickers',
      collection: null,
      categories: ['stickers'],
      collections: [],
      stock_total: 100,
      stock_left: 64,
      promo_available_units: 40,
      featured_skus: [],
      items: [],
      boom_kinds: ['sticker_boom'],
    },
  ],
  upcoming: [],
  items: [],
  total: 1,
  active_boom_kinds: ['sticker_boom'],
  active_booms: [],
  revision: 5,
  world_time_ms: 1_700_000_000_000,
}

const deals: DealsResponse = {
  sections: [],
  total: 0,
  revision: 5,
  world_time_ms: 1_700_000_000_000,
}

function jsonResponse(body: unknown, statusCode = 200) {
  return {
    ok: statusCode >= 200 && statusCode < 300,
    status: statusCode,
    text: async () => JSON.stringify(body),
  } as Response
}

function LocationProbe() {
  const location = useLocation()
  return <div data-testid="location">{location.pathname + location.search}</div>
}

function stubApi() {
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.startsWith('/api/bootstrap')) return jsonResponse(bootstrap)
      if (url.startsWith('/api/world/status')) return jsonResponse(status)
      if (url.startsWith('/api/vault/campaigns')) return jsonResponse(campaigns)
      if (url.startsWith('/api/vault/deals')) return jsonResponse(deals)
      if (url.startsWith('/api/vault/intake')) {
        return jsonResponse({
          categories: [],
          items: [],
          total: 0,
          page: 1,
          per_page: 1,
          total_pages: 1,
          user_quota: null,
          quota_reset_at_ms: null,
          window_ms: 86_400_000,
          revision: 5,
          world_time_ms: 1_700_000_000_000,
        })
      }
      if (url.startsWith('/api/vault/items')) {
        return jsonResponse({
          items: [],
          total: 0,
          page: 1,
          per_page: 24,
          total_pages: 1,
          revision: 5,
          world_time_ms: 1_700_000_000_000,
        })
      }
      if (url.startsWith('/api/market/facets')) {
        return jsonResponse({
          categories: [],
          rarities: [],
          collections: [],
          wears: [],
          editions: [],
          total_skus: 0,
          catalog_version: '1.0.0',
        })
      }
      if (url.startsWith('/api/watchlist')) {
        return jsonResponse({ items: [], total: 0, revision: 5, world_time_ms: 1_700_000_000_000 })
      }
      return jsonResponse({ error: { code: 'not_found', message: 'not mocked' } }, 404)
    }),
  )
}

function currentSearch(): URLSearchParams {
  const text = screen.getByTestId('location').textContent ?? ''
  const query = text.includes('?') ? text.slice(text.indexOf('?') + 1) : ''
  return new URLSearchParams(query)
}

function renderVault(initialEntry: string) {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={queryClient}>
      <ToastProvider>
        <VaultCartProvider profileId="p_test">
          <MemoryRouter initialEntries={[initialEntry]}>
            <LocationProbe />
            <Routes>
              <Route path="/vault" element={<VaultPage />} />
              <Route path="*" element={<LocationProbe />} />
            </Routes>
          </MemoryRouter>
        </VaultCartProvider>
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('VaultPage campaign filter lifecycle', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('hydrates campaign defaults into the URL once and lets every filter be cleared', async () => {
    stubApi()
    const user = userEvent.setup()
    renderVault('/vault?campaign=camp_1&promo_only=true')

    await waitFor(() => {
      const params = currentSearch()
      expect(params.get('campaign')).toBe('camp_1')
      expect(params.get('campaign_applied')).toBe('1')
      expect(params.get('category')).toBe('stickers')
      expect(params.get('only_sale')).toBe('1')
      expect(params.get('price_max_cents')).toBe('500')
    })

    const banner = () => screen.getByLabelText('Active campaign filter')
    expect(within(banner()).getByText('Stickers')).toBeInTheDocument()
    expect(within(banner()).getByText('On sale')).toBeInTheDocument()
    expect(within(banner()).getByText('Under $5.00')).toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: 'Clear filter Stickers' }))
    await waitFor(() => {
      const params = currentSearch()
      expect(params.has('category')).toBe(false)
      expect(params.get('campaign_applied')).toBe('1')
    })
    await waitFor(() =>
      expect(within(banner()).queryByText('Stickers')).not.toBeInTheDocument(),
    )
    // The cleared category must not be re-seeded from the campaign filter.
    await new Promise((resolve) => setTimeout(resolve, 20))
    expect(currentSearch().has('category')).toBe(false)

    await user.click(screen.getByRole('button', { name: /Clear filter Max \$5\.00/ }))
    await waitFor(() => {
      expect(currentSearch().has('price_max_cents')).toBe(false)
    })
    await waitFor(() =>
      expect(within(banner()).queryByText('Under $5.00')).not.toBeInTheDocument(),
    )

    const onSale = screen.getByRole('checkbox', { name: /On sale/i })
    expect(onSale).toBeChecked()
    await user.click(onSale)
    await waitFor(() => {
      expect(currentSearch().has('only_sale')).toBe(false)
    })
    expect(onSale).not.toBeChecked()
    await waitFor(() =>
      expect(within(banner()).queryByText('On sale')).not.toBeInTheDocument(),
    )
  })

  it('clears only campaign-derived fields while preserving unrelated search and rarity filters', async () => {
    stubApi()
    const user = userEvent.setup()
    renderVault('/vault?campaign=camp_1&promo_only=true&search=banana&rarity=rarity_common')

    await waitFor(() => {
      const params = currentSearch()
      expect(params.get('campaign_applied')).toBe('1')
      expect(params.get('category')).toBe('stickers')
      expect(params.get('price_max_cents')).toBe('500')
      expect(params.get('only_sale')).toBe('1')
    })

    await user.click(screen.getByRole('button', { name: /Clear campaign/i }))
    await waitFor(() => {
      const params = currentSearch()
      expect(params.get('search')).toBe('banana')
      expect(params.get('rarity')).toBe('rarity_common')
      expect(params.has('campaign')).toBe(false)
      expect(params.has('campaign_applied')).toBe(false)
      expect(params.has('category')).toBe(false)
      expect(params.has('price_max_cents')).toBe(false)
      expect(params.has('only_sale')).toBe(false)
      expect(params.has('sort')).toBe(false)
    })
  })
})
