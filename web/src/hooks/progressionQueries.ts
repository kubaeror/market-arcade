import { useQuery } from '@tanstack/react-query'

import { armoryApi, contactsApi, questsApi } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'
import { QUERY_STALE_MS } from '../api/queryConfig'

export interface QuestQueryParams {
  group?: string
  status?: string
  giver?: string
  path?: string
  chapter?: number
  tracked?: boolean
}

export function useQuests(params: QuestQueryParams = {}, enabled = true) {
  return useQuery({
    queryKey: [...queryKeys.quests, params] as const,
    queryFn: () => questsApi.list(params),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 2_000,
  })
}

export function usePaths() {
  return useQuery({
    queryKey: queryKeys.paths,
    queryFn: questsApi.paths,
    staleTime: QUERY_STALE_MS.staticContent,
  })
}

export function useJournal(enabled = true) {
  return useQuery({
    queryKey: queryKeys.journal,
    queryFn: questsApi.journal,
    enabled,
    staleTime: QUERY_STALE_MS.reference,
  })
}

export function useContactDetail(id: string | null) {
  return useQuery({
    queryKey: queryKeys.contact(id ?? ''),
    queryFn: () => contactsApi.detail(id ?? ''),
    enabled: Boolean(id),
    staleTime: QUERY_STALE_MS.staticContent,
  })
}

export function useArmoryStatus(enabled = true) {
  return useQuery({
    queryKey: [...queryKeys.armory, 'status'] as const,
    queryFn: armoryApi.status,
    enabled,
    staleTime: 2_000,
  })
}

export function useArmoryChallenges(enabled = true) {
  return useQuery({
    queryKey: [...queryKeys.armory, 'challenges'] as const,
    queryFn: armoryApi.challenges,
    enabled,
    staleTime: 2_000,
  })
}

export function useArmoryHistory(enabled = true) {
  return useQuery({
    queryKey: [...queryKeys.armory, 'history'] as const,
    queryFn: armoryApi.history,
    enabled,
    staleTime: 3_000,
  })
}
