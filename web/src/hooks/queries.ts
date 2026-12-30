import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { isApiError } from '../api/client'
import {
  collectionsApi,
  contactsApi,
  hallOfFameApi,
  marketApi,
  marketDataApi,
  portfolioApi,
  worldApi,
  type MarketItemsQuery,
  type TapeParams,
} from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'
import { QUERY_STALE_MS } from '../api/queryConfig'
import type {
  BootstrapResponse,
  CandleInterval,
  CreateProfileRequest,
  SelectSessionResponse,
  WorldStatusResponse,
} from '../api/types'
import { normalizeNotificationsQuery } from '../lib/cursorPagination'
import { useEventStreamState } from './useEventStream'

export function useBootstrap() {
  return useQuery({
    queryKey: queryKeys.bootstrap,
    queryFn: worldApi.bootstrap,
    staleTime: QUERY_STALE_MS.catalog,
  })
}

/**
 * World status with SSE fallback polling. Polls faster while the stream is
 * disconnected/reconnecting or while an offline catch-up is running.
 */
export function useWorldStatus() {
  const { connection } = useEventStreamState()
  return useQuery({
    queryKey: queryKeys.status,
    queryFn: worldApi.status,
    staleTime: 0,
    refetchInterval: (query) => {
      const data = query.state.data
      if (data?.catching_up) {
        return 1_000
      }
      if (connection !== 'connected') {
        return 2_500
      }
      return 15_000
    },
  })
}

export function useProfiles() {
  return useQuery({
    queryKey: queryKeys.profiles,
    queryFn: worldApi.profiles,
    staleTime: QUERY_STALE_MS.profile,
  })
}

export function useMe(enabled = true) {
  return useQuery({
    queryKey: queryKeys.me,
    queryFn: worldApi.me,
    enabled,
    retry: (failureCount, error) => {
      if (isApiError(error) && [401, 409, 404].includes(error.status)) {
        return false
      }
      return failureCount < 2
    },
    staleTime: 2_000,
  })
}

export function useNotifications(
  params: {
    limit?: number
    query?: string
    cursor?: string | null
    unread?: boolean
    kind?: string
  } = {},
  enabled = true,
) {
  const safe = normalizeNotificationsQuery(params)
  return useQuery({
    queryKey: queryKeys.notifications(safe),
    queryFn: () => worldApi.notifications(safe),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 2_000,
  })
}

export function useContacts() {
  return useQuery({
    queryKey: queryKeys.contacts,
    queryFn: () => contactsApi.list(),
    staleTime: QUERY_STALE_MS.staticContent,
  })
}

export function useWatchlist(enabled = true) {
  return useQuery({
    queryKey: queryKeys.watchlist,
    queryFn: portfolioApi.watchlist,
    enabled,
    staleTime: 5_000,
  })
}

export function useToggleWatchlist() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ sku, watched }: { sku: string; watched: boolean }) =>
      portfolioApi.toggleWatchlist(sku, watched),
    onSuccess: (data) => {
      queryClient.setQueryData(queryKeys.watchlist, data)
      void queryClient.invalidateQueries({ queryKey: queryKeys.market.all })
    },
  })
}

export function usePriceAlerts(enabled = true) {
  return useQuery({
    queryKey: queryKeys.priceAlerts,
    queryFn: portfolioApi.priceAlerts,
    enabled,
    staleTime: 5_000,
  })
}

export function useSetPriceAlert() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({
      sku,
      aboveCents,
      belowCents,
    }: {
      sku: string
      aboveCents: number | null
      belowCents: number | null
    }) => portfolioApi.setPriceAlert(sku, aboveCents, belowCents),
    onSuccess: (data) => {
      queryClient.setQueryData(queryKeys.priceAlerts, data)
      void queryClient.invalidateQueries({ queryKey: queryKeys.watchlist })
      void queryClient.invalidateQueries({ queryKey: queryKeys.me })
    },
  })
}

export function useRemovePriceAlert() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (sku: string) => portfolioApi.removePriceAlert(sku),
    onSuccess: (data) => {
      queryClient.setQueryData(queryKeys.priceAlerts, data)
      void queryClient.invalidateQueries({ queryKey: queryKeys.watchlist })
      void queryClient.invalidateQueries({ queryKey: queryKeys.me })
    },
  })
}

export function usePublicProfile(profileId: string | null | undefined, enabled = true) {
  return useQuery({
    queryKey: queryKeys.publicProfile(profileId ?? ''),
    queryFn: () => worldApi.publicProfile(profileId ?? ''),
    enabled: enabled && Boolean(profileId),
    staleTime: 10_000,
  })
}

export function useMarketItems(params: MarketItemsQuery, enabled = true) {
  return useQuery({
    queryKey: queryKeys.market.items(params),
    queryFn: () => marketApi.items(params),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 1_500,
  })
}

export function useMarketOrderProfile() {
  return useQuery({
    queryKey: queryKeys.market.orderProfile,
    queryFn: () => marketApi.orderProfile(),
    staleTime: 60_000,
    retry: false,
  })
}

export function useMarketDetail(sku: string | undefined) {
  return useQuery({
    queryKey: queryKeys.market.detail(sku ?? ''),
    queryFn: () => marketApi.detail(sku ?? ''),
    enabled: Boolean(sku),
    staleTime: 1_500,
  })
}

export function useMarketBook(sku: string | undefined) {
  return useQuery({
    queryKey: queryKeys.market.book(sku ?? ''),
    queryFn: () => marketApi.book(sku ?? ''),
    enabled: Boolean(sku),
    staleTime: 1_000,
  })
}

