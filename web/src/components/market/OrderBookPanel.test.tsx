import { render, screen } from '@testing-library/react'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { OrderBookResponse } from '../../api/types'
import { OrderBookPanel } from './OrderBookPanel'

const { mockUseMarketBook } = vi.hoisted(() => ({ mockUseMarketBook: vi.fn() }))

vi.mock('../../hooks/queries', () => ({
  useMarketBook: (sku: string) => mockUseMarketBook(sku),
}))

const indicativeBook: NonNullable<OrderBookResponse['indicative_book']> = {
  sku: 'sticker-34_stack',
  executable: false,
  source: 'indicative_market_maker',
  mid_cents: 25,
  spread_bps: 80,
  confidence: 'heuristic',
  liquidity_tier: 'high',
  supply_tier: null,
  levels: [
    { side: 'bid', level: 1, price_cents: 24, qty: 14 },
    { side: 'ask', level: 1, price_cents: 26, qty: 14 },
  ],
}

function book(overrides: Partial<OrderBookResponse> = {}): OrderBookResponse {
  return {
    sku: 'sticker-34_stack',
    bids: [{ price_cents: 24, qty: 7, order_count: 1, cumulative_qty: 7, own_qty: 0, market_maker_qty: 7, market_maker_order_count: 1 }],
    asks: [{ price_cents: 26, qty: 7, order_count: 1, cumulative_qty: 7, own_qty: 0, market_maker_qty: 7, market_maker_order_count: 1 }],
    best_bid_cents: 24,
    best_ask_cents: 26,
    mid_cents: 25,
    spread_bps: 800,
    last_price_cents: 25,
    reference_price_cents: 25,
    fvm_cents: 25,
    own_orders: [],
    indicative_book: indicativeBook,
    revision: 4,
    world_time_ms: 1_766_210_000_000,
    ...overrides,
  }
}

function mockQuery(data: OrderBookResponse) {
  mockUseMarketBook.mockReturnValue({
    data,
    isLoading: false,
    isError: false,
    error: null,
    refetch: vi.fn(),
  })
}

describe('OrderBookPanel backed Market Maker badges', () => {
  beforeEach(() => {
    mockUseMarketBook.mockReset()
  })

  it('marks MM levels, shows the MM quotes badge and clarifies backed orders in the indicative panel', () => {
    mockQuery(book())
    render(<OrderBookPanel sku="sticker-34_stack" />)
    expect(screen.getByText('MM quotes')).toBeInTheDocument()
    const mmBadges = screen.getAllByTitle(/Backed Market Maker venue liquidity on this level/)
    expect(mmBadges).toHaveLength(2)
    expect(mmBadges[0]).toHaveTextContent('MM')
    expect(screen.getByTestId('indicative-backed-note')).toHaveTextContent(
      /Backed executable MM orders are resting in the real order book/,
    )
    expect(
      screen.getByText(/Display only — not executable\. These synthetic levels are not resting orders/),
    ).toBeInTheDocument()
  })

  it('keeps player orders display unaffected and omits MM hints when no owned MM liquidity is present', () => {
    mockQuery(
      book({
        bids: [{ price_cents: 24, qty: 2, order_count: 1, cumulative_qty: 2, own_qty: 2, market_maker_qty: 0, market_maker_order_count: 0 }],
        asks: [{ price_cents: 26, qty: 1, order_count: 1, cumulative_qty: 1, own_qty: 0, market_maker_qty: 0, market_maker_order_count: 0 }],
        own_orders: [
          {
            id: 'ord_1',
            owner_id: 'p_0001',
            sku: 'sticker-34_stack',
            side: 'buy',
            kind: 'limit',
            price_cents: 24,
            qty: 2,
            filled_qty: 0,
            remaining_qty: 2,
            status: 'open',
            created_at_ms: 1,
            updated_at_ms: 1,
            ladder_id: null,
            iceberg_id: null,
            escrow_cash_cents: 48,
            escrow_units: 0,
            filled_notional_cents: 0,
            average_fill_price_cents: null,
            owner_kind: 'profile',
            is_market_maker: false,
          },
        ],
      }),
    )
    render(<OrderBookPanel sku="sticker-34_stack" />)
    expect(screen.queryByText('MM quotes')).not.toBeInTheDocument()
    expect(screen.queryAllByTitle(/Backed Market Maker venue liquidity/)).toHaveLength(0)
    expect(screen.queryByTestId('indicative-backed-note')).not.toBeInTheDocument()
    expect(screen.getByText('1 own order(s)')).toBeInTheDocument()
    expect(screen.getByText('Your resting orders')).toBeInTheDocument()
  })
})
