import { act, fireEvent, render, screen } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type { TapeEntry, WorldStatusResponse } from '../../api/types'

const hoisted = vi.hoisted(() => ({
  tapeItems: [] as TapeEntry[],
  promoItems: [] as Array<Record<string, unknown>>,
  lookupNames: {} as Record<string, string>,
  lookupCalls: [] as string[][],
}))

vi.mock('../../hooks/queries', () => ({
  useMarketTape: () => ({ data: { items: hoisted.tapeItems } }),
  useTickerMovers: () => ({ data: { items: [] } }),
  useCalendar: () => ({ data: { known_events: [], active_events: [] } }),
}))

vi.mock('../../hooks/vaultQueries', () => ({
  useVaultPromos: () => ({ data: { items: hoisted.promoItems } }),
}))

vi.mock('../../hooks/useSkuLookup', () => ({
  useSkuLookup: (skus: string[]) => {
    hoisted.lookupCalls.push([...skus])
    const map = new Map<string, { sku: string; name: string }>()
    for (const sku of skus) {
      const name = hoisted.lookupNames[sku]
      if (name) {
        map.set(sku, { sku, name })
      }
    }
    return map
  },
}))

import { TickerStrip } from './TickerStrip'

const status = {
  index_summary: {
    index_value_micros: 1_000_000_000,
    change_24h_bps: 120,
    change_7d_bps: 0,
    breadth_bps: 0,
    volume_gross_cents: 0,
    regime: 'calm',
  },
  regime: 'calm',
  active_events: [],
  macro_state: { active_macro_ids: [] },
  catchup_progress: null,
  campaign_summary: undefined,
  active_booms: [],
  active_boom_kinds: [],
} as unknown as WorldStatusResponse

function printEntry(id: number, sku: string, side: TapeEntry['side'] = 'buy'): TapeEntry {
  return {
    id,
    world_time_ms: 1_000 + id,
    sku,
    qty: 1,
    unit_price_cents: 1_200 + id,
    gross_cents: 1_200 + id,
    venue: 'vault_retail',
    buyer_id: 'p_1',
    seller_id: 'house',
    side,
    big_print: id === 1,
    related_ids: id === 2 ? ['promo_1'] : [],
  }
}

const originalMatchMedia = window.matchMedia

function setReactiveReducedMotion(initial: boolean) {
  let reduced = initial
  const listeners = new Set<() => void>()
  window.matchMedia = vi.fn().mockImplementation((query: string) => ({
    get matches() {
      return query.includes('prefers-reduced-motion') ? reduced : false
    },
    media: query,
    onchange: null,
    addEventListener: (_event: string, listener: () => void) => {
      if (query.includes('prefers-reduced-motion')) {
        listeners.add(listener)
      }
    },
    removeEventListener: (_event: string, listener: () => void) => {
      if (query.includes('prefers-reduced-motion')) {
        listeners.delete(listener)
      }
    },
    addListener: vi.fn(),
    removeListener: vi.fn(),
    dispatchEvent: vi.fn(),
  })) as unknown as typeof window.matchMedia
  return {
    set(next: boolean) {
      reduced = next
      for (const listener of listeners) {
        listener()
      }
    },
  }
}

function setReducedMotion(matches: boolean) {
  window.matchMedia = vi.fn().mockImplementation((query: string) => ({
    matches: query.includes('prefers-reduced-motion') ? matches : false,
    media: query,
    onchange: null,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    addListener: vi.fn(),
    removeListener: vi.fn(),
    dispatchEvent: vi.fn(),
  })) as unknown as typeof window.matchMedia
}

