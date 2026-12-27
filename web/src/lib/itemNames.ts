/** Shared player-facing item name resolution.
 *
 * Catalog names are preferred whenever a caller supplies a prepared name map,
 * lookup result or resolver function. Unknown SKUs fall back to the shared
 * human-readable SKU formatter (never the raw id). */

import type { MarketItemSummary } from '../api/types'
import { itemDisplayName, skuDisplayName } from './skuDisplay'

export type SkuNameSource =
  | ReadonlyMap<string, string>
  | Record<string, string>
  | ((sku: string) => string | undefined)
  | null
  | undefined

/** Looks up a prepared display name without applying a fallback. */
export function lookupSkuName(
  source: SkuNameSource,
  sku: string | null | undefined,
): string | undefined {
  const trimmed = sku?.trim() ?? ''
  if (!trimmed || !source) {
    return undefined
  }
  let value: string | undefined
  if (typeof source === 'function') {
    value = source(trimmed)
  } else if (source instanceof Map) {
    value = source.get(trimmed)
  } else {
    value = (source as Record<string, string>)[trimmed]
  }
  const name = value?.trim()
  return name ? name : undefined
}

/** Resolves a SKU to a catalog name when supplied, otherwise a readable fallback. */
export function resolveSkuName(
  sku: string | null | undefined,
  source?: SkuNameSource,
): string {
  const resolved = lookupSkuName(source, sku)
  if (resolved) {
    return resolved
  }
  return skuDisplayName(sku?.trim() ?? '')
}

/** Projects catalog lookup rows into a plain SKU -> display-name map. */
export function namesFromLookup(
  lookup: ReadonlyMap<string, MarketItemSummary> | null | undefined,
): Map<string, string> {
  const names = new Map<string, string>()
  if (!lookup) {
    return names
  }
  for (const [sku, item] of lookup) {
    names.set(
      sku,
      itemDisplayName({
        name: item.name,
        base_name: item.base_name,
        sku,
      }),
    )
  }
  return names
}
