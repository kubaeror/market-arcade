import type { QueryClient } from '@tanstack/react-query'

import { marketApi } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'
import { QUERY_STALE_MS } from '../api/queryConfig'
import type { TradeUpResultResponse } from '../api/types'
import { itemDisplayName } from './skuDisplay'

/** Resolves the catalog display name for a Trade-Up output, falling back to a readable SKU label. */
export async function resolveTradeUpOutputName(
  queryClient: QueryClient,
  result: TradeUpResultResponse,
): Promise<string> {
  try {
    const lookup = await queryClient.fetchQuery({
      queryKey: queryKeys.market.lookup([result.output_sku]),
      queryFn: () => marketApi.lookup([result.output_sku]),
      staleTime: QUERY_STALE_MS.reference,
    })
    const match = lookup.items.find((item) => item.sku === result.output_sku)
    return itemDisplayName({
      name: match?.name,
      base_name: match?.base_name,
      sku: result.output_sku,
      base_id: result.output_base_id,
    })
  } catch {
    return itemDisplayName({ sku: result.output_sku, base_id: result.output_base_id })
  }
}
