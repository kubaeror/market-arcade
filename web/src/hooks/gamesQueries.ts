import { useMemo } from 'react'
import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import {
  gamesApi,
  type BattleRequest,
  type ClaimGameProgressionRequest,
  type GameCaseQueryParams,
  type GameLeaderboardQueryParams,
  type GamePreferencesPatch,
  type GamePreferencesResponse,
  type GameResultSellRequest,
  type OpenGameCasesRequest,
  type UpgradeRequest,
  type UpgraderTargetRequest,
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

export function useGameProgression(enabled = true) {
  return useQuery({
    queryKey: queryKeys.games.progression,
    queryFn: () => gamesApi.progression(),
    enabled,
    staleTime: 2_000,
  })
}

export interface ClaimGameProgressionVariables {
  body: ClaimGameProgressionRequest
  idempotencyKey: string
}

export function useClaimGameProgression() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ body, idempotencyKey }: ClaimGameProgressionVariables) =>
      gamesApi.claimProgression(body, idempotencyKey),
    // Await the games + me invalidations so callers keep claim controls
    // disabled until the progression view reflects the confirmed claim.
    onSuccess: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: queryKeys.games.all }),
        queryClient.invalidateQueries({ queryKey: queryKeys.me }),
      ])
    },
  })
}

export function useGameLeaderboards(
  params: GameLeaderboardQueryParams,
  enabled = true,
) {
  return useQuery({
    queryKey: queryKeys.games.leaderboards(params),
    queryFn: () => gamesApi.leaderboards(params),
    enabled,
    staleTime: 5_000,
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

export function useUpgraderTargets(params: UpgraderTargetRequest, enabled = true) {
  return useQuery({
    queryKey: queryKeys.games.targets(params),
    queryFn: () => gamesApi.upgraderTargets(params),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 5_000,
  })
}

const EMPTY_UPGRADE_REQUEST: UpgradeRequest = { instance_ids: [], stacks: [] }

function isStructurallyValidUpgradeRequest(request: UpgradeRequest | null): request is UpgradeRequest {
  if (!request) {
    return false
  }
  const stackSkus = new Set<string>()
  let units = request.instance_ids.length
  if (units > 20 || new Set(request.instance_ids).size !== request.instance_ids.length) {
    return false
  }
  for (const stack of request.stacks) {
    if (!stack.sku.trim() || !Number.isInteger(stack.qty) || stack.qty <= 0) {
      return false
    }
    if (stackSkus.has(stack.sku)) {
      return false
    }
    stackSkus.add(stack.sku)
    units += stack.qty
  }
  if (units < 1 || units > 20) {
    return false
  }
  const hasTarget = Boolean(request.target_sku?.trim())
  const hasSteps =
    request.steps != null &&
    request.steps.length >= 1 &&
    request.steps.length <= 5 &&
    request.steps.every((step) => Boolean(step.target_sku.trim()))
  return (hasTarget && request.steps == null) || (hasSteps && request.target_sku == null)
}

/** Read-only Upgrader preview keyed by the exact request payload; disabled
 * until the request is structurally valid (and `enabled` is true). */
export function useUpgraderPreview(request: UpgradeRequest | null, enabled = true) {
  const validRequest = isStructurallyValidUpgradeRequest(request) ? request : null
  const requestKey = request ? JSON.stringify(request) : ''
  const queryEnabled = enabled && validRequest != null
  return useQuery({
    queryKey: queryKeys.games.upgraderPreview(requestKey),
    queryFn: () => gamesApi.upgraderPreview(validRequest ?? EMPTY_UPGRADE_REQUEST),
    enabled: queryEnabled,
    staleTime: 0,
  })
}

export interface ExecuteUpgradeVariables {
  body: UpgradeRequest
  idempotencyKey: string
}

export function useExecuteUpgrade() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ body, idempotencyKey }: ExecuteUpgradeVariables) =>
      gamesApi.executeUpgrade(body, idempotencyKey),
    onSuccess: () => invalidateGames(queryClient),
  })
}

const EMPTY_BATTLE_REQUEST: BattleRequest = {
  case_ids: [],
  opponents: 1,
  mode: 'highest',
}

function isStructurallyValidBattleRequest(
  request: BattleRequest | null,
): request is BattleRequest {
  if (!request) {
    return false
  }
  if (request.case_ids.length < 1 || request.case_ids.length > 5) {
    return false
  }
  if (request.case_ids.some((caseId) => !caseId.trim())) {
    return false
  }
  if (!Number.isInteger(request.opponents) || request.opponents < 1 || request.opponents > 3) {
    return false
  }
  return request.mode === 'highest' || request.mode === 'underdog'
}

/** Read-only Case Battle quote keyed by the exact request payload; disabled
 * until a structurally valid case sequence and opponent count exist. */
export function useBattleQuote(request: BattleRequest | null, enabled = true) {
  const validRequest = isStructurallyValidBattleRequest(request) ? request : null
  const requestKey = request ? JSON.stringify(request) : ''
  const queryEnabled = enabled && validRequest != null
  return useQuery({
    queryKey: queryKeys.games.battleQuote(requestKey),
    queryFn: () => gamesApi.battleQuote(validRequest ?? EMPTY_BATTLE_REQUEST),
    enabled: queryEnabled,
    staleTime: 0,
  })
}

export interface ExecuteBattleVariables {
  body: BattleRequest
  idempotencyKey: string
}

export function useExecuteBattle() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ body, idempotencyKey }: ExecuteBattleVariables) =>
      gamesApi.executeBattle(body, idempotencyKey),
    onSuccess: () => invalidateGames(queryClient),
  })
}

export interface ToggleFavoriteTargetVariables {
  sku: string
  favorite: boolean
  currentFavoriteSkus: string[]
}

/** Client-merged favorite target toggle with optimistic preferences update and
 * rollback on error; each toggle uses a fresh idempotency key. */
export function useToggleFavoriteGameTarget() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ sku, favorite, currentFavoriteSkus }: ToggleFavoriteTargetVariables) => {
      const nextSkus = favorite
        ? [...currentFavoriteSkus, sku].filter((id, index, all) => all.indexOf(id) === index)
        : currentFavoriteSkus.filter((id) => id !== sku)
      return gamesApi.updatePreferences(
        { favorite_target_skus: nextSkus },
        newGameIdempotencyKey(),
      )
    },
    onMutate: async ({ sku, favorite, currentFavoriteSkus }) => {
      await queryClient.cancelQueries({ queryKey: queryKeys.games.preferences })
      const previous = queryClient.getQueryData<GamePreferencesResponse>(
        queryKeys.games.preferences,
      )
      if (previous) {
        const nextSkus = favorite
          ? [...currentFavoriteSkus, sku].filter((id, index, all) => all.indexOf(id) === index)
          : currentFavoriteSkus.filter((id) => id !== sku)
        queryClient.setQueryData<GamePreferencesResponse>(queryKeys.games.preferences, {
          ...previous,
          favorite_target_skus: nextSkus,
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
      void queryClient.invalidateQueries({
        queryKey: queryKeys.games.upgraderTargetsRoot,
      })
    },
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
