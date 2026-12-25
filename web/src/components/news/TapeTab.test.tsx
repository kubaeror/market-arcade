import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { beforeEach, describe, expect, it, vi } from 'vitest'

import type { TapeEntry } from '../../api/types'

const hoisted = vi.hoisted(() => ({
  tape: vi.fn(),
  useMe: vi.fn(),
  useWorldStatus: vi.fn(),
  useMarketItems: vi.fn(),
  useSkuLookup: vi.fn(),
  useActorDirectory: vi.fn(),
}))

vi.mock('../../api/endpoints', () => ({
  marketApi: {
    tape: hoisted.tape,
  },
}))

vi.mock('../../hooks/queries', () => ({
  useMe: hoisted.useMe,
  useWorldStatus: hoisted.useWorldStatus,
  useMarketItems: hoisted.useMarketItems,
}))

vi.mock('../../hooks/useSkuLookup', () => ({
  useSkuLookup: hoisted.useSkuLookup,
}))

vi.mock('../../hooks/useActorDirectory', () => ({
  useActorDirectory: hoisted.useActorDirectory,
}))

import { TapeTab } from './TapeTab'

const entries: TapeEntry[] = [
  {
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
    related_ids: ['promo_3'],
    big_print: true,
  },
  {
    id: 2,
    world_time_ms: 1_699_999_000_000,
    sku: 'sticker-35_stack',
    qty: 1,
    unit_price_cents: 900,
    gross_cents: 900,
    venue: 'market',
    buyer_id: 'p_2',
    seller_id: 'p_1',
    side: 'sell',
    related_ids: [],
    big_print: false,
  },
]

describe('TapeTab public print tags', () => {
  beforeEach(() => {
    hoisted.tape.mockResolvedValue({
      items: entries,
      total: entries.length,
      next_cursor: null,
      revision: 1,
      world_time_ms: 1_700_000_000_000,
    })
    hoisted.useMe.mockReturnValue({ data: { id: 'p_1' } })
    hoisted.useWorldStatus.mockReturnValue({ data: { world_time_ms: 1_700_000_000_000 } })
    hoisted.useMarketItems.mockReturnValue({ data: { items: [] } })
    hoisted.useSkuLookup.mockReturnValue(
      new Map([
        ['sticker-34_stack', { name: 'Sticker | Banana', image: 'sticker-34.png' }],
        ['sticker-35_stack', { name: 'Sticker | Apple', image: 'sticker-35.png' }],
      ]),
    )
    hoisted.useActorDirectory.mockReturnValue({ label: (id: string) => id })
  })

  it('adds side and promo badges without breaking tape columns', async () => {
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <TapeTab />
        </MemoryRouter>
      </QueryClientProvider>,
    )
    expect(await screen.findByText('Sticker | Banana')).toBeInTheDocument()
    expect(screen.getByText('Sticker | Apple')).toBeInTheDocument()
    expect(screen.getAllByTestId('print-side-badge').map((node) => node.textContent)).toEqual([
      'BUY',
      'SELL',
    ])
    expect(screen.getAllByTestId('print-promo-badge')).toHaveLength(1)
    expect(screen.getByText('BIG PRINT')).toBeInTheDocument()
    expect(screen.getByRole('columnheader', { name: 'Qty' })).toBeInTheDocument()
  })
})
