import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render } from '@testing-library/react'
import { vi } from 'vitest'

import type { BasketLeg, BasketPreviewResponse, InventoryItem } from '../../api/types'
import { ToastProvider } from '../ui/ToastProvider'
import { BulkListMarketModal } from './BulkListMarketModal'

export function jsonResponse(body: unknown, status = 200) {
  return { ok: status >= 200 && status < 300, status, text: async () => JSON.stringify(body) } as Response
}

export const NOW = 1_766_210_000_000

export function item(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return {
    kind: 'instance',
    id: 'inst_1',
    instance_id: 'inst_1',
    stack_id: null,
    sku: 'skin-ak-redline_ft_normal',
    base_id: 'skin-ak-redline',
    name: 'AK-47 | Redline',
    base_name: 'AK-47 | Redline',
    image: 'ak.png',
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_mythical_weapon',
    rarity_name: 'Restricted',
    rarity_color: '#8847ff',
    collection: null,
    collection_name: null,
    qty: 1,
    float_micro: 123_456,
    wear: 'ft',
    wear_name: 'Field-Tested',
    edition: 'normal',
    pattern_label: null,
    pattern_tier: null,
    stickers: [],
    locked: false,
    lock_kind: null,
    unlock_at_ms: null,
    escrow_order_id: null,
    status: 'available',
    cost_basis_cents: 1_000,
    unit_cost_cents: 1_000,
    value_cents: 1_200,
    unit_value_cents: 1_200,
    pnl_cents: 200,
    acquired_at_ms: 1,
    source: 'vault',
    locker_id: null,
    effective_locker_id: null,
    tags: [],
    provenance_eligible: false,
    ...overrides,
  }
}

export function stack(overrides: Partial<InventoryItem> = {}): InventoryItem {
  return item({
    kind: 'stack',
    id: 'stk_case',
    instance_id: null,
    stack_id: 'stk_case',
    sku: 'crate-4669_stack',
    base_id: 'crate-4669',
    name: 'CS20 Case',
    base_name: 'CS20 Case',
    qty: 4,
    float_micro: null,
    wear: null,
    wear_name: null,
    edition: null,
    value_cents: 800,
    unit_value_cents: 200,
    ...overrides,
  })
}

export function detail(sku: string, name: string, bestBid: number | null, reference: number, stackable = false) {
  return {
    sku,
    base_id: sku,
    name,
    base_name: name,
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_mythical_weapon',
    rarity_name: 'Restricted',
    rarity_color: '#8847ff',
    collection: null,
    collection_name: null,
    wear: stackable ? null : 'ft',
    wear_name: stackable ? null : 'Field-Tested',
    edition: 'normal',
    kind: stackable ? 'stackable' : 'unique',
    stackable,
    image: 'item.png',
    liquidity_tier: 'high',
    tags: [],
    provenance_class: 'standard',
    provenance_eligible: false,
    min_float_micro: null,
    max_float_micro: null,
    seed_price_cents: reference,
    reference_price_cents: reference,
    fvm_cents: reference,
    confidence_bps: 10_000,
    last_price_cents: bestBid,
    best_bid_cents: bestBid,
    best_ask_cents: reference + 100,
    mid_cents: reference,
    spread_bps: 100,
    change_24h_bps: 0,
    change_7d_bps: 0,
    volume_24h_qty: 1,
    volume_24h_gross_cents: reference,
    sparkline: [],
    discount_vs_reference_bps: 0,
    demand: null,
    description: null,
    variants: [],
    recent_trades: [],
    stats: {},
    consensus: null,
    revision: 1,
    world_time_ms: NOW,
  }
}

export function orderPreview(leg: BasketLeg, overrides: Record<string, unknown> = {}) {
  const price = leg.price_cents ?? 0
  const qty = leg.qty ?? 0
  const immediateFillQty =
    typeof overrides.immediate_fill_qty === 'number' ? overrides.immediate_fill_qty : 0
  const immediateGross =
    typeof overrides.immediate_gross_cents === 'number'
      ? overrides.immediate_gross_cents
      : price * immediateFillQty
  const fee = typeof overrides.fee_cents === 'number' ? overrides.fee_cents : 0
  const restingQty =
    typeof overrides.resting_qty === 'number' ? overrides.resting_qty : qty - immediateFillQty
  const restingNotional =
    typeof overrides.resting_notional_cents === 'number'
      ? overrides.resting_notional_cents
      : price * Math.max(0, restingQty)
  const net =
    typeof overrides.net_proceeds_cents === 'number'
      ? overrides.net_proceeds_cents
      : immediateGross - fee
  return {
    kind: 'limit',
    side: 'sell',
    sku: leg.sku ?? '',
    qty,
    price_cents: price,
    tip_qty: null,
    confirm_price_cents: price,
    best_price_cents: price,
    average_fill_price_cents: immediateFillQty > 0 ? price : null,
    worst_fill_price_cents: immediateFillQty > 0 ? price : null,
    slippage_bps: 0,
    immediate_fill_qty: immediateFillQty,
    immediate_gross_cents: immediateGross,
    fee_cents: fee,
    net_proceeds_cents: net,
    resting_qty: restingQty,
    resting_notional_cents: restingNotional,
    estimated_gross_cents: immediateGross + restingNotional,
    escrow_required_cents: 0,
    escrow_required_units: qty,
    lock_ms: 0,
    unlock_at_ms: null,
    available_cash_cents: 10_000,
    levels: [],
    self_match_skipped: false,
    ...overrides,
  }
}