describe('TickerStrip', () => {
  beforeEach(() => {
    vi.useRealTimers()
    setReducedMotion(false)
    hoisted.tapeItems = [
      printEntry(1, 'sticker-1_stack', 'buy'),
      printEntry(2, 'sticker-2_stack', 'sell'),
      printEntry(3, 'sticker-3_stack', 'buy'),
      printEntry(4, 'sticker-4_stack', 'sell'),
    ]
    hoisted.promoItems = []
    hoisted.lookupNames = {
      'sticker-1_stack': 'Sticker | One',
      'sticker-2_stack': 'Sticker | Two',
      'sticker-3_stack': 'Sticker | Three',
      'sticker-4_stack': 'Sticker | Four',
      'sticker-5_stack': 'Sticker | Five Promo',
    }
    hoisted.lookupCalls = []
  })

  afterEach(() => {
    vi.useRealTimers()
    vi.restoreAllMocks()
    window.matchMedia = originalMatchMedia
  })

  it('resolves all fetched tape SKUs and the active promo SKU through useSkuLookup', () => {
    hoisted.promoItems = [
      {
        id: 'promo_9',
        kind: 'flash',
        sku: 'sticker-5_stack',
        discount_bps: 2_500,
        qty_limit: 10,
        qty_sold: 0,
        remaining_qty: 10,
        start_at_ms: 0,
        end_at_ms: 9_000,
        active: true,
      },
    ]
    render(
      <MemoryRouter>
        <TickerStrip status={status} worldTime={1_000} />
      </MemoryRouter>,
    )
    expect(hoisted.lookupCalls[0]).toEqual([
      'sticker-1_stack',
      'sticker-2_stack',
      'sticker-3_stack',
      'sticker-4_stack',
      'sticker-5_stack',
    ])
    expect(screen.getByText('Sticker | One')).toBeInTheDocument()
    expect(screen.getByText('Sticker | Two')).toBeInTheDocument()
    expect(screen.getByText('BIG')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: /Tape/ })).toHaveAttribute(
      'href',
      '/news?tab=tape',
    )
    expect(screen.getByText('Sticker | Five Promo')).toBeInTheDocument()
    expect(screen.getByRole('link', { name: /Promo/ })).toHaveAttribute(
      'href',
      '/vault/sticker-5_stack',
    )
  })

  it('rotates through fetched prints every 5s and cleans up the interval', () => {
    vi.useFakeTimers()
    const setIntervalSpy = vi.spyOn(window, 'setInterval')
    const clearIntervalSpy = vi.spyOn(window, 'clearInterval')
    const { unmount } = render(
      <MemoryRouter>
        <TickerStrip status={status} worldTime={1_000} />
      </MemoryRouter>,
    )
    expect(screen.getByText('Sticker | One')).toBeInTheDocument()
    expect(screen.getByText('Sticker | Two')).toBeInTheDocument()
    expect(screen.queryByText('Sticker | Three')).not.toBeInTheDocument()

    act(() => {
      vi.advanceTimersByTime(5_000)
    })
    expect(screen.getByText('Sticker | Three')).toBeInTheDocument()
    expect(screen.getByText('Sticker | Four')).toBeInTheDocument()
    expect(screen.queryByText('Sticker | One')).not.toBeInTheDocument()

    const rotationCall = setIntervalSpy.mock.calls.find((call) => call[1] === 5_000)
    expect(rotationCall).toBeTruthy()
    unmount()
    expect(clearIntervalSpy).toHaveBeenCalled()
  })

  it('pauses rotation on pointer hover and resumes on leave', () => {
    vi.useFakeTimers()
    render(
      <MemoryRouter>
        <TickerStrip status={status} worldTime={1_000} />
      </MemoryRouter>,
    )
    const tapeWindow = screen.getByTestId('ticker-tape-window')
    fireEvent.pointerEnter(tapeWindow)
    act(() => {
      vi.advanceTimersByTime(10_000)
    })
    expect(screen.getByText('Sticker | One')).toBeInTheDocument()
    expect(screen.queryByText('Sticker | Three')).not.toBeInTheDocument()

    fireEvent.pointerLeave(tapeWindow)
    act(() => {
      vi.advanceTimersByTime(5_000)
    })
    expect(screen.getByText('Sticker | Three')).toBeInTheDocument()
  })

  it('pauses rotation while focus is within the tape segment', () => {
    vi.useFakeTimers()
    render(
      <MemoryRouter>
        <TickerStrip status={status} worldTime={1_000} />
      </MemoryRouter>,
    )
    const tapeLink = screen.getByRole('link', { name: /Tape/ })
    fireEvent.focus(tapeLink)
    act(() => {
      vi.advanceTimersByTime(10_000)
    })
    expect(screen.queryByText('Sticker | Three')).not.toBeInTheDocument()

    fireEvent.blur(screen.getByTestId('ticker-tape-window'), { relatedTarget: document.body })
    act(() => {
      vi.advanceTimersByTime(5_000)
    })
    expect(screen.getByText('Sticker | Three')).toBeInTheDocument()
  })

  it('disables automatic rotation under prefers-reduced-motion', () => {
    setReducedMotion(true)
    vi.useFakeTimers()
    render(
      <MemoryRouter>
        <TickerStrip status={status} worldTime={1_000} />
      </MemoryRouter>,
    )
    act(() => {
      vi.advanceTimersByTime(20_000)
    })
    expect(screen.getByText('Sticker | One')).toBeInTheDocument()
    expect(screen.getByText('Sticker | Two')).toBeInTheDocument()
    expect(screen.queryByText('Sticker | Three')).not.toBeInTheDocument()
  })

  it('reacts to prefers-reduced-motion changes while mounted', () => {
    const reducedMotion = setReactiveReducedMotion(false)
    vi.useFakeTimers()
    render(
      <MemoryRouter>
        <TickerStrip status={status} worldTime={1_000} />
      </MemoryRouter>,
    )
    act(() => {
      reducedMotion.set(true)
    })
    act(() => {
      vi.advanceTimersByTime(20_000)
    })
    expect(screen.getByText('Sticker | One')).toBeInTheDocument()
    expect(screen.queryByText('Sticker | Three')).not.toBeInTheDocument()
  })

  it('does not repeat the first entry when an odd tape count wraps to the final page', () => {
    hoisted.tapeItems = [
      printEntry(1, 'sticker-1_stack', 'buy'),
      printEntry(2, 'sticker-2_stack', 'sell'),
      printEntry(3, 'sticker-3_stack', 'buy'),
    ]
    vi.useFakeTimers()
    render(
      <MemoryRouter>
        <TickerStrip status={status} worldTime={1_000} />
      </MemoryRouter>,
    )
    expect(screen.getByText('Sticker | One')).toBeInTheDocument()
    expect(screen.getByText('Sticker | Two')).toBeInTheDocument()

    act(() => {
      vi.advanceTimersByTime(5_000)
    })
    expect(screen.getByText('Sticker | Three')).toBeInTheDocument()
    expect(screen.queryByText('Sticker | One')).not.toBeInTheDocument()

    act(() => {
      vi.advanceTimersByTime(5_000)
    })
    expect(screen.getByText('Sticker | One')).toBeInTheDocument()
    expect(screen.getByText('Sticker | Two')).toBeInTheDocument()
  })
})
