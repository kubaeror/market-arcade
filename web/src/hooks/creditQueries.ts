import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import {
  creditApi,
  type CreditBorrowRequest,
  type CreditCollateralRequest,
  type CreditRepayRequest,
} from '../api/domainApi'
import { queryKeys } from '../api/queryKeys'
import type { CreditActionRequest } from '../api/types'

export function invalidateCreditQueries(queryClient: ReturnType<typeof useQueryClient>) {
  void queryClient.invalidateQueries({ queryKey: queryKeys.credit })
  void queryClient.invalidateQueries({ queryKey: queryKeys.me })
  void queryClient.invalidateQueries({ queryKey: queryKeys.inventoryRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
  void queryClient.invalidateQueries({ queryKey: queryKeys.leaderboardRoot })
  void queryClient.invalidateQueries({ queryKey: queryKeys.league })
  void queryClient.invalidateQueries({ queryKey: queryKeys.predictions })
}

export function useCreditSummary(enabled = true) {
  return useQuery({
    queryKey: queryKeys.credit,
    queryFn: creditApi.summary,
    enabled,
    staleTime: 2_000,
  })
}

export function useCreditHistory(enabled = true) {
  return useQuery({
    queryKey: queryKeys.creditHistory,
    queryFn: creditApi.history,
    enabled,
    staleTime: 3_000,
  })
}

export function useCreditPreview() {
  return useMutation({
    mutationFn: (body: CreditActionRequest) => creditApi.preview(body),
  })
}

export function useCreditBorrow() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (body: CreditBorrowRequest) => creditApi.borrow(body),
    onSuccess: () => invalidateCreditQueries(queryClient),
  })
}

export function useCreditRepay() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (body: CreditRepayRequest) => creditApi.repay(body),
    onSuccess: () => invalidateCreditQueries(queryClient),
  })
}

export function useCreditCollateralAdd() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (body: CreditCollateralRequest) => creditApi.collateralAdd(body),
    onSuccess: () => invalidateCreditQueries(queryClient),
  })
}

export function useCreditCollateralRemove() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (body: CreditCollateralRequest) => creditApi.collateralRemove(body),
    onSuccess: () => invalidateCreditQueries(queryClient),
  })
}
