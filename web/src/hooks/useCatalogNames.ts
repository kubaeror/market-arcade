import { useMemo } from 'react'

import type { MarketItemSummary } from '../api/types'
import { itemDisplayName } from '../lib/skuDisplay'
import { useSkuLookup } from './useSkuLookup'

/** Pure projection from catalog lookup rows to resolved display names. */
export function catalogNamesFromLookup(
  skus: readonly string[],
  lookup: ReadonlyMap<string, MarketItemSummary>,
): Map<string, string> {
  const names = new Map<string, string>()
  for (const sku of skus) {
    const trimmed = sku.trim()
    if (!trimmed) {
      continue
    }
    names.set(
      trimmed,
      itemDisplayName({
        name: lookup.get(trimmed)?.name,
        sku: trimmed,
      }),
    )
  }
  return names
}

/**
 * Resolves a catalog display name from a prepared `nameForSku` map, falling
 * back to the shared human-readable SKU formatter (never the raw SKU id).
 */
export function resolveCatalogName(
  names: ReadonlyMap<string, string> | undefined,
  sku: string | null | undefined,
): string {
  const trimmed = sku?.trim() ?? ''
  if (!trimmed) {
    return itemDisplayName({})
  }
  return names?.get(trimmed) ?? itemDisplayName({ sku: trimmed })
}

/**
 * Batched, deduplicated and cached catalog name lookup for a screen-level SKU
 * list. Delegates request batching/caching to `useSkuLookup` (React Query
 * `/api/catalog/lookup` chunks) and always returns a human-readable name:
 * the catalog `name` for known SKUs, otherwise a safe SKU-derived fallback.
 */
export function useCatalogNames(
  skus: string[],
  refreshKey?: string | number,
  enabled = true,
): Map<string, string> {
  const uniqueKey = useMemo(
    () =>
      [...new Set(skus.map((sku) => sku.trim()).filter(Boolean))]
        .sort()
        .join('\u0001'),
    [skus],
  )
  const unique = useMemo(
    () => (uniqueKey ? uniqueKey.split('\u0001') : []),
    [uniqueKey],
  )
  const lookup = useSkuLookup(unique, refreshKey, enabled && unique.length > 0)
  return useMemo(() => catalogNamesFromLookup(unique, lookup), [unique, lookup])
}
