import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { leagueApi, rivalsApi } from '../api/domainApi'
import { portfolioApi, type LeaderboardParams } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'
import { normalizeLeaderboardQuery } from '../lib/cursorPagination'

export function usePortfolioHistory(enabled = true, cursor?: string) {
  return useQuery({
    queryKey: cursor
      ? queryKeys.portfolioHistoryPage({ limit: 90, cursor })
      : queryKeys.portfolioHistory,
    queryFn: () => (cursor ? portfolioApi.history(90, cursor) : portfolioApi.history(90)),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 5_000,
  })
}

export function useRivals(enabled = true) {
  return useQuery({
    queryKey: queryKeys.rivals,
    queryFn: rivalsApi.list,
    enabled,
    staleTime: 4_000,
  })
}

export function useRivalProfile(firmId: string | null) {
  return useQuery({
    queryKey: queryKeys.rival(firmId ?? ''),
    queryFn: () => rivalsApi.rival(firmId ?? ''),
    enabled: Boolean(firmId),
    staleTime: 5_000,
  })
}

export function invalidateRivalState(queryClient: ReturnType<typeof useQueryClient>) {
  void queryClient.invalidateQueries({ queryKey: queryKeys.rivals })
  void queryClient.invalidateQueries({ queryKey: queryKeys.rivals })
  void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
  void queryClient.invalidateQueries({ queryKey: queryKeys.quests })
  void queryClient.invalidateQueries({ queryKey: queryKeys.tradeJournal })
}

export function useOfferChallenge() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: ({ rivalId, templateId }: { rivalId: string; templateId: string }) =>
      rivalsApi.offerChallenge(rivalId, templateId),
    onSuccess: () => invalidateRivalState(queryClient),
  })
}

export function useChallengeAction(action: 'accept' | 'decline' | 'claim') {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (id: string) => rivalsApi[action](id),
    onSuccess: () => invalidateRivalState(queryClient),
  })
}

export function useLeague(enabled = true) {
  return useQuery({
    queryKey: queryKeys.league,
    queryFn: leagueApi.view,
    enabled,
    staleTime: 5_000,
  })
}

export function useLeagueJoin() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: () => leagueApi.join(),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.league })
      void queryClient.invalidateQueries({ queryKey: queryKeys.leaderboardRoot })
      void queryClient.invalidateQueries({ queryKey: queryKeys.me })
      void queryClient.invalidateQueries({ queryKey: queryKeys.quests })
    },
  })
}

export function useLeagueLeave() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: () => leagueApi.leave(),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.league })
      void queryClient.invalidateQueries({ queryKey: queryKeys.leaderboardRoot })
      void queryClient.invalidateQueries({ queryKey: queryKeys.me })
    },
  })
}

export function useLeaderboard(params: LeaderboardParams = {}, enabled = true) {
  const safe = normalizeLeaderboardQuery(params)
  return useQuery({
    queryKey: queryKeys.leaderboard(safe),
    queryFn: () => leagueApi.leaderboard(safe),
    enabled,
    placeholderData: (previous) => previous,
    staleTime: 5_000,
  })
}