export function previewResponse(
  request: { legs: BasketLeg[] },
  overrides?: (leg: BasketLeg, index: number) => Record<string, unknown> | null,
): BasketPreviewResponse {
  let proceeds = 0
  let fees = 0
  let failures = 0
  const previews = request.legs.map((leg, index) => {
    const over = overrides?.(leg, index) ?? {}
    if ('fail' in over) {
      failures += 1
      return {
        index,
        kind: 'limit',
        sku: leg.sku ?? null,
        ok: false,
        skipped: false,
        error: { code: 'order_rejected', message: String(over.fail) },
        order_preview: null,
        ladder_preview: null,
        cancel_target: null,
      }
    }
    const order = orderPreview(leg, over)
    // Mirror engine basket totals: only simulated immediate net proceeds count.
    proceeds += order.net_proceeds_cents
    fees += order.fee_cents
    return {
      index,
      kind: 'limit',
      sku: leg.sku ?? null,
      ok: true,
      skipped: false,
      error: null,
      order_preview: order,
      ladder_preview: null,
      cancel_target: null,
    }
  })
  return {
    revision: 1,
    world_time_ms: NOW,
    stop_on_failure: false,
    legs: previews,
    total_estimated_cost_cents: 0,
    total_estimated_proceeds_cents: proceeds,
    total_fees_cents: fees,
    failure_count: failures,
    all_ok: failures === 0,
  } as BasketPreviewResponse
}

export function readBody(init?: RequestInit): Record<string, unknown> {
  return JSON.parse(String(init?.body ?? '{}')) as Record<string, unknown>
}

export function renderModal(
  entries: InventoryItem[],
  options: {
    details?: Record<string, ReturnType<typeof detail>>
    onPreview?: (request: { legs: BasketLeg[] }) => BasketPreviewResponse
    onExecute?: (request: { legs: BasketLeg[] }) => Record<string, unknown>
    queryClient?: QueryClient
    preferences?: {
      bulk_presets?: unknown[]
      basket_templates?: unknown[]
    }
  } = {},
) {
  const queryClient =
    options.queryClient ??
    new QueryClient({
      defaultOptions: { queries: { retry: false, gcTime: 0 }, mutations: { retry: false } },
    })
  let preferencesState = {
    schema_version: 1,
    bulk_presets: options.preferences?.bulk_presets ?? [],
    basket_templates: options.preferences?.basket_templates ?? [],
  }
  const fetchMock = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), 'http://localhost')
    if (url.pathname === '/api/me/preferences') {
      if ((init?.method ?? 'GET') === 'PATCH') {
        const body = readBody(init)
        preferencesState = {
          ...preferencesState,
          ...(body as Partial<typeof preferencesState>),
        }
        return jsonResponse({
          revision: 2,
          world_time_ms: NOW,
          ...preferencesState,
        })
      }
      return jsonResponse({ revision: 1, world_time_ms: NOW, ...preferencesState })
    }
    if (url.pathname.startsWith('/api/market/items/')) {
      const sku = decodeURIComponent(url.pathname.slice('/api/market/items/'.length))
      const entry = options.details?.[sku]
      if (entry) {
        return jsonResponse(entry)
      }
      return jsonResponse(detail(sku, `Item ${sku}`, 100, 110))
    }
    if (url.pathname === '/api/market/baskets/preview') {
      const body = readBody(init) as { legs: BasketLeg[] }
      return jsonResponse(
        options.onPreview ? options.onPreview(body) : previewResponse(body),
      )
    }
    if (url.pathname === '/api/market/baskets/execute') {
      const body = readBody(init) as { legs: BasketLeg[] }
      if (options.onExecute) {
        return jsonResponse(options.onExecute(body))
      }
      return jsonResponse({
        revision: 2,
        world_time_ms: NOW,
        stop_on_failure: false,
        legs: body.legs.map((leg, index) => ({
          index,
          kind: 'limit',
          sku: leg.sku ?? null,
          status: 'executed',
          error: null,
          order: {
            id: `ord_${index}`,
            owner_id: 'p_1',
            sku: leg.sku,
            side: 'sell',
            kind: 'limit',
            price_cents: leg.price_cents,
            qty: leg.qty,
            filled_qty: 0,
            remaining_qty: leg.qty,
            status: 'open',
            created_at_ms: NOW,
            updated_at_ms: NOW,
            ladder_id: null,
            iceberg_id: null,
            escrow_cash_cents: 0,
            escrow_units: leg.qty,
            filled_notional_cents: 0,
            average_fill_price_cents: null,
          },
          ladder: null,
          iceberg: null,
          released_cents: 0,
          released_units: 0,
          trades: [],
        })),
        executed: body.legs.length,
        failed: 0,
        skipped: 0,
      })
    }
    return jsonResponse({ error: { code: 'not_found', message: 'not found' } }, 404)
  })
  vi.stubGlobal('fetch', fetchMock)
  const view = render(
    <QueryClientProvider client={queryClient}>
      <ToastProvider>
        <BulkListMarketModal
          open
          onClose={vi.fn()}
          entries={entries}
          worldTimeMs={NOW}
        />
      </ToastProvider>
    </QueryClientProvider>,
  )
  return { fetchMock, queryClient, ...view }
}
