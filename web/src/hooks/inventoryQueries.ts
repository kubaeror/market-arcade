import { useQuery } from '@tanstack/react-query'

import { inventoryApi, type InventoryParams } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'

export function useInventoryList(params: InventoryParams = {}, enabled = true) {
  return useQuery({
    queryKey: queryKeys.inventory(params),
    queryFn: () => inventoryApi.list(params),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 2_500,
  })
}

export function useAutoFileRules(enabled = true) {
  return useQuery({
    queryKey: queryKeys.inventoryRules,
    queryFn: () => inventoryApi.rules(),
    enabled,
    staleTime: 2_500,
  })
}
