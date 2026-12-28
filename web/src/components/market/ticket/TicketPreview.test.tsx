import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type {
  LadderPreview,
  MarketItemSummary,
  OrderPreviewResponse,
  PlaceOrderResponse,
} from '../../../api/types'
import { DEFAULT_MARKET_ORDER_PROFILE } from '../../../lib/marketProfile'
import { ToastProvider } from '../../ui/ToastProvider'
import { OrderTicket } from './OrderTicket'
import { LadderPreviewSummary, OrderPreviewSummary, SellAvailabilityHint } from './TicketParts'

const preview: OrderPreviewResponse = {
  revision: 12,
  world_time_ms: 1_766_210_000_000,
  kind: 'limit',
  side: 'buy',
  sku: 'sku_1',
  qty: 2,
  price_cents: 1000,
  tip_qty: null,
  confirm_price_cents: 1000,
  best_price_cents: 1000,
  average_fill_price_cents: 1000,
  worst_fill_price_cents: 1000,
  slippage_bps: 0,
  immediate_fill_qty: 2,
  immediate_gross_cents: 2000,
  fee_cents: 0,
  net_proceeds_cents: 0,
  resting_qty: 0,
  resting_notional_cents: 0,
  estimated_gross_cents: 2000,
  escrow_required_cents: 2000,
  escrow_required_units: 0,
  lock_ms: 1_800_000,
  unlock_at_ms: 1_766_211_800_000,
  available_cash_cents: 100_000,
  levels: [{ price_cents: 1000, qty: 2, gross_cents: 2000 }],
  self_match_skipped: false,
}

const ladderPreview: LadderPreview = {
  side: 'sell',
  sku: 'sku_1',
  total_qty: 6,
  steps: 3,
  distribution: 'equal',
  children: [
    { index: 0, price_cents: 1000, qty: 2, gross_cents: 2000, immediate_fill_qty: 1, fee_cents: 10, escrow_required_cents: 0 },
    { index: 1, price_cents: 1100, qty: 2, gross_cents: 2200, immediate_fill_qty: 0, fee_cents: 0, escrow_required_cents: 0 },
    { index: 2, price_cents: 1200, qty: 2, gross_cents: 2400, immediate_fill_qty: 0, fee_cents: 0, escrow_required_cents: 0 },
  ],
  total_gross_cents: 6600,
  total_fee_cents: 10,
  total_escrow_required_cents: 0,
  total_escrow_required_units: 6,
}

const item: MarketItemSummary = {
  sku: 'sku_1',
  base_id: 'base_1',
  name: 'AK-47 | Test Skin',
  base_name: 'AK-47 | Test Skin',
  category: 'rifles',
  category_name: 'Rifles',
  rarity: 'rarity_rare_weapon',
  rarity_name: 'Mil-Spec Grade',
  rarity_color: '#4b69ff',
  collection: null,
  collection_name: null,
  wear: 'ft',
  wear_name: 'Field-Tested',
  edition: 'normal',
  kind: 'stackable',
  stackable: true,
  image: 'test.png',
  liquidity_tier: 'high',
  tags: [],
  provenance_class: 'none',
  provenance_eligible: false,
  min_float_micro: null,
  max_float_micro: null,
  seed_price_cents: 1000,
  reference_price_cents: 1100,
  fvm_cents: 1050,
  confidence_bps: 8000,
  last_price_cents: null,
  best_bid_cents: 950,
  best_ask_cents: 1200,
  mid_cents: 1075,
  spread_bps: 2000,
  change_24h_bps: 250,
  change_7d_bps: null,
  volume_24h_qty: 4,
  volume_24h_gross_cents: 4400,
  sparkline: [],
  discount_vs_reference_bps: null,
  demand: null,
}

function jsonResponse(body: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => JSON.stringify(body),
  } as Response
}

