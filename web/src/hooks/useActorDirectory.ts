import { useCallback, useContext, useMemo } from 'react'
import { QueryClient, QueryClientContext, useQuery } from '@tanstack/react-query'

import { worldApi } from '../api/endpoints'
import { queryKeys } from '../api/queryKeys'
import { QUERY_STALE_MS } from '../api/queryConfig'
import { actorDisplayName, buildActorNameMap } from '../lib/actorLabels'

const DISABLED_CLIENT = new QueryClient({
  defaultOptions: { queries: { enabled: false, retry: false } },
})

/**
 * Resolves actor ids to display names via the public `/api/actors` directory.
 * Safe outside `QueryClientProvider` (e.g. isolated component tests): the
 * lookup is disabled and falls back to role labels without firing requests.
 */
export function useActorDirectory(meId?: string | null) {
  const client = useContext(QueryClientContext)
  const actorsQuery = useQuery(
    {
      queryKey: queryKeys.actors,
      queryFn: worldApi.actors,
      staleTime: QUERY_STALE_MS.reference,
      enabled: Boolean(client),
    },
    client ?? DISABLED_CLIENT,
  )
  const names = useMemo(
    () => buildActorNameMap(actorsQuery.data?.items),
    [actorsQuery.data?.items],
  )
  const label = useCallback(
    (id: string | null | undefined, fallback?: string) =>
      actorDisplayName(id, { names, meId, fallback }),
    [names, meId],
  )
  const title = useCallback(
    (id: string | null | undefined) => {
      if (!id) {
        return undefined
      }
      return id.trim() || undefined
    },
    [],
  )
  return {
    names,
    label,
    title,
    isLoading: Boolean(client) && actorsQuery.isLoading,
  }
}
