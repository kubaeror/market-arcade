import { describe, expect, it } from 'vitest'

import type { MarketDataStatusResponse } from '../api/types'
import {
  formatAgeSeconds,
  formatFetchedTimestamp,
  hasAppliedPriceBook,
  presentReferenceStatus,
} from './pricebookStatus'

const base: MarketDataStatusResponse = {
  revision: 1,
  world_time_ms: 1_766_210_000_000,
  server_time_ms: 1_766_210_000_000,
  available: false,
  filename: 'pricebook.json',
  loaded_version: null,
  loaded_sha256: null,
  source: null,
  fetched_at: null,
  applied_version: null,
  applied_sha256: null,
  applied_fetched_at: null,
  applied_schema_version: null,
  up_to_date: false,
  coverage: null,
  entry_counts: {
    total: 0,
    live_listing: 0,
    suggested_only: 0,
    unavailable: 0,
    illiquid: 0,
    with_history: 0,
    catalog_skus: 0,
    mapped_skus: 0,
    resolved_entries: 0,
    applied_live: 0,
  },
  fallback_counts: {
    missing_market_hash_name: 0,
    missing_entry: 0,
    suggested_only: 0,
    unavailable: 0,
    invalid_reference: 0,
    total: 0,
  },
  confidence_counts: { pricebook_live_median: 0, catalog_heuristic_fallback: 0 },
  age_seconds: null,
  stale: false,
  stale_after_seconds: 604_800,
}

describe('pricebook status helpers', () => {
  it('formats relative age and full fetched timestamps', () => {
    expect(formatAgeSeconds(null)).toBeNull()
    expect(formatAgeSeconds(0)).toBe('just now')
    expect(formatAgeSeconds(4)).toBe('just now')
    expect(formatAgeSeconds(42)).toBe('42s ago')
    expect(formatAgeSeconds(3_600)).toBe('1h ago')
    expect(formatAgeSeconds(8 * 86_400)).toBe('8d ago')
    expect(formatFetchedTimestamp('2026-12-22T00:00:00Z')).toBe('22 Dec 2026, 00:00 UTC')
    expect(formatFetchedTimestamp('not-a-date')).toBe('not-a-date')
    expect(formatFetchedTimestamp(null)).toBeNull()
  })

  it('derives loaded/applied states only from API fields', () => {
    expect(presentReferenceStatus(base)).toMatchObject({
      label: 'Catalog heuristics',
      tone: 'neutral',
      loaded: false,
      applied: false,
    })
    expect(
      presentReferenceStatus({
        ...base,
        applied_version: '1.0.0',
      }),
    ).toMatchObject({
      label: 'PriceBook file absent · applied snapshot',
      tone: 'info',
      loaded: false,
      applied: true,
    })
    expect(
      presentReferenceStatus({
        ...base,
        available: true,
        loaded_version: '1.0.0',
      }),
    ).toMatchObject({
      label: 'PriceBook loaded · not applied',
      tone: 'warn',
      loaded: true,
      applied: false,
    })
    expect(
      presentReferenceStatus({
        ...base,
        available: true,
        loaded_version: '1.0.0',
        applied_version: '1.0.0',
        applied_schema_version: 1,
      }),
    ).toMatchObject({
      label: 'PriceBook loaded · applied differs',
      tone: 'warn',
    })
    expect(
      presentReferenceStatus({
        ...base,
        available: true,
        loaded_version: '1.0.0',
        applied_version: '1.0.0',
        applied_schema_version: 1,
        up_to_date: true,
      }),
    ).toMatchObject({
      label: 'PriceBook applied · up to date',
      tone: 'profit',
    })
  })

  it('detects applied metadata independently of availability', () => {
    expect(hasAppliedPriceBook(base)).toBe(false)
    expect(hasAppliedPriceBook({ ...base, applied_schema_version: 1 })).toBe(true)
  })
})