describe('ticket preview rendering', () => {
  it('renders order preview metrics and fill levels', () => {
    render(<OrderPreviewSummary preview={preview} />)
    expect(screen.getByText('Escrow required')).toBeInTheDocument()
    expect(screen.getAllByText('$20.00').length).toBeGreaterThan(0)
    expect(screen.getByText('Worst fill price')).toBeInTheDocument()
    expect(screen.getByText('Slippage')).toBeInTheDocument()
    expect(screen.getByText('Confirm price (IOC cap)')).toBeInTheDocument()
    expect(screen.getByText('30m')).toBeInTheDocument()
    expect(screen.getByText('Immediate fill walk')).toBeInTheDocument()
  })

  it('renders weighted-average and partial-fill indicators for depth walks', () => {
    render(
      <OrderPreviewSummary
        preview={{
          ...preview,
          kind: 'market',
          immediate_fill_qty: 1,
          qty: 2,
          weighted_average_price_cents: 1100,
          partial_fill: true,
          unfilled_qty: 1,
        }}
      />,
    )
    expect(screen.getByText('Weighted avg fill')).toBeInTheDocument()
    expect(screen.getAllByText('$11.00').length).toBeGreaterThan(0)
    expect(screen.getByText('Partial fill')).toBeInTheDocument()
    expect(screen.getByText('1 unfilled')).toBeInTheDocument()
  })

  it('does not label normal resting limit remainders as partial fills', () => {
    render(
      <OrderPreviewSummary
        preview={{
          ...preview,
          kind: 'limit',
          immediate_fill_qty: 0,
          resting_qty: 2,
          partial_fill: false,
          unfilled_qty: 0,
        }}
      />,
    )
    expect(screen.queryByText('Partial fill')).not.toBeInTheDocument()
    expect(screen.getByText('Resting qty')).toBeInTheDocument()
  })

  it('renders ladder preview totals and per-step rows', () => {
    render(<LadderPreviewSummary preview={ladderPreview} />)
    expect(screen.getByText('Estimated proceeds')).toBeInTheDocument()
    expect(screen.getByText('Total fees')).toBeInTheDocument()
    expect(screen.getByText('$65.90')).toBeInTheDocument()
    expect(screen.getAllByText('$11.00').length).toBeGreaterThan(0)
    expect(screen.getByText('Items escrowed')).toBeInTheDocument()
  })

  it('renders explicit Market lock reason/countdown in the sell availability hint', () => {
    render(
      <SellAvailabilityHint
        available={0}
        reason="Locked on Market until Sat, 20 Dec · 06:35 (42 min)"
      />,
    )
    expect(screen.getByText(/Available to sell/)).toBeInTheDocument()
    expect(
      screen.getByText('Locked on Market until Sat, 20 Dec · 06:35 (42 min)'),
    ).toBeInTheDocument()
  })
})

