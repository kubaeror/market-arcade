import { useQuery } from '@tanstack/react-query'

import { exchangeApi, type ShopItemsParams } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'

/** VAULT730 Shop catalog query (session/profile-aware key + ETag revalidation). */
export function useShopItems(profileId: string, params: ShopItemsParams = {}, enabled = true) {
  return useQuery({
    queryKey: queryKeys.exchangeShop(profileId, params),
    queryFn: () => exchangeApi.shopItems(params),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 2_000,
  })
}
