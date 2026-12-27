import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { predictionsApi } from '../api/domainApi'
import { queryKeys } from '../api/queryKeys'
import type { PredictionTradeRequest } from '../api/types'

export function usePredictions(status?: string) {
  return useQuery({
    queryKey: queryKeys.predictionList(status ?? 'all'),
    queryFn: () => predictionsApi.list(status),
    staleTime: 2_000,
  })
}

export function usePredictionDetail(id: string | undefined) {
  return useQuery({
    queryKey: queryKeys.predictionDetail(id ?? ''),
    queryFn: () => predictionsApi.detail(id ?? ''),
    enabled: Boolean(id),
    staleTime: 1_500,
  })
}

export function usePredictionHistory(id: string | undefined) {
  return useQuery({
    queryKey: queryKeys.predictionHistory(id ?? ''),
    queryFn: () => predictionsApi.history(id ?? ''),
    enabled: Boolean(id),
    staleTime: 2_000,
  })
}

export function usePredictionPositions(enabled = true) {
  return useQuery({
    queryKey: queryKeys.predictionPositions,
    queryFn: () => predictionsApi.positions(),
    enabled,
    staleTime: 2_000,
  })
}

export function usePredictionPreviewTrade() {
  return useMutation({
    mutationFn: (body: PredictionTradeRequest) => predictionsApi.previewTrade(body),
  })
}

export function usePredictionTrade() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (body: PredictionTradeRequest) => predictionsApi.trade(body),
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.predictions })
      void queryClient.invalidateQueries({ queryKey: queryKeys.me })
      void queryClient.invalidateQueries({ queryKey: queryKeys.status })
      void queryClient.invalidateQueries({ queryKey: queryKeys.credit })
    },
  })
}