export function useMarketCandles(
  sku: string | undefined,
  interval: CandleInterval,
  limit = 160,
) {
  return useQuery({
    queryKey: queryKeys.market.candles(sku ?? '', interval),
    queryFn: () => marketApi.candles(sku ?? '', interval, limit),
    enabled: Boolean(sku),
    staleTime: 2_000,
  })
}

export function useMyOrders(status: 'open' | 'history' | 'all' = 'all', enabled = true) {
  return useQuery({
    queryKey: queryKeys.market.orders(status),
    queryFn: () => marketApi.myOrders(status),
    enabled,
    staleTime: 1_500,
  })
}

export function useMarketTape(params: TapeParams = {}, enabled = true) {
  return useQuery({
    queryKey: queryKeys.tape(params),
    queryFn: () => marketApi.tape(params),
    enabled,
    staleTime: 2_000,
  })
}

export function useCollections(enabled = true) {
  return useQuery({
    queryKey: queryKeys.collections.list,
    queryFn: collectionsApi.list,
    enabled,
    staleTime: 5_000,
  })
}

export function useHallOfFame(enabled = true) {
  return useQuery({
    queryKey: queryKeys.hallOfFame,
    queryFn: hallOfFameApi.get,
    enabled,
    staleTime: 5_000,
  })
}

export function useCollectionDetail(id: string | null | undefined) {
  return useQuery({
    queryKey: queryKeys.collections.detail(id ?? ''),
    queryFn: () => collectionsApi.detail(id ?? ''),
    enabled: Boolean(id),
    staleTime: 5_000,
  })
}

export function useMarketFacets(enabled = true) {
  return useQuery({
    queryKey: queryKeys.market.facets,
    queryFn: marketApi.facets,
    enabled,
    staleTime: QUERY_STALE_MS.catalog,
  })
}

/** Public PriceBook/reference-data runtime status (loaded/applied metadata). */
export function useMarketDataStatus() {
  return useQuery({
    queryKey: queryKeys.marketData.status,
    queryFn: marketDataApi.status,
    staleTime: QUERY_STALE_MS.reference,
    refetchInterval: 60_000,
  })
}

/** Top movers for the slim ticker: `/api/market/movers` with top-volume fallback. */
export function useTickerMovers() {
  return useQuery({
    queryKey: queryKeys.tickerMovers,
    queryFn: async () => {
      try {
        const movers = await marketApi.movers(6)
        const combined = [...movers.gainers, ...movers.losers]
        if (combined.length > 0) {
          return { items: combined }
        }
      } catch {
        // Fall through to the catalog top-volume fallback below.
      }
      const fallback = await marketApi.items({ sort: 'top_volume', per_page: 30, page: 1 })
      return { items: fallback.items }
    },
    staleTime: 15_000,
  })
}

export function useCalendar() {
  return useQuery({
    queryKey: queryKeys.calendar,
    queryFn: worldApi.calendar,
    staleTime: QUERY_STALE_MS.reference,
  })
}

export function useInventory(enabled = true) {
  return useQuery({
    queryKey: queryKeys.inventory({ group_by: 'none' }),
    queryFn: () => portfolioApi.inventory({ group_by: 'none' }),
    enabled,
    staleTime: 3_000,
  })
}

export function useOfflineReport(enabled = true) {
  return useQuery({
    queryKey: queryKeys.offlineReport,
    queryFn: worldApi.offlineReport,
    enabled,
    staleTime: 5_000,
  })
}

export function useCreateProfile() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (body: CreateProfileRequest) => worldApi.createProfile(body),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.profiles })
    },
  })
}

export function useSelectSession() {
  const queryClient = useQueryClient()
  return useMutation<SelectSessionResponse, Error, { profileId: string; replace?: boolean }>({
    mutationFn: ({ profileId, replace }) => worldApi.selectSession(profileId, replace ?? false),
    onSuccess: (data) => {
      // Patch cached session/status immediately so the shell never flashes the
      // previously active profile, then refresh everything from the server.
      queryClient.setQueryData<WorldStatusResponse>(queryKeys.status, (current) =>
        current
          ? {
              ...current,
              active_session: data.session,
              active_profile_id: data.session.profile_id,
              active_profile_name: data.session.profile_name,
              speed: data.session.speed,
              catching_up: data.session.catching_up,
              world_time_ms: data.world_time_ms,
              session_ended_at_ms: null,
              revision: data.revision,
            }
          : current,
      )
      queryClient.setQueryData<BootstrapResponse>(queryKeys.bootstrap, (current) =>
        current ? { ...current, active_session: data.session } : current,
      )
      queryClient.removeQueries({ queryKey: queryKeys.me })
      void queryClient.invalidateQueries()
    },
  })
}

export function useLeaveSession() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: () => worldApi.leaveSession(),
    onSuccess: () => {
      queryClient.removeQueries({ queryKey: queryKeys.me })
      void queryClient.invalidateQueries()
    },
  })
}

export function useSetSpeed() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (speed: number) => worldApi.setSpeed(speed),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.status })
      void queryClient.invalidateQueries({ queryKey: queryKeys.bootstrap })
      void queryClient.invalidateQueries({ queryKey: queryKeys.me })
    },
  })
}

export function useRedeemCode() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (code: string) => worldApi.redeemCode(code),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.me })
      void queryClient.invalidateQueries({ queryKey: queryKeys.status })
    },
  })
}
