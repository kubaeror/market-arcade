import { render, screen, waitFor } from '@testing-library/react'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import App from './App'
import type {
  BootstrapResponse,
  MarketDataStatusResponse,
  ProfilesResponse,
  WorldStatusResponse,
} from './api/types'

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
  categories: [{ id: 'rifles', name: 'Rifles', slug: 'rifles', order: 1 }],
  difficulties: [
    {
      id: 'standard',
      name: 'Standard',
      description: 'Balanced baseline.',
      starting_market_cents: 35000,
      starting_vault_cents: 35000,
      seller_fee_tiers: [{ below_gross_cents: null, rate_bps: 500 }],
      vault_base_markup_bps: 1600,
      vault_base_buyback_margin_bps: 1800,
    },
  ],
  clock: {
    tick_ms: 300000,
    speed_presets: [1, 5, 10, 25, 100, 250, 1000],
    offline_catchup_speed: 1,
    heartbeat_seconds: 10,
    inactive_end_seconds: 30,
  },
  active_session: null,
  server_time_ms: 1_766_210_000_000,
  games: {
    available: false,
    version: null,
    case_count: 0,
    season_count: 0,
  },
}

const status: WorldStatusResponse = {
  world_time_ms: 1_766_210_000_000,
  revision: 3,
  server_time_ms: 1_766_210_000_000,
  active_session: null,
  active_profile_id: null,
  active_profile_name: null,
  speed: 1,
  session_ended_at_ms: null,
  catching_up: false,
  ticks_processed: 0,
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

const profiles: ProfilesResponse = {
  items: [
    {
      id: 'p_1',
      name: 'Alice',
      avatar: { initials: 'A', color: '#a34d7a' },
      difficulty: 'standard',
      created_at_ms: 1_766_210_000_000,
      last_played_at_ms: null,
      net_worth_cents: 70_000,
    },
  ],
  total: 1,
  active_session: null,
  revision: 3,
  server_time_ms: 1_766_210_000_000,
}

const activeSession = {
  session_id: 's_1',
  profile_id: 'p_1',
  profile_name: 'Alice',
  speed: 1,
  started_at_ms: 1_766_210_000_000,
  last_heartbeat_ms: 1_766_210_000_000,
  catching_up: false,
}

const activeStatus: WorldStatusResponse = {
  ...status,
  active_session: activeSession,
  active_profile_id: 'p_1',
  active_profile_name: 'Alice',
}

const meFixture = {
  id: 'p_1',
  name: 'Alice',
  avatar: { initials: 'A', color: '#a34d7a' },
  difficulty: 'standard',
  created_at_ms: 1_766_210_000_000,
  last_played_at_ms: 1_766_210_000_000,
  retired: false,
  balances: { market_cents: 35000, vault_cents: 35000 },
  escrow: { market_cents: 0, vault_cents: 0 },
  net_worth_cents: 70000,
  external_inflow_cents: 70000,
  inventory_fvm_cents: 0,
  inventory_cost_basis_cents: 0,
  unrealized_pnl_cents: 0,
  realized_profit_cents: 0,
  debt_cents: 0,
  settings: {},
  flags: [],
  titles: [],
  achievements: [],
  lockers: [{ id: 'locker_1', name: 'Main Shelf', icon: 'shelf', color: '#8b5a2b' }],
  auto_file_rules: [],
  lock_rules: {
    purchase_lock_ms: 1800000,
    reward_lock_ms: 21600000,
    offer_expiry_ms: 43200000,
    trade_lock_multiplier_default_bps: 10000,
  },
  contacts: {},
  recent_notifications: [],
  recent_journal: [],
}

const marketItem = {
  sku: 'sticker-34_stack',
  base_id: 'sticker-34',
  name: 'Sticker | Banana',
  base_name: 'Sticker | Banana',
  category: 'stickers',
  category_name: 'Stickers',
  rarity: 'rarity_common',
  rarity_name: 'Consumer Grade',
  rarity_color: '#b0c3d9',
  collection: null,
  collection_name: null,
  wear: null,
  wear_name: null,
  edition: null,
  kind: 'stackable',
  stackable: true,
  image: 'sticker-34.png',
  liquidity_tier: 'high',
  tags: [],
  provenance_class: 'none',
  provenance_eligible: false,
  min_float_micro: null,
  max_float_micro: null,
  seed_price_cents: 33,
  reference_price_cents: 33,
  fvm_cents: 33,
  confidence_bps: 8000,
  last_price_cents: null,
  best_bid_cents: 30,
  best_ask_cents: 38,
  mid_cents: 34,
  spread_bps: 2352,
  change_24h_bps: 120,
  change_7d_bps: null,
  volume_24h_qty: 12,
  volume_24h_gross_cents: 456,
  sparkline: [32, 33, 34, 33],
  discount_vs_reference_bps: null,
  demand: { label: 'steady', score_bps: 10000 },
}

const marketDataStatusFixture: MarketDataStatusResponse = {
  revision: 3,
  world_time_ms: 1_766_210_000_000,
  server_time_ms: 1_766_210_000_000,
  available: true,
  filename: 'pricebook.json',
  loaded_version: '1.0.0',
  loaded_sha256: 'a'.repeat(64),
  source: {
    name: 'Skinport public API',
    base_url: 'https://api.skinport.com/v1',
    attribution: 'Data from Skinport public API.',
    caveats: 'Not affiliated with Skinport or Valve.',
  },
  fetched_at: '2026-12-22T00:00:00Z',
  applied_version: '1.0.0',
  applied_sha256: 'a'.repeat(64),
  applied_fetched_at: '2026-12-22T00:00:00Z',
  applied_schema_version: 1,
  up_to_date: true,
  coverage: {
    total_entries: 4,
    live_listing: 2,
    suggested_only: 1,
    unavailable: 1,
    illiquid_entries: 2,
    with_history: 0,
    with_24h_history: 0,
    with_7d_history: 0,
    with_30d_history: 0,
    with_90d_history: 0,
  },
  entry_counts: {
    total: 4,
    live_listing: 2,
    suggested_only: 1,
    unavailable: 1,
    illiquid: 2,
    with_history: 0,
    catalog_skus: 4108,
    mapped_skus: 4064,
    resolved_entries: 4,
    applied_live: 2,
  },
  fallback_counts: {
    missing_market_hash_name: 44,
    missing_entry: 4060,
    suggested_only: 1,
    unavailable: 1,
    invalid_reference: 0,
    total: 4106,
  },
  confidence_counts: {
    pricebook_live_median: 2,
    catalog_heuristic_fallback: 4106,
  },
  age_seconds: 3600,
  stale: false,
  stale_after_seconds: 604800,
}

const calendarFixture = {
  revision: 3,
  world_time_ms: 1_766_210_000_000,
  current_week_index: 1,
  current_week_number: 1,
  current_day_index: 1,
  day_of_week: 1,
  armory_rotation_index: 1,
  next_day_ms: 0,
  next_week_ms: 0,
  next_armory_rotation_ms: 0,
  next_operation_ms: 0,
  next_major_ms: 0,
  known_events: [],
  active_events: [],
  active_event_kinds: [],
  macro_state: status.macro_state,
  macro_modifiers: {},
}

function jsonResponse(body: unknown, statusCode = 200) {
  return {
    ok: statusCode >= 200 && statusCode < 300,
    status: statusCode,
    text: async () => JSON.stringify(body),
  } as Response
}

describe('VAULT730 app smoke', () => {
  beforeEach(() => {
    window.localStorage.clear()
    window.sessionStorage.clear()
    window.history.pushState({}, '', '/')
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        if (url.startsWith('/api/bootstrap')) return jsonResponse(bootstrap)
        if (url.startsWith('/api/world/status')) return jsonResponse(status)
        if (url.startsWith('/api/profiles')) return jsonResponse(profiles)
        if (url.startsWith('/api/events')) {
          return jsonResponse({ error: { code: 'not_found', message: 'sse disabled in test' } }, 404)
        }
        return jsonResponse({ error: { code: 'not_found', message: 'not mocked' } }, 404)
      }),
    )
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    window.localStorage.clear()
    window.sessionStorage.clear()
  })

  it('renders the storefront landing with profile picker when no session is active', async () => {
    render(<App />)

    expect(
      await screen.findByRole('heading', { name: /Buy, sell and trade CS2 skins/i }),
    ).toBeInTheDocument()
    expect(screen.getByRole('heading', { name: 'Find your perfect skin' })).toBeInTheDocument()
    expect(screen.getAllByText(/VAULT730/).length).toBeGreaterThan(0)
    expect(await screen.findByText('Alice')).toBeInTheDocument()
    expect(screen.getByText('Local profiles')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Instant Sell/i })).toBeInTheDocument()
  })

  it('renders the Control Room at /operator without an active session', async () => {
    window.history.pushState({}, '', '/operator')

    render(<App />)

    expect(
      await screen.findByRole('heading', { name: /World control, voucher codes/i }),
    ).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Unlock Control Room' })).toBeInTheDocument()
    expect(window.location.pathname).toBe('/operator')
  })

  it('renders the catalog metrics and attribution disclaimer', async () => {
    render(<App />)

    expect(await screen.findByText('Catalog SKUs')).toBeInTheDocument()
    expect(screen.getByText('4,108')).toBeInTheDocument()
    expect(screen.getByText(/no affiliation with Valve or CS\.MONEY/i)).toBeInTheDocument()
    expect(screen.getByText(/simulated reference price/i)).toBeInTheDocument()
  })

  it('renders the Market shell and catalog with an active session', async () => {
    window.history.pushState({}, '', '/market')
    window.localStorage.setItem('vault_onboarding_done_p_1', '1')
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL) => {
        const url = String(input)
        if (url.startsWith('/api/bootstrap')) {
          return jsonResponse({ ...bootstrap, active_session: activeSession })
        }
        if (url.startsWith('/api/world/status')) return jsonResponse(activeStatus)
        if (url.startsWith('/api/market-data/status')) return jsonResponse(marketDataStatusFixture)
        if (url.startsWith('/api/me')) return jsonResponse(meFixture)
        if (url.startsWith('/api/market/items')) {
          return jsonResponse({
            items: [marketItem],
            total: 1,
            page: 1,
            per_page: 24,
            total_pages: 1,
            revision: 3,
            world_time_ms: 1_766_210_000_000,
          })
        }
        if (url.startsWith('/api/tape')) {
          return jsonResponse({ items: [], total: 0, next_cursor: null, revision: 3, world_time_ms: 1_766_210_000_000 })
        }
        if (url.startsWith('/api/calendar')) return jsonResponse(calendarFixture)
        if (url.startsWith('/api/watchlist')) {
          return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
        }
        if (url.startsWith('/api/market/orders')) {
          return jsonResponse({ items: [], total: 0, ladders: [], icebergs: [], revision: 3, world_time_ms: 1_766_210_000_000 })
        }
        return jsonResponse({ error: { code: 'not_found', message: 'not mocked' } }, 404)
      }),
    )

    render(<App />)

    expect(
      await screen.findByRole('heading', { name: 'Best prices. Instant delivery' }),
    ).toBeInTheDocument()
    expect(await screen.findByText('PriceBook applied · up to date')).toBeInTheDocument()
    expect(await screen.findByText('For you')).toBeInTheDocument()
    expect((await screen.findAllByText('Sticker | Banana')).length).toBeGreaterThan(0)
    expect(screen.getByText('My orders')).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Open basket/i })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Notifications/i })).toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Instant Sell/i })).toBeInTheDocument()
  })

  it('marks notifications read through the server endpoint and falls back only on error', async () => {
    window.history.pushState({}, '', '/market')
    window.localStorage.setItem('vault_onboarding_done_p_1', '1')
    const calls: string[] = []
    let read = false
    const notification = {
      id: 7,
      at_ms: 1_766_210_000_000,
      world_time_ms: 1_766_210_000_000,
      kind: 'market_fill',
      title: 'Order filled',
      message: 'Your limit bid filled.',
      read: false,
    }
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        if (init?.method === 'POST') calls.push(url)
        if (url.startsWith('/api/bootstrap')) {
          return jsonResponse({ ...bootstrap, active_session: activeSession })
        }
        if (url.startsWith('/api/world/status')) return jsonResponse(activeStatus)
        if (url.startsWith('/api/market-data/status')) return jsonResponse(marketDataStatusFixture)
        if (url.startsWith('/api/me/notifications/7/read')) {
          read = true
          return jsonResponse({ revision: 4, world_time_ms: 1_766_210_000_000, marked_read: 1, unread_count: 0 })
        }
        if (url.startsWith('/api/me')) {
          return jsonResponse({
            ...meFixture,
            recent_notifications: [{ ...notification, read }],
          })
        }
        if (url.startsWith('/api/market/items')) {
          return jsonResponse({
            items: [marketItem],
            total: 1,
            page: 1,
            per_page: 24,
            total_pages: 1,
            revision: 3,
            world_time_ms: 1_766_210_000_000,
          })
        }
        if (url.startsWith('/api/market/facets')) {
          return jsonResponse({
            categories: [],
            rarities: [],
            collections: [],
            wears: [],
            editions: [],
            total_skus: 1,
            catalog_version: '1.0.0',
          })
        }
        if (url.startsWith('/api/market/movers')) {
          return jsonResponse({ limit: 6, gainers: [], losers: [], revision: 3, world_time_ms: 1_766_210_000_000 })
        }
        if (url.startsWith('/api/tape')) {
          return jsonResponse({ items: [], total: 0, next_cursor: null, revision: 3, world_time_ms: 1_766_210_000_000 })
        }
        if (url.startsWith('/api/calendar')) return jsonResponse(calendarFixture)
        if (url.startsWith('/api/watchlist')) {
          return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
        }
        if (url.startsWith('/api/market/orders')) {
          return jsonResponse({ items: [], total: 0, ladders: [], icebergs: [], revision: 3, world_time_ms: 1_766_210_000_000 })
        }
        return jsonResponse({ error: { code: 'not_found', message: 'not mocked' } }, 404)
      }),
    )

    render(<App />)

    const bell = await screen.findByRole('button', { name: /Notifications \(1 unread\)/i })
    bell.click()
    const item = await screen.findByRole('button', { name: /Order filled/i })
    item.click()
    await waitFor(() => {
      expect(calls).toContain('/api/me/notifications/7/read')
    })
    await new Promise((resolve) => setTimeout(resolve, 20))
    expect(window.localStorage.getItem('vault_notif_read_p_1')).toBeNull()
  })

  it('shows an accessible fallback while a lazy route chunk loads', async () => {
    vi.resetModules()
    window.history.pushState({}, '', '/profiles')
    const { default: FreshApp } = await import('./App')
    render(<FreshApp />)

    expect(screen.getByText('Loading VAULT730…')).toBeInTheDocument()
    expect(
      await screen.findByRole('heading', { name: /Buy, sell and trade CS2 skins/i }),
    ).toBeInTheDocument()
    expect(await screen.findByText('Alice')).toBeInTheDocument()
  })

  it('persists the localStorage read fallback when the server mark-read call fails', async () => {
    window.history.pushState({}, '', '/market')
    window.localStorage.setItem('vault_onboarding_done_p_1', '1')
    const notification = {
      id: 7,
      at_ms: 1_766_210_000_000,
      world_time_ms: 1_766_210_000_000,
      kind: 'market_fill',
      title: 'Order filled',
      message: 'Your limit bid filled.',
      read: false,
    }
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        if (url.startsWith('/api/bootstrap')) {
          return jsonResponse({ ...bootstrap, active_session: activeSession })
        }
        if (url.startsWith('/api/world/status')) return jsonResponse(activeStatus)
        if (url.startsWith('/api/market-data/status')) return jsonResponse(marketDataStatusFixture)
        if (url.startsWith('/api/me/notifications/7/read') && init?.method === 'POST') {
          return jsonResponse({ error: { code: 'server_error', message: 'offline' } }, 500)
        }
        if (url.startsWith('/api/me')) {
          return jsonResponse({
            ...meFixture,
            recent_notifications: [notification],
          })
        }
        if (url.startsWith('/api/market/items')) {
          return jsonResponse({
            items: [marketItem],
            total: 1,
            page: 1,
            per_page: 24,
            total_pages: 1,
            revision: 3,
            world_time_ms: 1_766_210_000_000,
          })
        }
        if (url.startsWith('/api/market/facets')) {
          return jsonResponse({
            categories: [],
            rarities: [],
            collections: [],
            wears: [],
            editions: [],
            total_skus: 1,
            catalog_version: '1.0.0',
          })
        }
        if (url.startsWith('/api/market/movers')) {
          return jsonResponse({ limit: 6, gainers: [], losers: [], revision: 3, world_time_ms: 1_766_210_000_000 })
        }
        if (url.startsWith('/api/tape')) {
          return jsonResponse({ items: [], total: 0, next_cursor: null, revision: 3, world_time_ms: 1_766_210_000_000 })
        }
        if (url.startsWith('/api/calendar')) return jsonResponse(calendarFixture)
        if (url.startsWith('/api/watchlist')) {
          return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
        }
        if (url.startsWith('/api/market/orders')) {
          return jsonResponse({ items: [], total: 0, ladders: [], icebergs: [], revision: 3, world_time_ms: 1_766_210_000_000 })
        }
        return jsonResponse({ error: { code: 'not_found', message: 'not mocked' } }, 404)
      }),
    )

    render(<App />)

    const bell = await screen.findByRole('button', { name: /Notifications \(1 unread\)/i })
    bell.click()
    const item = await screen.findByRole('button', { name: /Order filled/i })
    item.click()
    await waitFor(() => {
      const stored = JSON.parse(window.localStorage.getItem('vault_notif_read_p_1') ?? '[]') as number[]
      expect(stored).toContain(7)
    })
  })
})
