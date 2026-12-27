import { render, screen } from '@testing-library/react'
import userEvent from '@testing-library/user-event'
import { describe, expect, it, vi } from 'vitest'

import type { MarketDepthBook } from '../../api/types'
import { MarketDepthPanel } from './MarketDepthPanel'

const book: MarketDepthBook = {
  sku: 'sticker-34_stack',
  executable: true,
  source: 'liquidity_desk',
  generation: 12,
  revision: 44,
  mid_cents: 101,
  spread_bps: 99,
  bids: [
    {
      level: 1,
      price_cents: 100,
      qty: 5,
      cumulative_qty: 5,
      order_count: 1,
      offers: [
        {
          quote_id: 'dq_bid_1',
          order_id: null,
          owner_actor_id: 'bot_tide',
          owner_label: 'Tide Liquidity',
          source: 'liquidity_desk',
          price_cents: 100,
          qty: 5,
          executable: true,
          generation: 12,
          revision: 44,
          issued_tick: 100,
          expires_tick: 105,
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
      price_cents: 102,
      qty: 4,
      cumulative_qty: 4,
      order_count: 2,
      offers: [
        {
          quote_id: 'dq_ask_1',
          order_id: null,
          owner_actor_id: 'bot_meridian',
          owner_label: 'Meridian Desk',
          source: 'liquidity_desk',
          price_cents: 102,
          qty: 3,
          executable: true,
          generation: 12,
          revision: 44,
          issued_tick: 100,
          expires_tick: 105,
          ttl_ticks: 5,
          expires_at_ms: 1_766_210_300_000,
          level: 1,
        },
        {
          quote_id: null,
          order_id: 'ord_1',
          owner_actor_id: 'p_0001',
          owner_label: 'Alice',
          source: 'order_book',
          price_cents: 102,
          qty: 1,
          executable: true,
          generation: 0,
          revision: 0,
          issued_tick: 0,
          expires_tick: 0,
          ttl_ticks: 0,
          expires_at_ms: 0,
          level: 1,
        },
      ],
    },
  ],
}

describe('MarketDepthPanel', () => {
  it('renders executable levels, owners, sources and quote metadata', () => {
    render(<MarketDepthPanel book={book} />)
    expect(screen.getByTestId('market-depth-panel')).toBeInTheDocument()
    expect(screen.getByText('Tide Liquidity')).toBeInTheDocument()
    expect(screen.getByText('Meridian Desk')).toBeInTheDocument()
    expect(screen.getByText('Alice')).toBeInTheDocument()
    expect(screen.getAllByText('liquidity_desk').length).toBeGreaterThan(0)
    expect(screen.getByText('order_book')).toBeInTheDocument()
    expect(screen.getByTestId('depth-level-bid-1')).toHaveTextContent('$1.00')
    expect(screen.getByTestId('depth-level-ask-1')).toHaveTextContent('$1.02')
    expect(screen.getAllByTestId('depth-offer')).toHaveLength(3)
  })

  it('selects aggregate level without a single-offer quote id and binds exact offer rows', async () => {
    const user = userEvent.setup()
    const onSelectOffer = vi.fn()
    render(<MarketDepthPanel book={book} onSelectOffer={onSelectOffer} />)
    // Ask level 1 aggregates Meridian Desk (3, dq_ask_1) + Alice (1, real).
    await user.click(screen.getByTestId('depth-level-ask-1'))
    expect(onSelectOffer).toHaveBeenCalledWith({
      side: 'buy',
      priceCents: 102,
      qty: 4,
      quoteId: null,
      ownerLabel: 'Meridian Desk',
      level: 1,
    })
    onSelectOffer.mockClear()
    await user.click(screen.getByRole('button', { name: /Select ask offer from Meridian Desk/ }))
    expect(onSelectOffer).toHaveBeenCalledWith({
      side: 'buy',
      priceCents: 102,
      qty: 3,
      quoteId: 'dq_ask_1',
      ownerLabel: 'Meridian Desk',
      level: 1,
    })
    onSelectOffer.mockClear()
    await user.click(screen.getByRole('button', { name: /Select ask offer from Alice/ }))
    expect(onSelectOffer).toHaveBeenCalledWith({
      side: 'buy',
      priceCents: 102,
      qty: 1,
      quoteId: null,
      ownerLabel: 'Alice',
      level: 1,
    })
  })
})
