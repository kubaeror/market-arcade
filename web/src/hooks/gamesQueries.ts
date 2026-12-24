import { useMemo } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import {
  gamesApi,
  type GameCaseQueryParams,
  type GamePreferencesPatch,
  type GamePreferencesResponse,
  type GameResultSellRequest,
  type OpenGameCasesRequest,
} from '../api/games'
import { queryKeys } from '../api/queryKeys'
import { newGameIdempotencyKey } from '../lib/gameRequests'
import { invalidateGames } from '../lib/invalidation'

export function useGamesOverview(params: GameCaseQueryParams = {}, enabled = true) {
  return useQuery({
    queryKey: queryKeys.games.overview(params),
    queryFn: () => gamesApi.overview(params),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 5_000,
  })
}

export function useGameCase(caseId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: queryKeys.games.case(caseId ?? ''),
    queryFn: () => gamesApi.caseDetail(caseId ?? ''),
    enabled: enabled && Boolean(caseId),
    staleTime: 2_000,
  })
}

/** Case id -> display name map from the public overview cache; empty when the
 * games artifact is unavailable so callers can fall back to case ids. */
export function useGameCaseNames(): Map<string, string> {
  const overviewQuery = useGamesOverview()
  return useMemo(() => {
    const map = new Map<string, string>()
    for (const card of overviewQuery.data?.cases ?? []) {
      map.set(card.id, card.name)
    }
    return map
  }, [overviewQuery.data?.cases])
}

export interface OpenGameCaseVariables {
  caseId: string
  body: OpenGameCasesRequest
  idempotencyKey: string
}

export function useOpenGameCase() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ caseId, body, idempotencyKey }: OpenGameCaseVariables) =>
      gamesApi.openCase(caseId, body, idempotencyKey),
    onSuccess: () => invalidateGames(queryClient),
  })
}

export function useGameHistory(
  params: { cursor?: string; limit?: number } = {},
  enabled = true,
) {
  return useQuery({
    queryKey: queryKeys.games.history(params),
    queryFn: () => gamesApi.history(params),
    enabled,
    staleTime: 2_000,
  })
}

export function useGameStats(enabled = true) {
  return useQuery({
    queryKey: queryKeys.games.stats,
    queryFn: () => gamesApi.stats(),
    enabled,
    staleTime: 2_000,
  })
}

export function useGameFeed(limit?: number, enabled = true) {
  return useQuery({
    queryKey: queryKeys.games.feed(limit),
    queryFn: () => gamesApi.feed(limit),
    enabled,
    staleTime: 5_000,
  })
}

export function useGamePreferences(enabled = true) {
  return useQuery({
    queryKey: queryKeys.games.preferences,
    queryFn: () => gamesApi.preferences(),
    enabled,
    staleTime: 5_000,
  })
}

export interface UpdateGamePreferencesVariables {
  body: GamePreferencesPatch
  idempotencyKey: string
}

export function useUpdateGamePreferences() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ body, idempotencyKey }: UpdateGamePreferencesVariables) =>
      gamesApi.updatePreferences(body, idempotencyKey),
    onSuccess: (data) => {
      queryClient.setQueryData(queryKeys.games.preferences, data)
      invalidateGames(queryClient)
    },
  })
}

export interface SellGameResultsVariables {
  body: GameResultSellRequest
  idempotencyKey: string
}

export function useSellGameResultsPreview() {
  return useMutation({
    mutationFn: (body: GameResultSellRequest) => gamesApi.sellResultsPreview(body),
  })
}

export function useSellGameResults() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ body, idempotencyKey }: SellGameResultsVariables) =>
      gamesApi.sellResults(body, idempotencyKey),
    onSuccess: () => invalidateGames(queryClient),
  })
}

export interface ToggleFavoriteCaseVariables {
  caseId: string
  favorite: boolean
  currentFavoriteIds: string[]
}

/** Client-merged favorite toggle: optimistic preferences update with rollback
 * on error, fresh idempotency key per toggle, public cached overview untouched. */
export function useToggleFavoriteGameCase() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ caseId, favorite, currentFavoriteIds }: ToggleFavoriteCaseVariables) => {
      const nextIds = favorite
        ? [...currentFavoriteIds, caseId].filter((id, index, all) => all.indexOf(id) === index)
        : currentFavoriteIds.filter((id) => id !== caseId)
      return gamesApi.updatePreferences({ favorite_case_ids: nextIds }, newGameIdempotencyKey())
    },
    onMutate: async ({ caseId, favorite, currentFavoriteIds }) => {
      await queryClient.cancelQueries({ queryKey: queryKeys.games.preferences })
      const previous = queryClient.getQueryData<GamePreferencesResponse>(
        queryKeys.games.preferences,
      )
      if (previous) {
        const nextIds = favorite
          ? [...currentFavoriteIds, caseId].filter((id, index, all) => all.indexOf(id) === index)
          : currentFavoriteIds.filter((id) => id !== caseId)
        queryClient.setQueryData<GamePreferencesResponse>(queryKeys.games.preferences, {
          ...previous,
          favorite_case_ids: nextIds,
        })
      }
      return { previous }
    },
    onError: (_error, _variables, context) => {
      if (context?.previous) {
        queryClient.setQueryData(queryKeys.games.preferences, context.previous)
      }
    },
    onSuccess: (data) => {
      queryClient.setQueryData(queryKeys.games.preferences, data)
    },
  })
}
