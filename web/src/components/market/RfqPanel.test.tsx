import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { DEFAULT_MARKET_ORDER_PROFILE } from '../../lib/marketProfile'
import { RfqPanel } from './RfqPanel'
import { SorPreviewPanel } from './SorPreviewPanel'

const rfqProfile = {
  ...DEFAULT_MARKET_ORDER_PROFILE,
  rfq_enabled: true,
}

function jsonResponse(body: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => JSON.stringify(body),
  } as Response
}

function renderWithQuery(node: React.ReactNode) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(<QueryClientProvider client={client}>{node}</QueryClientProvider>)
}

const emptyRfqView = {
  enabled: true,
  requests: [],
  quotes: [],
  trades: [],
  revision: 1,
  world_time_ms: 1000,
}

describe('RfqPanel', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('is hidden when the config-gated flag is disabled', () => {
    const { container } = renderWithQuery(
      <RfqPanel sku="sku_1" profile={DEFAULT_MARKET_ORDER_PROFILE} />,
    )
    expect(container).toBeEmptyDOMElement()
  })

  it('is hidden when authentication is missing', async () => {
    vi.stubGlobal(
      'fetch',
      vi.fn(async () =>
        jsonResponse({ error: { code: 'unauthorized', message: 'Sign in first' } }, 401),
      ),
    )
    const { container } = renderWithQuery(
      <RfqPanel sku="sku_1" profile={rfqProfile} />,
    )
    await waitFor(() => expect(container).toBeEmptyDOMElement())
  })

  it('posts a request, validates fields and shows accessible errors', async () => {
    const calls: Array<{ url: string; body: unknown; headers: unknown }> = []
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        calls.push({
          url,
          body: init?.body ? JSON.parse(String(init.body)) : undefined,
          headers: init?.headers,
        })
        if (url.endsWith('/api/me')) {
          return jsonResponse({ id: 'p_1' })
        }
        if (url.endsWith('/api/market/rfq') && (!init || !init.method || init.method === 'GET')) {
          return jsonResponse(emptyRfqView)
        }
        if (url.endsWith('/api/market/rfq/requests')) {
          return jsonResponse({
            revision: 2,
            world_time_ms: 1000,
            request: {
              id: 'rfq_000001',
              sku: 'sku_1',
              side: 'buy',
              qty: 2,
              price_cents: 1000,
              status: 'open',
              requester_label: 'Alice',
              mine: true,
              quote_count: 0,
              created_at_ms: 1000,
              expires_at_ms: 2000,
            },
          })
        }
        return jsonResponse(emptyRfqView)
      }),
    )
    const user = userEvent.setup()
    renderWithQuery(<RfqPanel sku="sku_1" profile={rfqProfile} />)
    await screen.findByText('No open RFQ requests yet.')
    expect(screen.getByLabelText('RFQ quantity')).toBeInTheDocument()
    expect(screen.getByLabelText('RFQ limit price')).toBeInTheDocument()
    await user.clear(screen.getByLabelText('RFQ quantity'))
    await user.type(screen.getByLabelText('RFQ quantity'), '2')
    // Invalid price shows an accessible inline error and does not post.
    await user.type(screen.getByLabelText('RFQ limit price'), 'abc')
    await user.click(screen.getByRole('button', { name: 'Post RFQ' }))
    expect(await screen.findByRole('alert')).toHaveTextContent(
      /limit price greater than \$0\.00/i,
    )
    expect(calls.some((call) => call.url.endsWith('/api/market/rfq/requests'))).toBe(false)
    await user.clear(screen.getByLabelText('RFQ limit price'))
    await user.type(screen.getByLabelText('RFQ limit price'), '10.00')
    await user.click(screen.getByRole('button', { name: 'Post RFQ' }))
    await waitFor(() =>
      expect(
        calls.some((call) => call.url.endsWith('/api/market/rfq/requests')),
      ).toBe(true),
    )
    const createCall = calls.find((call) => call.url.endsWith('/api/market/rfq/requests'))
    expect(createCall?.body).toMatchObject({
      sku: 'sku_1',
      side: 'buy',
      qty: 2,
      price_cents: 1000,
    })
    const body = createCall?.body as { client_request_id: string }
    expect(body.client_request_id).toMatch(/^rfq-req-/)
    expect(createCall?.headers).toMatchObject({
      'X-Idempotency-Key': body.client_request_id,
    })
  })

  it('shows quote acceptance controls only for the request owner and signs quote replays', async () => {
    const calls: Array<{ url: string; body: unknown; headers: unknown }> = []
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        calls.push({
          url,
          body: init?.body ? JSON.parse(String(init.body)) : undefined,
          headers: init?.headers,
        })
        if (url.endsWith('/api/me')) {
          return jsonResponse({ id: 'p_1' })
        }
        if (url.endsWith('/api/market/rfq/requests/rfq_000002/quotes')) {
          return jsonResponse({
            revision: 3,
            world_time_ms: 1000,
            quote: {
              id: 'q_2',
              request_id: 'rfq_000002',
              sku: 'sku_1',
              side: 'sell',
              qty: 1,
              price_cents: 1100,
              status: 'open',
              provider_label: 'Alice',
              requester_label: 'Bob',
              mine: true,
              created_at_ms: 1000,
              expires_at_ms: 9999,
              escrow_cash_cents: 0,
              escrow_units: 1,
            },
          })
        }
        if (url.endsWith('/api/market/rfq/quotes/q_1/accept')) {
          return jsonResponse({
            revision: 3,
            world_time_ms: 1000,
            trade: {
              id: 'rfqt_000001',
              request_id: 'rfq_000001',
              quote_id: 'q_1',
              sku: 'sku_1',
              qty: 2,
              price_cents: 1000,
              gross_cents: 2000,
              buyer_label: 'Alice',
              seller_label: 'Bob',
              buyer_fee_cents: 0,
              seller_fee_cents: 60,
              maker_rebate_cents: 0,
              tape_id: 5,
              trade_id: 4,
              executed_at_ms: 1000,
              attribution: 'otc_tape_rfq_receipt',
            },
            fill: {
              tape_id: 5,
              trade_id: 4,
              world_time_ms: 1000,
              sku: 'sku_1',
              qty: 2,
              unit_price_cents: 1000,
              gross_cents: 2000,
              fee_cents: 60,
              buyer_id: 'p_1',
              seller_id: 'p_2',
              side: 'buy',
              order_id: '',
              maker_order_id: null,
              big_print: false,
              unlock_at_ms: 1000,
            },
          })
        }
        return jsonResponse({
          enabled: true,
          requests: [
            {
              id: 'rfq_000001',
              sku: 'sku_1',
              side: 'buy',
              qty: 2,
              price_cents: 1100,
              status: 'open',
              requester_label: 'Alice',
              mine: true,
              quote_count: 1,
              created_at_ms: 1000,
              expires_at_ms: 9999,
            },
            {
              id: 'rfq_000002',
              sku: 'sku_1',
              side: 'sell',
              qty: 1,
              price_cents: 1000,
              status: 'open',
              requester_label: 'Bob',
              mine: false,
              quote_count: 0,
              created_at_ms: 1000,
              expires_at_ms: 9999,
            },
          ],
          quotes: [
            {
              id: 'q_1',
              request_id: 'rfq_000001',
              sku: 'sku_1',
              side: 'sell',
              qty: 2,
              price_cents: 1000,
              status: 'open',
              provider_label: 'Bob',
              requester_label: 'Alice',
              mine: false,
              created_at_ms: 1000,
              expires_at_ms: 9999,
              escrow_cash_cents: 0,
              escrow_units: 2,
            },
          ],
          trades: [],
          revision: 2,
          world_time_ms: 1000,
        })
      }),
    )
    const user = userEvent.setup()
    renderWithQuery(<RfqPanel sku="sku_1" profile={rfqProfile} />)
    const accept = await screen.findByRole('button', { name: 'Accept RFQ quote q_1' })
    expect(screen.getByText(/Offer \$10\.00/)).toBeInTheDocument()
    // Provider quote submission carries client_quote_id + X-Idempotency-Key.
    await user.click(screen.getByRole('button', { name: 'Quote RFQ request rfq_000002' }))
    await user.type(screen.getByLabelText('RFQ quote price'), '11.00')
    await user.click(screen.getByRole('button', { name: 'Submit quote' }))
    await waitFor(() =>
      expect(
        calls.some((call) => call.url.endsWith('/api/market/rfq/requests/rfq_000002/quotes')),
      ).toBe(true),
    )
    const quoteCall = calls.find((call) =>
      call.url.endsWith('/api/market/rfq/requests/rfq_000002/quotes'),
    )
    const quoteBody = quoteCall?.body as { client_quote_id: string; price_cents: number; qty: number }
    expect(quoteBody).toMatchObject({ price_cents: 1100, qty: 1 })
    expect(quoteBody.client_quote_id).toMatch(/^rfq-quote-/)
    expect(quoteCall?.headers).toMatchObject({
      'X-Idempotency-Key': quoteBody.client_quote_id,
    })
    await user.click(accept)
    await waitFor(() =>
      expect(calls.some((call) => call.url.endsWith('/quotes/q_1/accept'))).toBe(true),
    )
    const acceptCall = calls.find((call) => call.url.endsWith('/quotes/q_1/accept'))
    expect(acceptCall?.headers).toMatchObject({
      'X-Idempotency-Key': expect.stringMatching(/^rfq-accept-/),
    })
  })
})

