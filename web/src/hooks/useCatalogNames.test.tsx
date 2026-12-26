import { QueryClient, QueryClientProvider } from '@tanstack/react-query'
import { render, screen } from '@testing-library/react'
import { afterEach, describe, expect, it, vi } from 'vitest'

import type { MarketItemSummary } from '../api/types'
import { useCatalogNames } from './useCatalogNames'

function summary(sku: string, name: string): MarketItemSummary {
  return {
    sku,
    base_id: `base-${sku}`,
    name,
    base_name: name,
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
    floatless: false,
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
    best_bid_qty: null,
    best_ask_cents: null,
    best_ask_qty: null,
    mid_cents: null,
    spread_bps: null,
    change_24h_bps: null,
    change_7d_bps: null,
    volume_24h_qty: 0,
    volume_24h_gross_cents: 0,
    sparkline: [],
    discount_vs_reference_bps: null,
    demand: null,
    preview_float_micro: null,
    preview_float_percentile_bps: null,
    preview_float_tier: null,
    preview_float_badges: [],
    preview_wear: null,
    preview_edition: null,
    preview_stickers: [],
    sticker_slots: 5,
    sticker_slots_free: 5,
    delivery_lock_ms: 0,
    promo_purchase: false,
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
  const names = useCatalogNames(skus)
  return (
    <div data-testid="names">
      {skus.map((sku) => `${sku}=${names.get(sku) ?? ''}`).join('|')}
    </div>
  )
}

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('useCatalogNames', () => {
  it('batches, dedupes and caches catalog name lookups and falls back safely for unknown SKUs', async () => {
    const requested: string[][] = []
    const fetchMock = vi.fn(async (input: RequestInfo | URL) => {
      const url = new URL(String(input), 'http://localhost')
      expect(url.pathname).toBe('/api/catalog/lookup')
      const skus = (url.searchParams.get('skus') ?? '').split(',').filter(Boolean)
      requested.push(skus)
      return jsonResponse({
        items: skus
          .filter((sku) => sku !== 'sticker-unknown_stack')
          .map((sku) => summary(sku, sku === 'sticker-34_stack' ? 'Sticker | Banana' : `Catalog ${sku}`)),
        missing: skus.filter((sku) => sku === 'sticker-unknown_stack'),
        revision: 1,
        world_time_ms: 0,
      })
    })
    vi.stubGlobal('fetch', fetchMock)
    const client = new QueryClient({
      defaultOptions: { queries: { retry: false } },
    })
    const skus = [
      'sticker-34_stack',
      'sticker-34_stack',
      'sticker-unknown_stack',
      ...Array.from({ length: 115 }, (_, index) => `sticker-${String(index).padStart(3, '0')}_stack`),
    ]
    const view = render(
      <QueryClientProvider client={client}>
        <Probe skus={skus} />
      </QueryClientProvider>,
    )
    await screen.findByText(
      (text) =>
        text.includes('sticker-34_stack=Sticker | Banana') &&
        text.includes('sticker-114_stack=Catalog sticker-114_stack'),
    )
    expect(requested).toHaveLength(2)
    expect(requested.every((chunk) => chunk.length <= 100)).toBe(true)
    expect(new Set(requested.flat()).size).toBe(requested.flat().length)
    expect(requested.flat()).toHaveLength(117)
    expect(fetchMock).toHaveBeenCalledTimes(2)
    const text = screen.getByTestId('names').textContent ?? ''
    expect(text).toContain('sticker-unknown_stack=Sticker | Unknown')
    expect(text).not.toContain('sticker-unknown_stack=sticker-unknown_stack')

    view.unmount()
    const cached = render(
      <QueryClientProvider client={client}>
        <Probe skus={skus} />
      </QueryClientProvider>,
    )
    await screen.findByText((text) => text.includes('sticker-34_stack=Sticker | Banana'))
    expect(fetchMock).toHaveBeenCalledTimes(2)
    cached.unmount()
  })
})
