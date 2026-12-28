import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { BasketLeg, BasketPreviewResponse, InventoryItem } from '../../api/types'
import { resolveSkuName } from '../../lib/itemNames'
import { ToastProvider } from '../ui/ToastProvider'
import { BulkListMarketModal } from './BulkListMarketModal'

function jsonResponse(body: unknown, status = 200) {
  return { ok: status >= 200 && status < 300, status, text: async () => JSON.stringify(body) } as Response
}

const NOW = 1_766_210_000_000

function item(overrides: Partial<InventoryItem> = {}): InventoryItem {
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

function stack(overrides: Partial<InventoryItem> = {}): InventoryItem {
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

function detail(sku: string, name: string, bestBid: number | null, reference: number, stackable = false) {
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

function orderPreview(leg: BasketLeg, overrides: Record<string, unknown> = {}) {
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

function previewResponse(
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

function readBody(init?: RequestInit): Record<string, unknown> {
  return JSON.parse(String(init?.body ?? '{}')) as Record<string, unknown>
}

function renderModal(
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

afterEach(() => {
  vi.unstubAllGlobals()
  vi.restoreAllMocks()
})

describe('BulkListMarketModal grouped listing', () => {
  it('groups selected entries by SKU, prefills best-bid prices, previews exact legs and renders fees/proceeds in USD', async () => {
    const entries = [
      item({ id: 'inst_a', instance_id: 'inst_a' }),
      item({ id: 'inst_b', instance_id: 'inst_b' }),
      stack(),
    ]
    const details = {
      'skin-ak-redline_ft_normal': detail('skin-ak-redline_ft_normal', 'AK-47 | Redline', 1_200, 1_100),
      'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true),
    }
    const { fetchMock } = renderModal(entries, {
      details,
      onPreview: (body) =>
        previewResponse(body, (leg) =>
          leg.sku === 'skin-ak-redline_ft_normal'
            ? {
                immediate_fill_qty: 2,
                immediate_gross_cents: 2_400,
                fee_cents: 40,
                net_proceeds_cents: 2_360,
                resting_qty: 0,
                resting_notional_cents: 0,
              }
            : {
                immediate_fill_qty: 0,
                immediate_gross_cents: 0,
                fee_cents: 0,
                net_proceeds_cents: 0,
                resting_qty: 4,
                resting_notional_cents: 600,
              },
        ),
    })

    const rows = await screen.findAllByTestId('bulk-list-row')
    expect(rows).toHaveLength(2)
    expect(rows[0]).toHaveTextContent('AK-47 | Redline ×2')
    expect(rows[1]).toHaveTextContent('CS20 Case ×4')

    await waitFor(() => {
      expect(within(rows[0]!).getByLabelText('Limit price')).toHaveValue('12.00')
      expect(within(rows[1]!).getByLabelText('Limit price')).toHaveValue('1.50')
    })

    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).endsWith('/api/market/baskets/preview'),
      )
      expect(previewCall).toBeTruthy()
      expect(readBody(previewCall?.[1] as RequestInit)).toEqual({
        stop_on_failure: false,
        legs: [
          {
            kind: 'limit',
            side: 'sell',
            sku: 'skin-ak-redline_ft_normal',
            price_cents: 1_200,
            qty: 2,
            instance_ids: ['inst_a', 'inst_b'],
          },
          {
            kind: 'limit',
            side: 'sell',
            sku: 'crate-4669_stack',
            price_cents: 150,
            qty: 4,
          },
        ],
      })
    })

    await waitFor(() => {
      expect(rows[0]).toHaveTextContent('$23.60')
      expect(rows[0]).toHaveTextContent('$0.40')
      expect(within(rows[0]!).queryByTestId('bulk-list-resting')).not.toBeInTheDocument()
      expect(rows[1]).toHaveTextContent('$0.00')
      expect(within(rows[1]!).getByTestId('bulk-list-resting')).toHaveTextContent('$6.00')
      expect(screen.getByTestId('bulk-list-total')).toHaveTextContent('$23.60')
      expect(screen.getByTestId('bulk-list-fees')).toHaveTextContent('$0.40')
    })
    expect(screen.queryByText('skin-ak-redline_ft_normal')).not.toBeInTheDocument()
    expect(screen.queryByText('crate-4669_stack')).not.toBeInTheDocument()
  })

  it('keeps net immediate proceeds separate from gross resting notional with future fees disclosed', async () => {
    const entries = [stack()]
    const { fetchMock } = renderModal(entries, {
      details: { 'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true) },
      onPreview: (body) =>
        previewResponse(body, () => ({
          immediate_fill_qty: 1,
          immediate_gross_cents: 150,
          fee_cents: 5,
          net_proceeds_cents: 145,
          resting_qty: 3,
          resting_notional_cents: 450,
        })),
    })
    const row = await screen.findByTestId('bulk-list-row')
    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledWith(
        '/api/market/baskets/preview',
        expect.anything(),
      )
      expect(row).toHaveTextContent('Est. net proceeds $1.45')
      expect(within(row).getByTestId('bulk-list-resting')).toHaveTextContent('$4.50')
      expect(within(row).getByTestId('bulk-list-resting')).toHaveTextContent(
        'future seller fees apply',
      )
      expect(row).not.toHaveTextContent('$5.95')
      expect(screen.getByTestId('bulk-list-total')).toHaveTextContent('$1.45')
      expect(screen.getByTestId('bulk-list-fees')).toHaveTextContent('$0.05')
    })
  })

  it('re-previews when a row limit price changes and reports invalid row prices', async () => {
    const user = userEvent.setup()
    const entries = [stack()]
    const { fetchMock } = renderModal(entries, {
      details: { 'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true) },
    })
    const row = await screen.findByTestId('bulk-list-row')
    const input = await waitFor(() => {
      const field = within(row).getByLabelText('Limit price')
      expect(field).toHaveValue('1.50')
      return field
    })
    await waitFor(() => expect(fetchMock).toHaveBeenCalledWith('/api/market/baskets/preview', expect.anything()))
    fetchMock.mockClear()

    await user.clear(input)
    await user.type(input, '1.75')
    await waitFor(
      () => {
        const previewCall = fetchMock.mock.calls.find(([url]) =>
          String(url).endsWith('/api/market/baskets/preview'),
        )
        expect(previewCall).toBeTruthy()
        const body = readBody(previewCall?.[1] as RequestInit) as { legs: BasketLeg[] }
        expect(body.legs[0]?.price_cents).toBe(175)
      },
      { timeout: 2_000 },
    )

    fetchMock.mockClear()
    await user.clear(input)
    await user.type(input, '0')
    expect(within(row).getByRole('alert')).toHaveTextContent(/limit price/i)
    expect(screen.getByRole('button', { name: /List 1 order/i })).toBeDisabled()
    expect(
      fetchMock.mock.calls.filter(([url]) => String(url).endsWith('/api/market/baskets/preview')),
    ).toHaveLength(0)
  })

  it('executes sequentially, sends exact qty/ids per SKU and renders per-row success/failure', async () => {
    const user = userEvent.setup()
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false, gcTime: 0 }, mutations: { retry: false } },
    })
    const invalidateSpy = vi.spyOn(queryClient, 'invalidateQueries')
    const entries = [
      item({ id: 'inst_a', instance_id: 'inst_a' }),
      item({ id: 'inst_b', instance_id: 'inst_b' }),
      stack(),
    ]
    const { fetchMock } = renderModal(entries, {
      queryClient,
      details: {
        'skin-ak-redline_ft_normal': detail('skin-ak-redline_ft_normal', 'AK-47 | Redline', 1_200, 1_100),
        'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true),
      },
      onExecute: (body) => ({
        revision: 2,
        world_time_ms: NOW,
        stop_on_failure: false,
        legs: body.legs.map((leg, index) => ({
          index,
          kind: 'limit',
          sku: leg.sku ?? null,
          status: index === 0 ? 'executed' : 'failed',
          error:
            index === 0
              ? null
              : { code: 'item_locked', message: 'This item is locked on Market.' },
          order:
            index === 0
              ? {
                  id: 'ord_1',
                  owner_id: 'p_1',
                  sku: leg.sku,
                  side: 'sell',
                  kind: 'limit',
                  price_cents: leg.price_cents,
                  qty: leg.qty,
                  filled_qty: 1,
                  remaining_qty: (leg.qty ?? 1) - 1,
                  status: 'partially_filled',
                  created_at_ms: NOW,
                  updated_at_ms: NOW,
                  ladder_id: null,
                  iceberg_id: null,
                  escrow_cash_cents: 0,
                  escrow_units: (leg.qty ?? 1) - 1,
                  filled_notional_cents: leg.price_cents ?? 0,
                  average_fill_price_cents: leg.price_cents ?? 0,
                }
              : null,
          ladder: null,
          iceberg: null,
          released_cents: 0,
          released_units: 0,
          trades: [],
        })),
        executed: 1,
        failed: 1,
        skipped: 0,
      }),
    })

    const button = await screen.findByRole('button', { name: /List 2 orders/i }, { timeout: 2_000 })
    await waitFor(() => expect(button).toBeEnabled(), { timeout: 2_000 })
    await user.click(button)

    await waitFor(() => {
      const executeCall = fetchMock.mock.calls.find(([url]) =>
        String(url).endsWith('/api/market/baskets/execute'),
      )
      expect(executeCall).toBeTruthy()
      expect(readBody(executeCall?.[1] as RequestInit)).toEqual({
        stop_on_failure: false,
        legs: [
          {
            kind: 'limit',
            side: 'sell',
            sku: 'skin-ak-redline_ft_normal',
            price_cents: 1_200,
            qty: 2,
            instance_ids: ['inst_a', 'inst_b'],
          },
          {
            kind: 'limit',
            side: 'sell',
            sku: 'crate-4669_stack',
            price_cents: 150,
            qty: 4,
          },
        ],
      })
    })

    const rows = screen.getAllByTestId('bulk-list-row')
    await waitFor(() => {
      expect(rows[0]).toHaveTextContent('Listed')
      expect(rows[1]).toHaveTextContent('Failed')
      expect(rows[1]).toHaveTextContent('This item is locked on Market.')
    })
    expect(screen.getByRole('button', { name: 'Done' })).toBeInTheDocument()
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['inventory'] })
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['market'] })
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['tape'] })
    expect(invalidateSpy).toHaveBeenCalledWith({ queryKey: ['games'] })
  })

  it('splits over-cap selections into sequential 10-leg batches for preview and execution', async () => {
    const user = userEvent.setup()
    const entries = Array.from({ length: 12 }, (_, index) => {
      const sku = `skin-bulk-${index}_ft_normal`
      return item({
        id: `inst_${index}`,
        instance_id: `inst_${index}`,
        sku,
        name: `Skin ${index}`,
        base_id: `skin-bulk-${index}`,
      })
    })
    const details = Object.fromEntries(
      entries.map((entry) => [entry.sku, detail(entry.sku, entry.name, 100 + Number(entry.id.split('_')[1]), 100)]),
    )
    const { fetchMock } = renderModal(entries, { details })

    await waitFor(
      () => {
        const previewCalls = fetchMock.mock.calls.filter(([url]) =>
          String(url).endsWith('/api/market/baskets/preview'),
        )
        expect(previewCalls).toHaveLength(2)
        const sizes = previewCalls.map(([, init]) => {
          const body = readBody(init as RequestInit) as { legs: BasketLeg[] }
          return body.legs.length
        })
        expect(sizes).toEqual([10, 2])
      },
      { timeout: 2_500 },
    )
    expect(screen.getByTestId('bulk-list-batches')).toHaveTextContent('2 sequential batches')
    expect(screen.getAllByTestId('bulk-list-row')).toHaveLength(12)

    const button = screen.getByRole('button', { name: /List 12 orders/i })
    await waitFor(() => expect(button).toBeEnabled(), { timeout: 2_000 })
    await user.click(button)

    await waitFor(
      () => {
        const executeCalls = fetchMock.mock.calls.filter(([url]) =>
          String(url).endsWith('/api/market/baskets/execute'),
        )
        expect(executeCalls).toHaveLength(2)
        const sizes = executeCalls.map(([, init]) => {
          const body = readBody(init as RequestInit) as { legs: BasketLeg[] }
          return body.legs.length
        })
        expect(sizes).toEqual([10, 2])
      },
      { timeout: 2_500 },
    )
    await waitFor(() => {
      for (const row of screen.getAllByTestId('bulk-list-row')) {
        expect(row).toHaveTextContent('Listed')
      }
    })
  })

  it('excludes locked and non-tradable entries from rows and requests with an explanation', async () => {
    const entries = [
      stack(),
      stack({
        id: 'stk_key',
        stack_id: 'stk_key',
        sku: 'key-cs20_stack',
        name: 'CS20 Case Key',
        tradable: false,
      }),
      item({
        id: 'inst_locked',
        instance_id: 'inst_locked',
        sku: 'skin-locked_ft_normal',
        name: 'Locked Skin',
        locked: true,
        lock_scope: 'market',
        locked_market: true,
        locked_non_market: false,
        unlock_at_ms: NOW + 60_000,
        status: 'locked',
      }),
    ]
    const { fetchMock } = renderModal(entries, {
      details: {
        'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true),
      },
    })

    const rows = await screen.findAllByTestId('bulk-list-row')
    expect(rows).toHaveLength(1)
    expect(rows[0]).toHaveTextContent('CS20 Case ×4')
    expect(screen.getByTestId('bulk-list-excluded')).toHaveTextContent(/2 selected items excluded/i)
    expect(screen.getByTestId('bulk-list-excluded')).toHaveTextContent(/CS20 Case Key/)
    expect(screen.getByTestId('bulk-list-excluded')).toHaveTextContent(/Locked Skin/)

    await waitFor(
      () => {
        const previewCall = fetchMock.mock.calls.find(([url]) =>
          String(url).endsWith('/api/market/baskets/preview'),
        )
        expect(previewCall).toBeTruthy()
        const body = readBody(previewCall?.[1] as RequestInit) as { legs: BasketLeg[] }
        expect(body.legs).toHaveLength(1)
        expect(body.legs[0]?.sku).toBe('crate-4669_stack')
      },
      { timeout: 2_000 },
    )
    expect(fetchMock).not.toHaveBeenCalledWith(
      expect.stringContaining('key-cs20_stack'),
      expect.anything(),
    )
  })
})

