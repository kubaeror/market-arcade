import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react'
import { MemoryRouter } from 'react-router-dom'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

import type {
  MarketItemSummary,
  MeResponse,
  ScreenerResponse,
  ScreenerRowData,
} from '../../api/types'
import { BasketProvider } from '../../context/BasketContext'
import { ScreenerPage } from './ScreenerPage'

const NOW = 1_800_000_000_000
const meFixture = { id: 'p_1' } as unknown as MeResponse

function row(overrides: Partial<ScreenerRowData> = {}): ScreenerRowData {
  return {
    sku: 'sku_a',
    name: 'Row One',
    image: 'sku_a.webp',
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rare',
    rarity_name: 'Rare',
    rarity_color: '#4b69ff',
    price_cents: 800,
    reference_price_cents: 1000,
    fvm_cents: 990,
    discount_vs_reference_bps: 2000,
    spread_bps: 1000,
    change_24h_bps: 300,
    change_7d_bps: null,
    volume_24h_gross_cents: 2400,
    demand_label: 'heating',
    demand_score_bps: 12_000,
    confidence_bps: 8000,
    intake_state: 'open',
    vault_demand_label: 'heating',
    consensus_median_target_cents: 1200,
    consensus_expected_change_bps: 2000,
    consensus_bullish_bps: 6200,
    consensus_confidence_bps: 5500,
    consensus_low_target_cents: 900,
    consensus_high_target_cents: 1400,
    ...overrides,
  }
}

function screenerResponse(
  overrides: Partial<ScreenerResponse> & { items?: ScreenerRowData[] } = {},
): ScreenerResponse {
  const items = overrides.items ?? [row()]
  return {
    items,
    total: items.length,
    page: 1,
    per_page: 50,
    total_pages: 1,
    market_count: 100,
    consensus_count: 90,
    screens: [],
    revision: 3,
    world_time_ms: NOW,
    ...overrides,
  }
}

function marketSummary(overrides: Partial<MarketItemSummary> = {}): MarketItemSummary {
  return {
    sku: 'sku_a',
    base_id: 'base_a',
    name: 'Row One',
    base_name: 'Row One',
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rare',
    rarity_name: 'Rare',
    rarity_color: '#4b69ff',
    collection: null,
    collection_name: null,
    wear: null,
    wear_name: null,
    edition: null,
    kind: 'unique_skin_variant',
    stackable: false,
    image: 'sku_a.webp',
    liquidity_tier: 'high',
    tags: [],
    provenance_class: 'none',
    provenance_eligible: false,
    min_float_micro: null,
    max_float_micro: null,
    seed_price_cents: 1000,
    reference_price_cents: 1000,
    fvm_cents: 990,
    confidence_bps: 8000,
    last_price_cents: null,
    best_bid_cents: null,
    best_ask_cents: 950,
    mid_cents: null,
    spread_bps: null,
    change_24h_bps: null,
    change_7d_bps: null,
    volume_24h_qty: 0,
    volume_24h_gross_cents: 0,
    sparkline: [],
    discount_vs_reference_bps: 500,
    demand: { score_bps: 10_000, label: 'steady' },
    ...overrides,
  }
}

function jsonResponse(body: unknown, status = 200) {
  return {
    ok: status >= 200 && status < 300,
    status,
    text: async () => JSON.stringify(body),
  } as Response
}

function renderPage() {
  const client = new QueryClient({
    defaultOptions: {
      queries: { retry: false },
      mutations: { retry: false },
    },
  })
  return render(
    <MemoryRouter initialEntries={['/screener']}>
      <QueryClientProvider client={client}>
        <BasketProvider profileId="p_1">
          <ScreenerPage />
        </BasketProvider>
      </QueryClientProvider>
    </MemoryRouter>,
  )
}

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>((res) => {
    resolve = res
  })
  return { promise, resolve }
}

function stubApi(
  handler: (url: URL, init?: RequestInit) => Promise<Response | undefined> | Response | undefined,
) {
  const fn = vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
    const url = new URL(String(input), 'http://localhost')
    return (
      (await handler(url, init)) ??
      jsonResponse({ error: { code: 'not_found', message: `unmocked ${url}` } }, 404)
    )
  })
  vi.stubGlobal('fetch', fn)
  return fn
}

function basketLegs(): Array<{ sku: string; leg: { price_cents?: number } }> {
  const raw = window.localStorage.getItem('vault_basket_p_1')
  return raw ? (JSON.parse(raw) as Array<{ sku: string; leg: { price_cents?: number } }>) : []
}

beforeEach(() => {
  window.localStorage.clear()
  window.sessionStorage.clear()
})

afterEach(() => {
  vi.unstubAllGlobals()
  window.localStorage.clear()
  window.sessionStorage.clear()
})

