import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { MarketItemDetail, MarketItemSummary } from '../../api/types'
import { BasketProvider } from '../../context/BasketContext'
import { ToastProvider } from '../../components/ui/ToastProvider'
import { MarketDetailPage } from './MarketDetailPage'

const SKU = 'skin-x_fn_stattrak'

const summary: MarketItemSummary = {
  sku: SKU,
  base_id: 'skin-x',
  name: 'AK-47 | Test Skin',
  base_name: 'AK-47 | Test Skin',
  category: 'rifles',
  category_name: 'Rifles',
  rarity: 'rarity_legendary_weapon',
  rarity_name: 'Classified',
  rarity_color: '#d32ce6',
  collection: 'collection-set-test',
  collection_name: 'Test Collection',
  wear: 'fn',
  wear_name: 'Factory New',
  edition: 'stattrak',
  kind: 'unique_skin_variant',
  stackable: false,
  image: 'skin-x.png',
  liquidity_tier: 'high',
  tags: [],
  provenance_class: 'none',
  provenance_eligible: true,
  min_float_micro: 0,
  max_float_micro: 100_000,
  seed_price_cents: 10_000,
  reference_price_cents: 10_000,
  fvm_cents: 9_900,
  confidence_bps: 9_000,
  last_price_cents: 9_800,
  best_bid_cents: 9_400,
  best_bid_qty: 2,
  best_ask_cents: 9_500,
  best_ask_qty: 4,
  mid_cents: 9_450,
  spread_bps: 100,
  change_24h_bps: 120,
  change_7d_bps: 400,
  volume_24h_qty: 12,
  volume_24h_gross_cents: 114_000,
  sparkline: [9_200, 9_500],
  discount_vs_reference_bps: 500,
  demand: { score_bps: 10_000, label: 'steady' },
  preview_float_micro: 42_000,
  preview_float_percentile_bps: 4_200,
  preview_float_tier: 'top_1_pct',
  preview_float_badges: ['top_1_pct'],
  preview_wear: 'fn',
  preview_edition: 'stattrak',
  preview_stickers: [
    { slot: 0, sticker_sku: 'sticker-34_stack', name: 'Sticker | Banana', image: 'sticker-34.png', value_cents: 33 },
  ],
  sticker_slots: 5,
  sticker_slots_free: 4,
  delivery_lock_ms: 1_800_000,
  promo_purchase: false,
}

const indicativeBook = {
  sku: SKU,
  executable: false as const,
  source: 'indicative_market_maker' as const,
  mid_cents: 9_500,
  spread_bps: 220,
  confidence: 'heuristic' as const,
  liquidity_tier: 'high',
  supply_tier: null,
  levels: [
    { side: 'bid' as const, level: 1, price_cents: 9_395, qty: 8 },
    { side: 'bid' as const, level: 2, price_cents: 9_335, qty: 5 },
    { side: 'bid' as const, level: 3, price_cents: 9_275, qty: 3 },
    { side: 'ask' as const, level: 1, price_cents: 9_605, qty: 8 },
    { side: 'ask' as const, level: 2, price_cents: 9_665, qty: 5 },
    { side: 'ask' as const, level: 3, price_cents: 9_725, qty: 3 },
  ],
}

const detail: MarketItemDetail = {
  ...summary,
  description: 'A test skin description.',
  variants: [
    {
      sku: SKU,
      name: 'AK-47 | Test Skin (Factory New)',
      wear: 'fn',
      edition: 'stattrak',
      image: 'skin-x.png',
      seed_price_cents: 10_000,
      reference_price_cents: 10_000,
      fvm_cents: 9_900,
      last_price_cents: 9_800,
      best_bid_cents: 9_400,
      best_ask_cents: 9_500,
      provenance_eligible: true,
    },
    {
      sku: 'skin-x_ft_normal',
      name: 'AK-47 | Test Skin (Field-Tested)',
      wear: 'ft',
      edition: 'normal',
      image: 'skin-x.png',
      seed_price_cents: 6_000,
      reference_price_cents: 6_000,
      fvm_cents: 5_900,
      last_price_cents: null,
      best_bid_cents: null,
      best_ask_cents: null,
      provenance_eligible: true,
    },
  ],
  recent_trades: [],
  stats: {
    sku: SKU,
    seed_price_cents: 10_000,
    reference_price_cents: 10_000,
    fvm_cents: 9_900,
    confidence_bps: 9_000,
    best_bid_cents: 9_400,
    best_ask_cents: 9_500,
    mid_cents: 9_450,
    spread_bps: 100,
    last_price_cents: 9_800,
    change_24h_bps: 120,
    change_7d_bps: 400,
    volume_24h_qty: 12,
    volume_24h_gross_cents: 114_000,
    sparkline: [9_200, 9_500],
    high_24h_cents: 9_900,
    low_24h_cents: 9_000,
    liquidity_tier: 'high',
  },
  consensus: null,
  indicative_book: indicativeBook,
  revision: 3,
  world_time_ms: 1_766_210_000_000,
}