describe('SorPreviewPanel', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('previews a deterministic fee-net route', async () => {
    const calls: Array<{ url: string; body: unknown }> = []
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        calls.push({ url, body: init?.body ? JSON.parse(String(init.body)) : undefined })
        return jsonResponse({
          revision: 4,
          world_time_ms: 1000,
          preview: {
            sku: 'sku_1',
            side: 'buy',
            qty_requested: 2,
            qty_filled: 2,
            qty_unfilled: 0,
            fee_bps: 100,
            gross_cents: 2010,
            fee_cents: 20,
            net_cents: 2030,
            average_price_cents: 1005,
            average_net_price_cents: 1015,
            limit_price_cents: null,
            levels: [
              {
                price_cents: 1000,
                qty: 1,
                gross_cents: 1000,
                fee_cents: 10,
                net_cents: 1010,
                sources: ['order_book'],
                owner_labels: ['Seller One'],
                quote_ids: [],
              },
            ],
            sources: ['order_book'],
            fully_routed: true,
            ownership_excluded: false,
            derived_included: true,
          },
        })
      }),
    )
    const user = userEvent.setup()
    renderWithQuery(<SorPreviewPanel sku="sku_1" />)
    await user.clear(screen.getByLabelText('SOR quantity'))
    await user.type(screen.getByLabelText('SOR quantity'), '2')
    await user.type(screen.getByLabelText('Fee bps'), '100')
    await user.click(screen.getByRole('button', { name: 'Preview route' }))
    await waitFor(() => expect(calls.length).toBeGreaterThan(0))
    expect(calls[0]?.body).toEqual({
      sku: 'sku_1',
      side: 'buy',
      qty: 2,
      fee_bps: 100,
      limit_price_cents: null,
      include_derived: true,
    })
    expect(await screen.findByText('$20.30')).toBeInTheDocument()
    expect(screen.getByText('$0.20')).toBeInTheDocument()
    expect(screen.getByText('2/2')).toBeInTheDocument()
    expect(screen.getByText(/Seller One|order_book/)).toBeInTheDocument()
  })
})
