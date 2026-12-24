import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { VaultItemDetail, VaultItemSummary } from '../../api/types'
import { VaultCartProvider } from '../../context/VaultCartContext'
import { ToastProvider } from '../../components/ui/ToastProvider'
import { VaultDetailPage } from './VaultDetailPage'

const SKU = 'skin-x_fn_stattrak'

const summary: VaultItemSummary = {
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
  kind: 'stackable',
  stackable: true,
  image: 'skin-x.png',
  liquidity_tier: 'high',
  tags: [],
  provenance_class: 'none',
  provenance_eligible: true,
  reference_price_cents: 10_000,
  fvm_cents: 9_900,
  sale_cents: 8_900,
  buyback_cents: 7_000,
  buyback_available: true,
  stock_units: 3,
  soft_cap_units: 5,
  hard_cap_units: 10,
  target_units_micro: 4_000_000,
  stock_health_bps: 7_500,
  days_of_supply: 2,
  intake_state: 'open',
  category_state: 'open',
  demand_score_bps: 10_000,
  demand_label: 'steady',
  promo: {
    id: 'promo_1',
    kind: 'flash',
    sku: SKU,
    discount_bps: 1_100,
    qty_limit: 10,
    qty_sold: 4,
    remaining_qty: 6,
    start_at_ms: 1,
    end_at_ms: 10_000_000,
    active: true,
  },
  discount_vs_reference_bps: 1_100,
  preview_float_micro: 42_000,
  preview_float_percentile_bps: 4_200,
  preview_float_tier: 'top_1_pct',
  preview_float_badges: ['top_1_pct'],
  preview_wear: 'fn',
  preview_edition: 'stattrak',
  preview_stickers: [
    { slot: 0, sticker_sku: 'sticker-34_stack', name: 'Sticker | Banana', image: 'sticker-34.png', value_cents: 33 },
  ],
  delivery_lock_ms: 1_800_000,
  promo_purchase: true,
}

const other: VaultItemSummary = {
  ...summary,
  sku: 'skin-y_ft_normal',
  name: 'AK-47 | Similar Vault Skin',
  promo: null,
  sale_cents: 6_500,
  reference_price_cents: 8_000,
  discount_vs_reference_bps: 1_875,
  promo_purchase: false,
}

const detail: VaultItemDetail = {
  ...summary,
  description: 'A test vault description.',
  variants: [
    {
      sku: SKU,
      name: 'AK-47 | Test Skin (Factory New)',
      wear: 'fn',
      edition: 'stattrak',
      image: 'skin-x.png',
      sale_cents: 8_900,
      buyback_cents: 7_000,
      stock_units: 3,
      intake_state: 'open',
    },
  ],
  instances: [],
  quote: {
    sku: SKU,
    stackable: true,
    stock_units: 3,
    target_units_micro: 4_000_000,
    soft_cap_units: 5,
    hard_cap_units: 10,
    stock_health_bps: 7_500,
    days_of_supply: 2,
    demand_score_bps: 10_000,
    intake_state: 'open',
    category: 'rifles',
    category_state: 'open',
    promo: summary.promo,
    sale_cents: 8_900,
    buyback_cents: 7_000,
    normal_buyback_cents: 7_400,
    buyback_suspended: false,
    tier_multiplier_bps: 10_000,
    reserve_multiplier_bps: 10_000,
    buyback_margin_bps: 1_800,
    min_buyback_margin_bps: 500,
  },
  quota: null,
  history: [],
  recent_trades: [],
  revision: 3,
  world_time_ms: 1_766_210_000_000,
}

function jsonResponse(body: unknown, status = 200) {
  return { ok: status >= 200 && status < 300, status, text: async () => JSON.stringify(body) } as Response
}

function stubApi() {
  return vi.spyOn(globalThis, 'fetch').mockImplementation(async (input: RequestInfo | URL) => {
    const url = String(input)
    if (url.startsWith(`/api/vault/items/${SKU}`)) {
      return jsonResponse(detail)
    }
    if (url.startsWith('/api/vault/items')) {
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
    if (url.startsWith('/api/vault/intake')) {
      return jsonResponse({
        categories: [],
        items: [],
        total: 0,
        user_quota: null,
        quota_reset_at_ms: null,
        window_ms: 86_400_000,
        revision: 3,
        world_time_ms: 1_766_210_000_000,
      })
    }
    if (url.startsWith('/api/inventory')) {
      return jsonResponse({
        items: [],
        groups: [],
        total: 0,
        instance_count: 0,
        stack_count: 0,
        total_units: 0,
        total_value_cents: 0,
        total_cost_basis_cents: 0,
        total_pnl_cents: 0,
        lockers: [],
        main_locker_id: null,
        group_by: 'none',
        sort: 'name',
        sort_dir: 'asc',
        auto_file_rules: [],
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
        <VaultCartProvider profileId="p_0001">
          <MemoryRouter initialEntries={[`/vault/${SKU}`]}>
            <Routes>
              <Route path="/vault/:sku" element={<VaultDetailPage />} />
            </Routes>
          </MemoryRouter>
        </VaultCartProvider>
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('VaultDetailPage CS.MONEY layout', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('renders hero, promo, preview float/stickers, variant chips, buy actions, chart and similar items', async () => {
    stubApi()
    renderPage()
    expect(await screen.findByRole('heading', { name: 'AK-47 | Test Skin' })).toBeInTheDocument()
    expect(screen.getByText('PROMO -11%')).toBeInTheDocument()
    expect(screen.getAllByText('$89.00').length).toBeGreaterThanOrEqual(1)
    expect(screen.getAllByText('$100.00').length).toBeGreaterThanOrEqual(1)
    expect(screen.getByText('0.0420')).toBeInTheDocument()
    expect(screen.getByTestId('vault-detail-float-badges')).toHaveTextContent('Top 1% float')
    expect(screen.getAllByTitle('Sticker | Banana').length).toBeGreaterThanOrEqual(1)
    expect(screen.getAllByText('Test Collection').length).toBeGreaterThanOrEqual(1)
    expect(screen.getByText(/StatTrak/)).toBeInTheDocument()
    expect(screen.queryByText('stattrak')).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: /Add to cart/ })).toBeInTheDocument()
    expect(screen.getAllByRole('button', { name: /Buy now/ }).length).toBeGreaterThanOrEqual(1)
    expect(screen.getByRole('link', { name: 'Trade' })).toHaveAttribute(
      'href',
      '/trade?search=AK-47%20%7C%20Test%20Skin',
    )
    expect(screen.getByText('Vault price history')).toBeInTheDocument()
    expect(await screen.findByRole('heading', { name: 'Similar items' })).toBeInTheDocument()
    expect(await screen.findByRole('link', { name: /View.*AK-47 \| Similar Vault Skin/ })).toHaveAttribute(
      'href',
      '/vault/skin-y_ft_normal',
    )
  })
})