const other: MarketItemSummary = {
  ...summary,
  sku: 'skin-y_ft_normal',
  name: 'AK-47 | Similar Skin',
  best_ask_cents: 7_000,
  reference_price_cents: 8_000,
  discount_vs_reference_bps: 1_250,
}

function jsonResponse(body: unknown, status = 200) {
  return { ok: status >= 200 && status < 300, status, text: async () => JSON.stringify(body) } as Response
}

function stubApi(detailOverride: MarketItemDetail = detail) {
  return vi.spyOn(globalThis, 'fetch').mockImplementation(async (input: RequestInfo | URL) => {
    const url = String(input)
    if (url.startsWith(`/api/market/items/${SKU}/candles`)) {
      return jsonResponse({
        sku: SKU,
        interval: '5m',
        tick_ms: 300_000,
        items: [],
        reference_price_cents: 10_000,
        fvm_cents: 9_900,
        world_time_ms: 1_766_210_000_000,
      })
    }
    if (url.startsWith(`/api/market/items/${SKU}/book`)) {
      return jsonResponse({
        sku: SKU,
        bids: [{ price_cents: 9_400, qty: 2, order_count: 1, cumulative_qty: 2, own_qty: 0 }],
        asks: [{ price_cents: 9_500, qty: 1, order_count: 1, cumulative_qty: 1, own_qty: 0 }],
        best_bid_cents: 9_400,
        best_ask_cents: 9_500,
        mid_cents: 9_450,
        spread_bps: 100,
        last_price_cents: 9_800,
        reference_price_cents: 10_000,
        fvm_cents: 9_900,
        own_orders: [],
        indicative_book: indicativeBook,
        revision: 3,
        world_time_ms: 1_766_210_000_000,
      })
    }
    if (url.startsWith(`/api/market/items/${SKU}/trades`)) {
      return jsonResponse({ items: [], total: 0, next_cursor: null, revision: 3, world_time_ms: 1_766_210_000_000 })
    }
    if (url.startsWith(`/api/market/items/${SKU}`)) {
      return jsonResponse(detailOverride)
    }
    if (url.startsWith('/api/market/items')) {
      return jsonResponse({
        items: [other],
        total: 1,
        page: 1,
        per_page: 9,
        total_pages: 1,
        revision: 3,
        world_time_ms: 1_766_210_000_000,
      })
    }
    if (url.startsWith('/api/watchlist')) {
      return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
    }
    if (url.startsWith('/api/world/status')) {
      return jsonResponse({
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
        macro_state: {},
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
      })
    }
    return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
  })
}

