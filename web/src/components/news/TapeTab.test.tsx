import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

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

const newEntry: TapeEntry = {
  id: 3,
  world_time_ms: 1_700_001_000_000,
  sku: 'crate-4669_stack',
  qty: 1,
  unit_price_cents: 500,
  gross_cents: 500,
  venue: 'market',
  buyer_id: 'p_2',
  seller_id: 'p_1',
  side: 'sell',
  related_ids: [],
  big_print: false,
}

function renderTape() {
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
  return client
}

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
        ['crate-4669_stack', { name: 'CS20 Case', image: 'case.png' }],
      ]),
    )
    hoisted.useActorDirectory.mockReturnValue({ label: (id: string) => id })
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      configurable: true,
      value: vi.fn((query: string) => ({
        matches: false,
        media: query,
        onchange: null,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
        addListener: vi.fn(),
        removeListener: vi.fn(),
        dispatchEvent: vi.fn(),
      })),
    })
  })

  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('adds side and promo badges without breaking tape columns', async () => {
    renderTape()
    expect(await screen.findByText('Sticker | Banana')).toBeInTheDocument()
    expect(screen.getByText('Sticker | Apple')).toBeInTheDocument()
    expect(screen.queryByText('Sticker #34')).not.toBeInTheDocument()
    expect(screen.getAllByTestId('print-side-badge').map((node) => node.textContent)).toEqual([
      'BUY',
      'SELL',
    ])
    expect(screen.getAllByTestId('print-promo-badge')).toHaveLength(1)
    expect(screen.getByText('BIG PRINT')).toBeInTheDocument()
    expect(screen.getByRole('columnheader', { name: 'Qty' })).toBeInTheDocument()
    expect(screen.getByRole('switch', { name: 'Follow live auto-scroll' })).toHaveAttribute(
      'aria-checked',
      'true',
    )
  })

  it('prepends new prints and auto-scrolls to the top while follow is enabled', async () => {
    const scrollTo = vi.fn()
    Object.defineProperty(Element.prototype, 'scrollTo', {
      writable: true,
      configurable: true,
      value: scrollTo,
    })
    renderTape()
    expect(await screen.findByText('Sticker | Banana')).toBeInTheDocument()
    hoisted.tape.mockResolvedValue({
      items: [newEntry, ...entries],
      total: entries.length + 1,
      next_cursor: null,
      revision: 2,
      world_time_ms: 1_700_001_000_000,
    })
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }))
    expect(await screen.findByText('CS20 Case')).toBeInTheDocument()
    await waitFor(() =>
      expect(scrollTo).toHaveBeenCalledWith({ top: 0, behavior: 'smooth' }),
    )
    expect(screen.getByRole('switch', { name: 'Follow live auto-scroll' })).toHaveAttribute(
      'aria-checked',
      'true',
    )
  })

  it('pauses follow, does not scroll and shows a new-print control when follow is off', async () => {
    const scrollTo = vi.fn()
    Object.defineProperty(Element.prototype, 'scrollTo', {
      writable: true,
      configurable: true,
      value: scrollTo,
    })
    renderTape()
    expect(await screen.findByText('Sticker | Banana')).toBeInTheDocument()
    const toggle = screen.getByRole('switch', { name: 'Follow live auto-scroll' })
    fireEvent.click(toggle)
    expect(toggle).toHaveAttribute('aria-checked', 'false')
    expect(screen.getByRole('status')).toHaveTextContent('Auto-scroll paused')
    hoisted.tape.mockResolvedValue({
      items: [newEntry, ...entries],
      total: entries.length + 1,
      next_cursor: null,
      revision: 2,
      world_time_ms: 1_700_001_000_000,
    })
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }))
    expect(await screen.findByText('CS20 Case')).toBeInTheDocument()
    expect(scrollTo).not.toHaveBeenCalled()
    const resume = await screen.findByRole('button', { name: /1 new print · Follow live/ })
    fireEvent.click(resume)
    expect(toggle).toHaveAttribute('aria-checked', 'true')
    expect(scrollTo).toHaveBeenCalledWith({ top: 0, behavior: 'smooth' })
  })

  it('pauses automatically when the user scrolls up and resumes via the control', async () => {
    renderTape()
    expect(await screen.findByText('Sticker | Banana')).toBeInTheDocument()
    const list = screen.getByTestId('tape-list')
    list.scrollTop = 240
    fireEvent.scroll(list)
    const toggle = screen.getByRole('switch', { name: 'Follow live auto-scroll' })
    expect(toggle).toHaveAttribute('aria-checked', 'false')
    expect(screen.getByRole('status')).toHaveTextContent('Auto-scroll paused')
    fireEvent.click(toggle)
    expect(toggle).toHaveAttribute('aria-checked', 'true')
  })

  it('does not auto-scroll on new prints when prefers-reduced-motion is set', async () => {
    const scrollTo = vi.fn()
    Object.defineProperty(Element.prototype, 'scrollTo', {
      writable: true,
      configurable: true,
      value: scrollTo,
    })
    Object.defineProperty(window, 'matchMedia', {
      writable: true,
      configurable: true,
      value: vi.fn((query: string) => ({
        matches: query.includes('prefers-reduced-motion'),
        media: query,
        onchange: null,
        addEventListener: vi.fn(),
        removeEventListener: vi.fn(),
        addListener: vi.fn(),
        removeListener: vi.fn(),
        dispatchEvent: vi.fn(),
      })),
    })
    renderTape()
    expect(await screen.findByText('Sticker | Banana')).toBeInTheDocument()
    hoisted.tape.mockResolvedValue({
      items: [newEntry, ...entries],
      total: entries.length + 1,
      next_cursor: null,
      revision: 2,
      world_time_ms: 1_700_001_000_000,
    })
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }))
    expect(await screen.findByText('CS20 Case')).toBeInTheDocument()
    expect(scrollTo).not.toHaveBeenCalled()
    expect(screen.getByRole('switch', { name: 'Follow live auto-scroll' })).toHaveAttribute(
      'aria-checked',
      'true',
    )
    expect(await screen.findByRole('button', { name: /1 new print · Follow live/ })).toBeInTheDocument()
  })

  it('keeps cursor pagination and loads the next page', async () => {
    hoisted.tape.mockImplementation(async (params: { before_id?: number }) => {
      if (params.before_id === 2) {
        return {
          items: [
            {
              ...entries[1],
              id: 4,
              world_time_ms: 1_699_998_000_000,
              sku: 'crate-4669_stack',
            },
          ],
          total: 3,
          next_cursor: null,
          revision: 1,
          world_time_ms: 1_700_000_000_000,
        }
      }
      return {
        items: entries,
        total: 3,
        next_cursor: 2,
        revision: 1,
        world_time_ms: 1_700_000_000_000,
      }
    })
    renderTape()
    expect(await screen.findByText('Sticker | Banana')).toBeInTheDocument()
    fireEvent.click(screen.getByRole('button', { name: 'Load more prints' }))
    expect(await screen.findByText('CS20 Case')).toBeInTheDocument()
    expect(hoisted.tape).toHaveBeenCalledWith(
      expect.objectContaining({ before_id: 2, limit: 50 }),
    )
  })
})
