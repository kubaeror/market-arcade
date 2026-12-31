import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import {
  boomsApi,
  exchangeApi,
  lotsApi,
  quietApi,
  wantedApi,
} from '../api/endpoints'
import type { TradeItemsParams } from '../api/endpoints'
import type { TradeFavoritesResponse } from '../api/types'
import { queryKeys } from '../api/queryKeys'
import { QUERY_STALE_MS } from '../api/queryConfig'

export function useExchangePartners() {
  return useQuery({
    queryKey: [...queryKeys.exchange, 'partners'] as const,
    queryFn: exchangeApi.partners,
    staleTime: QUERY_STALE_MS.reference,
  })
}

export function useTradeItems(params: TradeItemsParams = {}, enabled = true) {
  return useQuery({
    queryKey: queryKeys.exchangeTrade(params),
    queryFn: () => exchangeApi.tradeItems(params),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 2_000,
  })
}

export function usePartnerDetail(id: string | null) {
  return useQuery({
    queryKey: [...queryKeys.exchange, 'partner', id] as const,
    queryFn: () => exchangeApi.partner(id ?? ''),
    enabled: Boolean(id),
    staleTime: 3_000,
  })
}

export function useExchangeOffers(
  filter: 'all' | 'incoming' | 'outgoing' | 'open' = 'all',
  enabled = true,
) {
  return useQuery({
    queryKey: [...queryKeys.exchange, 'offers', filter] as const,
    queryFn: () => exchangeApi.offers(filter),
    enabled,
    staleTime: 2_000,
  })
}

export function useWantedAds(
  params: {
    status?: string
    sku?: string
    base_id?: string
    poster?: string
    for_you?: boolean
    mine?: boolean
  } = {},
  enabled = true,
) {
  return useQuery({
    queryKey: [...queryKeys.wanted, 'list', params] as const,
    queryFn: () => wantedApi.list(params),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 3_000,
  })
}

export function useMyWantedAds(params: { status?: string } = {}, enabled = true) {
  return useQuery({
    queryKey: [...queryKeys.wanted, 'my', params] as const,
    queryFn: () => wantedApi.my(params),
    enabled,
    staleTime: 2_000,
  })
}

export function useWantedMatches(adId: string | null) {
  return useQuery({
    queryKey: [...queryKeys.wanted, 'matches', adId] as const,
    queryFn: () => wantedApi.matches(adId ?? ''),
    enabled: Boolean(adId),
    staleTime: 1_500,
  })
}

export function useQuietExposure(enabled = true) {
  return useQuery({
    queryKey: [...queryKeys.quiet, 'exposure'] as const,
    queryFn: quietApi.exposure,
    enabled,
    staleTime: 2_000,
  })
}

export function useQuietIndications(enabled = true) {
  return useQuery({
    queryKey: [...queryKeys.quiet, 'indications'] as const,
    queryFn: quietApi.indications,
    enabled,
    staleTime: 2_000,
  })
}

export function useQuietCounterparties(enabled = true) {
  return useQuery({
    queryKey: [...queryKeys.quiet, 'counterparties'] as const,
    queryFn: quietApi.counterparties,
    enabled,
    staleTime: 5_000,
  })
}

export function useQuietDeals(status: string | undefined, enabled = true) {
  return useQuery({
    queryKey: [...queryKeys.quiet, 'deals', status ?? 'all'] as const,
    queryFn: () => quietApi.deals(status),
    enabled,
    staleTime: 2_000,
  })
}

export function useQuietHistory(enabled = true) {
  return useQuery({
    queryKey: [...queryKeys.quiet, 'history'] as const,
    queryFn: quietApi.history,
    enabled,
    staleTime: 3_000,
  })
}

export function useLots(
  params: {
    kind?: string
    status?: string
    owner?: string
    watching?: boolean
    search?: string
  } = {},
  enabled = true,
) {
  return useQuery({
    queryKey: [...queryKeys.lots, 'list', params] as const,
    queryFn: () => lotsApi.list(params),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 2_500,
  })
}

export function useLotDetail(id: string | null) {
  return useQuery({
    queryKey: [...queryKeys.lots, 'detail', id] as const,
    queryFn: () => lotsApi.detail(id ?? ''),
    enabled: Boolean(id),
    staleTime: 1_500,
  })
}

export function useMyLots(enabled = true) {
  return useQuery({
    queryKey: [...queryKeys.lots, 'my'] as const,
    queryFn: lotsApi.my,
    enabled,
    staleTime: 2_000,
  })
}


export function useTradeFavorites(profileId: string) {
  return useQuery({
    queryKey: queryKeys.tradeFavorites(profileId),
    queryFn: exchangeApi.favorites,
    enabled: Boolean(profileId),
    staleTime: QUERY_STALE_MS.staticContent,
  })
}

export function useToggleTradeFavorite(profileId: string) {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ sku, favorite }: { sku: string; favorite?: boolean }) =>
      exchangeApi.toggleFavorite(sku, favorite),
    onSuccess: (data: TradeFavoritesResponse) => {
      queryClient.setQueryData(queryKeys.tradeFavorites(profileId), data)
      void queryClient.invalidateQueries({ queryKey: queryKeys.exchangeTradeRoot })
    },
  })
}

export function useBooms(limit = 12, enabled = true) {
  return useQuery({
    queryKey: [...queryKeys.booms, limit] as const,
    queryFn: () => boomsApi.overview(limit),
    enabled,
    staleTime: 5_000,
  })
}
