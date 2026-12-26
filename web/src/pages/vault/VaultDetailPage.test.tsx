import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { MemoryRouter, Route, Routes } from 'react-router-dom'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { InventoryItem, VaultItemDetail, VaultItemSummary } from '../../api/types'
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
  floatless: false,
  bulk_purchasable: true,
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
    promo_available_units: 3,
  },
  promo_available_units: 3,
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
    promo_available_units: 3,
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

function stubApi(
  options: {
    detail?: VaultItemDetail
    inventoryItems?: InventoryItem[]
    capturePreviewBody?: (body: { items?: Array<Record<string, unknown>> }) => void
  } = {},
) {
  const activeDetail = options.detail ?? detail
  const similarItems = activeDetail.sku === other.sku ? [] : [other]
  return vi
    .spyOn(globalThis, 'fetch')
    .mockImplementation(async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input)
      if (url.startsWith('/api/vault/checkout/preview')) {
        const body = (init?.body ? JSON.parse(String(init.body)) : {}) as {
          items?: Array<Record<string, unknown>>
        }
        options.capturePreviewBody?.(body)
        const items = Array.isArray(body.items) ? body.items : []
        let total = 0
        const lines = items.map((item, index) => {
          const instanceId = typeof item.instance_id === 'string' ? item.instance_id : null
          const instance = instanceId
            ? activeDetail.instances.find((entry) => entry.id === instanceId)
            : undefined
          const price = instance?.sale_cents ?? activeDetail.sale_cents
          total += price
          return {
            index,
            kind: instanceId ? 'instance' : 'stack',
            instance_id: instanceId,
            sku: activeDetail.sku,
            qty: 1,
            unit_price_cents: price,
            promo_id: null,
            promo_discount_bps: null,
            promo_available_units: null,
            promo_qty_limit: null,
            available: 1,
            valid: true,
            line_total_cents: price,
            reason: null,
          }
        })
        return jsonResponse({
          revision: 3,
          world_time_ms: 1_766_210_000_000,
          lines,
          changed_lines: [],
          total_cents: total,
          expected_total_cents: total,
          total_changed: false,
          all_available: true,
          balance_cents: 1_000_000,
          sufficient: true,
          shortfall_cents: 0,
          item_count: lines.length,
          requires_confirmation: false,
        })
      }
      if (url.startsWith(`/api/vault/items/${activeDetail.sku}`)) {
        return jsonResponse(activeDetail)
      }
      if (url.startsWith('/api/vault/items')) {
        return jsonResponse({
          items: similarItems,
          total: similarItems.length,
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
        const items = options.inventoryItems ?? []
        return jsonResponse({
          items,
          groups: [],
          total: items.length,
          instance_count: 0,
          stack_count: items.length,
          total_units: items.reduce((sum, item) => sum + item.qty, 0),
          total_value_cents: items.reduce((sum, item) => sum + item.value_cents, 0),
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

function renderPage(sku = SKU) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={client}>
      <ToastProvider>
        <VaultCartProvider profileId="p_0001">
          <MemoryRouter initialEntries={[`/vault/${sku}`]}>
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
    expect(screen.getByText(/Flash deal · allocation 4 \/ 10 sold/)).toBeInTheDocument()
    const progress = screen.getByRole('progressbar')
    expect(progress).toHaveAttribute('aria-valuenow', '4')
    expect(progress.getAttribute('title')).toMatch(
      /Promo allocation progress: 4 of 10 sold \(3 currently purchasable\)/,
    )
    expect(screen.getByText('3 of 10 left at promo price')).toBeInTheDocument()
    expect(screen.queryByText(/6 of 10/)).not.toBeInTheDocument()
    expect(screen.getAllByText('$89.00').length).toBeGreaterThanOrEqual(1)
    expect(screen.getAllByText('$100.00').length).toBeGreaterThanOrEqual(1)
    expect(screen.getByText('0.0420')).toBeInTheDocument()
    expect(screen.getByTestId('vault-detail-float-badges')).toHaveTextContent('Top 1% of range')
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

  it('shows a non-tradable key at normal price with buyback, promo and trade disabled but purchase available', async () => {
    const keySku = 'key-cs20_stack'
    const keyDetail: VaultItemDetail = {
      ...detail,
      sku: keySku,
      base_id: 'key-cs20',
      name: 'CS20 Case Key',
      base_name: 'CS20 Case Key',
      category: 'keys',
      category_name: 'Keys',
      collection: null,
      collection_name: null,
      wear: null,
      wear_name: null,
      edition: null,
      kind: 'stackable',
      stackable: true,
      image: 'key-cs20.png',
      rarity: 'rarity_common',
      rarity_name: 'Base Grade',
      rarity_color: '#b0c3d9',
      provenance_class: 'none',
      provenance_eligible: false,
      sale_cents: 250,
      reference_price_cents: 260,
      fvm_cents: 250,
      buyback_cents: null,
      buyback_available: false,
      discount_vs_reference_bps: 0,
      promo_purchase: false,
      tradable: false,
      variants: [],
      instances: [],
      quote: {
        ...detail.quote,
        sku: keySku,
        stackable: true,
        sale_cents: 250,
        buyback_cents: null,
        normal_buyback_cents: null,
        promo: detail.promo,
        buyback_suspended: false,
        stock_units: 5,
      },
      history: [],
      recent_trades: [],
    }
    const ownedKey = {
      kind: 'stack',
      id: 'stk_key',
      instance_id: null,
      stack_id: 'stk_key',
      sku: keySku,
      name: 'CS20 Case Key',
      base_name: 'CS20 Case Key',
      image: 'key-cs20.png',
      rarity_color: '#b0c3d9',
      qty: 2,
      locked: false,
      status: 'available',
      unit_value_cents: 250,
      value_cents: 500,
      wear_name: null,
      edition: null,
      float_micro: null,
      stickers: [],
      tradable: false,
    } as unknown as InventoryItem
    stubApi({ detail: keyDetail, inventoryItems: [ownedKey] })
    renderPage(keySku)

    expect(await screen.findByRole('heading', { name: 'CS20 Case Key' })).toBeInTheDocument()
    expect(screen.getAllByText('Not tradable').length).toBeGreaterThanOrEqual(1)
    expect(screen.queryByText(/PROMO/)).not.toBeInTheDocument()
    expect(screen.queryByText(/Flash deal/)).not.toBeInTheDocument()
    expect(screen.getAllByText('$2.50').length).toBeGreaterThanOrEqual(1)
    expect(screen.getByRole('button', { name: 'Add to cart' })).toBeEnabled()
    expect(screen.getAllByRole('button', { name: /Buy now/ })[0]).toBeEnabled()
    expect(screen.queryByRole('link', { name: 'Trade' })).not.toBeInTheDocument()
    expect(screen.getByRole('button', { name: 'Trade unavailable' })).toBeDisabled()
    expect(screen.getByRole('button', { name: 'Sell yours' })).toBeDisabled()
    expect(
      screen.getAllByText(/Keys, collectibles and souvenir-only stickers are not tradable/).length,
    ).toBeGreaterThanOrEqual(1)
    expect(screen.getByText(/Buyback, promos, intake and trading are disabled/)).toBeInTheDocument()
    expect(screen.queryByText('Buyback margin')).not.toBeInTheDocument()
    expect(screen.queryByText('Normal buyback')).not.toBeInTheDocument()
    expect(screen.queryByText('Min margin guard')).not.toBeInTheDocument()
    expect(screen.queryByText(/bounded by stock \/ promo cap/)).not.toBeInTheDocument()
    expect(screen.queryByText(/buyback quotes are reduced/)).not.toBeInTheDocument()
  })

  it('does not copy a key/instance promo id into the cart when the SKU is non-tradable', async () => {
    const user = userEvent.setup()
    const keySku = 'key-cs20_stack'
    const instancePromo: VaultItemDetail = {
      ...detail,
      sku: keySku,
      base_id: 'key-cs20',
      name: 'CS20 Case Key',
      base_name: 'CS20 Case Key',
      category: 'keys',
      category_name: 'Keys',
      collection: null,
      collection_name: null,
      wear: null,
      wear_name: null,
      edition: null,
      kind: 'unique_skin_variant',
      stackable: false,
      floatless: false,
      bulk_purchasable: false,
      sale_cents: 250,
      reference_price_cents: 260,
      fvm_cents: 250,
      buyback_cents: null,
      buyback_available: false,
      discount_vs_reference_bps: 0,
      promo_purchase: false,
      tradable: false,
      variants: [],
      instances: [
        {
          id: 'inst_key_1',
          float_micro: 67_300,
          floatless: false,
          wear: null,
          edition: null,
          pattern_seed: 1,
          pattern_label: null,
          pattern_tier: null,
          stickers: [],
          provenance: {
            eligible: false,
            featured: false,
            certificate: null,
          } as unknown as VaultItemDetail['instances'][number]['provenance'],
          sale_cents: 250,
          buyback_cents: null,
          promo_id: 'promo_key',
        },
      ],
      quote: {
        ...detail.quote,
        sku: keySku,
        stackable: false,
        sale_cents: 250,
        buyback_cents: null,
        normal_buyback_cents: null,
        promo: null,
        buyback_suspended: false,
        stock_units: 1,
      },
      history: [],
      recent_trades: [],
    }
    localStorage.removeItem('vault730_cart_p_0001')
    stubApi({ detail: instancePromo })
    renderPage(keySku)
    expect(await screen.findByRole('heading', { name: 'CS20 Case Key' })).toBeInTheDocument()
    expect(screen.getByText('Available unique instances')).toBeInTheDocument()
    const addButtons = screen.getAllByRole('button', { name: /Add CS20 Case Key to cart/ })
    await user.click(addButtons[0])
    await waitFor(() => {
      const stored = JSON.parse(
        localStorage.getItem('vault730_cart_p_0001') ?? '[]',
      ) as Array<{ promoId?: string | null }>
      expect(stored).toHaveLength(1)
      expect(stored[0].promoId).toBeNull()
    })
  })

  it('shows Promo sold out in the hero when effective promo units are zero', async () => {
    const soldOutPromo: VaultItemDetail = {
      ...detail,
      stock_units: 0,
      promo_available_units: 0,
      promo: summary.promo ? { ...summary.promo, promo_available_units: 0 } : null,
      quote: {
        ...detail.quote,
        stock_units: 0,
        promo_available_units: 0,
        promo: summary.promo ? { ...summary.promo, promo_available_units: 0 } : null,
      },
    }
    stubApi({ detail: soldOutPromo })
    renderPage()
    expect(await screen.findByRole('heading', { name: 'AK-47 | Test Skin' })).toBeInTheDocument()
    expect(screen.getByText('Promo sold out')).toBeInTheDocument()
    expect(screen.queryByText(/^PROMO/)).not.toBeInTheDocument()
    expect(screen.queryByText(/6 of 10/)).not.toBeInTheDocument()
    expect(screen.getAllByRole('button', { name: /Sold out/ })[0]).toBeDisabled()
  })

  it('renders the clean non-tradable error state for item_not_tradable vault detail errors', async () => {
    vi.spyOn(globalThis, 'fetch').mockImplementation(async (input: RequestInfo | URL) => {
      const url = String(input)
      if (url.startsWith(`/api/vault/items/${SKU}`) && !url.includes('/api/vault/items?')) {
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
      if (url.startsWith('/api/watchlist')) {
        return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
      }
      return jsonResponse({ items: [], total: 0, revision: 3, world_time_ms: 1_766_210_000_000 })
    })
    renderPage()
    expect(
      await screen.findByRole('heading', { name: 'This item is not available in VAULT730' }),
    ).toBeInTheDocument()
    expect(
      screen.getByText(/This SKU is not part of the VAULT730 retail or trading catalog/),
    ).toBeInTheDocument()
    expect(screen.queryByRole('button', { name: 'Add to cart' })).not.toBeInTheDocument()
  })

  it('shows the quantity flow and hides the instance picker/float metadata for floatless bulk SKUs', async () => {
    const user = userEvent.setup()
    const floatlessSku = 'knife-vanilla_fn_normal'
    const floatlessDetail: VaultItemDetail = {
      ...detail,
      sku: floatlessSku,
      base_id: 'knife-vanilla',
      name: '★ Knife',
      base_name: '★ Knife',
      category: 'knives',
      category_name: 'Knives',
      collection: null,
      collection_name: null,
      wear: null,
      wear_name: null,
      edition: null,
      kind: 'unique_skin_variant',
      stackable: false,
      floatless: true,
      bulk_purchasable: true,
      sale_cents: 10_000,
      reference_price_cents: 11_000,
      discount_vs_reference_bps: 909,
      promo: null,
      promo_available_units: null,
      promo_purchase: false,
      stock_units: 4,
      preview_float_micro: 0,
      preview_float_percentile_bps: 0,
      preview_float_tier: 'min_float',
      preview_float_badges: ['min_float'],
      preview_wear: null,
      preview_edition: null,
      preview_stickers: [],
      variants: [],
      instances: [
        {
          id: 'inst_floatless_1',
          float_micro: null,
          floatless: true,
          wear: null,
          edition: null,
          pattern_seed: 0,
          pattern_label: null,
          pattern_tier: null,
          stickers: [],
          provenance: {
            eligible: false,
            featured: false,
            certificate: null,
          } as unknown as VaultItemDetail['instances'][number]['provenance'],
          sale_cents: 10_000,
          buyback_cents: 8_000,
          promo_id: null,
        },
      ],
      quote: {
        ...detail.quote,
        sku: floatlessSku,
        stackable: false,
        stock_units: 4,
        sale_cents: 10_000,
        promo: null,
        promo_available_units: null,
      },
      history: [],
      recent_trades: [],
    }
    localStorage.removeItem('vault730_cart_p_0001')
    stubApi({ detail: floatlessDetail })
    renderPage(floatlessSku)

    expect(await screen.findByRole('heading', { name: '★ Knife' })).toBeInTheDocument()
    expect(screen.queryByText('Available unique instances')).not.toBeInTheDocument()
    expect(screen.queryByTestId('vault-instance-row')).not.toBeInTheDocument()
    expect(screen.queryByText('0.0000')).not.toBeInTheDocument()
    expect(screen.queryByTestId('vault-detail-float-badges')).not.toBeInTheDocument()
    expect(screen.getByLabelText('★ Knife quantity')).toHaveValue('1')

    const qtyInput = screen.getByLabelText('★ Knife quantity')
    await user.clear(qtyInput)
    await user.type(qtyInput, '3')
    expect(screen.getByRole('button', { name: /Buy now · \$300\.00/ })).toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Add to cart' }))
    await waitFor(() => {
      const stored = JSON.parse(
        localStorage.getItem('vault730_cart_p_0001') ?? '[]',
      ) as Array<{ kind: string; sku: string; qty: number }>
      expect(stored).toHaveLength(1)
      expect(stored[0]).toMatchObject({ kind: 'bulk', sku: floatlessSku, qty: 3 })
    })
  })

  it('shows offer range, count and depth on the detail hero when offer data is present', async () => {
    const offerDetail: VaultItemDetail = {
      ...detail,
      sale_cents: 100,
      offer_count: 3,
      ask_min_cents: 100,
      ask_max_cents: 300,
      offer_depth_units: 12,
    }
    stubApi({ detail: offerDetail })
    renderPage()
    expect(await screen.findByRole('heading', { name: 'AK-47 | Test Skin' })).toBeInTheDocument()
    expect(screen.getAllByText(/\$1\.00 – \$3\.00/).length).toBeGreaterThan(0)
    expect(screen.getByText(/3 offers · 12 units depth/i)).toBeInTheDocument()
  })

  it('opens a multi-line Buy now modal for Buy all 3 unique offers with exact instance ids and summed total', async () => {
    const user = userEvent.setup()
    const baseInstance = {
      id: 'inst_base',
      float_micro: 150_000,
      floatless: false,
      wear: 'fn',
      edition: 'normal',
      pattern_seed: 1,
      pattern_label: null,
      pattern_tier: null,
      stickers: [],
      sticker_slots: 5,
      sticker_slots_free: 5,
      sticker_previews: [],
      provenance: { eligible: false, featured: false, certificate: null },
      sale_cents: 100,
      buyback_cents: 80,
      promo_id: null,
    } as unknown as VaultItemDetail['instances'][number]
    const uniques = [
      {
        ...baseInstance,
        id: 'inst_exp',
        sale_cents: 300,
        float_micro: 300_000,
        promo_id: null,
      },
      {
        ...baseInstance,
        id: 'inst_cheap',
        sale_cents: 100,
        float_micro: 100_000,
        promo_id: null,
      },
      {
        ...baseInstance,
        id: 'inst_mid',
        sale_cents: 200,
        float_micro: 200_000,
        promo_id: null,
      },
    ]
    const uniqueSku = 'skin-x_fn_normal'
    const uniqueDetail: VaultItemDetail = {
      ...detail,
      sku: uniqueSku,
      kind: 'unique_skin_variant',
      stackable: false,
      floatless: false,
      bulk_purchasable: false,
      promo: null,
      promo_available_units: null,
      promo_purchase: false,
      stock_units: 3,
      sale_cents: 100,
      variants: [],
      instances: uniques,
      quote: { ...detail.quote, sku: uniqueSku, stackable: false, stock_units: 3, promo: null, promo_available_units: null },
    }
    const previewBodies: Array<{ items?: Array<Record<string, unknown>> }> = []
    stubApi({
      detail: uniqueDetail,
      capturePreviewBody: (body) => previewBodies.push(body),
    })
    renderPage(uniqueSku)

    expect(await screen.findByRole('heading', { name: 'AK-47 | Test Skin' })).toBeInTheDocument()
    expect(screen.queryByText(/inst_exp|inst_cheap|inst_mid/)).not.toBeInTheDocument()
    await user.click(screen.getByRole('button', { name: 'Buy all 3 · $6.00' }))
    expect(await screen.findByRole('button', { name: 'Confirm purchase · $6.00' })).toBeEnabled()
    expect(screen.getByText('3 offers selected')).toBeInTheDocument()
    expect(previewBodies[0]?.items).toEqual([
      { instance_id: 'inst_exp', qty: 1, expected_unit_price_cents: 300 },
      { instance_id: 'inst_cheap', qty: 1, expected_unit_price_cents: 100 },
      { instance_id: 'inst_mid', qty: 1, expected_unit_price_cents: 200 },
    ])
    expect(screen.queryByText(/inst_exp|skin-x_fn_normal/)).not.toBeInTheDocument()
  })
})
