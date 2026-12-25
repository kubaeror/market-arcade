import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes, useLocation } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type {
  BootstrapResponse,
  CampaignsResponse,
  DealsResponse,
  ProfilesResponse,
  WorldStatusResponse,
} from '../../api/types'
import { ToastProvider } from '../../components/ui/ToastProvider'
import { ProfilePickerPage } from './ProfilePickerPage'

const bootstrap: BootstrapResponse = {
  catalog_version: '1.0.0',
  content_version: '1.0.0',
  catalog_counts: { categories: 16, rarities: 17, collections: 42, base_items: 550, skus: 4108, containers: 29 },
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
  categories: [],
  difficulties: [
    {
      id: 'standard',
      name: 'Standard',
      description: 'Balanced baseline.',
      starting_market_cents: 35_000,
      starting_vault_cents: 35_000,
      seller_fee_tiers: [{ below_gross_cents: null, rate_bps: 500 }],
      vault_base_markup_bps: 1600,
      vault_base_buyback_margin_bps: 1800,
    },
  ],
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

const profiles: ProfilesResponse = {
  items: [
    {
      id: 'p_alice',
      name: 'Alice',
      avatar: { initials: 'AL', color: '#6b4fbb' },
      difficulty: 'standard',
      created_at_ms: 1_700_000_000_000,
      last_played_at_ms: 1_700_000_000_000,
      net_worth_cents: 70_500,
    },
  ],
  total: 1,
  active_session: {
    session_id: 's_1',
    profile_id: 'p_alice',
    profile_name: 'Alice',
    speed: 1,
    started_at_ms: 1_700_000_000_000,
    last_heartbeat_ms: 1_700_000_005_000,
    catching_up: false,
  },
  revision: 5,
  server_time_ms: 1_700_000_000_000,
}

const status: WorldStatusResponse = {
  world_time_ms: 1_700_000_000_000,
  revision: 5,
  server_time_ms: 1_700_000_000_000,
  active_session: profiles.active_session,
  active_profile_id: 'p_alice',
  active_profile_name: 'Alice',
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

const campaignItem = {
  sku: 'sticker-34_stack',
  base_id: 'sticker-34',
  name: 'Sticker | Banana',
  base_name: 'Sticker | Banana',
  image: 'sticker-34.png',
  category: 'stickers',
  rarity: 'rarity_common',
  collection: null,
  stackable: true,
  reference_price_cents: 99,
  fvm_cents: 95,
  price_cents: 115,
  sale_price_cents: 48,
  discount_bps: 5151,
  promo_id: 'promo_1',
  promo_discount_bps: 5151,
  stock_units: 12,
  promo_remaining: 12,
  promo_available_units: 8,
  promo_qty_limit: 12,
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
          max_price_cents: null,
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
      featured_skus: ['sticker-34_stack'],
      items: [campaignItem],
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
  sections: [
    {
      id: 'best_deals',
      title: 'Best Deals',
      subtitle: 'Deepest real promo discounts in the Vault right now.',
      badge: 'TOP DISCOUNTS',
      kind: 'best_deals',
      theme: 'best_deals',
      accent: '#f97316',
      gradient: 'linear-gradient(135deg,#f97316,#ef4444)',
      campaign_id: null,
      cta: {
        label: 'View all',
        link: '/vault?promo_only=true&sort=discount',
        filter: {
          categories: [],
          category: null,
          collection: null,
          promo_only: true,
          max_price_cents: null,
          sort: 'discount',
        },
      },
      items: [campaignItem],
      total: 1,
    },
  ],
  total: 1,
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

function stubApi(
  options: { profiles?: ProfilesResponse; campaigns?: CampaignsResponse; deals?: DealsResponse } = {},
) {
  const profilesData = options.profiles ?? profiles
  const campaignsData = options.campaigns ?? campaigns
  const dealsData = options.deals ?? deals
  vi.stubGlobal(
    'fetch',
    vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input)
      if (url.startsWith('/api/bootstrap')) return jsonResponse(bootstrap)
      if (url.startsWith('/api/world/status')) return jsonResponse(status)
      if (url.startsWith('/api/session/select') && init?.method === 'POST') {
        const body = JSON.parse(String(init.body ?? '{}')) as { profile_id: string }
        const profile = profilesData.items.find((item) => item.id === body.profile_id) ?? profilesData.items[0]
        return jsonResponse({
          revision: 6,
          session: {
            session_id: 's_2',
            profile_id: body.profile_id,
            profile_name: profile?.name ?? 'Alice',
            speed: 1,
            started_at_ms: 1_700_000_000_000,
            last_heartbeat_ms: 1_700_000_005_000,
            catching_up: false,
          },
          profile,
          offline: { elapsed_real_ms: 0, game_ms: 0, ticks: 0, world_time_ms: 1_700_000_000_000 },
          world_time_ms: 1_700_000_000_000,
          offline_report: null,
          offline_report_pending: false,
        })
      }
      if (url.startsWith('/api/profiles')) return jsonResponse(profilesData)
      if (url.startsWith('/api/vault/campaigns')) return jsonResponse(campaignsData)
      if (url.startsWith('/api/vault/deals')) return jsonResponse(dealsData)
      if (url.startsWith('/api/inventory')) {
        return jsonResponse({
          items: [],
          total: 0,
          revision: 5,
          world_time_ms: 1_700_000_000_000,
        })
      }
      if (url.startsWith('/api/events')) {
        return jsonResponse({ error: { code: 'not_found', message: 'sse disabled' } }, 404)
      }
      return jsonResponse({ error: { code: 'not_found', message: 'not mocked' } }, 404)
    }),
  )
}