describe('OrderTicket preview -> submit flow', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('previews a limit order then places it and blocks duplicate submits', async () => {
    const calls: Array<{ url: string; body: unknown }> = []
    const placed: PlaceOrderResponse = {
      revision: 13,
      world_time_ms: 1_766_210_000_000,
      order: {
        id: 'ord_1',
        owner_id: 'p_1',
        sku: 'sku_1',
        side: 'buy',
        kind: 'limit',
        price_cents: 1200,
        qty: 1,
        filled_qty: 1,
        remaining_qty: 0,
        status: 'filled',
        created_at_ms: 1,
        updated_at_ms: 1,
        ladder_id: null,
        iceberg_id: null,
        escrow_cash_cents: 0,
        escrow_units: 0,
        filled_notional_cents: 1200,
        average_fill_price_cents: 1200,
      },
      iceberg: null,
      trades: [],
    }
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        const body = init?.body ? JSON.parse(String(init.body)) : undefined
        calls.push({ url, body })
        if (url.endsWith('/api/market/orders/preview')) {
          return jsonResponse({ ...preview, qty: 1, escrow_required_cents: 1200, price_cents: 1200 })
        }
        if (url.endsWith('/api/market/orders')) {
          return jsonResponse(placed)
        }
        return jsonResponse({ error: { code: 'not_found', message: 'unexpected' } }, 404)
      }),
    )

    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    const user = userEvent.setup()
    render(
      <QueryClientProvider client={queryClient}>
        <ToastProvider>
          <OrderTicket item={item} bestBidCents={950} bestAskCents={1200} lastCents={null} />
        </ToastProvider>
      </QueryClientProvider>,
    )

    const previewButton = screen.getByRole('button', { name: 'Preview' })
    const placeButton = screen.getByRole('button', { name: 'Place bid' })
    expect(placeButton).toBeDisabled()

    await user.click(previewButton)

    await waitFor(() => {
      expect(calls.some((call) => call.url.endsWith('/market/orders/preview'))).toBe(true)
    })
    expect(calls[0]?.body).toMatchObject({
      kind: 'limit',
      side: 'buy',
      sku: 'sku_1',
      price_cents: 1200,
      qty: 1,
    })
    await screen.findByText('Escrow required')
    expect(screen.getByText('Confirm price (IOC cap)')).toBeInTheDocument()
    expect(screen.getByText('Worst fill price')).toBeInTheDocument()

    await waitFor(() => expect(placeButton).toBeEnabled())
    fireEvent.click(placeButton)
    fireEvent.click(placeButton)

    await waitFor(() => expect(calls.some((call) => call.url.endsWith('/market/orders'))).toBe(true))
    expect(calls.filter((call) => call.url.endsWith('/market/orders'))).toHaveLength(1)
    expect(calls.find((call) => call.url.endsWith('/market/orders'))?.body).toMatchObject({
      kind: 'limit',
      side: 'buy',
      sku: 'sku_1',
      qty: 1,
    })
    expect(await screen.findByText(/Order accepted/)).toBeInTheDocument()
  })

  it('prefills aggregate level or exact offer payloads matching the displayed depth selection', async () => {
    const calls: Array<{ url: string; body: unknown }> = []
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        calls.push({ url, body: init?.body ? JSON.parse(String(init.body)) : undefined })
        return jsonResponse({ ...preview, kind: 'limit', side: 'buy' })
      }),
    )
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    const user = userEvent.setup()
    const view = (
      <QueryClientProvider client={queryClient}>
        <ToastProvider>
          <OrderTicket
            item={item}
            bestBidCents={950}
            bestAskCents={1200}
            lastCents={null}
            prefill={{
              side: 'buy',
              priceCents: 102,
              qty: 4,
              quoteId: null,
              ownerLabel: 'Meridian Desk',
              level: 1,
              nonce: 1,
            }}
          />
        </ToastProvider>
      </QueryClientProvider>
    )
    const { unmount } = render(view)
    expect(screen.getByLabelText('Limit price')).toHaveValue('1.02')
    expect(screen.getByLabelText('Quantity (exact)')).toHaveValue('4')
    await user.click(screen.getByRole('button', { name: 'Preview' }))
    await waitFor(() => expect(calls.length).toBeGreaterThan(0))
    expect(calls[0]?.body).toMatchObject({
      kind: 'limit',
      side: 'buy',
      price_cents: 102,
      qty: 4,
      quote_id: null,
    })
    unmount()
  })

  it('clamps a deep-linked advanced ticket mode when the profile disables advanced orders', () => {
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    render(
      <QueryClientProvider client={queryClient}>
        <ToastProvider>
          <OrderTicket
            item={item}
            bestBidCents={950}
            bestAskCents={1200}
            lastCents={null}
            initialMode="advanced"
          />
        </ToastProvider>
      </QueryClientProvider>,
    )
    expect(screen.getByLabelText('Limit price')).toBeInTheDocument()
    expect(screen.queryByLabelText('Advanced order type')).not.toBeInTheDocument()
  })

  it('opens the advanced ticket tab for an enabled profile deep link', () => {
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    render(
      <QueryClientProvider client={queryClient}>
        <ToastProvider>
          <OrderTicket
            item={{
              ...item,
              order_profile: {
                ...DEFAULT_MARKET_ORDER_PROFILE,
                advanced_orders_enabled: true,
                stop_orders_enabled: true,
              },
            }}
            bestBidCents={950}
            bestAskCents={1200}
            lastCents={null}
            initialMode="advanced"
          />
        </ToastProvider>
      </QueryClientProvider>,
    )
    expect(screen.getByLabelText('Advanced order type')).toBeInTheDocument()
  })

  it('shows a stale quote conflict and resets the preview so the user can revalidate', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        jsonResponse(
          {
            error: {
              code: 'market_quote_stale',
              message: 'market quote `dq_1` is stale: generation_mismatch',
              quote_id: 'dq_1',
              reason: 'generation_mismatch',
            },
          },
          409,
        ),
      ),
    )
    const queryClient = new QueryClient({
      defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
    })
    const user = userEvent.setup()
    render(
      <QueryClientProvider client={queryClient}>
        <ToastProvider>
          <OrderTicket item={item} bestBidCents={950} bestAskCents={1200} lastCents={null} />
        </ToastProvider>
      </QueryClientProvider>,
    )
    await user.click(screen.getByRole('button', { name: 'Preview' }))
    expect((await screen.findAllByText(/market quote `dq_1` is stale/)).length).toBeGreaterThan(0)
    expect(screen.getByRole('button', { name: 'Preview' })).toBeEnabled()
    expect(screen.getByRole('button', { name: 'Place bid' })).toBeDisabled()
  })
})
