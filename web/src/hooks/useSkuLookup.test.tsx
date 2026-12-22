import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { act, render, screen, waitFor } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { MarketItemSummary } from '../api/types'
import { invalidateForScope } from '../lib/liveInvalidation'
import { chunkSkuLookup, SKU_LOOKUP_BATCH_SIZE, useSkuLookup } from './useSkuLookup'

function summary(sku: string): MarketItemSummary {
  return {
    sku,
    base_id: `base-${sku}`,
    name: `Item ${sku}`,
    base_name: `Base ${sku}`,
    category: 'rifles',
    category_name: 'Rifles',
    rarity: 'rarity_common',
    rarity_name: 'Consumer',
    rarity_color: '#b0c3d9',
    collection: null,
    collection_name: null,
    wear: null,
    wear_name: null,
    edition: null,
    kind: 'unique_skin_variant',
    stackable: false,
    image: `${sku}.webp`,
    liquidity_tier: 'high',
    tags: [],
    provenance_class: 'none',
    provenance_eligible: false,
    min_float_micro: null,
    max_float_micro: null,
    seed_price_cents: 100,
    reference_price_cents: 100,
    fvm_cents: 100,
    confidence_bps: 5_000,
    last_price_cents: null,
    best_bid_cents: null,
    best_ask_cents: null,
    mid_cents: null,
    spread_bps: null,
    change_24h_bps: null,
    change_7d_bps: null,
    volume_24h_qty: 0,
    volume_24h_gross_cents: 0,
    sparkline: [],
    discount_vs_reference_bps: null,
    demand: { score_bps: 10_000, label: 'steady' },
  }
}

function jsonResponse(body: unknown) {
  return {
    ok: true,
    status: 200,
    text: async () => JSON.stringify(body),
  } as Response
}

function Probe({ skus }: { skus: string[] }) {
  const map = useSkuLookup(skus)
  return (
    <div data-testid="lookup">
      {skus
        .map((sku) => map.get(sku)?.name ?? '')
        .filter(Boolean)
        .join('|')}
    </div>
  )
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('useSkuLookup', () => {
  it('deduplicates, sorts and chunks SKU batches', () => {
    const skus = ['b', 'a', 'b', ...Array.from({ length: 205 }, (_, i) => `s${i}`)]
    const chunks = chunkSkuLookup(skus)
    expect(chunks.map((chunk) => chunk.length)).toEqual([
      SKU_LOOKUP_BATCH_SIZE,
      SKU_LOOKUP_BATCH_SIZE,
      expect.any(Number),
    ])
    expect(chunks.flat()).toHaveLength(207)
    expect(new Set(chunks.flat()).size).toBe(207)
    expect(chunks[0][0]).toBe('a')
    expect(chunks[0][1]).toBe('b')
  })

  it('batches >100 SKUs into bounded lookup requests and caches results', async () => {
    const requested: string[][] = []
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = new URL(String(input), 'http://localhost')
      expect(url.pathname).toBe('/api/catalog/lookup')
      const skus = (url.searchParams.get('skus') ?? '').split(',').filter(Boolean)
      requested.push(skus)
      return jsonResponse({
        items: skus.filter((sku) => sku !== 'missing').map(summary),
        missing: skus.filter((sku) => sku === 'missing'),
        revision: 1,
        world_time_ms: 0,
      })
    })
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const skus = [
      'missing',
      ...Array.from({ length: 120 }, (_, index) => `sku-${String(index).padStart(3, '0')}`),
    ]
    const view = render(
      <QueryClientProvider client={client}>
        <Probe skus={skus} />
      </QueryClientProvider>,
    )
    await screen.findByText((text) => text.includes('Item sku-000') && text.includes('Item sku-119'))
    expect(requested).toHaveLength(2)
    expect(requested.every((chunk) => chunk.length <= SKU_LOOKUP_BATCH_SIZE)).toBe(true)
    expect(requested.flat()).toHaveLength(121)
    expect(fetchMock).toHaveBeenCalledTimes(2)
    expect(screen.getByTestId('lookup').textContent).not.toContain('missing')

    view.unmount()
    render(
      <QueryClientProvider client={client}>
        <Probe skus={skus} />
      </QueryClientProvider>,
    )
    await screen.findByText((text) => text.includes('Item sku-000'))
    expect(fetchMock).toHaveBeenCalledTimes(2)

    // Active batches are refreshed by the throttled tick scope even though the
    // query staleTime is 30 s, keeping live summary quote fields near-live.
    await act(async () => {
      invalidateForScope(client, 'tick')
    })
    await waitFor(() => {
      expect(fetchMock).toHaveBeenCalledTimes(4)
    })
  })
})
