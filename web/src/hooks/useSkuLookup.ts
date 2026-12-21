import { useMemo } from 'react'
import { useQueries } from '@tanstack/react-query'

import { marketApi } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'
import type { MarketItemDetail } from '../api/types'

/** Resolves catalog names/images/FVM for SKU lists returned without catalog metadata. */
export function useSkuLookup(skus: string[]): Map<string, MarketItemDetail> {
  const unique = useMemo(() => [...new Set(skus)].sort(), [skus])
  const queries = useQueries({
    queries: unique.map((sku) => ({
      queryKey: queryKeys.market.detail(sku),
      queryFn: () => marketApi.detail(sku),
      staleTime: 30_000,
    })),
  })
  return useMemo(() => {
    const map = new Map<string, MarketItemDetail>()
    queries.forEach((query, index) => {
      const sku = unique[index]
      if (sku && query.data) {
        map.set(sku, query.data)
      }
    })
    return map
  }, [queries, unique])
}
