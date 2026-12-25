import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { describe, expect, it } from 'vitest'

import type { TapeEntry } from '../../api/types'
import { RecentTradesPanel } from '../market/RecentTradesPanel'
import { VaultRecentTradesPanel } from '../vault/VaultRecentTradesPanel'
import { PrintTags } from './PrintTags'
import {
  PROMO_PRINT_TITLE,
  printIsPromo,
  printSideTag,
} from '../../lib/prints'

const baseTape: TapeEntry = {
  id: 1,
  world_time_ms: 1_700_000_000_000,
  sku: 'sticker-34_stack',
  qty: 2,
  unit_price_cents: 1_200,
  gross_cents: 2_400,
  venue: 'vault_retail',
  buyer_id: 'p_1',
  seller_id: 'house',
  side: 'buy',
  related_ids: [],
  big_print: false,
}

describe('print helpers', () => {
  it('maps buy/sell to badges and keeps an unknown side neutral', () => {
    expect(printSideTag('buy')).toEqual({ label: 'BUY', tone: 'profit' })
    expect(printSideTag('sell')).toEqual({ label: 'SELL', tone: 'loss' })
    expect(printSideTag('trade')).toEqual({ label: 'TRADE', tone: 'neutral' })
    expect(printSideTag(null)).toEqual({ label: 'TRADE', tone: 'neutral' })
  })

  it('detects promo references by related id prefix', () => {
    expect(printIsPromo(['order_1', 'promo_7'])).toBe(true)
    expect(printIsPromo(['order_1', 'event_2'])).toBe(false)
    expect(printIsPromo(undefined)).toBe(false)
  })
})

describe('PrintTags', () => {
  it('renders side and promo badges with an explanatory promo title', () => {
    render(<PrintTags side="sell" relatedIds={['promo_42']} />)
    expect(screen.getByTestId('print-side-badge')).toHaveTextContent('SELL')
    expect(screen.getByTestId('print-promo-badge')).toHaveTextContent('PROMO')
    expect(screen.getByTestId('print-promo-badge')).toHaveAttribute(
      'title',
      PROMO_PRINT_TITLE,
    )
  })

  it('uses a neutral label without a promo badge when references are absent', () => {
    render(<PrintTags side="trade" relatedIds={['order_1']} />)
    expect(screen.getByTestId('print-side-badge')).toHaveTextContent('TRADE')
    expect(screen.queryByTestId('print-promo-badge')).not.toBeInTheDocument()
  })
})

describe('public print surfaces', () => {
  it('shows side and promo badges on market recent trades alongside the venue', () => {
    render(
      <MemoryRouter>
        <RecentTradesPanel
          sku={baseTape.sku}
          trades={[{ ...baseTape, side: 'buy', related_ids: ['promo_1'] }]}
        />
      </MemoryRouter>,
    )
    expect(screen.getByTestId('print-side-badge')).toHaveTextContent('BUY')
    expect(screen.getByTestId('print-promo-badge')).toBeInTheDocument()
  })

  it('shows side and promo badges on vault recent trades alongside the venue', () => {
    render(
      <MemoryRouter>
        <VaultRecentTradesPanel
          trades={[{ ...baseTape, side: 'sell', related_ids: ['promo_2'] }]}
        />
      </MemoryRouter>,
    )
    expect(screen.getByTestId('print-side-badge')).toHaveTextContent('SELL')
    expect(screen.getByTestId('print-promo-badge')).toBeInTheDocument()
  })
})
