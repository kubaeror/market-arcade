import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { operatorApi } from '../api/domainApi'
import { queryKeys } from '../api/queryKeys'
import type { OperatorCreateCodeRequest } from '../api/types'

function invalidateOperator(queryClient: ReturnType<typeof useQueryClient>) {
  void queryClient.invalidateQueries({ queryKey: ['operator'] })
  void queryClient.invalidateQueries({ queryKey: queryKeys.profiles })
  void queryClient.invalidateQueries({ queryKey: queryKeys.bootstrap })
  void queryClient.invalidateQueries({ queryKey: queryKeys.status })
}

export function useOperatorWorld(operatorKey: string) {
  return useQuery({
    queryKey: queryKeys.operator('world'),
    queryFn: () => operatorApi.world(operatorKey),
    enabled: Boolean(operatorKey),
    retry: false,
    staleTime: 5_000,
  })
}

export function useOperatorProfiles(operatorKey: string) {
  return useQuery({
    queryKey: queryKeys.operator('profiles'),
    queryFn: () => operatorApi.profiles(operatorKey),
    enabled: Boolean(operatorKey),
    retry: false,
    staleTime: 5_000,
  })
}

export function useOperatorCodes(operatorKey: string) {
  return useQuery({
    queryKey: queryKeys.operator('codes'),
    queryFn: () => operatorApi.codes(operatorKey),
    enabled: Boolean(operatorKey),
    retry: false,
    staleTime: 5_000,
  })
}

export function useOperatorCreateCode(operatorKey: string) {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (body: OperatorCreateCodeRequest) => operatorApi.createCode(operatorKey, body),
    onSuccess: () => invalidateOperator(queryClient),
  })
}

export function useOperatorRevokeCode(operatorKey: string) {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (code: string) => operatorApi.revokeCode(operatorKey, code),
    onSuccess: () => invalidateOperator(queryClient),
  })
}

export function useOperatorRetireProfile(operatorKey: string) {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (profileId: string) => operatorApi.retireProfile(operatorKey, profileId),
    onSuccess: () => invalidateOperator(queryClient),
  })
}

export function useOperatorResetWorld(operatorKey: string) {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (body: { confirm: string; seed?: number }) =>
      operatorApi.resetWorld(operatorKey, body),
    onSuccess: () => {
      invalidateOperator(queryClient)
      void queryClient.invalidateQueries()
    },
  })
}