describe('ScreenerPage regressions', () => {
  it('does not show stale rows while paging and clamps an out-of-range page after a shrink', async () => {
    let shrink = false
    let page2Gate: ReturnType<typeof deferred<void>> | null = deferred<void>()
    const requestedPages: number[] = []
    stubApi(async (url) => {
      if (url.pathname === '/api/me') return jsonResponse(meFixture)
      if (url.pathname !== '/api/screener') return undefined
      const page = Number(url.searchParams.get('page') ?? '1')
      requestedPages.push(page)
      if (page === 1) {
        return jsonResponse(
          screenerResponse({
            page: 1,
            total_pages: shrink ? 1 : 2,
            total: 1,
            items: [row({ sku: 'sku_a', name: shrink ? 'Row Clamped' : 'Row One' })],
          }),
        )
      }
      if (page === 2) {
        if (shrink) {
          return jsonResponse(
            screenerResponse({ page: 2, total_pages: 1, total: 1, items: [] }),
          )
        }
        if (page2Gate) {
          await page2Gate.promise
        }
        return jsonResponse(
          screenerResponse({
            page: 2,
            total_pages: 2,
            total: 1,
            items: [row({ sku: 'sku_b', name: 'Row Two', price_cents: 1200 })],
          }),
        )
      }
      return jsonResponse(screenerResponse())
    })
    renderPage()
    expect(await screen.findByText('Row One')).toBeInTheDocument()

    fireEvent.click(screen.getByRole('button', { name: 'Next page' }))
    await waitFor(() => expect(requestedPages).toContain(2))
    // The prior page must not be rendered under the new page label while loading.
    expect(screen.queryByText('Row One')).not.toBeInTheDocument()
    page2Gate.resolve()
    page2Gate = null
    expect(await screen.findByText('Row Two')).toBeInTheDocument()

    shrink = true
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }))
    expect(await screen.findByText('Row Clamped')).toBeInTheDocument()
    expect(screen.queryByText(/No SKUs match these conditions/)).not.toBeInTheDocument()
    expect(requestedPages.slice(-2)).toEqual([2, 1])
  })

  it('surfaces API errors on refresh even when cached rows existed', async () => {
    let fail = false
    stubApi((url) => {
      if (url.pathname === '/api/me') return jsonResponse(meFixture)
      if (url.pathname === '/api/screener') {
        return fail
          ? jsonResponse({ error: { code: 'internal_error', message: 'boom failed' } }, 500)
          : jsonResponse(screenerResponse())
      }
      return undefined
    })
    renderPage()
    expect(await screen.findByText('Row One')).toBeInTheDocument()
    fail = true
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }))
    expect(await screen.findByText('boom failed')).toBeInTheDocument()
    expect(screen.getByRole('alert')).toBeInTheDocument()
    expect(screen.queryByText('Row One')).not.toBeInTheDocument()
  })

  it('shows invalid saved-screen validation instead of sending it to the server', async () => {
    const invalidScreen = {
      id: 'bad_screen',
      name: 'Bad legacy',
      config: {
        logic: 'and',
        columns: ['price'],
        conditions: Array.from({ length: 33 }, (_, index) => ({
          id: `c${index}`,
          field: 'price_cents',
          op: 'gte',
          value: '1',
        })),
      },
      alertEnabled: true,
      createdAt: 0,
      updatedAt: 0,
    }
    const longValueScreen = {
      id: 'bad_long_value',
      name: 'Bad long value',
      config: {
        logic: 'and',
        columns: ['price'],
        conditions: [{ id: 'c1', field: 'category', op: 'contains', value: 'x'.repeat(129) }],
      },
      alertEnabled: true,
      createdAt: 0,
      updatedAt: 0,
    }
    const validScreen = {
      id: 'good_screen',
      name: 'Good screen',
      config: {
        logic: 'and',
        columns: ['price'],
        conditions: [{ id: 'c1', field: 'price_cents', op: 'gte', value: '1' }],
      },
      alertEnabled: false,
      createdAt: 0,
      updatedAt: 0,
    }
    window.localStorage.setItem(
      'vault_screener_screens_p_1',
      JSON.stringify([validScreen, invalidScreen, longValueScreen]),
    )
    const screenPayloads: string[] = []
    stubApi((url) => {
      if (url.pathname === '/api/me') return jsonResponse(meFixture)
      if (url.pathname === '/api/screener') {
        const screens = url.searchParams.get('screens')
        if (screens) {
          screenPayloads.push(screens)
        }
        return jsonResponse(
          screenerResponse({
            screens: [{ id: 'good_screen', total: 1 }],
          }),
        )
      }
      return undefined
    })
    renderPage()
    expect(await screen.findByText('Row One')).toBeInTheDocument()
    expect(await screen.findByText('At most 32 conditions are allowed.')).toBeInTheDocument()
    expect(
      await screen.findByText('Condition values must be 128 characters or fewer.'),
    ).toBeInTheDocument()
    await waitFor(() => expect(screenPayloads.length).toBeGreaterThan(0))
    expect(screenPayloads.some((payload) => payload.includes('bad_screen'))).toBe(false)
    expect(screenPayloads.some((payload) => payload.includes('bad_long_value'))).toBe(false)
    expect(screenPayloads.some((payload) => payload.includes('good_screen'))).toBe(true)
    const loadButtons = screen.getAllByRole('button', { name: 'Load' })
    expect(loadButtons.filter((button) => (button as HTMLButtonElement).disabled)).toHaveLength(2)
    expect(loadButtons.some((button) => !(button as HTMLButtonElement).disabled)).toBe(true)
  })

  it('caps builder conditions and condition value length', async () => {
    stubApi((url) => {
      if (url.pathname === '/api/me') return jsonResponse(meFixture)
      if (url.pathname === '/api/screener') return jsonResponse(screenerResponse())
      return undefined
    })
    renderPage()
    expect(await screen.findByText('Row One')).toBeInTheDocument()
    for (let index = 0; index < 32; index += 1) {
      fireEvent.click(screen.getByRole('button', { name: /Add condition/i }))
    }
    const addButton = screen.getByRole('button', { name: /Add condition/i })
    expect(addButton).toBeDisabled()
    expect(screen.getByText(/32\/32 conditions/)).toBeInTheDocument()
    const valueInput = screen.getAllByLabelText(/Value for condition/)[0]
    expect(valueInput).toHaveAttribute('maxlength', '128')
    fireEvent.change(valueInput, { target: { value: 'x'.repeat(140) } })
    expect((valueInput as HTMLInputElement).value).toHaveLength(128)
  }, 15_000)

  it('refreshes an on-page selected row price before adding it to the basket', async () => {
    let price = 800
    let requests = 0
    stubApi((url) => {
      if (url.pathname === '/api/me') return jsonResponse(meFixture)
      if (url.pathname === '/api/screener') {
        requests += 1
        return jsonResponse(
          screenerResponse({ items: [row({ sku: 'sku_a', name: 'Row One', price_cents: price })] }),
        )
      }
      return undefined
    })
    renderPage()
    expect(await screen.findByText('Row One')).toBeInTheDocument()
    fireEvent.click(screen.getByLabelText('Select Row One'))
    expect(screen.getByText('1 selected')).toBeInTheDocument()
    price = 900
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }))
    await waitFor(() => expect(requests).toBeGreaterThanOrEqual(2))
    await waitFor(() => expect(screen.getByText('$9.00')).toBeInTheDocument())
    fireEvent.click(screen.getByRole('button', { name: /Add to basket/i }))
    await waitFor(() => {
      const legs = basketLegs()
      expect(legs).toHaveLength(1)
      expect(legs[0].sku).toBe('sku_a')
      expect(legs[0].leg.price_cents).toBe(900)
    })
  })

  it('refreshes off-page selected row prices via compact catalog lookup', async () => {
    const page2Gate = deferred<void>()
    const lookupRequested: string[] = []
    let lookupPrice = 950
    let mainRevision = 3
    stubApi(async (url) => {
      if (url.pathname === '/api/me') return jsonResponse(meFixture)
      if (url.pathname === '/api/catalog/lookup') {
        const skus = (url.searchParams.get('skus') ?? '').split(',').filter(Boolean)
        lookupRequested.push(...skus)
        return jsonResponse({
          items: skus.map((sku) => marketSummary({ sku, best_ask_cents: lookupPrice })),
          missing: [],
          revision: mainRevision,
          world_time_ms: NOW,
        })
      }
      if (url.pathname !== '/api/screener') return undefined
      const page = Number(url.searchParams.get('page') ?? '1')
      if (page === 2) {
        await page2Gate.promise
        return jsonResponse(
          screenerResponse({
            page: 2,
            total_pages: 2,
            total: 1,
            revision: mainRevision,
            items: [row({ sku: 'sku_b', name: 'Row Two', price_cents: 1200 })],
          }),
        )
      }
      return jsonResponse(
        screenerResponse({
          page: 1,
          total_pages: 2,
          total: 1,
          revision: mainRevision,
          items: [row({ sku: 'sku_a', name: 'Row One', price_cents: 800 })],
        }),
      )
    })
    renderPage()
    expect(await screen.findByText('Row One')).toBeInTheDocument()
    fireEvent.click(screen.getByLabelText('Select Row One'))
    fireEvent.click(screen.getByRole('button', { name: 'Next page' }))
    page2Gate.resolve()
    expect(await screen.findByText('Row Two')).toBeInTheDocument()
    await waitFor(() => expect(lookupRequested).toEqual(['sku_a']))
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    lookupPrice = 975
    mainRevision = 4
    fireEvent.click(screen.getByRole('button', { name: 'Refresh' }))
    await waitFor(() => expect(lookupRequested).toEqual(['sku_a', 'sku_a']))
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 0))
    })
    fireEvent.click(screen.getByRole('button', { name: /Add to basket/i }))
    await waitFor(() => {
      const legs = basketLegs()
      expect(legs).toHaveLength(1)
      expect(legs[0].sku).toBe('sku_a')
      expect(legs[0].leg.price_cents).toBe(975)
    })
  })
})