describe('BulkListMarketModal T25/T26 presets, CSV and templates', () => {
  const preset = {
    id: 'preset_cases',
    name: 'Cases off 2%',
    kind: 'listing',
    price_offset_bps: -200,
    sku_filters: ['crate-4669_stack'],
    group_qty_cap: 2,
    sort_by: 'value',
    sort_dir: 'desc',
  }

  it('applies a saved preset by filling fields and leaves execution to explicit confirm', async () => {
    const user = userEvent.setup()
    const entries = [
      stack(),
      item({ id: 'inst_ak', instance_id: 'inst_ak' }),
    ]
    const details = {
      'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true),
      'skin-ak-redline_ft_normal': detail('skin-ak-redline_ft_normal', 'AK-47 | Redline', 1_200, 1_100),
    }
    const { fetchMock } = renderModal(entries, {
      details,
      preferences: { bulk_presets: [preset] },
    })

    const presetSelect = await waitFor(() => {
      const select = screen.getByLabelText('Saved bulk presets')
      expect(select).toBeEnabled()
      return select
    })
    await user.selectOptions(presetSelect, 'preset_cases')
    await user.click(screen.getByRole('button', { name: 'Apply preset' }))

    const rows = await screen.findAllByTestId('bulk-list-row')
    expect(rows).toHaveLength(1)
    expect(rows[0]).toHaveAttribute('data-sku', 'crate-4669_stack')
    expect(screen.getByLabelText('Price offset percent')).toHaveValue('-2')
    expect(screen.getByLabelText('Preset SKU filter')).toHaveValue('crate-4669_stack')
    expect(screen.getByLabelText('Group qty cap')).toHaveValue('2')
    await waitFor(() => {
      expect(within(rows[0]!).getByLabelText('Limit price')).toHaveValue('1.47')
      const previewCall = fetchMock.mock.calls
        .filter(([url]) => String(url).endsWith('/api/market/baskets/preview'))
        .at(-1)
      expect(previewCall).toBeTruthy()
      const body = readBody(previewCall?.[1] as RequestInit) as { legs: BasketLeg[] }
      expect(body.legs).toEqual([
        {
          kind: 'limit',
          side: 'sell',
          sku: 'crate-4669_stack',
          price_cents: 147,
          qty: 2,
        },
      ])
    })
    expect(rows[0]).toHaveTextContent('listing 2 now')
    expect(
      fetchMock.mock.calls.filter(([url]) => String(url).endsWith('/api/market/baskets/execute')),
    ).toHaveLength(0)
    expect(screen.getByRole('button', { name: /List 1 order/i })).toBeEnabled()
  })

  it('saves a named preset through PATCH /api/me/preferences with idempotency key', async () => {
    const user = userEvent.setup()
    const { fetchMock } = renderModal([stack()], {
      details: { 'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true) },
    })
    await waitFor(() => expect(screen.getByLabelText('Preset name')).toBeEnabled())
    await user.type(screen.getByLabelText('Price offset percent'), '-1.5')
    await user.type(screen.getByLabelText('Preset name'), 'Cases dip')
    await user.click(screen.getByRole('button', { name: 'Save preset' }))

    await waitFor(() => {
      const patchCall = fetchMock.mock.calls.find(([url, init]) =>
        String(url).endsWith('/api/me/preferences') && (init?.method ?? 'GET') === 'PATCH',
      )
      expect(patchCall).toBeTruthy()
      if (!patchCall) return
      const headers = (patchCall[1] as RequestInit).headers as Record<string, string>
      expect(headers['X-Idempotency-Key']).toMatch(/^pref-/)
      const body = readBody(patchCall[1] as RequestInit) as {
        bulk_presets: Array<Record<string, unknown>>
      }
      expect(body.bulk_presets).toHaveLength(1)
      expect(body.bulk_presets[0]).toMatchObject({
        name: 'Cases dip',
        kind: 'listing',
        price_offset_bps: -150,
        group_qty_cap: 10_000,
      })
    })
  })

  it('previews CSV import per row and applies fields without executing', async () => {
    const user = userEvent.setup()
    const { fetchMock } = renderModal([stack()], {
      details: { 'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true) },
    })
    const csv = 'sku,name,qty,price_usd\r\ncrate-4669_stack,CS20 Case,2,2.25'
    fireEvent.change(screen.getByLabelText('CSV text'), { target: { value: csv } })
    await user.click(screen.getByRole('button', { name: 'Preview import' }))
    expect(screen.getByTestId('bulk-csv-preview')).toHaveTextContent('CS20 Case')
    await user.click(screen.getByRole('button', { name: 'Apply 1 valid row to fields' }))

    const row = screen.getByTestId('bulk-list-row')
    await waitFor(() => expect(within(row).getByLabelText('Limit price')).toHaveValue('2.25'))
    expect(screen.getByTestId('bulk-csv-import-note')).toHaveTextContent(/nothing was executed/i)
    await waitFor(() => {
      const previewCall = fetchMock.mock.calls.find(([url]) =>
        String(url).endsWith('/api/market/baskets/preview'),
      )
      const body = readBody(previewCall?.[1] as RequestInit) as { legs: BasketLeg[] }
      expect(body.legs[0]).toMatchObject({ sku: 'crate-4669_stack', qty: 2, price_cents: 225 })
    })
    expect(
      fetchMock.mock.calls.filter(([url]) => String(url).endsWith('/api/market/baskets/execute')),
    ).toHaveLength(0)

    fireEvent.change(screen.getByLabelText('CSV text'), {
      target: { value: 'sku,name,qty,price_usd\r\ncrate-4669_stack,CS20 Case,2,0.00' },
    })
    await user.click(screen.getByRole('button', { name: 'Preview import' }))
    expect(screen.getByTestId('bulk-csv-errors')).toHaveTextContent(/Row 1/)
    expect(screen.queryByRole('button', { name: /Apply 1 valid row/i })).not.toBeInTheDocument()
  })

  it('requires inline confirmation before running a basket template and stops/reports failed legs', async () => {
    const user = userEvent.setup()
    const template = {
      id: 'template_cases',
      name: 'Two-leg run',
      legs: [
        { sku: 'crate-4669_stack', qty: 1, price_cents: 150 },
        { sku: 'skin-second_ft_normal', qty: 1, price_cents: 500 },
      ],
    }
    const { fetchMock } = renderModal([], {
      preferences: { basket_templates: [template] },
      onPreview: (body) =>
        body.legs[0]?.sku === 'skin-second_ft_normal'
          ? previewResponse(body, () => ({ fail: 'Second leg rejected.' }))
          : previewResponse(body),
    })
    const templateCard = await screen.findByTestId('basket-template')
    expect(templateCard).toHaveTextContent('Two-leg run')

    await user.click(within(templateCard).getByRole('button', { name: 'Run template' }))
    expect(screen.getByTestId('template-confirm')).toBeInTheDocument()
    expect(
      fetchMock.mock.calls.filter(([url]) => String(url).endsWith('/api/market/baskets/execute')),
    ).toHaveLength(0)

    // Confirmation checkbox is mandatory before the confirm button enables.
    expect(screen.getByRole('button', { name: 'Confirm run template' })).toBeDisabled()
    await user.click(screen.getByRole('checkbox', { name: /confirm sequential execution/i }))
    await user.click(screen.getByRole('button', { name: 'Confirm run template' }))

    await waitFor(() => {
      const result = screen.getByTestId('template-run-result')
      expect(result).toHaveTextContent('executed 1 · failed 1 · skipped 0')
      expect(result).toHaveTextContent('Second leg rejected.')
    })
    const executes = fetchMock.mock.calls.filter(([url]) =>
      String(url).endsWith('/api/market/baskets/execute'),
    )
    expect(executes).toHaveLength(1)
    const body = readBody(executes[0]?.[1] as RequestInit) as { legs: BasketLeg[] }
    expect(body.legs[0]?.sku).toBe('crate-4669_stack')
  })

  it('stops a three-leg template on execute failure after preview and reports remaining legs skipped', async () => {
    const user = userEvent.setup()
    const template = {
      id: 'template_three',
      name: 'Three-leg run',
      legs: [
        { sku: 'crate-4669_stack', qty: 1, price_cents: 150 },
        { sku: 'skin-second_ft_normal', qty: 1, price_cents: 500 },
        { sku: 'skin-third_ft_normal', qty: 1, price_cents: 700 },
      ],
    }
    const { fetchMock } = renderModal([], {
      preferences: { basket_templates: [template] },
      onExecute: (body) => {
        const sku = body.legs[0]?.sku
        const failed = sku === 'skin-second_ft_normal'
        return {
          revision: 2,
          world_time_ms: NOW,
          stop_on_failure: false,
          legs: [
            {
              index: 0,
              kind: 'limit',
              sku,
              status: failed ? 'failed' : 'executed',
              error: failed
                ? { code: 'item_locked', message: 'Execute rejected second leg.' }
                : null,
              order: null,
              ladder: null,
              iceberg: null,
              released_cents: 0,
              released_units: 0,
              trades: [],
            },
          ],
          executed: failed ? 0 : 1,
          failed: failed ? 1 : 0,
          skipped: 0,
        }
      },
    })
    const templateCard = await screen.findByTestId('basket-template')
    await user.click(within(templateCard).getByRole('button', { name: 'Run template' }))
    await user.click(screen.getByRole('checkbox', { name: /confirm sequential execution/i }))
    await user.click(screen.getByRole('button', { name: 'Confirm run template' }))

    await waitFor(() => {
      const result = screen.getByTestId('template-run-result')
      expect(result).toHaveTextContent('executed 1 · failed 1 · skipped 1')
      expect(result).toHaveTextContent('Execute rejected second leg.')
      expect(result).toHaveTextContent(`${resolveSkuName('skin-third_ft_normal')} · skipped`)
    })
    const executes = fetchMock.mock.calls.filter(([url]) =>
      String(url).endsWith('/api/market/baskets/execute'),
    )
    expect(executes).toHaveLength(2)
    const skus = executes.map(
      ([, init]) => (readBody(init as RequestInit) as { legs: BasketLeg[] }).legs[0]?.sku,
    )
    expect(skus).toEqual(['crate-4669_stack', 'skin-second_ft_normal'])
  })

  it('loads a template into modal fields only without executing', async () => {
    const user = userEvent.setup()
    const template = {
      id: 'template_load',
      name: 'Load only',
      legs: [{ sku: 'crate-4669_stack', qty: 2, price_cents: 333 }],
    }
    const { fetchMock } = renderModal([stack()], {
      details: { 'crate-4669_stack': detail('crate-4669_stack', 'CS20 Case', 150, 200, true) },
      preferences: { basket_templates: [template] },
    })
    const templateCard = await screen.findByTestId('basket-template')
    await user.click(within(templateCard).getByRole('button', { name: 'Load template' }))
    const row = await screen.findByTestId('bulk-list-row')
    await waitFor(() => expect(within(row).getByLabelText('Limit price')).toHaveValue('3.33'))
    expect(screen.getByTestId('template-loaded-note')).toHaveTextContent(/confirm/i)
    expect(
      fetchMock.mock.calls.filter(([url]) => String(url).endsWith('/api/market/baskets/execute')),
    ).toHaveLength(0)
  })
})
