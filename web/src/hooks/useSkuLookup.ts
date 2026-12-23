import { useMemo } from 'react'
import { useQueries } from '@tanstack/react-query'

import { marketApi } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'
import { QUERY_STALE_MS } from '../api/queryConfig'
import type { MarketItemSummary } from '../api/types'

/** Maximum unique SKUs accepted by one `/api/catalog/lookup` request. */
export const SKU_LOOKUP_BATCH_SIZE = 100

/** Splits unique sorted SKU ids into bounded lookup batches. */
export function chunkSkuLookup(skus: string[], batchSize = SKU_LOOKUP_BATCH_SIZE): string[][] {
  const unique = [...new Set(skus)].sort()
  const chunks: string[][] = []
  for (let index = 0; index < unique.length; index += batchSize) {
    chunks.push(unique.slice(index, index + batchSize))
  }
  return chunks
}

/** Resolves catalog names/images/summary fields for SKU lists via bounded,
 * cached batch lookups (`GET /api/catalog/lookup`) instead of one detail
 * request per SKU. Active batches still refresh on the throttled 4 s live tick
 * cadence because summary quotes include FVM/change/sparkline fields. */
export function useSkuLookup(
  skus: string[],
  refreshKey?: string | number,
  enabled = true,
): Map<string, MarketItemSummary> {
  const chunks = useMemo(() => chunkSkuLookup(skus), [skus])
  const queries = useQueries({
    queries: chunks.map((chunk) => ({
      queryKey:
        refreshKey === undefined
          ? queryKeys.market.lookup(chunk)
          : [...queryKeys.market.lookup(chunk), refreshKey],
      queryFn: () => marketApi.lookup(chunk),
      staleTime: QUERY_STALE_MS.reference,
      enabled,
    })),
  })
  return useMemo(() => {
    const map = new Map<string, MarketItemSummary>()
    for (const query of queries) {
      for (const item of query.data?.items ?? []) {
        map.set(item.sku, item)
      }
    }
    return map
  }, [queries])
}
