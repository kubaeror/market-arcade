import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import {
  gamesApi,
  type GameCaseQueryParams,
  type GamePreferencesPatch,
  type GameResultSellRequest,
  type OpenGameCasesRequest,
} from '../api/games'
import { queryKeys } from '../api/queryKeys'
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
