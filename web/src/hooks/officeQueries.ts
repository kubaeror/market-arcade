import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query'

import { officeApi } from '../api/domainApi'
import { queryKeys } from '../api/queryKeys'
import { QUERY_STALE_MS } from '../api/queryConfig'
import type { OfficeLayout } from '../api/types'

export function useOffice(enabled = true) {
  return useQuery({
    queryKey: queryKeys.office,
    queryFn: officeApi.get,
    enabled,
    staleTime: 3_000,
  })
}

export function useOfficePublic(profileId: string | undefined, enabled = true) {
  return useQuery({
    queryKey: queryKeys.officePublic(profileId ?? ''),
    queryFn: () => officeApi.publicOffice(profileId ?? ''),
    enabled: Boolean(profileId) && enabled,
    staleTime: QUERY_STALE_MS.reference,
  })
}

export function useSaveOfficeLayout() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (layout: OfficeLayout) => officeApi.saveLayout(layout),
    onSuccess: (data) => {
      queryClient.setQueryData(queryKeys.office, {
        revision: data.revision,
        world_time_ms: data.world_time_ms,
        office: data.office,
      })
      void queryClient.invalidateQueries({ queryKey: queryKeys.office })
      void queryClient.invalidateQueries({ queryKey: queryKeys.status })
    },
  })
}

export function useRefreshOfficeGuestbook() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: () => officeApi.refreshGuestbook(),
    onSuccess: (data) => {
      queryClient.setQueryData(queryKeys.office, {
        revision: data.revision,
        world_time_ms: data.world_time_ms,
        office: data.office,
      })
    },
  })
}

export function useVisitOffice() {
  const queryClient = useQueryClient()
  return useMutation({
    mutationFn: (profileId: string) => officeApi.visit(profileId),
    onSuccess: (_data, profileId) => {
      void queryClient.invalidateQueries({ queryKey: queryKeys.officePublic(profileId) })
      void queryClient.invalidateQueries({ queryKey: queryKeys.office })
    },
  })
}
