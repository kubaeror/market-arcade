import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen, waitFor } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { afterEach, describe, expect, it, vi } from 'vitest'

import { DEFAULT_MARKET_ORDER_PROFILE } from '../../../lib/marketProfile'
import { ToastProvider } from '../../ui/ToastProvider'
import { AdvancedTicket } from './AdvancedTicket'
import type { OwnedInventoryState } from './useOwnedInventory'

const profile = {
  ...DEFAULT_MARKET_ORDER_PROFILE,
  advanced_orders_enabled: true,
  stop_orders_enabled: true,
  trailing_stop_enabled: true,
  pegged_orders_enabled: true,
  taker_fee_bps: 300,
  maker_fee_bps: 100,
  maker_rebate_bps: 50,
  latency_ticks: 1,
  trade_hold_profile: 'realism_7d',
  trade_hold_ms: 604_800_000,
}

const owned: OwnedInventoryState = {
  instances: [],
  availableStack: 10,
  stackBlockedReason: null,
  stackItems: [],
  isLoading: false,
  isError: false,
  error: null,
  refetch: () => {},
}

function jsonResponse(body: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => JSON.stringify(body),
  } as Response
}

function renderTicket() {
  const queryClient = new QueryClient({
    defaultOptions: { queries: { retry: false }, mutations: { retry: false } },
  })
  return render(
    <QueryClientProvider client={queryClient}>
      <ToastProvider>
        <AdvancedTicket
          sku="sku_1"
          side="buy"
          stackable
          bestBidCents={950}
          bestAskCents={1200}
          referenceCents={1100}
          lastCents={1150}
          owned={owned}
          selectedIds={[]}
          onSelectedIdsChange={() => {}}
          profile={profile}
        />
      </ToastProvider>
    </QueryClientProvider>,
  )
}

describe('AdvancedTicket', () => {
  afterEach(() => {
    vi.unstubAllGlobals()
  })

  it('exposes accessible controls and validates trigger fields before preview', async () => {
    renderTicket()
    expect(screen.getByLabelText('Advanced order type')).toHaveValue('stop')
    expect(screen.getByLabelText('Trigger price')).toBeInTheDocument()
    expect(screen.getByLabelText('Trigger source')).toBeInTheDocument()
    expect(screen.getByText(/30-minute|7-day/)).toBeInTheDocument()
    const previewButton = screen.getByRole('button', { name: 'Preview' })
    expect(previewButton).toBeDisabled()
    // Empty trigger shows inline alert.
    expect(screen.getByRole('alert')).toHaveTextContent(/trigger price/i)
  })

  it('previews and submits stop-limit requests with trigger metadata', async () => {
    const calls: Array<{ url: string; body: unknown }> = []
    vi.stubGlobal(
      'fetch',
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input)
        const body = init?.body ? JSON.parse(String(init.body)) : undefined
        calls.push({ url, body })
        if (url.endsWith('/api/market/orders/preview')) {
          return jsonResponse({
            revision: 5,
            world_time_ms: 1000,
            kind: 'stop_limit',
            side: 'buy',
            sku: 'sku_1',
            qty: 2,
            price_cents: 1200,
            tip_qty: null,
            confirm_price_cents: 1200,
            best_price_cents: null,
            average_fill_price_cents: null,
            worst_fill_price_cents: null,
            slippage_bps: 0,
            immediate_fill_qty: 0,
            immediate_gross_cents: 0,
            fee_cents: 0,
            net_proceeds_cents: 0,
            resting_qty: 2,
            resting_notional_cents: 2400,
            estimated_gross_cents: 2400,
            escrow_required_cents: 2400,
            escrow_required_units: 0,
            lock_ms: 1_800_000,
            unlock_at_ms: null,
            available_cash_cents: 50000,
            levels: [],
            self_match_skipped: false,
            trigger_price_cents: 1100,
            trigger_reference: 'last',
            latency_ticks: 1,
            trade_hold_profile: 'realism_7d',
            trade_hold_ms: 604_800_000,
            taker_fee_bps: 300,
            maker_fee_bps: 100,
            maker_rebate_bps: 50,
          })
        }
        if (url.endsWith('/api/market/orders')) {
          return jsonResponse({
            revision: 6,
            world_time_ms: 1000,
            order: {
              id: 'ord_1',
              owner_id: 'p_1',
              sku: 'sku_1',
              side: 'buy',
              kind: 'stop_limit',
              price_cents: 1200,
              qty: 2,
              filled_qty: 0,
              remaining_qty: 2,
              status: 'open',
              created_at_ms: 1000,
              updated_at_ms: 1000,
              ladder_id: null,
              iceberg_id: null,
              escrow_cash_cents: 2400,
              escrow_units: 0,
              filled_notional_cents: 0,
              average_fill_price_cents: null,
            },
            iceberg: null,
            trades: [],
          })
        }
        return jsonResponse({ error: { code: 'not_found', message: 'unexpected' } }, 404)
      }),
    )
    const user = userEvent.setup()
    renderTicket()
    await user.selectOptions(screen.getByLabelText('Advanced order type'), 'stop_limit')
    await user.type(screen.getByLabelText('Limit price'), '12.00')
    await user.type(screen.getByLabelText('Trigger price'), '11.00')
    await user.selectOptions(screen.getByLabelText('Trigger source'), 'last')
    await user.clear(screen.getByLabelText('Quantity (exact)'))
    await user.type(screen.getByLabelText('Quantity (exact)'), '2')
    await user.click(screen.getByRole('button', { name: 'Preview' }))
    await waitFor(() =>
      expect(calls.some((call) => call.url.endsWith('/market/orders/preview'))).toBe(true),
    )
    expect(calls.find((call) => call.url.endsWith('/market/orders/preview'))?.body).toMatchObject({
      kind: 'stop_limit',
      side: 'buy',
      sku: 'sku_1',
      price_cents: 1200,
      trigger_price_cents: 1100,
      trigger_on: 'last',
      qty: 2,
    })
    await screen.findAllByText('Trigger price')
    expect(screen.getAllByText('Trigger source').length).toBeGreaterThan(0)
    expect(screen.getByText('Submission latency')).toBeInTheDocument()
    expect(screen.getByText('Hold profile')).toBeInTheDocument()
    await waitFor(() =>
      expect(screen.getByRole('button', { name: 'Place advanced order' })).toBeEnabled(),
    )
    await user.click(screen.getByRole('button', { name: 'Place advanced order' }))
    await waitFor(() =>
      expect(calls.some((call) => call.url.endsWith('/market/orders'))).toBe(true),
    )
    expect(await screen.findByText(/Order accepted/)).toBeInTheDocument()
  })

  it('validates pegged offset against configured bounds', async () => {
    renderTicket()
    const user = userEvent.setup()
    await user.selectOptions(screen.getByLabelText('Advanced order type'), 'pegged')
    const offset = screen.getByLabelText('Peg offset (bps)')
    await user.clear(offset)
    await user.type(offset, '999')
    expect(screen.getByRole('alert')).toHaveTextContent(/±500 bps/)
    expect(screen.getByRole('button', { name: 'Preview' })).toBeDisabled()
  })
})