function renderPage() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={queryClient}>
      <ToastProvider>
        <MemoryRouter initialEntries={['/profiles']}>
          <LocationProbe />
          <Routes>
            <Route path="/profiles" element={<ProfilePickerPage />} />
          </Routes>
        </MemoryRouter>
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('ProfilePicker landing storefront', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
    window.sessionStorage.clear()
  })

  it('renders campaign hero, deal rows and routes the hero CTA to the vault campaign link', async () => {
    stubApi()
    const user = userEvent.setup()
    renderPage()

    expect(await screen.findByRole('heading', { name: 'Sticker Boom' })).toBeInTheDocument()
    expect(screen.getByText('UP TO -50%')).toBeInTheDocument()
    expect(await screen.findByRole('heading', { name: 'Best Deals' })).toBeInTheDocument()
    expect(screen.getByTestId('deal-card')).toBeInTheDocument()

    // With an active session, the header Instant Sell CTA opens the real flow
    // instead of navigating away from the landing page.
    await user.click(screen.getByRole('button', { name: /Instant Sell/i }))
    const instantDialog = await screen.findByRole('dialog', { name: /Instant Sell/i })
    expect(instantDialog).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Close dialog' }))
    expect(screen.queryByRole('dialog', { name: /Instant Sell/i })).not.toBeInTheDocument()

    await user.click(screen.getByRole('button', { name: /Shop stickers/i }))
    await waitFor(() =>
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/vault?campaign=camp_1&promo_only=true',
      ),
    )
  })

  it('uses neutral fallback copy without invented discounts when campaigns are empty', async () => {
    stubApi({
      campaigns: {
        ...campaigns,
        active: [],
        total: 0,
      },
      deals: { ...deals, sections: [], total: 0 },
    })
    renderPage()

    expect(
      await screen.findByRole('heading', { name: 'Buy, sell and trade CS2 skins.' }),
    ).toBeInTheDocument()
    expect(screen.queryByText(/UP TO -\d+%/i)).not.toBeInTheDocument()
    expect(screen.queryByText(/Up to -\d+%/i)).not.toBeInTheDocument()
  })

  it('queues a campaign CTA for a no-session visitor and opens it after picking a trader', async () => {
    const noSessionProfiles: ProfilesResponse = { ...profiles, active_session: null }
    stubApi({ profiles: noSessionProfiles })
    const user = userEvent.setup()
    renderPage()

    expect(await screen.findByRole('heading', { name: 'Sticker Boom' })).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /Shop stickers/i }))
    expect(window.sessionStorage.getItem('vault_pending_path')).toBe(
      '/vault?campaign=camp_1&promo_only=true',
    )
    expect(screen.getByTestId('location')).toHaveTextContent('/profiles')

    const card = (await screen.findByText('Alice')).closest('article')
    expect(card).not.toBeNull()
    await user.click(card!.querySelector('button')!)
    await waitFor(() =>
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/vault?campaign=camp_1&promo_only=true',
      ),
    )
    expect(window.sessionStorage.getItem('vault_pending_path')).toBeNull()
  })

  it('clears the queued CTA when the New Profile modal is closed', async () => {
    const emptyProfiles: ProfilesResponse = {
      ...profiles,
      items: [],
      total: 0,
      active_session: null,
    }
    stubApi({ profiles: emptyProfiles })
    const user = userEvent.setup()
    renderPage()

    expect(await screen.findByRole('heading', { name: 'Sticker Boom' })).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: /Shop stickers/i }))
    expect(window.sessionStorage.getItem('vault_pending_path')).toBe(
      '/vault?campaign=camp_1&promo_only=true',
    )
    expect(
      await screen.findByRole('dialog', { name: /New trader profile/i }),
    ).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Cancel' }))
    expect(screen.queryByRole('dialog', { name: /New trader profile/i })).not.toBeInTheDocument()
    expect(window.sessionStorage.getItem('vault_pending_path')).toBeNull()
  })

  it('submits the skin search to Market with the query when a session is active', async () => {
    stubApi()
    const user = userEvent.setup()
    renderPage()

    const input = await screen.findByPlaceholderText('Find what to get…')
    await user.type(input, 'AK-47 Redline')
    await user.click(screen.getByRole('button', { name: 'Find skins' }))
    await waitFor(() =>
      expect(screen.getByTestId('location')).toHaveTextContent(
        '/market?search=AK-47%20Redline',
      ),
    )
  })
})