function renderPage() {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <BasketProvider profileId="p_0001">
          <MemoryRouter initialEntries={[`/market/${SKU}`]}>
            <Routes>
              <Route path="/market/:sku" element={<MarketDetailPage />} />
            </Routes>
          </MemoryRouter>
        </BasketProvider>
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('MarketDetailPage CS.MONEY layout', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('renders the large hero, preview attributes, variants, actions, chart and similar items', async () => {
    stubApi()
    renderPage()
    expect(await screen.findByRole('heading', { name: 'AK-47 | Test Skin' })).toBeInTheDocument()
    expect(
      screen.getAllByRole('heading', {
        name: 'Indicative Market Maker depth (display only — not executable)',
      }),
    ).toHaveLength(1)
    expect(screen.getByText(/Below Steam/)).toBeInTheDocument()
    expect(screen.getByText(/Below Steam 5\.00%/)).toBeInTheDocument()
    expect(screen.getAllByText('$95.00').length).toBeGreaterThanOrEqual(1)
    expect(screen.getByText('Steam reference')).toBeInTheDocument()
    expect(screen.getAllByText('4 available at best ask $95.00').length).toBeGreaterThanOrEqual(1)
    expect(screen.getByText('2 bid')).toBeInTheDocument()
    expect(screen.getByText('0.0420')).toBeInTheDocument()
    expect(screen.getByTestId('market-detail-float-badges')).toHaveTextContent('Top 1% of range')
    expect(screen.getByText('Sticker | Banana')).toBeInTheDocument()
    expect(screen.getByText('1/5')).toBeInTheDocument()
    expect(screen.queryByText('1/4')).not.toBeInTheDocument()
    expect(screen.getAllByText('Test Collection').length).toBeGreaterThanOrEqual(1)
    expect(screen.getByRole('link', { name: /Trade/ })).toHaveAttribute(
      'href',
      '/trade?search=AK-47%20%7C%20Test%20Skin',
    )
    expect(screen.getAllByRole('button', { name: 'Add to basket' })[0]).toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'My orders' })).toBeInTheDocument()
    expect(screen.getByRole('link', { name: /Field-Tested/ })).toBeInTheDocument()
    expect(await screen.findByRole('heading', { name: 'Similar items' })).toBeInTheDocument()
    expect(await screen.findByRole('link', { name: /View.*AK-47 \| Similar Skin/ })).toBeInTheDocument()
    expect(screen.getByRole('tab', { name: 'Order ticket' })).toBeInTheDocument()
  })

  it('shows five sticker slots for default equipment weapon skins (Zeus x27)', async () => {
    const equipmentDetail: MarketItemDetail = {
      ...detail,
      sku: 'skin-9446ef74272b_fn_normal',
      name: 'Zeus x27 | Charged Up',
      base_name: 'Zeus x27 | Charged Up',
      category: 'equipment',
      category_name: 'Equipment',
      preview_stickers: [],
    }
    delete equipmentDetail.sticker_slots
    delete equipmentDetail.sticker_slots_free
    stubApi(equipmentDetail)
    renderPage()
    expect(
      await screen.findByRole('heading', { name: 'Zeus x27 | Charged Up' }),
    ).toBeInTheDocument()
    expect(screen.getByText('0/5')).toBeInTheDocument()
    expect(screen.queryByText('0/0')).not.toBeInTheDocument()
  })

  it('suppresses false float, percentile and range badges for floatless market detail', async () => {
    const floatlessDetail: MarketItemDetail = {
      ...detail,
      sku: 'knife-vanilla_fn_normal',
      name: '★ Knife',
      base_name: '★ Knife',
      stackable: false,
      floatless: true,
      preview_float_micro: 0,
      preview_float_percentile_bps: 0,
      preview_float_tier: 'min_float',
      preview_float_badges: ['min_float'],
      min_float_micro: null,
      max_float_micro: null,
    }
    stubApi(floatlessDetail)
    renderPage()
    expect(await screen.findByRole('heading', { name: '★ Knife' })).toBeInTheDocument()
    expect(screen.getByText('Floatless')).toBeInTheDocument()
    expect(screen.queryByText('Range')).not.toBeInTheDocument()
    expect(screen.queryByText('0.0000')).not.toBeInTheDocument()
    expect(screen.queryByText(/Min float/)).not.toBeInTheDocument()
    expect(screen.queryByText(/Top .* of range/)).not.toBeInTheDocument()
    expect(screen.queryByTestId('market-detail-float-badges')).not.toBeInTheDocument()
  })

  it('renders a clean empty state for direct non-tradable or missing SKU errors', async () => {
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.startsWith(`/api/market/items/${SKU}`)) {
        return jsonResponse(
          {
            error: {
              code: 'sku_not_found',
              message: 'unknown SKU',
              sku: SKU,
            },
          },
          404,
        )
      }
      return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
    })
    renderPage()
    expect(await screen.findByRole('heading', { name: 'SKU not found' })).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Add to basket' })).not.toBeInTheDocument()
  })

  it('renders the non-tradable empty state for item_not_tradable detail errors', async () => {
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.startsWith(`/api/market/items/${SKU}`)) {
        return jsonResponse(
          {
            error: {
              code: 'item_not_tradable',
              message: 'This item is not tradable',
              sku: SKU,
            },
          },
          409,
        )
      }
      return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
    })
    renderPage()
    expect(
      await screen.findByRole('heading', { name: 'This item is not tradable on the Market' }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/Keys, collectibles and souvenir-only stickers are not listed on the Market/),
    ).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Add to basket' })).not.toBeInTheDocument()
    expect(screen.queryByTestId('order-ticket')).not.toBeInTheDocument()
  })

  it('keeps the order ticket visible by default and moves book/trades/stats into tabs below', async () => {
    stubApi()
    const user = userEvent.setup()
    const scrollIntoView = vi.fn()
    Element.prototype.scrollIntoView = scrollIntoView
    renderPage()
    expect(await screen.findByTestId('order-ticket')).toBeVisible()
    expect(
      screen.queryByText('Aggregated top levels · public iceberg tips only'),
    ).not.toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'Order book' }))
    expect(
      await screen.findByText('Aggregated top levels · public iceberg tips only'),
    ).toBeInTheDocument()
    expect(
      screen.getAllByRole('heading', {
        name: 'Indicative Market Maker depth (display only — not executable)',
      }),
    ).toHaveLength(2)

    await user.click(screen.getByRole('tab', { name: 'Recent trades' }))
    expect(
      await screen.findByText('Public Global Tape prints for this SKU (newest first)'),
    ).toBeInTheDocument()

    await user.click(screen.getByRole('tab', { name: 'Stats & demand' }))
    await waitFor(() => expect(screen.getByText('24h range')).toBeInTheDocument())

    await user.click(screen.getByRole('button', { name: 'Order ticket' }))
    await waitFor(() => expect(scrollIntoView).toHaveBeenCalled())
    expect(screen.getByTestId('order-ticket')).toBeVisible()
  })

  it('clicking an executable depth level prefills the order ticket and replaces the display-only panel', async () => {
    const executableBook = {
      sku: SKU,
      executable: true,
      source: 'liquidity_desk',
      generation: 7,
      revision: 3,
      mid_cents: 9_450,
      spread_bps: 100,
      bids: [
        {
          level: 1,
          price_cents: 9_400,
          qty: 2,
          cumulative_qty: 2,
          order_count: 1,
          offers: [
            {
              quote_id: 'dq_bid_1',
              order_id: null,
              owner_actor_id: 'bot_tide',
              owner_label: 'Tide Desk',
              source: 'liquidity_desk',
              price_cents: 9_400,
              qty: 2,
              executable: true,
              generation: 7,
              revision: 3,
              issued_tick: 1,
              expires_tick: 6,
              ttl_ticks: 5,
              expires_at_ms: 1_766_210_300_000,
              level: 1,
            },
          ],
        },
      ],
      asks: [
        {
          level: 1,
          price_cents: 10_250,
          qty: 3,
          cumulative_qty: 3,
          order_count: 1,
          offers: [
            {
              quote_id: 'dq_ask_1',
              order_id: null,
              owner_actor_id: 'bot_meridian',
              owner_label: 'Meridian Desk',
              source: 'liquidity_desk',
              price_cents: 10_250,
              qty: 3,
              executable: true,
              generation: 7,
              revision: 3,
              issued_tick: 1,
              expires_tick: 6,
              ttl_ticks: 5,
              expires_at_ms: 1_766_210_300_000,
              level: 1,
            },
          ],
        },
      ],
    }
    stubApi({ ...detail, indicative_book: undefined, executable_book: executableBook })
    const user = userEvent.setup()
    renderPage()
    expect(await screen.findByTestId('market-depth-panel')).toBeInTheDocument()
    expect(screen.queryByTestId('indicative-book-panel')).not.toBeInTheDocument()
    expect(screen.getByText('Meridian Desk')).toBeInTheDocument()
    await user.click(screen.getByTestId('depth-level-ask-1'))
    expect(await screen.findByTestId('order-ticket')).toBeVisible()
    expect(screen.getByLabelText('Limit price')).toHaveValue('102.50')
    expect(screen.getByLabelText('Quantity (exact)')).toHaveValue('3')
  })

  it('falls back to price-only detail when best ask quantity is null or zero', async () => {
    const noQty = { ...detail, best_ask_qty: null, best_bid_qty: 0 }
    stubApi(noQty)
    renderPage()
    expect(await screen.findByRole('heading', { name: 'AK-47 | Test Skin' })).toBeInTheDocument()
    expect(screen.getAllByText('$95.00').length).toBeGreaterThanOrEqual(1)
    expect(screen.queryByText(/available at best ask/)).not.toBeInTheDocument()
    expect(screen.queryByText(/\d+ available$/)).not.toBeInTheDocument()
    expect(screen.queryByText(/\d+ bid$/)).not.toBeInTheDocument()
  })

})
